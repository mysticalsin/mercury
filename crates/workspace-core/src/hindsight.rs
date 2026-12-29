//! What the vault knows: the people, accounts and topics its items name, and how the items
//! connect. Every count, link and sentence here comes from an item that exists now. Locked
//! notes are counted and never read.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::files::settings;
use crate::format::{FormatError, NoteItem, OrbItem, SkillItem, TaskItem, atomic_write, fm_str};
use crate::insights::counted;
use crate::meetings::MeetingRecord;
use crate::names::NoteNames;
use crate::vault::{due_date, link_name};

const LABELS_PATH: &str = ".rain/ontology_labels.json";
/// Older versions kept a copy of the summaries here. It could outlive a deleted or locked note.
const OLD_MODELS_PATH: &str = ".rain/hindsight_models.json";
const REFLECTED: &str = "reflected.txt";
/// A drawing with more items than this cannot be read. The newest ones are kept.
const MOST_SOURCES: usize = 400;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OntologyLabelValue {
    pub value: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OntologyLabelGroup {
    pub key: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_label_type")]
    pub kind: String, // value | multi-values | text
    #[serde(default)]
    pub values: Vec<OntologyLabelValue>,
}

fn default_label_type() -> String {
    "multi-values".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OntologyLabelsConfig {
    pub attributes: Vec<OntologyLabelGroup>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HindsightEvidenceRef {
    pub source_id: String,
    pub source_kind: String, // note | meeting | task | skill | orb
    pub title: String,
    pub fact_type: String,
    pub excerpt: String,
    pub occurred_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HindsightEntity {
    pub id: String,
    pub canonical_name: String,
    /// Person | Account | Project | Department | Decision | Risk | Directive | Skill | Topic
    pub entity_type: String,
    pub aliases: Vec<String>,
    pub mention_count: usize,
    pub co_occurring: Vec<String>,
    pub tags: Vec<String>,
    pub first_seen: String,
    pub last_seen: String,
    pub summary: String,
    pub memories: Vec<HindsightEvidenceRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HindsightObservation {
    pub id: String,
    pub title: String,
    pub text: String,
    pub cluster_key: String,
    pub entities: Vec<String>,
    pub tags: Vec<String>,
    /// Items that name it.
    pub proof_count: usize,
    pub based_on: Vec<HindsightEvidenceRef>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HindsightMentalModel {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub summary: String,
    pub status: String, // fresh | attention
    pub entities: Vec<String>,
    /// Open risks recorded in meetings that name it.
    pub open_risks: Vec<String>,
    pub based_on: Vec<HindsightEvidenceRef>,
    pub refreshed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HindsightGraphNode {
    pub id: String,
    pub source_id: String,
    pub source_kind: String, // note | meeting | task | skill | orb | entity | observation | mental_model
    /// world | experience | observation | mental_model
    pub fact_type: String,
    pub entity_type: Option<String>,
    pub label: String,
    pub snippet: String,
    pub path: Option<String>,
    pub cluster_key: String,
    pub cluster_label: String,
    pub entities: Vec<String>,
    pub tags: Vec<String>,
    pub degree: usize,
    pub proof_count: usize,
    pub connectivity_heat: f32,
    pub recency_heat: f32,
    pub occurred_at: String,
    pub mentioned_at: String,
    pub fx: f32,
    pub fy: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HindsightGraphEdge {
    pub from: String,
    pub to: String,
    /// entity | semantic | temporal | causal
    pub link_type: String,
    pub weight: f32,
    pub entity_name: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HindsightStats {
    pub world_count: usize,
    pub experience_count: usize,
    pub observation_count: usize,
    pub mental_model_count: usize,
    pub entity_count: usize,
    /// Items the graph was built from, all of them, also those left out of the drawing.
    pub source_count: usize,
    /// Items changed since the last reflection.
    pub changed_since: Option<usize>,
    pub edge_counts: BTreeMap<String, usize>,
    pub locked_notes_excluded: usize,
    pub layout_ms: f64,
    pub last_reflected_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HindsightGraphPayload {
    pub nodes: Vec<HindsightGraphNode>,
    pub edges: Vec<HindsightGraphEdge>,
    pub entities: Vec<HindsightEntity>,
    pub observations: Vec<HindsightObservation>,
    pub mental_models: Vec<HindsightMentalModel>,
    pub labels: OntologyLabelsConfig,
    pub stats: HindsightStats,
}

pub fn default_ontology_labels() -> OntologyLabelsConfig {
    let values = |list: &[(&str, &str)]| list.iter().map(|(value, description)| OntologyLabelValue { value: (*value).into(), description: (*description).into() }).collect();
    OntologyLabelsConfig {
        attributes: vec![
            OntologyLabelGroup {
                key: "entity_type".into(),
                description: "What a name can stand for".into(),
                kind: "value".into(),
                values: values(&[
                    ("Person", "Attendees, assignees and @mentions"),
                    ("Account", "Companies and clients"),
                    ("Project", "Projects and programmes"),
                    ("Department", "Departments set on notes and meetings"),
                    ("Decision", "Decisions recorded in meetings"),
                    ("Risk", "Risks recorded in meetings"),
                    ("Directive", "Policies and rules"),
                    ("Skill", "Skills in this vault"),
                    ("Topic", "Names that are none of these"),
                ]),
            },
            OntologyLabelGroup {
                key: "domain".into(),
                description: "Words that put an item in a domain".into(),
                kind: "multi-values".into(),
                values: values(&[("finance", ""), ("legal", ""), ("engineering", ""), ("personal", "")]),
            },
        ],
        updated_at: String::new(),
    }
}

pub fn load_ontology_labels(vault_root: &Path) -> OntologyLabelsConfig {
    let saved = settings::<OntologyLabelsConfig>(&vault_root.join(LABELS_PATH)).ok().flatten();
    saved.filter(|cfg| !cfg.attributes.is_empty()).unwrap_or_else(default_ontology_labels)
}

pub fn save_ontology_labels(
    vault_root: &Path,
    mut cfg: OntologyLabelsConfig,
) -> Result<OntologyLabelsConfig, String> {
    cfg.attributes.retain(|g| !g.key.trim().is_empty());
    if cfg.attributes.is_empty() {
        return Err("Keep at least one label group.".into());
    }
    for g in &mut cfg.attributes {
        g.key = g.key.trim().to_ascii_lowercase().replace(' ', "_");
        g.values.retain(|v| !v.value.trim().is_empty());
    }
    cfg.updated_at = Utc::now().to_rfc3339();
    let p = vault_root.join(LABELS_PATH);
    let bytes = serde_json::to_vec_pretty(&cfg).map_err(|e| e.to_string())?;
    atomic_write(&p, &bytes).map_err(|e| e.to_string())?;
    Ok(cfg)
}

fn entity_key(raw: &str) -> String {
    let clean = raw.trim().trim_start_matches('@').to_lowercase();
    let words: Vec<&str> = clean
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '&' | '\'')))
        .filter(|w| !w.is_empty() && !matches!(*w, "ag" | "inc" | "llc" | "ltd" | "gmbh" | "sa" | "sas" | "the"))
        .collect();
    words.join(" ")
}

fn clip(text: &str, most: usize) -> String {
    // Only as much of a long note as the line can hold is gone through.
    let (mut clean, mut long) = (String::new(), 0);
    for word in text.split_whitespace() {
        if long > most {
            break;
        }
        if long > 0 {
            clean.push(' ');
            long += 1;
        }
        clean.push_str(word);
        long += word.chars().count();
    }
    if clean.chars().count() <= most {
        return clean;
    }
    let cut: String = clean.chars().take(most).collect();
    let end = cut.rfind(' ').filter(|i| *i > cut.len() / 2).unwrap_or(cut.len());
    format!("{}…", &cut[..end])
}

fn seconds(when: &str) -> i64 {
    DateTime::parse_from_rfc3339(when)
        .map(|d| d.timestamp())
        .ok()
        .or_else(|| Some(due_date(when)?.and_hms_opt(12, 0, 0)?.and_utc().timestamp()))
        .unwrap_or(0)
}

fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(str::to_lowercase).filter(|w| !COMMON.contains(&w.as_str())).collect()
}

const COMMON: &[&str] = &[
    "about", "also", "been", "each", "from", "have", "into", "more", "must", "note", "notes", "only", "should", "than", "that", "their", "them", "they", "this", "were", "what", "when",
    "where", "will", "with", "your",
];
/// Capitalised words that open a sentence or a heading more often than a name.
const OPENERS: &[&str] = &[
    "Action", "Add", "All", "April", "Ask", "Attendees", "August", "Book", "Build", "Call", "Check", "Confirm", "Connect", "Contact", "Create", "Current", "Dear", "December", "Decision", "Draft",
    "Email", "Export", "February", "Final", "First", "Follow", "Friday", "Hello", "Hi", "Import", "Invite", "January", "July", "June", "Keep", "Last", "March", "May", "Meet", "Meeting", "Monday", "New", "Next", "Note", "Notes", "November", "October", "Open", "Prepare", "Remind", "Review",
    "Risk", "Run", "Saturday", "Schedule", "Second", "Send", "September", "Summary", "Sunday", "Tell", "Thank", "That", "The", "These", "This", "Those", "Thursday", "Today", "Tomorrow", "Tuesday", "Update", "Use", "Verify", "Visit",
    "Wednesday", "What", "When", "Where", "Comité", "Point", "Suivi", "Weekly",
];
const ACCOUNT_WORDS: &[&str] = &["bank", "capital", "corp", "group", "holdings", "labs", "partners", "systems", "technologies", "ventures"];
const PROJECT_WORDS: &[&str] = &["launch", "migration", "program", "programme", "project", "proposal", "rfp", "roadmap", "rollout", "sprint"];
const DIRECTIVE_WORDS: &[&str] = &["directive", "guardrail", "policy", "protocol"];

/// Names of two or three capitalised words, and @mentions. A name that is no known person and
/// has no telling word is a topic, not a guess.
fn names_in(text: &str, people: &HashSet<String>) -> Vec<(String, &'static str)> {
    let mut found: Vec<(String, &'static str)> = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |name: String, kind| {
        if seen.insert(entity_key(&name)) {
            found.push((name, kind));
        }
    };
    let capitalised = |w: &str| w.len() >= 2 && w.starts_with(char::is_uppercase) && w.chars().all(|c| c.is_alphabetic() || matches!(c, '-' | '\'')) && w.chars().any(char::is_lowercase);
    // A name has a capital letter or starts with @. Most lines of a long note have neither, and
    // those are not cut up.
    let may_name = |line: &&str| line.bytes().any(|b| b == b'@' || b.is_ascii_uppercase() || !b.is_ascii());
    for piece in text.split('\n').filter(may_name).flat_map(|line| line.split([',', ';', ':', '.', '!', '?', '(', ')', '[', ']', '|', '"', '`', '*'])) {
        let list: Vec<&str> = piece.trim().trim_start_matches(['#', '-', '>', ' ']).split_whitespace().collect();
        let mut i = 0;
        while i < list.len() {
            if let Some(mention) = list[i].strip_prefix('@') {
                let name: String = mention.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-')).collect();
                if name.chars().count() >= 2 {
                    let mut chars = name.chars();
                    add(chars.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default() + chars.as_str(), "Person");
                }
                i += 1;
                continue;
            }
            let run = list[i..].iter().take(3).take_while(|w| capitalised(w)).count();
            if run < 2 || OPENERS.contains(&list[i]) {
                i += 1;
                continue;
            }
            let name = list[i..i + run].join(" ");
            let lower: Vec<String> = list[i..i + run].iter().map(|w| w.to_lowercase()).collect();
            let has = |words: &[&str]| lower.iter().any(|w| words.contains(&w.as_str()));
            let kind = match () {
                () if people.contains(&entity_key(&name)) => "Person",
                () if has(ACCOUNT_WORDS) => "Account",
                () if has(DIRECTIVE_WORDS) => "Directive",
                () if has(PROJECT_WORDS) => "Project",
                () => "Topic",
            };
            add(name, kind);
            i += run;
        }
    }
    found
}

/// One item of the vault, as the graph sees it.
struct Source<'a> {
    kind: &'static str,
    id: &'a str,
    title: &'a str,
    path: &'a str,
    text: String,
    snippet: String,
    group: Option<&'a str>,
    tags: Vec<String>,
    created: &'a str,
    updated: &'a str,
    /// Names given in a field rather than found in the text.
    given: Vec<(&'a str, &'static str)>,
    experience: bool,
}

impl Source<'_> {
    fn node(&self) -> String {
        format!("{}:{}", self.kind, self.id)
    }

    fn fact(&self) -> &'static str {
        if self.experience { "experience" } else { "world" }
    }
}

fn sources<'a>(notes: &'a [NoteItem], meetings: &'a [MeetingRecord], tasks: &'a [TaskItem], orbs: &'a [OrbItem], skills: &'a [SkillItem]) -> Vec<Source<'a>> {
    let mut out = Vec::new();
    for n in notes.iter().filter(|n| !n.locked) {
        let mut given: Vec<(&str, &str)> = n.department.iter().map(|d| (d.as_str(), "Department")).collect();
        // A note tagged as a person or a company gives its title that kind of name.
        let tagged = |words: &[&str]| n.tags.iter().any(|tag| words.iter().any(|w| tag.eq_ignore_ascii_case(w)));
        if tagged(&["person", "people"]) {
            given.push((n.title.as_str(), "Person"));
        } else if tagged(&["client", "company"]) {
            given.push((n.title.as_str(), "Account"));
        }
        let experience = n.source_app.is_some() || matches!(n.category.as_str(), "email" | "calendar" | "messages" | "meeting" | "audio" | "voice" | "capture");
        out.push(Source {
            kind: "note",
            id: &n.id,
            title: &n.title,
            path: &n.path,
            text: format!("{}\n{}", n.title, n.body),
            snippet: clip(&n.body, 170),
            group: n.department.as_deref().or(Some(&n.folder)),
            tags: n.tags.clone(),
            created: &n.created,
            updated: &n.updated,
            given,
            experience,
        });
    }
    for m in meetings {
        let mut given: Vec<(&str, &str)> = m.attendees.iter().map(|a| (a.as_str(), "Person")).collect();
        given.extend(m.department.iter().map(|d| (d.as_str(), "Department")));
        given.extend(m.ontology_candidates.iter().filter_map(|c| {
            let kind = match c.type_id.to_lowercase().as_str() {
                "account" | "client" => "Account",
                "person" => "Person",
                "directive" | "policy" => "Directive",
                "project" => "Project",
                "decision" => "Decision",
                "risk" => "Risk",
                _ => return None,
            };
            Some((c.title.as_str(), kind))
        }));
        out.push(Source {
            kind: "meeting",
            id: &m.id,
            title: &m.title,
            path: &m.path,
            text: format!("{}\n{}\n{}", m.title, m.summary, m.transcript),
            snippet: clip(&m.summary, 170),
            group: m.department.as_deref().or(Some("Meetings")),
            tags: vec![],
            created: &m.date,
            updated: &m.updated,
            given,
            experience: true,
        });
    }
    for t in tasks {
        let due = t.due.as_deref().map(|d| format!(", due {d}")).unwrap_or_default();
        out.push(Source {
            kind: "task",
            id: &t.id,
            title: &t.title,
            path: &t.path,
            text: format!("{}\n{}", t.title, t.body),
            snippet: format!("{}, {} priority{due}", t.status, t.priority),
            group: Some("Tasks"),
            tags: t.tags.clone(),
            created: &t.created,
            updated: &t.updated,
            given: t.assignee.iter().map(|a| (a.as_str(), "Person")).collect(),
            experience: true,
        });
    }
    for s in skills {
        out.push(Source {
            kind: "skill",
            id: &s.id,
            title: &s.name,
            path: &s.path,
            text: format!("{}\n{}\n{}", s.name, s.description, s.body),
            snippet: clip(&s.description, 170),
            group: s.department.as_deref().or(Some("Skills")),
            tags: vec![],
            created: "",
            updated: "",
            given: vec![(&s.name, "Skill")],
            experience: false,
        });
    }
    for o in orbs {
        out.push(Source {
            kind: "orb",
            id: &o.id,
            title: &o.name,
            path: &o.path,
            text: format!("{}\n{}", o.name, o.instructions),
            snippet: clip(&o.instructions, 170),
            group: Some("Automations"),
            tags: vec![],
            created: &o.created,
            updated: &o.updated,
            given: vec![],
            experience: false,
        });
    }
    out
}

/// Labels the person defined, found as whole words in an item: `domain:legal`.
fn labels_in(text: &str, labels: &OntologyLabelsConfig) -> Vec<String> {
    let clean = format!(" {} ", text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let groups = labels.attributes.iter().filter(|g| g.key != "entity_type");
    groups
        .flat_map(|g| g.values.iter().map(move |v| (g, v)))
        .filter(|(_, v)| {
            let value = v.value.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            !value.is_empty() && clean.contains(&format!(" {value} "))
        })
        .map(|(g, v)| format!("{}:{}", g.key, v.value))
        .collect()
}

/// Notes the time, so the graph can say what changed since.
#[allow(clippy::too_many_arguments)]
pub fn run_hindsight_reflect(
    vault_root: &Path,
    state: &Path,
    notes: &[NoteItem],
    meetings: &[MeetingRecord],
    tasks: &[TaskItem],
    orbs: &[OrbItem],
    skills: &[SkillItem],
    today: NaiveDate,
) -> Result<HindsightGraphPayload, FormatError> {
    atomic_write(&state.join(REFLECTED), Utc::now().to_rfc3339().as_bytes())?;
    Ok(build_hindsight_graph(vault_root, state, notes, meetings, tasks, orbs, skills, today))
}

#[allow(clippy::too_many_arguments)]
pub fn build_hindsight_graph(
    vault_root: &Path,
    state: &Path,
    notes: &[NoteItem],
    meetings: &[MeetingRecord],
    tasks: &[TaskItem],
    orbs: &[OrbItem],
    skills: &[SkillItem],
    today: NaiveDate,
) -> HindsightGraphPayload {
    let started = Instant::now();
    let _ = fs::remove_file(vault_root.join(OLD_MODELS_PATH));
    let labels = load_ontology_labels(vault_root);
    let mut sources = sources(notes, meetings, tasks, orbs, skills);
    sources.sort_by_cached_key(|s| (std::cmp::Reverse(seconds(s.updated)), s.node()));
    let source_count = sources.len();
    let (world_count, experience_count) = (sources.iter().filter(|s| !s.experience).count(), sources.iter().filter(|s| s.experience).count());

    let people: HashSet<String> = sources.iter().flat_map(|s| &s.given).filter(|(_, kind)| *kind == "Person").map(|(name, _)| entity_key(name)).collect();
    let mut entities: Vec<HindsightEntity> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut named: Vec<Vec<usize>> = Vec::with_capacity(sources.len());
    for source in &sources {
        let mut here: Vec<usize> = Vec::new();
        let given = source.given.iter().map(|(name, kind)| (name.trim().trim_start_matches('@').to_string(), *kind));
        for (name, kind) in given.chain(names_in(&source.text, &people)) {
            let key = entity_key(&name);
            if key.chars().count() < 2 {
                continue;
            }
            let at = *by_key.entry(key.clone()).or_insert_with(|| {
                entities.push(HindsightEntity {
                    id: format!("ent:{}", key.replace(' ', "_")),
                    canonical_name: name.clone(),
                    entity_type: kind.into(),
                    aliases: vec![],
                    mention_count: 0,
                    co_occurring: vec![],
                    tags: vec![],
                    first_seen: String::new(),
                    last_seen: String::new(),
                    summary: String::new(),
                    memories: vec![],
                });
                entities.len() - 1
            });
            let entity = &mut entities[at];
            if entity.entity_type == "Topic" {
                entity.entity_type = kind.into();
            }
            if entity.canonical_name != name && !entity.aliases.contains(&name) {
                entity.aliases.push(name);
            }
            if here.contains(&at) {
                continue;
            }
            here.push(at);
            entity.tags.extend(source.tags.iter().filter(|t| !entity.tags.contains(t)).cloned().collect::<Vec<_>>());
            entity.mention_count += 1;
            entity.memories.push(HindsightEvidenceRef {
                source_id: source.id.into(),
                source_kind: source.kind.into(),
                title: source.title.into(),
                fact_type: source.fact().into(),
                excerpt: source.snippet.clone(),
                occurred_at: if source.created.is_empty() { source.updated } else { source.created }.into(),
            });
        }
        named.push(here);
    }

    let mut together: Vec<HashMap<usize, usize>> = vec![HashMap::new(); entities.len()];
    for here in &named {
        // An item that names very many things says little about any pair of them.
        for (i, a) in here.iter().take(40).enumerate() {
            for b in here.iter().take(40).skip(i + 1) {
                *together[*a].entry(*b).or_default() += 1;
                *together[*b].entry(*a).or_default() += 1;
            }
        }
    }
    for (at, counts) in together.iter().enumerate() {
        let mut list: Vec<(usize, &str)> = counts.iter().map(|(other, n)| (*n, entities[*other].canonical_name.as_str())).collect();
        list.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        let list: Vec<String> = list.into_iter().take(6).map(|(_, name)| name.to_string()).collect();
        let entity = &mut entities[at];
        entity.co_occurring = list;
        entity.memories.sort_by_key(|m| std::cmp::Reverse(seconds(&m.occurred_at)));
        let mut dated = entity.memories.iter().filter(|m| !m.occurred_at.is_empty());
        entity.last_seen = dated.next().map(|m| m.occurred_at.clone()).unwrap_or_default();
        entity.first_seen = dated.next_back().map(|m| m.occurred_at.clone()).unwrap_or_else(|| entity.last_seen.clone());
        entity.summary = entity.memories.first().map(|m| m.excerpt.clone()).unwrap_or_default();
        entity.tags.sort();
    }
    let display: Vec<String> = entities.iter().map(|e| e.canonical_name.clone()).collect();

    let mut ranked: Vec<&HindsightEntity> = entities.iter().filter(|e| e.mention_count >= 2).collect();
    ranked.sort_by(|a, b| b.mention_count.cmp(&a.mention_count).then(a.canonical_name.cmp(&b.canonical_name)));
    let observations = observe(&ranked, meetings, tasks, today);
    let mental_models = model(&ranked, &sources, &named, &display, meetings, tasks);

    let mut nodes: Vec<HindsightGraphNode> = Vec::new();
    let kept = sources.len().min(MOST_SOURCES);
    for (source, here) in sources.iter().zip(&named).take(kept) {
        let cluster = source.group.unwrap_or("Notes");
        let mut tags = source.tags.clone();
        tags.extend(labels_in(&source.text, &labels));
        nodes.push(HindsightGraphNode {
            id: source.node(),
            source_id: source.id.into(),
            source_kind: source.kind.into(),
            fact_type: source.fact().into(),
            entity_type: (source.kind == "skill").then(|| "Skill".into()),
            label: source.title.into(),
            snippet: source.snippet.clone(),
            path: Some(source.path.into()),
            cluster_key: entity_key(cluster),
            cluster_label: cluster.into(),
            entities: here.iter().map(|i| display[*i].clone()).collect(),
            tags,
            degree: 0,
            proof_count: 1,
            connectivity_heat: 0.0,
            recency_heat: 0.0,
            occurred_at: source.created.into(),
            mentioned_at: source.updated.into(),
            fx: 0.0,
            fy: 0.0,
        });
    }
    let mut links: Vec<HindsightGraphEdge> = Vec::new();
    let mut edge = |from: &str, to: &str, kind: &str, weight: f32, entity: Option<&str>, label: Option<String>| {
        links.push(HindsightGraphEdge { from: from.into(), to: to.into(), link_type: kind.into(), weight, entity_name: entity.map(str::to_string), label });
    };
    let derived = observations
        .iter()
        .map(|o| (&o.id, &o.title, &o.text, &o.cluster_key, "observation", None, &o.entities, &o.tags, o.proof_count, &o.based_on, &o.updated_at))
        .chain(mental_models.iter().map(|m| (&m.id, &m.name, &m.summary, &m.name, "mental_model", Some(&m.domain), &m.entities, &m.open_risks, m.based_on.len(), &m.based_on, &m.refreshed_at)));
    for (id, label, text, cluster, kind, entity_type, names, tags, proofs, based_on, when) in derived {
        for proof in based_on {
            edge(id, &format!("{}:{}", proof.source_kind, proof.source_id), "causal", 1.0, None, Some("based on".into()));
        }
        nodes.push(HindsightGraphNode {
            id: id.clone(),
            source_id: id.clone(),
            source_kind: kind.into(),
            fact_type: kind.into(),
            entity_type: entity_type.cloned(),
            label: label.clone(),
            snippet: text.clone(),
            path: None,
            cluster_key: entity_key(cluster),
            cluster_label: cluster.clone(),
            entities: names.clone(),
            tags: if kind == "observation" { tags.clone() } else { vec![] },
            degree: 0,
            proof_count: proofs,
            connectivity_heat: 0.0,
            recency_heat: 0.0,
            occurred_at: when.clone(),
            mentioned_at: when.clone(),
            fx: 0.0,
            fy: 0.0,
        });
    }

    let names = NoteNames::of(notes.iter().filter(|n| !n.locked));
    let meeting_titles: HashMap<String, String> = meetings.iter().map(|m| (m.title.to_lowercase(), format!("meeting:{}", m.id))).collect();
    for n in notes.iter().filter(|n| !n.locked) {
        for link in &n.outgoing_links {
            if let Some(to) = names.find(link, &n.folder) {
                edge(&format!("note:{}", n.id), &format!("note:{}", to.id), "causal", 1.0, None, Some("links to".into()));
            }
        }
    }
    for t in tasks {
        let from = format!("task:{}", t.id);
        // A task made of a meeting's action knows the meeting by its id.
        let meeting = fm_str(&t.extra, "meeting").map(|id| format!("meeting:{id}"));
        let named = t.source.as_deref().and_then(|s| {
            names.find(s, "").map(|n| format!("note:{}", n.id)).or_else(|| meeting_titles.get(&link_name(s).to_lowercase()).cloned())
        });
        if let Some(to) = meeting.or(named) {
            edge(&from, &to, "causal", 1.0, None, Some("came from".into()));
        }
        if let Some(orb) = t.orb.as_deref().and_then(|name| orbs.iter().find(|o| o.id == name || o.name.eq_ignore_ascii_case(name))) {
            edge(&format!("orb:{}", orb.id), &from, "causal", 1.0, None, Some("created".into()));
        }
    }

    let mut naming: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (at, here) in named.iter().enumerate().take(kept) {
        here.iter().for_each(|entity| naming.entry(*entity).or_default().push(at));
    }
    for (entity, items) in &naming {
        // A chain instead of every pair, so a common name does not become a knot.
        for pair in items.windows(2) {
            edge(&nodes[pair[0]].id, &nodes[pair[1]].id, "entity", 2.0 / items.len() as f32, Some(&display[*entity]), Some(display[*entity].clone()));
        }
    }

    let vocabulary: Vec<HashSet<String>> = sources.iter().take(kept).map(|s| words(&s.text)).collect();
    for (i, mine) in vocabulary.iter().enumerate() {
        let mut near: Vec<(f32, usize)> = (i + 1..kept)
            .filter_map(|j| {
                let shared = mine.intersection(&vocabulary[j]).count();
                let alike = shared as f32 / (mine.len() + vocabulary[j].len() - shared).max(1) as f32;
                (shared >= 3 && alike >= 0.14).then_some((alike, j))
            })
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (alike, j) in near.into_iter().take(2) {
            edge(&nodes[i].id, &nodes[j].id, "semantic", alike, None, Some(format!("{:.0}% of their words in common", alike * 100.0)));
        }
    }

    let mut timed: Vec<(i64, &str)> = nodes.iter().take(kept).filter(|n| n.fact_type == "experience").map(|n| (seconds(&n.occurred_at), n.id.as_str())).filter(|(at, _)| *at > 0).collect();
    timed.sort_unstable();
    for pair in timed.windows(2) {
        let apart = pair[1].0 - pair[0].0;
        if apart <= 2 * DAY {
            edge(pair[0].1, pair[1].1, "temporal", 1.0 - apart as f32 / (4 * DAY) as f32, None, Some("within two days".into()));
        }
    }

    let ids: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let mut seen = HashSet::new();
    let mut degree = vec![0usize; nodes.len()];
    let edges: Vec<HindsightGraphEdge> = links
        .into_iter()
        .filter(|e| {
            let (Some(a), Some(b)) = (ids.get(e.from.as_str()), ids.get(e.to.as_str())) else { return false };
            let new = a != b && seen.insert((*a.min(b), *a.max(b), e.link_type.clone()));
            if new {
                degree[*a] += 1;
                degree[*b] += 1;
            }
            new
        })
        .collect();
    let mut edge_counts: BTreeMap<String, usize> = BTreeMap::new();
    for e in &edges {
        *edge_counts.entry(e.link_type.clone()).or_default() += 1;
    }

    let most = degree.iter().copied().max().unwrap_or(0).max(1) as f32;
    let times: Vec<i64> = nodes.iter().map(|n| seconds(&n.mentioned_at)).collect();
    let known = times.iter().copied().filter(|t| *t > 0);
    let (oldest, newest) = (known.clone().min().unwrap_or(0), known.max().unwrap_or(0));
    for (i, node) in nodes.iter_mut().enumerate() {
        node.degree = degree[i];
        node.connectivity_heat = degree[i] as f32 / most;
        node.recency_heat = if newest > oldest { ((times[i] - oldest).max(0) as f64 / (newest - oldest) as f64) as f32 } else { 0.0 };
    }
    place(&mut nodes);

    entities.sort_by(|a, b| b.mention_count.cmp(&a.mention_count).then_with(|| a.canonical_name.cmp(&b.canonical_name)));
    let last_reflected_at = fs::read_to_string(state.join(REFLECTED)).ok();
    let changed_since = last_reflected_at.as_deref().map(seconds).map(|then| sources.iter().filter(|s| seconds(s.updated) > then).count());
    HindsightGraphPayload {
        stats: HindsightStats {
            world_count,
            experience_count,
            observation_count: observations.len(),
            mental_model_count: mental_models.len(),
            entity_count: entities.len(),
            source_count,
            changed_since,
            edge_counts,
            locked_notes_excluded: notes.iter().filter(|n| n.locked).count(),
            layout_ms: started.elapsed().as_secs_f64() * 1000.0,
            last_reflected_at,
        },
        nodes,
        edges,
        entities,
        observations,
        mental_models,
        labels,
    }
}

/// What is named in more than one item, and what is late or at risk.
fn observe(ranked: &[&HindsightEntity], meetings: &[MeetingRecord], tasks: &[TaskItem], today: NaiveDate) -> Vec<HindsightObservation> {
    let mut out = Vec::new();
    for entity in ranked.iter().take(8) {
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for memory in &entity.memories {
            *kinds.entry(&memory.source_kind).or_default() += 1;
        }
        let kinds: Vec<String> = kinds.into_iter().map(|(kind, n)| counted(n, kind, &format!("{kind}s"))).collect();
        let with = if entity.co_occurring.is_empty() { String::new() } else { format!(" Often together with {}.", entity.co_occurring[..entity.co_occurring.len().min(3)].join(", ")) };
        out.push(HindsightObservation {
            id: format!("obs:{}", entity.id.trim_start_matches("ent:")),
            title: format!("{} comes up often", entity.canonical_name),
            text: format!("{} is named in {}.{with}", entity.canonical_name, kinds.join(", ")),
            cluster_key: entity.canonical_name.clone(),
            entities: std::iter::once(&entity.canonical_name).chain(entity.co_occurring.iter().take(3)).cloned().collect(),
            tags: entity.tags.iter().take(5).cloned().collect(),
            proof_count: entity.mention_count,
            based_on: entity.memories.iter().take(5).cloned().collect(),
            updated_at: entity.last_seen.clone(),
        });
    }

    let late: Vec<&TaskItem> = tasks.iter().filter(|t| t.status != "done" && t.status != "cancelled" && t.due.as_deref().and_then(due_date).is_some_and(|d| d < today)).collect();
    let risks: Vec<(&MeetingRecord, &String)> = meetings.iter().flat_map(|m| m.risks.iter().map(move |r| (m, r))).collect();
    if !late.is_empty() || !risks.is_empty() {
        let proof = |id: &str, kind: &str, title: &str, excerpt: String, when: &str| HindsightEvidenceRef {
            source_id: id.into(),
            source_kind: kind.into(),
            title: title.into(),
            fact_type: "experience".into(),
            excerpt,
            occurred_at: when.into(),
        };
        let mut based_on: Vec<_> = risks.iter().map(|(m, r)| proof(&m.id, "meeting", &m.title, clip(r, 140), &m.date)).collect();
        based_on.extend(late.iter().map(|t| proof(&t.id, "task", &t.title, format!("Was due {}", t.due.as_deref().unwrap_or_default()), &t.updated)));
        let said: Vec<String> = [(risks.len(), "risk recorded in meetings", "risks recorded in meetings"), (late.len(), "overdue task", "overdue tasks")]
            .into_iter()
            .filter(|(n, ..)| *n > 0)
            .map(|(n, one, many)| counted(n, one, many))
            .collect();
        out.push(HindsightObservation {
            id: "obs:open_risks".into(),
            title: "Risks and late work".into(),
            text: format!("{}.", said.join(" and ")),
            cluster_key: "Risks".into(),
            entities: vec![],
            tags: vec![],
            proof_count: based_on.len(),
            updated_at: based_on.iter().map(|b| b.occurred_at.clone()).max_by_key(|w| seconds(w)).unwrap_or_default(),
            based_on,
        });
    }
    out
}

/// What the vault holds about the names that come up most.
fn model(ranked: &[&HindsightEntity], sources: &[Source], named: &[Vec<usize>], display: &[String], meetings: &[MeetingRecord], tasks: &[TaskItem]) -> Vec<HindsightMentalModel> {
    let topics = ranked.iter().filter(|e| matches!(e.entity_type.as_str(), "Account" | "Project" | "Directive" | "Department" | "Person" | "Topic"));
    let mut out = Vec::new();
    for entity in topics.take(5) {
        let naming: HashSet<String> = sources.iter().zip(named).filter(|(_, here)| here.iter().any(|i| display[*i] == entity.canonical_name)).map(|(s, _)| s.node()).collect();
        let risks: Vec<String> =
            meetings.iter().filter(|m| naming.contains(&format!("meeting:{}", m.id))).flat_map(|m| &m.risks).map(|r| format!("Open risk: {}", clip(r, 110))).collect();
        let open = tasks.iter().filter(|t| t.status != "done" && t.status != "cancelled" && naming.contains(&format!("task:{}", t.id))).count();
        let day = |when: &str| when.chars().take(10).collect::<String>();
        let mut summary = format!("Named in {}", counted(entity.mention_count, "item", "items"));
        if !entity.last_seen.is_empty() {
            summary += &format!(", first on {} and last on {}", day(&entity.first_seen), day(&entity.last_seen));
        }
        summary.push('.');
        if !entity.co_occurring.is_empty() {
            summary += &format!(" Comes up with {}.", entity.co_occurring[..entity.co_occurring.len().min(4)].join(", "));
        }
        if open > 0 {
            summary += &format!(" {} still open.", counted(open, "task is", "tasks are"));
        }
        out.push(HindsightMentalModel {
            id: format!("mm:{}", entity.id.trim_start_matches("ent:")),
            name: entity.canonical_name.clone(),
            domain: entity.entity_type.clone(),
            summary,
            status: if risks.is_empty() { "fresh" } else { "attention" }.into(),
            entities: std::iter::once(&entity.canonical_name).chain(entity.co_occurring.iter().take(4)).cloned().collect(),
            open_risks: risks,
            based_on: entity.memories.iter().take(6).cloned().collect(),
            refreshed_at: entity.last_seen.clone(),
        });
    }
    out
}

/// Clusters on a ring, items around their cluster, then pushed apart where they overlap.
fn place(nodes: &mut [HindsightGraphNode]) {
    let clusters: Vec<String> = nodes.iter().map(|n| n.cluster_key.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let spread = if clusters.len() > 1 { (290.0, 175.0) } else { (0.0, 0.0) };
    let centres: HashMap<&str, (f32, f32)> = clusters
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let angle = i as f32 / clusters.len() as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            (key.as_str(), (520.0 + spread.0 * angle.cos(), 300.0 + spread.1 * angle.sin()))
        })
        .collect();
    let mut placed: HashMap<String, usize> = HashMap::new();
    for node in nodes.iter_mut() {
        let k = placed.entry(node.cluster_key.clone()).or_default();
        let (angle, radius) = (*k as f32 * 2.399_963_2, 24.0 + 26.0 * (*k as f32 + 0.5).sqrt());
        *k += 1;
        let (x, y) = centres[node.cluster_key.as_str()];
        node.fx = x + radius * angle.cos();
        node.fy = y + radius * 0.72 * angle.sin();
    }
    for _ in 0..28 {
        let mut moves = vec![(0.0f32, 0.0f32); nodes.len()];
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let (dx, dy) = (nodes[i].fx - nodes[j].fx, nodes[i].fy - nodes[j].fy);
                let apart = (dx * dx + dy * dy).max(16.0).sqrt();
                let wanted = if nodes[i].cluster_key == nodes[j].cluster_key { 56.0 } else { 90.0 };
                if apart < wanted {
                    let push = (wanted - apart) * 0.14 / apart;
                    moves[i] = (moves[i].0 + dx * push, moves[i].1 + dy * push);
                    moves[j] = (moves[j].0 - dx * push, moves[j].1 - dy * push);
                }
            }
            let (x, y) = centres[nodes[i].cluster_key.as_str()];
            moves[i] = (moves[i].0 + (x - nodes[i].fx) * 0.03, moves[i].1 + (y - nodes[i].fy) * 0.03);
        }
        for (node, (x, y)) in nodes.iter_mut().zip(moves) {
            node.fx = (node.fx + x).clamp(64.0, 976.0);
            node.fy = (node.fy + y).clamp(52.0, 548.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::tests::{meeting, note, task};
    use tempfile::tempdir;

    fn graph(dir: &Path, notes: &[NoteItem], meetings: &[MeetingRecord], tasks: &[TaskItem]) -> HindsightGraphPayload {
        build_hindsight_graph(dir, dir, notes, meetings, tasks, &[], &[], chrono::Local::now().date_naive())
    }

    #[test]
    fn an_empty_vault_knows_nothing() {
        let dir = tempdir().unwrap();
        let empty = graph(dir.path(), &[], &[], &[]);
        assert!(empty.nodes.is_empty() && empty.entities.is_empty() && empty.observations.is_empty() && empty.mental_models.is_empty());
        assert_eq!((empty.stats.source_count, empty.stats.changed_since), (0, None));
    }

    #[test]
    fn a_note_tagged_person_names_a_person() {
        let dir = tempdir().unwrap();
        let mut one = note("a", "Priya Raman", "Leads the warehouse work.");
        one.tags = vec!["person".into()];
        let out = graph(dir.path(), &[one], &[], &[]);
        let found = out.entities.iter().find(|e| e.canonical_name == "Priya Raman").expect("named");
        assert_eq!(found.entity_type, "Person");
    }

    #[test]
    fn every_statement_has_its_source() {
        let dir = tempdir().unwrap();
        let mut review = meeting("m", "Review", "Harbour Bank asked for a new date.\nRisk: The harbour date may slip\n");
        review.attendees = vec!["Ada Moss".into()];
        review.date = "2026-01-03".into();
        let notes = [note("a", "Harbour", "Harbour Bank wants a plan. Ada Moss will send it. See [[Log]]."), note("b", "Log", "Blue Lantern is a boat.")];
        let mut call = task("t", "todo", Some("2020-01-01"));
        call.body = "Call Harbour Bank".into();
        call.source = Some("[[Review]]".into());
        let out = graph(dir.path(), &notes, std::slice::from_ref(&review), std::slice::from_ref(&call));

        let entity = |name: &str| out.entities.iter().find(|e| e.canonical_name == name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!((entity("Harbour Bank").mention_count, entity("Harbour Bank").entity_type.as_str()), (3, "Account"));
        assert_eq!((entity("Ada Moss").mention_count, entity("Ada Moss").entity_type.as_str()), (2, "Person"));
        assert_eq!(entity("Blue Lantern").entity_type, "Topic");

        let bank = out.observations.iter().find(|o| o.cluster_key == "Harbour Bank").unwrap();
        assert_eq!((bank.proof_count, bank.based_on.len()), (3, 3));
        assert!(bank.text.starts_with("Harbour Bank is named in 1 meeting, 1 note, 1 task."), "{}", bank.text);
        let risks = out.observations.iter().find(|o| o.id == "obs:open_risks").unwrap();
        assert_eq!((risks.text.as_str(), risks.proof_count), ("1 risk recorded in meetings and 1 overdue task.", 2));
        let model = out.mental_models.iter().find(|m| m.name == "Harbour Bank").unwrap();
        assert_eq!(model.open_risks, ["Open risk: The harbour date may slip"]);
        assert!(model.summary.contains("1 task is still open."), "{}", model.summary);

        let has = |from: &str, to: &str, kind: &str| out.edges.iter().any(|e| e.from == from && e.to == to && e.link_type == kind);
        assert!(has("note:a", "note:b", "causal") && has("task:t", "meeting:m", "causal"));
        assert_eq!(out.stats.edge_counts.values().sum::<usize>(), out.edges.len());
        let again = graph(dir.path(), &notes, &[review], &[call]);
        assert_eq!(serde_json::to_value(&out.edges).unwrap(), serde_json::to_value(&again.edges).unwrap());
    }

    #[test]
    fn a_locked_note_is_counted_and_never_read() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".rain")).unwrap();
        fs::write(dir.path().join(OLD_MODELS_PATH), "Quince Holdings").unwrap();
        let mut secret = note("s", "Quince Holdings", "Quince Holdings and @plum");
        secret.locked = true;
        let out = graph(dir.path(), &[secret], &[], &[]);
        assert_eq!(out.stats.locked_notes_excluded, 1);
        assert!(!serde_json::to_string(&out).unwrap().contains("Quince"));
        assert!(!dir.path().join(OLD_MODELS_PATH).exists());
    }

    #[test]
    fn reflecting_marks_the_time_for_later_changes() {
        let dir = tempdir().unwrap();
        let mut one = note("a", "One", "text");
        let done = run_hindsight_reflect(dir.path(), dir.path(), std::slice::from_ref(&one), &[], &[], &[], &[], chrono::Local::now().date_naive()).unwrap();
        assert_eq!(done.stats.changed_since, Some(0));
        one.updated = "2999-01-01T00:00:00Z".into();
        assert_eq!(graph(dir.path(), &[one], &[], &[]).stats.changed_since, Some(1));
    }

    #[test]
    fn labels_are_saved_and_used() {
        let dir = tempdir().unwrap();
        let mut labels = load_ontology_labels(dir.path());
        labels.attributes.push(OntologyLabelGroup { key: "Region".into(), description: String::new(), kind: "value".into(), values: vec![OntologyLabelValue { value: "Upper Rhine".into(), description: String::new() }] });
        save_ontology_labels(dir.path(), labels).unwrap();
        let out = graph(dir.path(), &[note("a", "One", "The upper rhine team, legal"), note("b", "Two", "illegal")], &[], &[]);
        let tags = |id: &str| out.nodes.iter().find(|n| n.id == id).unwrap().tags.clone();
        assert_eq!(tags("note:a"), ["domain:legal", "region:Upper Rhine"]);
        assert!(tags("note:b").is_empty());
    }

    #[test]
    fn a_large_vault_is_quick() {
        let dir = tempdir().unwrap();
        let notes: Vec<_> = (0..3_000).map(|i| note(&format!("n{i}"), &format!("Note {i}"), &format!("Harbour Bank and Group{i} Partners talk about number {i}"))).collect();
        let out = graph(dir.path(), &notes, &[], &[]);
        assert_eq!((out.stats.source_count, out.stats.world_count), (3_000, 3_000));
        assert!(out.nodes.len() < MOST_SOURCES + 20);
    }
}

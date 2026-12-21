//! Pure-Rust Hindsight Cognitive Memory & Ontology Knowledge Graph Engine.
//!
//! Inspired by `hindsight` (`Retain · Recall · Reflect`):
//! - Splits unlocked vault knowledge into 4 cognitive memory networks:
//!   `world` (objective facts/rules/playbooks), `experience` (meetings/emails/events/actions),
//!   `observation` (synthesized cross-source patterns with proof counts), and
//!   `mental_model` (living entity/domain beliefs with confidence & provenance).
//! - Resolves canonical typed ontology entities (`Person`, `Account`, `Project`,
//!   `Decision`, `Risk`, `Directive`, `Skill`) with trigram-assisted deduplication.
//! - Builds a 4-edge-family graph (`entity`, `semantic`, `temporal`, `causal`)
//!   with deterministic cluster centroids & repulsive layout for Constellation rendering.
//! - Strictly skips AES-256-GCM locked notes (Security Invariant #5).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::format::{NoteItem, OrbItem, SkillItem, TaskItem, atomic_write};
use crate::meetings::MeetingRecord;

const LABELS_PATH: &str = ".rain/ontology_labels.json";
const MODELS_PATH: &str = ".rain/hindsight_models.json";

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
    /// Person | Account | Project | Decision | Risk | Directive | Skill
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
    pub proof_count: usize,
    pub confidence: f32,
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
    pub confidence: f32,
    pub status: String, // fresh | attention | contradiction
    pub entities: Vec<String>,
    pub contradictions: Vec<String>,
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
    pub confidence: f32,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedReflection {
    reflected_at: String,
    observations: Vec<HindsightObservation>,
    mental_models: Vec<HindsightMentalModel>,
}

pub fn default_ontology_labels() -> OntologyLabelsConfig {
    OntologyLabelsConfig {
        attributes: vec![
            OntologyLabelGroup {
                key: "entity_type".into(),
                description: "Canonical ontology object classes extracted at retain time".into(),
                kind: "value".into(),
                values: vec![
                    OntologyLabelValue { value: "Person".into(), description: "Collaborators, clients, and stakeholders".into() },
                    OntologyLabelValue { value: "Account".into(), description: "Companies, banks, and commercial clients".into() },
                    OntologyLabelValue { value: "Project".into(), description: "Initiatives, bids, and workstreams".into() },
                    OntologyLabelValue { value: "Decision".into(), description: "Approved commitments and commercial floors".into() },
                    OntologyLabelValue { value: "Risk".into(), description: "Blockers, compliance gaps, and schedule risks".into() },
                    OntologyLabelValue { value: "Directive".into(), description: "Standing rules, guardrails, and playbooks".into() },
                    OntologyLabelValue { value: "Skill".into(), description: "Reusable operating procedures and domain skills".into() },
                ],
            },
            OntologyLabelGroup {
                key: "domain".into(),
                description: "Primary knowledge cluster for Constellation hulls".into(),
                kind: "multi-values".into(),
                values: vec![
                    OntologyLabelValue { value: "banking".into(), description: "Financial services & DORA deals".into() },
                    OntologyLabelValue { value: "compliance".into(), description: "Regulatory, privacy, and legal rules".into() },
                    OntologyLabelValue { value: "strategy".into(), description: "Operating playbooks and executive priorities".into() },
                    OntologyLabelValue { value: "engineering".into(), description: "Architecture, Rust, MCP, and infrastructure".into() },
                    OntologyLabelValue { value: "personal".into(), description: "Private local-only notes and routines".into() },
                ],
            },
            OntologyLabelGroup {
                key: "signal".into(),
                description: "Attention priority attached to retained facts".into(),
                kind: "value".into(),
                values: vec![
                    OntologyLabelValue { value: "canonical".into(), description: "Verified ground-truth rule or agreement".into() },
                    OntologyLabelValue { value: "actionable".into(), description: "Requires follow-up or decision".into() },
                    OntologyLabelValue { value: "ephemeral".into(), description: "Point-in-time log or transient thread".into() },
                ],
            },
        ],
        updated_at: Utc::now().to_rfc3339(),
    }
}

pub fn load_ontology_labels(vault_root: &Path) -> OntologyLabelsConfig {
    let p = vault_root.join(LABELS_PATH);
    if let Ok(bytes) = fs::read(&p)
        && let Ok(cfg) = serde_json::from_slice::<OntologyLabelsConfig>(&bytes)
        && !cfg.attributes.is_empty()
    {
        return cfg;
    }
    default_ontology_labels()
}

pub fn save_ontology_labels(
    vault_root: &Path,
    mut cfg: OntologyLabelsConfig,
) -> Result<OntologyLabelsConfig, String> {
    cfg.attributes.retain(|g| !g.key.trim().is_empty());
    if cfg.attributes.is_empty() {
        return Err("At least one ontology label group is required.".into());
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

fn load_persisted_reflection(vault_root: &Path) -> Option<PersistedReflection> {
    let p = vault_root.join(MODELS_PATH);
    fs::read(&p)
        .ok()
        .and_then(|b| serde_json::from_slice::<PersistedReflection>(&b).ok())
}

fn save_persisted_reflection(vault_root: &Path, data: &PersistedReflection) -> Result<(), String> {
    let p = vault_root.join(MODELS_PATH);
    let bytes = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    atomic_write(&p, &bytes).map_err(|e| e.to_string())
}

fn normalize_entity_key(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('@')
        .trim_matches(|c: char| !c.is_alphanumeric() && c != ' ' && c != '-' && c != '&')
        .to_ascii_lowercase();
    let parts: Vec<&str> = cleaned
        .split_whitespace()
        .filter(|w| !matches!(*w, "ag" | "inc" | "llc" | "ltd" | "gmbh" | "sa" | "sas" | "the"))
        .collect();
    parts.join(" ")
}

fn trigrams(s: &str) -> HashSet<String> {
    let padded = format!(" {s} ");
    let chars: Vec<char> = padded.chars().collect();
    let mut out = HashSet::new();
    if chars.len() < 3 {
        out.insert(s.to_string());
        return out;
    }
    for w in chars.windows(3) {
        out.insert(w.iter().collect());
    }
    out
}

fn trigram_similarity(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let ta = trigrams(a);
    let tb = trigrams(b);
    let inter = ta.intersection(&tb).count() as f32;
    let uni = ta.union(&tb).count() as f32;
    if uni == 0.0 { 0.0 } else { inter / uni }
}

fn entity_slug(entity_type: &str, canonical: &str) -> String {
    let mut s = String::new();
    for ch in canonical.chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch.to_ascii_lowercase());
        } else if !s.ends_with('_') {
            s.push('_');
        }
    }
    format!(
        "ent:{}:{}",
        entity_type.to_ascii_lowercase(),
        s.trim_matches('_')
    )
}

fn clip(s: &str, max_chars: usize) -> String {
    let clean: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let truncated: String = clean.chars().take(max_chars).collect();
    match truncated.rfind(' ') {
        Some(idx) if idx > max_chars / 2 => format!("{}…", &truncated[..idx]),
        _ => format!("{truncated}…"),
    }
}

fn parse_ts(s: &str) -> i64 {
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return dt.timestamp();
    }
    if s.len() >= 10
        && let Ok(d) = chrono::NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d")
        && let Some(dt) = d.and_hms_opt(12, 0, 0)
    {
        return dt.and_utc().timestamp();
    }
    Utc::now().timestamp()
}

fn tokenize_semantic(text: &str) -> HashSet<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "that", "this", "from", "have", "will", "your", "into",
        "about", "notes", "note", "local", "rain", "mercury", "when", "what", "where", "they",
        "them", "their", "been", "were", "only", "also", "more", "than", "each", "must", "should",
    ];
    text.split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 4 && !STOP.contains(&w.as_str()))
        .collect()
}

fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f32;
    let uni = a.union(b).count() as f32;
    if uni == 0.0 { 0.0 } else { inter / uni }
}

fn classify_note_fact_type(note: &NoteItem) -> &'static str {
    let cat = note.category.to_ascii_lowercase();
    let folder = note.folder.to_ascii_lowercase();
    if matches!(
        cat.as_str(),
        "email" | "calendar" | "messages" | "meeting" | "audio" | "voice" | "capture"
    ) || folder.contains("inbox")
        || folder.contains("calendar")
        || folder.contains("quick")
        || folder.contains("journal")
        || note.source_app.is_some()
    {
        "experience"
    } else {
        "world"
    }
}

fn extract_at_mentions(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for tok in text.split_whitespace() {
        if let Some(rest) = tok.strip_prefix('@') {
            let clean: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if clean.len() >= 2 && clean.len() <= 28 && !clean.contains('.') {
                let mut chars = clean.chars();
                if let Some(first) = chars.next() {
                    let cap = format!("{}{}", first.to_uppercase(), chars.as_str());
                    if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(&cap)) {
                        out.push(cap);
                    }
                }
            }
        }
    }
    out
}

fn extract_named_entities_from_text(text: &str) -> Vec<(String, &'static str)> {
    let mut found: Vec<(String, &'static str)> = Vec::new();
    let lower = text.to_ascii_lowercase();

    // Known domain acronyms & key ontology anchors
    let domain_patterns: &[(&str, &str, &str)] = &[
        ("dora", "DORA Compliance", "Directive"),
        ("gdpr", "GDPR Privacy", "Directive"),
        ("soc 2", "SOC 2 Governance", "Directive"),
        ("iso 27001", "ISO 27001", "Directive"),
        ("privacy firewall", "Privacy Firewall", "Directive"),
        ("margin floor", "Margin Floor Guardrail", "Decision"),
        ("gross margin", "Gross Margin Guardrail", "Decision"),
        ("deal floor", "Commercial Deal Floor", "Decision"),
    ];
    for (needle, canonical, kind) in domain_patterns {
        if lower.contains(needle) && !found.iter().any(|(n, _)| n == canonical) {
            found.push(((*canonical).to_string(), kind));
        }
    }

    // Multi-word Proper Noun phrases (e.g., "Frankfurt Bank", "Maya Chen", "Rain Enterprise")
    const SKIP_FIRST: &[&str] = &[
        "The", "This", "That", "These", "Those", "When", "Where", "What", "Action", "Decision",
        "Risk", "Note", "Notes", "Summary", "Meeting", "Meetings", "Attendees", "Private",
        "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday",
        "January", "February", "March", "April", "May", "June", "July", "August",
        "September", "October", "November", "December", "Today", "Tomorrow", "Review",
        "Check", "Update", "Follow", "Send", "Open", "Keep", "Current", "Active", "Account",
        "Next", "First", "Second", "Last", "Final", "Draft", "Local", "Remote", "Custom",
        "Quick", "Full", "Live", "Zero", "Pure", "Safe", "Key", "Core", "Main", "New",
        "All", "Verify", "Confirm", "Prepare", "Import", "Export", "Connect", "Sync",
        "Build", "Run", "Use", "Add", "Create", "Enable", "Disable", "Locked", "Unlocked",
    ];
    const NON_PERSON_WORDS: &[&str] = &[
        "architecture", "brief", "priorities", "priority", "guardrail", "overview", "local-first",
        "stack", "notes", "note", "workspace", "studio", "engine", "system", "protocol",
        "framework", "template", "checklist", "bridge", "brain", "gateway", "firewall",
        "compliance", "margin", "contract", "clause", "policy", "server", "client", "canvas",
        "portal", "vault", "graph", "memory", "model", "models", "ontology", "meeting", "task",
        "tasks", "daily", "weekly", "quarter", "board", "finance", "legal", "sales", "desktop",
        "mobile", "conversation", "conversations", "thread", "inbox", "folder", "index",
        "search", "sync", "connector", "connectors", "oauth", "token", "keychain", "backup",
        "rust", "tauri", "sqlite", "apple", "google", "microsoft", "claude", "cursor",
        "obsidian", "hindsight", "mercury", "rain", "sovereign", "universal", "cognitive",
        "reservoir", "operating", "commercial", "enterprise", "department", "personal",
        "delivery", "pressure", "strategy", "strategic", "decision", "decisions", "directive",
        "directives", "risk", "risks", "skill", "skills", "automation", "automations",
        "intelligence", "knowledge", "constellation", "living", "neural", "orbit", "matrix",
        "security", "privacy", "encryption", "redaction", "governance", "audit", "report",
        "summary", "status", "health", "metric", "metrics", "floor", "deal", "deals",
        "renewal", "pipeline", "quota", "budget", "pricing", "invoice", "addendum",
    ];
    let org_suffixes = ["bank", "enterprise", "group", "capital", "labs", "corp", "studio", "cloud", "systems", "partners", "holdings", "ventures", "technologies"];
    let project_suffixes = ["sync", "steering", "program", "playbook", "roadmap", "addendum", "rfp", "proposal", "redline", "sprint", "launch", "architecture", "bridge", "migration", "rollout"];
    let directive_suffixes = ["guardrail", "policy", "firewall", "compliance", "protocol", "governance", "floor", "directive", "clause"];

    for line in text.lines() {
        let trimmed = line.trim().trim_start_matches('#').trim();
        let words: Vec<&str> = trimmed
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | ':' | '"' | '`' | '*'))
            .filter(|w| !w.is_empty())
            .collect();
        let mut i = 0;
        while i + 1 < words.len() {
            let w0 = words[i].trim_end_matches(|c: char| matches!(c, '.' | '!' | '?'));
            let w1 = words[i + 1].trim_end_matches(|c: char| matches!(c, '.' | '!' | '?'));
            let is_cap = |w: &str| {
                let mut cs = w.chars();
                matches!(cs.next(), Some(c) if c.is_ascii_uppercase())
                    && w.len() >= 2
                    && w.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
            };
            if is_cap(w0) && is_cap(w1) && !SKIP_FIRST.contains(&w0) {
                let mut phrase = format!("{w0} {w1}");
                let mut word_count = 2usize;
                if i + 2 < words.len() {
                    let w2 = words[i + 2].trim_end_matches(|c: char| matches!(c, '.' | '!' | '?'));
                    if is_cap(w2) && !SKIP_FIRST.contains(&w2) {
                        phrase.push(' ');
                        phrase.push_str(w2);
                        word_count = 3;
                        i += 1;
                    }
                }
                let plow = phrase.to_ascii_lowercase();
                let phrase_tokens: Vec<&str> = plow.split_whitespace().collect();
                let kind = if org_suffixes.iter().any(|s| phrase_tokens.iter().any(|t| *t == *s)) {
                    Some("Account")
                } else if directive_suffixes.iter().any(|s| phrase_tokens.iter().any(|t| *t == *s)) {
                    Some("Directive")
                } else if project_suffixes.iter().any(|s| phrase_tokens.iter().any(|t| *t == *s)) {
                    Some("Project")
                } else if word_count == 2
                    && !phrase_tokens.iter().any(|t| NON_PERSON_WORDS.contains(t))
                    && !w0.contains('-')
                    && !w1.contains('-')
                {
                    // Clean two-word proper name with zero tech/heading words -> Person
                    Some("Person")
                } else {
                    None
                };
                if let Some(entity_kind) = kind
                    && !found.iter().any(|(n, _)| n.eq_ignore_ascii_case(&phrase))
                {
                    found.push((phrase, entity_kind));
                }
                i += 2;
                continue;
            }
            i += 1;
        }
    }

    // Explicit @mentions -> Person
    for person in extract_at_mentions(text) {
        if !found.iter().any(|(n, _)| n.eq_ignore_ascii_case(&person)) {
            found.push((person, "Person"));
        }
    }

    found
}

#[derive(Default)]
struct EntityAccumulator {
    canonical_name: String,
    entity_type: String,
    aliases: Vec<String>,
    tags: HashSet<String>,
    first_seen: String,
    last_seen: String,
    memories: Vec<HindsightEvidenceRef>,
}

fn upsert_entity(
    store: &mut Vec<EntityAccumulator>,
    raw_name: &str,
    entity_type: &str,
    ev: HindsightEvidenceRef,
    tags: &[String],
) -> String {
    let trimmed = raw_name.trim();
    let norm = normalize_entity_key(trimmed);
    if norm.len() < 2 {
        return String::new();
    }

    // Exact match first, then trigram similarity >= 0.72 within compatible entity types
    let matched_idx = store.iter().position(|e| {
        let ek = normalize_entity_key(&e.canonical_name);
        if ek == norm {
            return true;
        }
        if e.entity_type == entity_type && norm.len() >= 5 && ek.len() >= 5 {
            return trigram_similarity(&ek, &norm) >= 0.72;
        }
        false
    });

    if let Some(idx) = matched_idx {
        let acc = &mut store[idx];
        if !acc.canonical_name.eq_ignore_ascii_case(trimmed)
            && !acc.aliases.iter().any(|a| a.eq_ignore_ascii_case(trimmed))
        {
            acc.aliases.push(trimmed.to_string());
        }
        if !acc
            .memories
            .iter()
            .any(|m| m.source_id == ev.source_id && m.source_kind == ev.source_kind)
        {
            if parse_ts(&ev.occurred_at) < parse_ts(&acc.first_seen) {
                acc.first_seen = ev.occurred_at.clone();
            }
            if parse_ts(&ev.occurred_at) > parse_ts(&acc.last_seen) {
                acc.last_seen = ev.occurred_at.clone();
            }
            acc.memories.push(ev);
        }
        for t in tags {
            acc.tags.insert(t.clone());
        }
        return entity_slug(&acc.entity_type, &acc.canonical_name);
    }

    let mut tag_set = HashSet::new();
    for t in tags {
        tag_set.insert(t.clone());
    }
    let slug = entity_slug(entity_type, trimmed);
    store.push(EntityAccumulator {
        canonical_name: trimmed.to_string(),
        entity_type: entity_type.to_string(),
        aliases: Vec::new(),
        tags: tag_set,
        first_seen: ev.occurred_at.clone(),
        last_seen: ev.occurred_at.clone(),
        memories: vec![ev],
    });
    slug
}

fn synthesize_observations_and_models(
    entities: &[HindsightEntity],
    notes: &[NoteItem],
    meetings: &[MeetingRecord],
    tasks: &[TaskItem],
) -> (Vec<HindsightObservation>, Vec<HindsightMentalModel>) {
    let now = Utc::now().to_rfc3339();
    let today_str = Utc::now().format("%Y-%m-%d").to_string();
    let mut observations = Vec::new();
    let mut models = Vec::new();

    // 1. Multi-source entity convergence observations
    for ent in entities.iter().filter(|e| e.mention_count >= 2).take(8) {
        let kinds: HashSet<&str> = ent.memories.iter().map(|m| m.source_kind.as_str()).collect();
        let kind_list: Vec<&str> = kinds.into_iter().collect();
        let text = format!(
            "{} ({}) recurs across {} local memories ({}) with {} co-occurring entities{}.",
            ent.canonical_name,
            ent.entity_type,
            ent.mention_count,
            kind_list.join(", "),
            ent.co_occurring.len(),
            if ent.co_occurring.is_empty() {
                String::new()
            } else {
                format!(": {}", ent.co_occurring.iter().take(3).cloned().collect::<Vec<_>>().join(", "))
            }
        );
        let conf = (0.58 + (ent.mention_count as f32 * 0.08)).min(0.96);
        observations.push(HindsightObservation {
            id: format!("obs:{}", ent.id.trim_start_matches("ent:")),
            title: format!("{} Convergence Pattern", ent.canonical_name),
            text,
            cluster_key: ent.canonical_name.clone(),
            entities: std::iter::once(ent.canonical_name.clone())
                .chain(ent.co_occurring.iter().take(3).cloned())
                .collect(),
            tags: ent.tags.iter().take(5).cloned().collect(),
            proof_count: ent.mention_count,
            confidence: conf,
            based_on: ent.memories.iter().take(5).cloned().collect(),
            updated_at: now.clone(),
        });
    }

    // 2. Risk & overdue commitment observation
    let open_risks: Vec<HindsightEvidenceRef> = meetings
        .iter()
        .flat_map(|m| {
            m.risks.iter().map(move |r| HindsightEvidenceRef {
                source_id: m.id.clone(),
                source_kind: "meeting".into(),
                title: m.title.clone(),
                fact_type: "experience".into(),
                excerpt: clip(r, 140),
                occurred_at: m.updated.clone(),
            })
        })
        .collect();

    let overdue_tasks: Vec<&TaskItem> = tasks
        .iter()
        .filter(|t| {
            t.status != "done"
                && t.status != "cancelled"
                && t.due.as_deref().map(|d| d < today_str.as_str()).unwrap_or(false)
        })
        .collect();

    if !open_risks.is_empty() || !overdue_tasks.is_empty() {
        let mut refs = open_risks.clone();
        for t in overdue_tasks.iter().take(4) {
            refs.push(HindsightEvidenceRef {
                source_id: t.id.clone(),
                source_kind: "task".into(),
                title: t.title.clone(),
                fact_type: "experience".into(),
                excerpt: format!("Overdue task ({}) · due {}", t.priority, t.due.as_deref().unwrap_or("unspecified")),
                occurred_at: t.updated.clone(),
            });
        }
        observations.push(HindsightObservation {
            id: "obs:risk_execution_pressure".into(),
            title: "Active Risk & Delivery Pressure".into(),
            text: format!(
                "Detected {} recorded meeting risk(s) and {} overdue open task(s) requiring executive triage.",
                open_risks.len(),
                overdue_tasks.len()
            ),
            cluster_key: "Risks & Execution".into(),
            entities: vec!["Risk".into()],
            tags: vec!["risk".into(), "execution".into()],
            proof_count: refs.len(),
            confidence: 0.91,
            based_on: refs.into_iter().take(6).collect(),
            updated_at: now.clone(),
        });
    }

    // 3. Mental Models per top Account / Project / Directive entity
    let focus_entities: Vec<&HindsightEntity> = entities
        .iter()
        .filter(|e| matches!(e.entity_type.as_str(), "Account" | "Project" | "Directive" | "Decision"))
        .take(5)
        .collect();

    for ent in focus_entities {
        let mut contradictions = Vec::new();
        let ent_low = ent.canonical_name.to_ascii_lowercase();
        let linked_risks: Vec<String> = meetings
            .iter()
            .filter(|m| {
                m.title.to_ascii_lowercase().contains(&ent_low)
                    || m.transcript.to_ascii_lowercase().contains(&ent_low)
            })
            .flat_map(|m| m.risks.iter().cloned())
            .collect();
        if !linked_risks.is_empty() {
            contradictions.push(format!("Open risk: {}", clip(&linked_risks[0], 110)));
        }
        let linked_open_tasks = tasks
            .iter()
            .filter(|t| {
                t.status != "done"
                    && t.status != "cancelled"
                    && (t.title.to_ascii_lowercase().contains(&ent_low)
                        || t.body.to_ascii_lowercase().contains(&ent_low))
            })
            .count();

        let status = if !contradictions.is_empty() {
            "attention"
        } else {
            "fresh"
        };
        let summary = format!(
            "{} is grounded in {} local source(s) (first seen {}, latest {}). Co-occurs with {}.{}",
            ent.canonical_name,
            ent.mention_count,
            &ent.first_seen.chars().take(10).collect::<String>(),
            &ent.last_seen.chars().take(10).collect::<String>(),
            if ent.co_occurring.is_empty() {
                "independent facts".to_string()
            } else {
                ent.co_occurring.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
            },
            if linked_open_tasks > 0 {
                format!(" {linked_open_tasks} open task(s) remain active.")
            } else {
                String::new()
            }
        );

        models.push(HindsightMentalModel {
            id: format!("mm:{}", ent.id.trim_start_matches("ent:")),
            name: format!("{} — Operating Model", ent.canonical_name),
            domain: ent.entity_type.clone(),
            summary,
            confidence: (0.64 + (ent.mention_count as f32 * 0.07)).min(0.95),
            status: status.into(),
            entities: std::iter::once(ent.canonical_name.clone())
                .chain(ent.co_occurring.iter().take(4).cloned())
                .collect(),
            contradictions,
            based_on: ent.memories.iter().take(6).cloned().collect(),
            refreshed_at: now.clone(),
        });
    }

    // Always include a sovereign Vault Posture mental model so Reflect is immediately meaningful
    let unlocked_notes: Vec<&NoteItem> = notes.iter().filter(|n| !n.locked).collect();
    let open_tasks_total = tasks
        .iter()
        .filter(|t| t.status != "done" && t.status != "cancelled")
        .count();
    let sample_refs: Vec<HindsightEvidenceRef> = unlocked_notes
        .iter()
        .take(4)
        .map(|n| HindsightEvidenceRef {
            source_id: n.id.clone(),
            source_kind: "note".into(),
            title: n.title.clone(),
            fact_type: classify_note_fact_type(n).into(),
            excerpt: clip(&n.body, 120),
            occurred_at: n.updated.clone(),
        })
        .collect();
    models.push(HindsightMentalModel {
        id: "mm:mercury_posture".into(),
        name: "Mercury Brain — Cognitive Posture".into(),
        domain: "System".into(),
        summary: format!(
            "Tracking {} unlocked notes, {} meetings, {} open tasks, and {} canonical ontology entities strictly on local disk.",
            unlocked_notes.len(),
            meetings.len(),
            open_tasks_total,
            entities.len()
        ),
        confidence: 0.94,
        status: if overdue_tasks.is_empty() { "fresh".into() } else { "attention".into() },
        entities: entities.iter().take(4).map(|e| e.canonical_name.clone()).collect(),
        contradictions: if overdue_tasks.is_empty() {
            Vec::new()
        } else {
            vec![format!("{} overdue open task(s) need rescheduling or completion", overdue_tasks.len())]
        },
        based_on: sample_refs,
        refreshed_at: now,
    });

    (observations, models)
}

/// Runs a fresh local Hindsight CARA reflection pass and persists Observations & Mental Models.
pub fn run_hindsight_reflect(
    vault_root: &Path,
    notes: &[NoteItem],
    meetings: &[MeetingRecord],
    tasks: &[TaskItem],
    orbs: &[OrbItem],
    skills: &[SkillItem],
) -> Result<HindsightGraphPayload, String> {
    let payload = build_hindsight_graph_inner(vault_root, notes, meetings, tasks, orbs, skills, true);
    let persisted = PersistedReflection {
        reflected_at: Utc::now().to_rfc3339(),
        observations: payload.observations.clone(),
        mental_models: payload.mental_models.clone(),
    };
    save_persisted_reflection(vault_root, &persisted)?;
    Ok(payload)
}

/// Builds the full Hindsight Ontology & Constellation Graph payload over unlocked local vault items.
pub fn build_hindsight_graph(
    vault_root: &Path,
    notes: &[NoteItem],
    meetings: &[MeetingRecord],
    tasks: &[TaskItem],
    orbs: &[OrbItem],
    skills: &[SkillItem],
) -> HindsightGraphPayload {
    build_hindsight_graph_inner(vault_root, notes, meetings, tasks, orbs, skills, false)
}

fn build_hindsight_graph_inner(
    vault_root: &Path,
    notes: &[NoteItem],
    meetings: &[MeetingRecord],
    tasks: &[TaskItem],
    orbs: &[OrbItem],
    skills: &[SkillItem],
    force_reflect: bool,
) -> HindsightGraphPayload {
    let started = Instant::now();
    let labels = load_ontology_labels(vault_root);

    let mut entity_store: Vec<EntityAccumulator> = Vec::new();
    let mut node_entities_map: HashMap<String, Vec<String>> = HashMap::new();
    let mut node_tokens_map: HashMap<String, HashSet<String>> = HashMap::new();
    let mut nodes: Vec<HindsightGraphNode> = Vec::new();
    let mut edges: Vec<HindsightGraphEdge> = Vec::new();
    let mut locked_notes_excluded = 0usize;

    let mut note_title_to_node: HashMap<String, String> = HashMap::new();

    // 1. Retain unlocked notes into World / Experience networks
    for n in notes {
        if n.locked {
            locked_notes_excluded += 1;
            continue;
        }
        let node_id = format!("note:{}", n.id);
        note_title_to_node.insert(n.title.to_ascii_lowercase(), node_id.clone());
        for a in &n.aliases {
            note_title_to_node.insert(a.to_ascii_lowercase(), node_id.clone());
        }

        let fact_type = classify_note_fact_type(n).to_string();
        let ev = HindsightEvidenceRef {
            source_id: n.id.clone(),
            source_kind: "note".into(),
            title: n.title.clone(),
            fact_type: fact_type.clone(),
            excerpt: clip(&n.body, 150),
            occurred_at: n.updated.clone(),
        };

        let mut ent_names = Vec::new();
        let combined = format!("{}\n{}", n.title, n.body);
        for (ename, ekind) in extract_named_entities_from_text(&combined) {
            let slug = upsert_entity(&mut entity_store, &ename, ekind, ev.clone(), &n.tags);
            if !slug.is_empty() && !ent_names.iter().any(|x: &String| x.eq_ignore_ascii_case(&ename)) {
                ent_names.push(ename);
            }
        }
        if let Some(dept) = n.department.as_deref()
            && !dept.trim().is_empty()
        {
            let _ = upsert_entity(&mut entity_store, dept, "Project", ev.clone(), &n.tags);
            if !ent_names.iter().any(|x| x.eq_ignore_ascii_case(dept)) {
                ent_names.push(dept.to_string());
            }
        }

        let cluster_label = n
            .department
            .clone()
            .or_else(|| ent_names.first().cloned())
            .unwrap_or_else(|| n.folder.clone());
        let cluster_key = normalize_entity_key(&cluster_label);

        node_tokens_map.insert(node_id.clone(), tokenize_semantic(&combined));
        node_entities_map.insert(node_id.clone(), ent_names.clone());

        nodes.push(HindsightGraphNode {
            id: node_id,
            source_id: n.id.clone(),
            source_kind: "note".into(),
            fact_type,
            entity_type: None,
            label: n.title.clone(),
            snippet: clip(&n.body, 170),
            path: Some(n.path.clone()),
            cluster_key: if cluster_key.is_empty() { "notes".into() } else { cluster_key },
            cluster_label,
            entities: ent_names,
            tags: n.tags.clone(),
            degree: 0,
            proof_count: 1,
            confidence: 0.92,
            connectivity_heat: 0.0,
            recency_heat: 0.5,
            occurred_at: n.created.clone(),
            mentioned_at: n.updated.clone(),
            fx: 520.0,
            fy: 300.0,
        });
    }

    // 2. Retain Meetings into Experience network + extract attendees, decisions, risks, ontology candidates
    for m in meetings {
        let node_id = format!("meeting:{}", m.id);
        let ev = HindsightEvidenceRef {
            source_id: m.id.clone(),
            source_kind: "meeting".into(),
            title: m.title.clone(),
            fact_type: "experience".into(),
            excerpt: clip(&m.summary, 150),
            occurred_at: m.date.clone(),
        };
        let mut ent_names = Vec::new();
        for att in &m.attendees {
            let _ = upsert_entity(&mut entity_store, att, "Person", ev.clone(), &["meeting".into()]);
            ent_names.push(att.clone());
        }
        for oc in &m.ontology_candidates {
            let mapped_kind = match oc.type_id.to_ascii_lowercase().as_str() {
                "decision" => "Decision",
                "risk" => "Risk",
                "account" | "client" => "Account",
                "person" => "Person",
                "directive" | "policy" => "Directive",
                _ => "Project",
            };
            let _ = upsert_entity(&mut entity_store, &oc.title, mapped_kind, ev.clone(), &["meeting".into()]);
            if !ent_names.iter().any(|x| x.eq_ignore_ascii_case(&oc.title)) {
                ent_names.push(oc.title.clone());
            }
        }
        let combined = format!("{}\n{}\n{}", m.title, m.summary, m.transcript);
        for (ename, ekind) in extract_named_entities_from_text(&combined) {
            let _ = upsert_entity(&mut entity_store, &ename, ekind, ev.clone(), &["meeting".into()]);
            if !ent_names.iter().any(|x| x.eq_ignore_ascii_case(&ename)) {
                ent_names.push(ename);
            }
        }

        let cluster_label = m
            .department
            .clone()
            .or_else(|| ent_names.first().cloned())
            .unwrap_or_else(|| "Meetings".into());
        let cluster_key = normalize_entity_key(&cluster_label);

        node_tokens_map.insert(node_id.clone(), tokenize_semantic(&combined));
        node_entities_map.insert(node_id.clone(), ent_names.clone());

        nodes.push(HindsightGraphNode {
            id: node_id,
            source_id: m.id.clone(),
            source_kind: "meeting".into(),
            fact_type: "experience".into(),
            entity_type: None,
            label: m.title.clone(),
            snippet: clip(&m.summary, 170),
            path: Some(m.path.clone()),
            cluster_key: if cluster_key.is_empty() { "meetings".into() } else { cluster_key },
            cluster_label,
            entities: ent_names,
            tags: vec!["meeting".into()],
            degree: 0,
            proof_count: 1 + m.decisions.len() + m.action_items.len(),
            confidence: 0.95,
            connectivity_heat: 0.0,
            recency_heat: 0.8,
            occurred_at: m.date.clone(),
            mentioned_at: m.updated.clone(),
            fx: 520.0,
            fy: 300.0,
        });
    }

    // 3. Retain Tasks into Experience network
    for t in tasks {
        let node_id = format!("task:{}", t.id);
        let ev = HindsightEvidenceRef {
            source_id: t.id.clone(),
            source_kind: "task".into(),
            title: t.title.clone(),
            fact_type: "experience".into(),
            excerpt: clip(if t.body.is_empty() { &t.title } else { &t.body }, 140),
            occurred_at: t.updated.clone(),
        };
        let mut ent_names = Vec::new();
        if let Some(assignee) = t.assignee.as_deref()
            && !assignee.trim().is_empty()
        {
            let _ = upsert_entity(&mut entity_store, assignee, "Person", ev.clone(), &t.tags);
            ent_names.push(assignee.trim_start_matches('@').to_string());
        }
        let combined = format!("{}\n{}", t.title, t.body);
        for (ename, ekind) in extract_named_entities_from_text(&combined) {
            let _ = upsert_entity(&mut entity_store, &ename, ekind, ev.clone(), &t.tags);
            if !ent_names.iter().any(|x| x.eq_ignore_ascii_case(&ename)) {
                ent_names.push(ename);
            }
        }
        let cluster_label = ent_names
            .first()
            .cloned()
            .unwrap_or_else(|| "Tasks & Execution".into());
        let cluster_key = normalize_entity_key(&cluster_label);

        node_tokens_map.insert(node_id.clone(), tokenize_semantic(&combined));
        node_entities_map.insert(node_id.clone(), ent_names.clone());

        nodes.push(HindsightGraphNode {
            id: node_id,
            source_id: t.id.clone(),
            source_kind: "task".into(),
            fact_type: "experience".into(),
            entity_type: None,
            label: t.title.clone(),
            snippet: format!("{} · {} priority{}", t.status, t.priority, t.due.as_deref().map(|d| format!(" · due {d}")).unwrap_or_default()),
            path: Some(t.path.clone()),
            cluster_key: if cluster_key.is_empty() { "tasks".into() } else { cluster_key },
            cluster_label,
            entities: ent_names,
            tags: t.tags.clone(),
            degree: 0,
            proof_count: 1,
            confidence: 0.9,
            connectivity_heat: 0.0,
            recency_heat: 0.7,
            occurred_at: t.created.clone(),
            mentioned_at: t.updated.clone(),
            fx: 520.0,
            fy: 300.0,
        });
    }

    // 4. Retain Skills & Orbs into World network
    for s in skills {
        let node_id = format!("skill:{}", s.id);
        let ev = HindsightEvidenceRef {
            source_id: s.id.clone(),
            source_kind: "skill".into(),
            title: s.name.clone(),
            fact_type: "world".into(),
            excerpt: clip(&s.description, 140),
            occurred_at: Utc::now().to_rfc3339(),
        };
        let _ = upsert_entity(&mut entity_store, &s.name, "Skill", ev, &["skill".into()]);
        let cluster_label = s.department.clone().unwrap_or_else(|| "Skills & Playbooks".into());
        let cluster_key = normalize_entity_key(&cluster_label);
        let combined = format!("{}\n{}\n{}", s.name, s.description, s.body);
        node_tokens_map.insert(node_id.clone(), tokenize_semantic(&combined));
        node_entities_map.insert(node_id.clone(), vec![s.name.clone()]);
        nodes.push(HindsightGraphNode {
            id: node_id,
            source_id: s.id.clone(),
            source_kind: "skill".into(),
            fact_type: "world".into(),
            entity_type: Some("Skill".into()),
            label: s.name.clone(),
            snippet: clip(&s.description, 160),
            path: Some(s.path.clone()),
            cluster_key: if cluster_key.is_empty() { "skills".into() } else { cluster_key },
            cluster_label,
            entities: vec![s.name.clone()],
            tags: vec!["skill".into()],
            degree: 0,
            proof_count: 1,
            confidence: 0.96,
            connectivity_heat: 0.0,
            recency_heat: 0.5,
            occurred_at: Utc::now().to_rfc3339(),
            mentioned_at: Utc::now().to_rfc3339(),
            fx: 520.0,
            fy: 300.0,
        });
    }

    for o in orbs {
        let node_id = format!("orb:{}", o.id);
        let combined = format!("{}\n{}\n{}", o.name, o.instructions, o.memory_md);
        node_tokens_map.insert(node_id.clone(), tokenize_semantic(&combined));
        node_entities_map.insert(node_id.clone(), Vec::new());
        nodes.push(HindsightGraphNode {
            id: node_id,
            source_id: o.id.clone(),
            source_kind: "orb".into(),
            fact_type: "world".into(),
            entity_type: None,
            label: o.name.clone(),
            snippet: clip(&o.instructions, 160),
            path: Some(o.path.clone()),
            cluster_key: "automations".into(),
            cluster_label: "Automations".into(),
            entities: Vec::new(),
            tags: vec!["orb".into()],
            degree: 0,
            proof_count: 1,
            confidence: 0.9,
            connectivity_heat: 0.0,
            recency_heat: 0.6,
            occurred_at: o.created.clone(),
            mentioned_at: o.updated.clone(),
            fx: 520.0,
            fy: 300.0,
        });
    }

    // 5. Finalize canonical Entities + pairwise co-occurrence
    let mut entities: Vec<HindsightEntity> = entity_store
        .into_iter()
        .map(|mut acc| {
            acc.memories
                .sort_by(|a, b| parse_ts(&b.occurred_at).cmp(&parse_ts(&a.occurred_at)));
            let mention_count = acc.memories.len();
            let id = entity_slug(&acc.entity_type, &acc.canonical_name);
            let mut tags: Vec<String> = acc.tags.into_iter().collect();
            tags.sort();
            let summary = acc
                .memories
                .first()
                .map(|m| m.excerpt.clone())
                .unwrap_or_default();
            HindsightEntity {
                id,
                canonical_name: acc.canonical_name,
                entity_type: acc.entity_type,
                aliases: acc.aliases,
                mention_count,
                co_occurring: Vec::new(),
                tags,
                first_seen: acc.first_seen,
                last_seen: acc.last_seen,
                summary,
                memories: acc.memories,
            }
        })
        .collect();

    // Compute co-occurrences across shared source_ids
    let mem_sets: Vec<HashSet<String>> = entities
        .iter()
        .map(|e| {
            e.memories
                .iter()
                .map(|m| format!("{}:{}", m.source_kind, m.source_id))
                .collect()
        })
        .collect();
    for i in 0..entities.len() {
        let mut co: Vec<(usize, String)> = Vec::new();
        for j in 0..entities.len() {
            if i == j {
                continue;
            }
            let shared = mem_sets[i].intersection(&mem_sets[j]).count();
            if shared > 0 {
                co.push((shared, entities[j].canonical_name.clone()));
            }
        }
        co.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        entities[i].co_occurring = co.into_iter().take(6).map(|(_, name)| name).collect();
    }
    entities.sort_by(|a, b| {
        b.mention_count
            .cmp(&a.mention_count)
            .then_with(|| a.canonical_name.cmp(&b.canonical_name))
    });

    // 6. Synthesize or reuse persisted Observations & Mental Models (CARA Reflect)
    let persisted = if force_reflect {
        None
    } else {
        load_persisted_reflection(vault_root)
    };
    let (observations, mental_models, last_reflected_at) = if let Some(p) = persisted
        && !p.mental_models.is_empty()
    {
        (p.observations, p.mental_models, Some(p.reflected_at))
    } else {
        let (obs, mms) = synthesize_observations_and_models(&entities, notes, meetings, tasks);
        (obs, mms, if force_reflect { Some(Utc::now().to_rfc3339()) } else { None })
    };

    // Add Observation & Mental Model nodes to the Constellation graph
    for obs in &observations {
        let ck = normalize_entity_key(&obs.cluster_key);
        nodes.push(HindsightGraphNode {
            id: obs.id.clone(),
            source_id: obs.id.clone(),
            source_kind: "observation".into(),
            fact_type: "observation".into(),
            entity_type: None,
            label: obs.title.clone(),
            snippet: obs.text.clone(),
            path: None,
            cluster_key: if ck.is_empty() { "observations".into() } else { ck },
            cluster_label: obs.cluster_key.clone(),
            entities: obs.entities.clone(),
            tags: obs.tags.clone(),
            degree: 0,
            proof_count: obs.proof_count,
            confidence: obs.confidence,
            connectivity_heat: 0.0,
            recency_heat: 0.9,
            occurred_at: obs.updated_at.clone(),
            mentioned_at: obs.updated_at.clone(),
            fx: 520.0,
            fy: 300.0,
        });
        for ev in &obs.based_on {
            edges.push(HindsightGraphEdge {
                from: obs.id.clone(),
                to: format!("{}:{}", ev.source_kind, ev.source_id),
                link_type: "causal".into(),
                weight: 0.85,
                entity_name: None,
                label: Some("synthesized_from".into()),
            });
        }
    }

    for mm in &mental_models {
        let ck = normalize_entity_key(&mm.name);
        nodes.push(HindsightGraphNode {
            id: mm.id.clone(),
            source_id: mm.id.clone(),
            source_kind: "mental_model".into(),
            fact_type: "mental_model".into(),
            entity_type: Some(mm.domain.clone()),
            label: mm.name.clone(),
            snippet: mm.summary.clone(),
            path: None,
            cluster_key: if ck.is_empty() { "models".into() } else { ck },
            cluster_label: mm.domain.clone(),
            entities: mm.entities.clone(),
            tags: vec!["mental-model".into()],
            degree: 0,
            proof_count: mm.based_on.len().max(1),
            confidence: mm.confidence,
            connectivity_heat: 0.0,
            recency_heat: 1.0,
            occurred_at: mm.refreshed_at.clone(),
            mentioned_at: mm.refreshed_at.clone(),
            fx: 520.0,
            fy: 300.0,
        });
        for ev in &mm.based_on {
            edges.push(HindsightGraphEdge {
                from: mm.id.clone(),
                to: format!("{}:{}", ev.source_kind, ev.source_id),
                link_type: "causal".into(),
                weight: 0.9,
                entity_name: None,
                label: Some("grounded_in".into()),
            });
        }
    }

    // 7. Build the 4 typed Hindsight edge families (causal, entity, semantic, temporal)
    let valid_ids: HashSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
    let mut seen_edges: HashSet<(String, String, String)> = HashSet::new();
    let mut push_edge = |edges_vec: &mut Vec<HindsightGraphEdge>,
                         from: String,
                         to: String,
                         link_type: &str,
                         weight: f32,
                         entity_name: Option<String>,
                         label: Option<String>| {
        if from == to || !valid_ids.contains(&from) || !valid_ids.contains(&to) {
            return;
        }
        let (a, b) = if from < to { (from.clone(), to.clone()) } else { (to.clone(), from.clone()) };
        if seen_edges.insert((a, b, link_type.to_string())) {
            edges_vec.push(HindsightGraphEdge {
                from,
                to,
                link_type: link_type.to_string(),
                weight,
                entity_name,
                label,
            });
        }
    };

    // Deduplicate existing observation/model causal edges through valid_ids filter
    let existing = std::mem::take(&mut edges);
    for e in existing {
        push_edge(&mut edges, e.from, e.to, &e.link_type, e.weight, e.entity_name, e.label);
    }

    // 7a. Causal edges: explicit [[wikilinks]], task sources, orb owners
    for n in notes.iter().filter(|n| !n.locked) {
        let from = format!("note:{}", n.id);
        for target_name in &n.outgoing_links {
            if let Some(to) = note_title_to_node.get(&target_name.to_ascii_lowercase()) {
                push_edge(&mut edges, from.clone(), to.clone(), "causal", 1.0, None, Some("wikilink".into()));
            }
        }
    }
    for t in tasks {
        let tid = format!("task:{}", t.id);
        if let Some(src) = t.source.as_deref() {
            let slow = src.to_ascii_lowercase();
            if let Some(to) = note_title_to_node.get(&slow) {
                push_edge(&mut edges, tid.clone(), to.clone(), "causal", 0.9, None, Some("derived_from".into()));
            }
            for m in meetings {
                if m.title.to_ascii_lowercase().contains(&slow) || slow.contains(&m.title.to_ascii_lowercase()) {
                    push_edge(&mut edges, tid.clone(), format!("meeting:{}", m.id), "causal", 0.95, None, Some("action_from".into()));
                }
            }
        }
        if let Some(orb_ref) = t.orb.as_deref() {
            for o in orbs {
                if o.id == orb_ref || o.name.eq_ignore_ascii_case(orb_ref) {
                    push_edge(&mut edges, format!("orb:{}", o.id), tid.clone(), "causal", 0.85, None, Some("spawned_by".into()));
                }
            }
        }
    }

    // 7b. Entity edges: connect primary memory nodes sharing a canonical ontology entity
    let mut entity_to_nodes: HashMap<String, Vec<String>> = HashMap::new();
    for (nid, ents) in &node_entities_map {
        for e in ents {
            let k = normalize_entity_key(e);
            if !k.is_empty() {
                entity_to_nodes.entry(k).or_default().push(nid.clone());
            }
        }
    }
    for (ekey, nids) in &entity_to_nodes {
        if nids.len() < 2 {
            continue;
        }
        let display = entities
            .iter()
            .find(|e| normalize_entity_key(&e.canonical_name) == *ekey)
            .map(|e| e.canonical_name.clone())
            .unwrap_or_else(|| ekey.clone());
        // Cap fanout per entity to keep graph crisp (hub-and-chain)
        let cap = nids.len().min(6);
        for i in 0..cap {
            for j in (i + 1)..cap {
                push_edge(
                    &mut edges,
                    nids[i].clone(),
                    nids[j].clone(),
                    "entity",
                    0.78,
                    Some(display.clone()),
                    Some(format!("entity:{display}")),
                );
            }
        }
    }

    // 7c. Semantic edges: pairwise token Jaccard >= 0.14 on primary vault nodes
    let primary_ids: Vec<String> = node_tokens_map.keys().cloned().collect();
    for i in 0..primary_ids.len() {
        let mut best: Vec<(f32, &String)> = Vec::new();
        let a = &node_tokens_map[&primary_ids[i]];
        for j in (i + 1)..primary_ids.len() {
            let b = &node_tokens_map[&primary_ids[j]];
            let sim = jaccard(a, b);
            if sim >= 0.14 {
                best.push((sim, &primary_ids[j]));
            }
        }
        best.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
        for (sim, target) in best.into_iter().take(2) {
            push_edge(
                &mut edges,
                primary_ids[i].clone(),
                target.clone(),
                "semantic",
                sim.min(1.0),
                None,
                Some(format!("sim {:.0}%", sim * 100.0)),
            );
        }
    }

    // 7d. Temporal edges: consecutive memories within 48h window
    let mut timed: Vec<(i64, String)> = nodes
        .iter()
        .filter(|n| matches!(n.source_kind.as_str(), "note" | "meeting" | "task"))
        .map(|n| (parse_ts(&n.occurred_at), n.id.clone()))
        .collect();
    timed.sort_by_key(|(ts, _)| *ts);
    for pair in timed.windows(2) {
        let dt = (pair[1].0 - pair[0].0).abs();
        if dt <= 48 * 3600 {
            let w = 1.0 - (dt as f32 / (48.0 * 3600.0)) * 0.5;
            push_edge(
                &mut edges,
                pair[0].1.clone(),
                pair[1].1.clone(),
                "temporal",
                w.clamp(0.35, 0.95),
                None,
                Some("temporal_window".into()),
            );
        }
    }

    // 8. Compute node degrees, heat gradients & clustered force layout
    let mut degree_map: HashMap<String, usize> = HashMap::new();
    let mut edge_counts: BTreeMap<String, usize> = BTreeMap::new();
    for e in &edges {
        *degree_map.entry(e.from.clone()).or_default() += 1;
        *degree_map.entry(e.to.clone()).or_default() += 1;
        *edge_counts.entry(e.link_type.clone()).or_default() += 1;
    }

    let max_deg = degree_map.values().copied().max().unwrap_or(1).max(1) as f32;
    let min_ts = nodes.iter().map(|n| parse_ts(&n.mentioned_at)).min().unwrap_or(0);
    let max_ts = nodes.iter().map(|n| parse_ts(&n.mentioned_at)).max().unwrap_or(1);
    let ts_span = (max_ts - min_ts).max(1) as f64;

    // Assign cluster centroids in a clean golden-angle ring
    let mut clusters: Vec<String> = nodes
        .iter()
        .map(|n| n.cluster_key.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    clusters.sort();
    let mut cluster_centers: HashMap<String, (f32, f32)> = HashMap::new();
    let c_len = clusters.len().max(1) as f32;
    for (ci, ck) in clusters.iter().enumerate() {
        let angle = (ci as f32 / c_len) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let rx = if clusters.len() <= 1 { 0.0 } else { 290.0 };
        let ry = if clusters.len() <= 1 { 0.0 } else { 175.0 };
        cluster_centers.insert(ck.clone(), (520.0 + rx * angle.cos(), 300.0 + ry * angle.sin()));
    }

    let mut per_cluster_idx: HashMap<String, usize> = HashMap::new();
    for n in &mut nodes {
        let deg = degree_map.get(&n.id).copied().unwrap_or(0);
        n.degree = deg;
        n.connectivity_heat = (deg as f32 / max_deg).clamp(0.0, 1.0);
        let ts = parse_ts(&n.mentioned_at);
        n.recency_heat = ((ts - min_ts) as f64 / ts_span).clamp(0.0, 1.0) as f32;

        let (cx, cy) = cluster_centers.get(&n.cluster_key).copied().unwrap_or((520.0, 300.0));
        let idx = per_cluster_idx.entry(n.cluster_key.clone()).or_default();
        let k = *idx as f32;
        *idx += 1;
        let phi = k * 2.3999632;
        let r = 24.0 + 26.0 * (k + 0.5).sqrt();
        n.fx = (cx + r * phi.cos()).clamp(70.0, 970.0);
        n.fy = (cy + r * 0.72 * phi.sin()).clamp(58.0, 542.0);
    }

    // Light cluster-preserving relaxation (28 iterations) so nodes never stack on top of each other
    let n_len = nodes.len();
    for _ in 0..28 {
        let mut disp = vec![(0.0f32, 0.0f32); n_len];
        for i in 0..n_len {
            for j in (i + 1)..n_len {
                let dx = nodes[i].fx - nodes[j].fx;
                let dy = nodes[i].fy - nodes[j].fy;
                let d2 = (dx * dx + dy * dy).max(16.0);
                let dist = d2.sqrt();
                let target_sep = if nodes[i].cluster_key == nodes[j].cluster_key { 56.0 } else { 90.0 };
                if dist < target_sep {
                    let push = (target_sep - dist) * 0.14;
                    let ux = dx / dist;
                    let uy = dy / dist;
                    disp[i].0 += ux * push;
                    disp[i].1 += uy * push;
                    disp[j].0 -= ux * push;
                    disp[j].1 -= uy * push;
                }
            }
            // Gentle spring back toward cluster centroid
            if let Some(&(cx, cy)) = cluster_centers.get(&nodes[i].cluster_key) {
                disp[i].0 += (cx - nodes[i].fx) * 0.03;
                disp[i].1 += (cy - nodes[i].fy) * 0.03;
            }
        }
        for i in 0..n_len {
            nodes[i].fx = (nodes[i].fx + disp[i].0).clamp(64.0, 976.0);
            nodes[i].fy = (nodes[i].fy + disp[i].1).clamp(52.0, 548.0);
        }
    }

    let world_count = nodes.iter().filter(|n| n.fact_type == "world").count();
    let experience_count = nodes.iter().filter(|n| n.fact_type == "experience").count();
    let observation_count = observations.len();
    let mental_model_count = mental_models.len();

    HindsightGraphPayload {
        stats: HindsightStats {
            world_count,
            experience_count,
            observation_count,
            mental_model_count,
            entity_count: entities.len(),
            edge_counts,
            locked_notes_excluded,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceVault;
    use tempfile::tempdir;

    #[test]
    fn hindsight_graph_builds_four_networks_and_excludes_locked_notes() {
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Mercury Test").unwrap();

        // Create and lock a secret note — MUST never appear in Hindsight ontology!
        let secret = vault
            .upsert_note(
                None,
                "Locked Personal Journal",
                "Private note mentioning SecretUnicornCorp and @secretperson.",
                Some("note"),
                None,
                vec!["private".into()],
            )
            .unwrap();
        vault.lock_note(&secret.id, "super-secret-pass").unwrap();

        let notes = vault.load_notes();
        let meetings = vault.load_meetings();
        let tasks = vault.load_tasks();
        let (orbs, _) = vault.load_orbs();
        let skills = vault.load_skills();

        let graph = build_hindsight_graph(dir.path(), &notes, &meetings, &tasks, &orbs, &skills);
        assert_eq!(graph.stats.locked_notes_excluded, 1);
        assert!(graph.stats.world_count >= 1);
        assert!(graph.stats.experience_count >= 1);
        assert!(graph.stats.mental_model_count >= 1);
        assert!(!graph.entities.is_empty());

        // Zero leakage of locked note content into nodes or entities
        assert!(
            !graph
                .nodes
                .iter()
                .any(|n| n.label.contains("Locked Personal Journal") || n.snippet.contains("SecretUnicornCorp"))
        );
        assert!(
            !graph
                .entities
                .iter()
                .any(|e| e.canonical_name.contains("SecretUnicornCorp") || e.canonical_name.contains("secretperson"))
        );

        // Reflect persists cleanly
        let reflected = run_hindsight_reflect(dir.path(), &notes, &meetings, &tasks, &orbs, &skills).unwrap();
        assert!(reflected.stats.last_reflected_at.is_some());
        assert!(dir.path().join(MODELS_PATH).exists());
    }

    #[test]
    fn ontology_labels_save_and_reload() {
        let dir = tempdir().unwrap();
        let mut cfg = load_ontology_labels(dir.path());
        cfg.attributes.push(OntologyLabelGroup {
            key: "region".into(),
            description: "Operating geography".into(),
            kind: "value".into(),
            values: vec![OntologyLabelValue {
                value: "DACH".into(),
                description: "Germany, Austria, Switzerland".into(),
            }],
        });
        save_ontology_labels(dir.path(), cfg).unwrap();
        let reloaded = load_ontology_labels(dir.path());
        assert!(reloaded.attributes.iter().any(|g| g.key == "region"));
    }
}

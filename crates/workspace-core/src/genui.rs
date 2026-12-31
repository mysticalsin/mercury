//! Turns a request such as "overdue tasks" into a page of cards. Every card shows vault data
//! as it is now.

use std::collections::BTreeMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::format::{NoteItem, OrbItem, OrbRunItem, SkillItem, TaskItem};
use crate::graph::{BrainHealth, KnowledgeGraph, MentionRecord, at_least};
use crate::insights::counted;
use crate::search::SearchHit;
use crate::vault::due_date;

/// How many of the best matches a page is made from.
pub(crate) const MOST_HITS: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenUiBlock {
    pub id: String,
    pub component: String, // kpi_strip | force_graph | task_board | mention_actions | note_grid | health_radar | orb_stream | skill_cards | callout | matrix_table
    pub title: String,
    pub subtitle: Option<String>,
    pub span: String, // full | half
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenUiDocument {
    pub id: String,
    pub prompt: String,
    pub title: String,
    pub summary: String,
    pub lens: String,
    pub generated_at: String,
    pub planner: String,
    pub blocks: Vec<GenUiBlock>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecallFilters {
    pub source: String,
    pub folder: String,
    pub tag: String,
    pub from: String,
    pub to: String,
}

impl RecallFilters {
    pub fn matches(&self, note: &NoteItem) -> bool {
        let date = note.updated.get(..10).unwrap_or_default();
        note.recallable()
            && (self.source.is_empty() || note.source_app.as_ref() == Some(&self.source))
            && (self.folder.is_empty() || note.folder == self.folder)
            && (self.tag.is_empty() || note.tags.contains(&self.tag))
            && (self.from.is_empty() || date >= self.from.as_str())
            && (self.to.is_empty() || date <= self.to.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedView {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub prompt: String,
    pub lens: String,
    pub created: String,
    // Legacy thread pointers are ignored on read and disappear on the next save.
    #[serde(default)]
    pub filters: RecallFilters,
}

pub struct VaultSnapshot<'a> {
    pub today: chrono::NaiveDate,
    pub workspace_name: &'a str,
    pub notes: &'a [NoteItem],
    pub tasks: &'a [TaskItem],
    pub orbs: &'a [OrbItem],
    pub runs: &'a [OrbRunItem],
    pub skills: &'a [SkillItem],
    pub graph: &'a KnowledgeGraph,
    pub unlinked: &'a [MentionRecord],
    pub health: &'a BrainHealth,
    /// What the search found for the request.
    pub hits: &'a [SearchHit],
}

fn lens_of(prompt: &str) -> &'static str {
    let has = |words: &[&str]| prompt.split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w.trim_end_matches('s')));
    if prompt.is_empty() || has(&["overview", "everything", "entire", "summary", "vault"]) {
        "executive_overview"
    } else if has(&["graph", "link", "mention", "orphan", "lien"]) {
        "graph_and_links"
    } else if has(&["task", "blocker", "todo", "overdue", "deadline", "tâche", "tache", "retard", "échéance", "echeance"]) {
        "commitments"
    } else if has(&["orb", "agent", "skill", "automation"]) {
        "orbs_and_skills"
    } else {
        "topic_deep_dive"
    }
}

/// Builds the page. `planner` names what wrote `summary`, if a model did.
pub fn compile_genui(prompt: &str, snap: &VaultSnapshot<'_>, planner: &str, summary: Option<String>) -> GenUiDocument {
    let prompt = prompt.trim();
    let lens = lens_of(&prompt.to_lowercase());
    let open: Vec<&TaskItem> = snap.tasks.iter().filter(|t| t.status == "todo" || t.status == "in-progress").collect();
    let block = |id: &str, component: &str, span: &str, title: &str, subtitle: String, data: Value| GenUiBlock {
        id: id.into(),
        component: component.into(),
        title: title.into(),
        subtitle: (!subtitle.is_empty()).then_some(subtitle),
        span: span.into(),
        data,
    };
    let graph = |span: &str, lit: Vec<String>| {
        let shown = snap.graph.nodes.len();
        let size = if shown < snap.graph.total_nodes { format!("The {shown} best connected of {} items", snap.graph.total_nodes) } else { counted(shown, "item", "items") };
        let subtitle = format!("{size}, {}", counted(snap.graph.edges.len(), "link", "links"));
        block("graph", "force_graph", span, "Graph", subtitle, json!({ "nodes": snap.graph.nodes, "edges": snap.graph.edges, "highlightIds": lit }))
    };
    let mentions = || block("mentions", "mention_actions", "half", "Mentions that could be links", at_least(snap.unlinked.len(), "mention", "mentions"), json!({ "mentions": snap.unlinked }));
    let health = || block("health", "health_radar", "half", "How connected your notes are", String::new(), json!(snap.health));
    let orbs = || {
        let subtitle = format!("{}, {}", counted(snap.health.active_orbs, "active", "active"), counted(snap.runs.len(), "run", "runs"));
        block("orbs", "orb_stream", "half", "Automations", subtitle, json!({ "orbs": snap.orbs, "runs": snap.runs }))
    };
    let skills = || block("skills", "skill_cards", "half", "Skills", counted(snap.skills.len(), "skill", "skills"), json!({ "skills": snap.skills }));
    let tasks = |span: &str| block("tasks", "task_board", span, "Tasks", format!("{} open", open.len()), json!({ "tasks": snap.tasks }));

    let mut blocks = vec![block("numbers", "kpi_strip", "full", "At a glance", snap.workspace_name.into(), numbers(snap, &open))];
    match lens {
        "graph_and_links" => blocks.extend([graph("full", vec![]), mentions(), health()]),
        "commitments" => {
            let asked = prompt.to_lowercase();
            if asked.contains("overdue") || asked.contains("retard") {
                let today = snap.today.format("%Y-%m-%d").to_string();
                let late: Vec<&TaskItem> = open.iter().filter(|t| t.due.as_deref().and_then(|due| due.get(..10)).is_some_and(|due| due < today.as_str())).copied().collect();
                blocks.push(if late.is_empty() {
                    block("answer", "callout", "full", prompt, String::new(), json!({ "body": "No task is overdue.", "recommendations": [] }))
                } else {
                    block("tasks", "task_board", "full", "Tasks", format!("{} overdue", late.len()), json!({ "tasks": late }))
                });
                blocks.extend([orbs(), health()]);
            } else {
                blocks.extend([tasks("full"), orbs(), health()]);
            }
        }
        "orbs_and_skills" => blocks.extend([orbs(), skills(), block("coverage", "matrix_table", "full", "Notes by department or category", String::new(), coverage(snap.notes, snap.tasks))]),
        "executive_overview" => blocks.extend([graph("half", vec![]), health(), tasks("half"), mentions(), orbs(), skills()]),
        _ => {
            let found = |kind: &str| snap.hits.iter().filter(|h| h.kind == kind).map(|h| h.id.as_str()).collect::<Vec<_>>();
            let (note_ids, task_ids) = (found("note"), found("task"));
            let notes: Vec<&NoteItem> = note_ids.iter().filter_map(|id| snap.notes.iter().find(|n| n.id == *id)).collect();
            let related: Vec<&TaskItem> = task_ids.iter().filter_map(|id| snap.tasks.iter().find(|t| t.id == *id)).collect();
            let body = summary.clone().unwrap_or_else(|| match snap.hits.len() {
                0 => format!("Nothing in this vault matches \"{prompt}\"."),
                MOST_HITS => format!("The {MOST_HITS} best matches for \"{prompt}\"."),
                n => format!("{} \"{prompt}\".", counted(n, "item matches", "items match")),
            });
            blocks.push(block("answer", "callout", "full", prompt, if snap.hits.len() == MOST_HITS { format!("{MOST_HITS} best matches") } else { counted(snap.hits.len(), "match", "matches") }, json!({ "body": body, "recommendations": [] })));
            if !notes.is_empty() {
                let lit = notes.iter().map(|n| format!("note:{}", n.id)).collect();
                blocks.push(graph("half", lit));
                blocks.push(block("notes", "note_grid", "half", "Notes", counted(notes.len(), "note", "notes"), json!({ "notes": notes.iter().map(|n| card(n)).collect::<Vec<_>>() })));
            }
            if !related.is_empty() {
                blocks.push(block("tasks", "task_board", "full", "Tasks", counted(related.len(), "task", "tasks"), json!({ "tasks": related })));
            }
        }
    }

    let title = match lens {
        "graph_and_links" => "Graph and links",
        "commitments" => "Tasks",
        "orbs_and_skills" => "Automations and skills",
        "executive_overview" => snap.workspace_name,
        _ => prompt,
    };
    let summary = summary.unwrap_or_else(|| {
        let parts = [(snap.notes.len(), "note", "notes"), (snap.tasks.len(), "task", "tasks"), (snap.orbs.len(), "automation", "automations"), (snap.skills.len(), "skill", "skills")];
        format!("From {}.", parts.map(|(n, one, many)| counted(n, one, many)).join(", "))
    });
    GenUiDocument {
        id: format!("genui_{}", uuid::Uuid::new_v4().simple()),
        prompt: prompt.into(),
        title: title.into(),
        summary,
        lens: lens.into(),
        generated_at: Utc::now().to_rfc3339(),
        planner: planner.into(),
        blocks,
    }
}

fn numbers(snap: &VaultSnapshot<'_>, open: &[&TaskItem]) -> Value {
    let today = snap.today;
    let late = open.iter().filter(|t| t.due.as_deref().and_then(due_date).is_some_and(|d| d < today)).count();
    let share = |n: Option<u8>| n.map_or_else(|| "None yet".to_string(), |n| format!("{n}%"));
    let tone = |bad: bool| if bad { "eclaircie" } else { "neutral" };
    json!({ "items": [
        { "label": "Notes", "value": snap.notes.len(), "meta": "", "tone": "neutral" },
        { "label": "Linked notes", "value": share(snap.health.link_density_pct), "meta": at_least(snap.unlinked.len(), "possible link", "possible links"), "tone": "neutral" },
        { "label": "Open tasks", "value": open.len(), "meta": format!("{late} overdue"), "tone": tone(late > 0) },
        { "label": "Tasks done", "value": share(snap.health.task_completion_pct), "meta": "", "tone": "neutral" },
        { "label": "Active automations", "value": snap.health.active_orbs, "meta": counted(snap.runs.len(), "run", "runs"), "tone": "neutral" },
    ] })
}

fn card(n: &NoteItem) -> Value {
    let excerpt: String = n.body.lines().find(|l| !l.trim().is_empty() && !l.trim().starts_with('#')).unwrap_or("").chars().take(160).collect();
    json!({
        "id": n.id,
        "title": n.title,
        "category": n.category,
        "department": n.department,
        "tags": n.tags,
        "wordCount": n.word_count,
        "links": n.outgoing_links.len(),
        "updated": n.updated,
        "excerpt": excerpt,
    })
}

fn coverage(notes: &[NoteItem], tasks: &[TaskItem]) -> Value {
    let mut groups: BTreeMap<String, [usize; 4]> = BTreeMap::new();
    for n in notes {
        let group = groups.entry(n.department.clone().unwrap_or_else(|| n.category.clone())).or_default();
        group[0] += 1;
        group[1] += n.outgoing_links.len();
        group[2] += n.word_count;
    }
    for (name, group) in &mut groups {
        group[3] = tasks.iter().filter(|t| t.tags.iter().any(|tag| tag.eq_ignore_ascii_case(name))).count();
    }
    let rows: Vec<Value> = groups.into_iter().map(|(name, [count, links, words, tasks])| json!({ "category": name, "notes": count, "links": links, "words": words, "tasks": tasks })).collect();
    json!({ "columns": ["Department or category", "Notes", "Links", "Words", "Tasks"], "rows": rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{build_knowledge_graph, compute_brain_health};
    use crate::vault::tests::{note, task};

    fn page(prompt: &str, notes: &[NoteItem], tasks: &[TaskItem], hits: &[SearchHit]) -> GenUiDocument {
        let graph = build_knowledge_graph(notes, tasks, &[], &[], &[]);
        let health = compute_brain_health(notes, tasks, &[], &[]);
        let snap = VaultSnapshot { workspace_name: "Mine", notes, tasks, orbs: &[], runs: &[], skills: &[], graph: &graph, unlinked: &[], health: &health, hits, today: chrono::Local::now().date_naive() };
        compile_genui(prompt, &snap, "vault", None)
    }

    #[test]
    fn numbers_are_the_vaults_own() {
        let notes = [note("a", "One", "[[Two]]"), note("b", "Two", "")];
        let tasks = [task("1", "todo", Some("2020-01-01")), task("2", "done", None)];
        let items = |doc: &GenUiDocument| doc.blocks[0].data["items"].as_array().unwrap().iter().map(|i| i["value"].clone()).collect::<Vec<_>>();
        assert_eq!(items(&page("", &notes, &tasks, &[])), [json!(2), json!("100%"), json!(1), json!("50%"), json!(0)]);
        assert_eq!(items(&page("", &[], &[], &[])), [json!(0), json!("None yet"), json!(0), json!("None yet"), json!(0)]);
    }

    #[test]
    fn a_topic_without_a_match_shows_nothing_else() {
        let doc = page("quarterly harbour", &[note("a", "One", "text")], &[task("1", "todo", None)], &[]);
        assert_eq!(doc.lens, "topic_deep_dive");
        assert_eq!(doc.blocks.iter().map(|b| b.component.as_str()).collect::<Vec<_>>(), ["kpi_strip", "callout"]);
        assert_eq!(doc.blocks[1].data["body"], "Nothing in this vault matches \"quarterly harbour\".");
    }

    #[test]
    fn a_count_that_was_cut_off_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let vault = crate::WorkspaceVault::open_or_init(dir.path(), "Mine").unwrap();
        vault.upsert_note(None, "Harbour plan", "x", None, None, vec![]).unwrap();
        for n in 0..70 {
            vault.upsert_note(None, &format!("Day {n}"), "We talked about the harbour plan.", None, None, vec![]).unwrap();
        }
        let shown = |prompt: &str| serde_json::to_string(&vault.generate_genui(prompt, "vault", None)).unwrap();
        assert!(shown("").contains("At least 60 possible links") && shown("").contains("At least 60 mentions"));
        assert!(shown("harbour plan").contains("The 12 best matches for"));
        let brief = vault.overview(false);
        assert!(brief.insights.insights.iter().any(|i| i.title == "At least 60 mentions could be links"));
        assert!(brief.health.recommendations.iter().any(|r| r.starts_with("At least 60 plain mentions")));
    }

    #[test]
    fn requests_choose_their_page() {
        for (prompt, lens) in [("", "executive_overview"), ("show orphans", "graph_and_links"), ("overdue tasks", "commitments"), ("my skills", "orbs_and_skills"), ("suborbital flights", "topic_deep_dive")] {
            assert_eq!(page(prompt, &[], &[], &[]).lens, lens, "{prompt}");
        }
    }
}

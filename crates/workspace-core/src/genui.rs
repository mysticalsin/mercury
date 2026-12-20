//! GenUI ViewPlan Compiler for Rain Local Brain.
//! Turns natural-language prompts (or saved YAML Views / LLM MCP calls) into rich,
//! verified, interactive GenUI dashboard specifications grounded 100% in real vault files.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::format::{NoteItem, OrbItem, OrbRunItem, SkillItem, TaskItem};
use crate::index::{BrainHealth, KnowledgeGraph, MentionRecord, SearchIndex};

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
    pub planner: String, // rust-local | ollama | anthropic | mcp-llm
    pub blocks: Vec<GenUiBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedView {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub prompt: String,
    pub lens: String,
    pub created: String,
}

pub struct VaultSnapshot<'a> {
    pub workspace_name: &'a str,
    pub notes: &'a [NoteItem],
    pub tasks: &'a [TaskItem],
    pub orbs: &'a [OrbItem],
    pub runs: &'a [OrbRunItem],
    pub skills: &'a [SkillItem],
    pub graph: &'a KnowledgeGraph,
    pub unlinked: &'a [MentionRecord],
    pub health: &'a BrainHealth,
    pub index: &'a SearchIndex,
}

/// Compiles a natural-language visualization request into an interactive GenUI document.
pub fn compile_genui(
    prompt: &str,
    snap: &VaultSnapshot<'_>,
    planner_label: &str,
    llm_summary: Option<String>,
) -> GenUiDocument {
    let trimmed = prompt.trim();
    let effective_prompt = if trimmed.is_empty() {
        "Visualize my entire Second Brain"
    } else {
        trimmed
    };
    let lower = effective_prompt.to_ascii_lowercase();

    let lens = if lower.contains("graph")
        || lower.contains("link")
        || lower.contains("mention")
        || lower.contains("orphan")
        || lower.contains("connect")
    {
        "graph_and_links"
    } else if lower.contains("task")
        || lower.contains("blocker")
        || lower.contains("commit")
        || lower.contains("focus")
        || lower.contains("urgent")
        || lower.contains("todo")
    {
        "commitments"
    } else if lower.contains("orb")
        || lower.contains("agent")
        || lower.contains("skill")
        || lower.contains("rainmaker")
        || lower.contains("automation")
    {
        "orbs_and_skills"
    } else if lower.contains("overview")
        || lower.contains("entire")
        || lower.contains("second brain")
        || lower.contains("executive")
        || lower.contains("summary")
        || lower.contains("visualize")
    {
        "executive_overview"
    } else {
        "topic_deep_dive"
    };

    let open_tasks: Vec<&TaskItem> = snap
        .tasks
        .iter()
        .filter(|t| t.status == "todo" || t.status == "in-progress")
        .collect();
    let high_tasks: Vec<&TaskItem> = open_tasks
        .iter()
        .copied()
        .filter(|t| t.priority == "urgent" || t.priority == "high")
        .collect();

    let mut blocks: Vec<GenUiBlock> = Vec::new();

    // 1. Always open with high-signal Rain KPI Strip grounded in real disk metrics
    blocks.push(GenUiBlock {
        id: "kpi-overview".into(),
        component: "kpi_strip".into(),
        title: "Reservoir Pulse".into(),
        subtitle: Some(format!("Live from {}", snap.workspace_name)),
        span: "full".into(),
        data: json!({
            "items": [
                { "label": "Brain Health", "value": format!("{}%", snap.health.score), "meta": snap.health.status, "tone": if snap.health.score >= 80 { "pousse" } else { "eclaircie" } },
                { "label": "Markdown Notes", "value": snap.notes.len(), "meta": format!("{}% linked", snap.health.link_density_pct), "tone": "neutral" },
                { "label": "Open Commitments", "value": open_tasks.len(), "meta": format!("{} high/urgent", high_tasks.len()), "tone": if high_tasks.is_empty() { "pousse" } else { "eclaircie" } },
                { "label": "Autonomous Orbs", "value": snap.health.active_orbs, "meta": format!("{} run receipts", snap.runs.len()), "tone": "neutral" },
                { "label": "Unlinked Mentions", "value": snap.unlinked.len(), "meta": "1-click link ready", "tone": if snap.unlinked.is_empty() { "pousse" } else { "eclaircie" } },
            ]
        }),
    });

    match lens {
        "topic_deep_dive" => {
            let hits = snap.index.search(effective_prompt, 12);
            let matched_note_ids: Vec<&str> = hits
                .iter()
                .filter(|h| h.kind == "note")
                .map(|h| h.id.as_str())
                .collect();

            let matched_notes: Vec<&NoteItem> = if matched_note_ids.is_empty() {
                snap.notes.iter().take(6).collect()
            } else {
                snap.notes
                    .iter()
                    .filter(|n| matched_note_ids.contains(&n.id.as_str()))
                    .collect()
            };

            let matched_tasks: Vec<&TaskItem> = snap
                .tasks
                .iter()
                .filter(|t| {
                    let hay = format!("{} {}", t.title, t.body).to_ascii_lowercase();
                    effective_prompt
                        .split_whitespace()
                        .filter(|w| w.len() >= 3)
                        .any(|w| hay.contains(&w.to_ascii_lowercase()))
                })
                .collect();

            blocks.push(GenUiBlock {
                id: "topic-callout".into(),
                component: "callout".into(),
                title: format!("Synthesis: {effective_prompt}"),
                subtitle: Some(format!("{} matching vault record(s)", hits.len())),
                span: "full".into(),
                data: json!({
                    "body": llm_summary.clone().unwrap_or_else(|| {
                        if hits.is_empty() {
                            format!("No exact keyword hits for \"{effective_prompt}\" yet. Showing your full local graph and top notes so you can connect or capture new knowledge.")
                        } else {
                            format!("Found {} matching record(s) across local Markdown files, tasks, and Rainmaker skills for \"{}\". Click any card or graph node below to inspect or link directly.", hits.len(), effective_prompt)
                        }
                    }),
                    "recommendations": snap.health.recommendations,
                }),
            });

            blocks.push(GenUiBlock {
                id: "topic-graph".into(),
                component: "force_graph".into(),
                title: "Focused Knowledge Constellation".into(),
                subtitle: Some(format!("{} nodes · {} edges", snap.graph.nodes.len(), snap.graph.edges.len())),
                span: "half".into(),
                data: json!({
                    "nodes": snap.graph.nodes,
                    "edges": snap.graph.edges,
                    "highlightIds": matched_note_ids.iter().map(|id| format!("note:{id}")).collect::<Vec<_>>(),
                }),
            });

            blocks.push(GenUiBlock {
                id: "topic-notes".into(),
                component: "note_grid".into(),
                title: "Matching Knowledge Notes".into(),
                subtitle: Some(format!("{} note(s)", matched_notes.len())),
                span: "half".into(),
                data: json!({
                    "notes": matched_notes.iter().map(|n| json!({
                        "id": n.id,
                        "title": n.title,
                        "category": n.category,
                        "department": n.department,
                        "tags": n.tags,
                        "wordCount": n.word_count,
                        "links": n.outgoing_links.len(),
                        "updated": n.updated,
                        "excerpt": n.body.lines().find(|l| !l.trim().is_empty() && !l.trim().starts_with('#')).unwrap_or("").chars().take(160).collect::<String>(),
                    })).collect::<Vec<_>>()
                }),
            });

            if !matched_tasks.is_empty() {
                blocks.push(GenUiBlock {
                    id: "topic-tasks".into(),
                    component: "task_board".into(),
                    title: "Related Commitments".into(),
                    subtitle: Some(format!("{} task(s)", matched_tasks.len())),
                    span: "full".into(),
                    data: json!({ "tasks": matched_tasks }),
                });
            }
        }
        "graph_and_links" => {
            blocks.push(GenUiBlock {
                id: "full-graph".into(),
                component: "force_graph".into(),
                title: "Live Second Brain Knowledge Graph".into(),
                subtitle: Some(format!(
                    "{} nodes · {} links · Rust layout {:.2} ms",
                    snap.graph.nodes.len(),
                    snap.graph.edges.len(),
                    snap.graph.layout_ms
                )),
                span: "full".into(),
                data: json!({
                    "nodes": snap.graph.nodes,
                    "edges": snap.graph.edges,
                    "highlightIds": [],
                }),
            });
            blocks.push(GenUiBlock {
                id: "mentions-action".into(),
                component: "mention_actions".into(),
                title: "Unlinked Mentions Queue (1-Click Link)".into(),
                subtitle: Some("Plain-text prose references detected by Rust scanner".into()),
                span: "half".into(),
                data: json!({ "mentions": snap.unlinked }),
            });
            blocks.push(GenUiBlock {
                id: "health-radar".into(),
                component: "health_radar".into(),
                title: "Graph & Memory Health".into(),
                subtitle: Some("4-axis local vault diagnostics".into()),
                span: "half".into(),
                data: json!(snap.health),
            });
        }
        "commitments" => {
            blocks.push(GenUiBlock {
                id: "tasks-kanban".into(),
                component: "task_board".into(),
                title: "Unified Human + Orb Commitments".into(),
                subtitle: Some("Click status pills to cycle directly on disk".into()),
                span: "full".into(),
                data: json!({ "tasks": snap.tasks }),
            });
            blocks.push(GenUiBlock {
                id: "orb-telemetry".into(),
                component: "orb_stream".into(),
                title: "Autonomous Orbs Tracking These Commitments".into(),
                subtitle: Some(format!("{} active orb(s)", snap.health.active_orbs)),
                span: "half".into(),
                data: json!({ "orbs": snap.orbs, "runs": snap.runs }),
            });
            blocks.push(GenUiBlock {
                id: "health-commit".into(),
                component: "health_radar".into(),
                title: "Execution Readiness".into(),
                subtitle: Some("Open risk & completion posture".into()),
                span: "half".into(),
                data: json!(snap.health),
            });
        }
        "orbs_and_skills" => {
            blocks.push(GenUiBlock {
                id: "orb-stream".into(),
                component: "orb_stream".into(),
                title: "Autonomous Local Orbs & Receipts".into(),
                subtitle: Some("YAML+Markdown agents with explicit tool allowlists".into()),
                span: "half".into(),
                data: json!({ "orbs": snap.orbs, "runs": snap.runs }),
            });
            blocks.push(GenUiBlock {
                id: "skill-cards".into(),
                component: "skill_cards".into(),
                title: "Rainmaker Skills Reservoir".into(),
                subtitle: Some("Portable SKILL.md playbooks ready for Claude & any LLM".into()),
                span: "half".into(),
                data: json!({ "skills": snap.skills }),
            });
            blocks.push(GenUiBlock {
                id: "dept-matrix".into(),
                component: "matrix_table".into(),
                title: "Knowledge Coverage by Category".into(),
                subtitle: Some("Live inventory across notes, skills, and commitments".into()),
                span: "full".into(),
                data: build_category_matrix(snap.notes, snap.tasks),
            });
        }
        _ => {
            // Executive Overview: the ultimate flagship GenUI view of the user's entire Second Brain
            blocks.push(GenUiBlock {
                id: "exec-graph".into(),
                component: "force_graph".into(),
                title: "Second Brain Constellation".into(),
                subtitle: Some(format!(
                    "{} nodes · {} links · Rust layout {:.2} ms",
                    snap.graph.nodes.len(),
                    snap.graph.edges.len(),
                    snap.graph.layout_ms
                )),
                span: "half".into(),
                data: json!({
                    "nodes": snap.graph.nodes,
                    "edges": snap.graph.edges,
                    "highlightIds": [],
                }),
            });
            blocks.push(GenUiBlock {
                id: "exec-health".into(),
                component: "health_radar".into(),
                title: "Brain Health & Next Best Actions".into(),
                subtitle: Some("Real-time diagnostics from your local vault".into()),
                span: "half".into(),
                data: json!(snap.health),
            });
            blocks.push(GenUiBlock {
                id: "exec-tasks".into(),
                component: "task_board".into(),
                title: "Active Commitments & Priorities".into(),
                subtitle: Some(format!("{} open across humans and Orbs", open_tasks.len())),
                span: "half".into(),
                data: json!({ "tasks": snap.tasks }),
            });
            blocks.push(GenUiBlock {
                id: "exec-mentions".into(),
                component: "mention_actions".into(),
                title: "Unlinked Knowledge Bridges".into(),
                subtitle: Some("Turn plain prose into live [[wikilinks]] in 1 click".into()),
                span: "half".into(),
                data: json!({ "mentions": snap.unlinked }),
            });
            blocks.push(GenUiBlock {
                id: "exec-orbs".into(),
                component: "orb_stream".into(),
                title: "Autonomous Orbs & Recent Runs".into(),
                subtitle: Some("Local-first background specialists".into()),
                span: "half".into(),
                data: json!({ "orbs": snap.orbs, "runs": snap.runs }),
            });
            blocks.push(GenUiBlock {
                id: "exec-skills".into(),
                component: "skill_cards".into(),
                title: "Rainmaker Skills Ready for Any LLM".into(),
                subtitle: Some("Exposed over MCP to Claude, Cursor, Ollama & LM Studio".into()),
                span: "half".into(),
                data: json!({ "skills": snap.skills }),
            });
        }
    }

    let title = match lens {
        "graph_and_links" => "Knowledge Graph & Unlinked Bridges".into(),
        "commitments" => "Commitments, Priorities & Blockers".into(),
        "orbs_and_skills" => "Autonomous Orbs & Rainmaker Skills".into(),
        "executive_overview" => format!("{} · Live Second Brain Canvas", snap.workspace_name),
        _ => format!("GenUI View · {effective_prompt}"),
    };

    let summary = llm_summary.unwrap_or_else(|| {
        format!(
            "Synthesized {} interactive GenUI widgets from {} notes, {} tasks, {} Orbs, and {} skills on disk.",
            blocks.len(),
            snap.notes.len(),
            snap.tasks.len(),
            snap.orbs.len(),
            snap.skills.len()
        )
    });

    GenUiDocument {
        id: format!("genui_{}", uuid::Uuid::new_v4().simple()),
        prompt: effective_prompt.to_string(),
        title,
        summary,
        lens: lens.to_string(),
        generated_at: Utc::now().to_rfc3339(),
        planner: planner_label.to_string(),
        blocks,
    }
}

fn build_category_matrix(notes: &[NoteItem], tasks: &[TaskItem]) -> Value {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for n in notes {
        let key = n.department.clone().unwrap_or_else(|| n.category.clone());
        let entry = map.entry(key).or_insert((0, 0, 0));
        entry.0 += 1;
        entry.1 += n.outgoing_links.len();
        entry.2 += n.word_count;
    }
    let rows: Vec<Value> = map
        .into_iter()
        .map(|(cat, (count, links, words))| {
            let related_tasks = tasks
                .iter()
                .filter(|t| {
                    t.tags.iter().any(|tg| tg.eq_ignore_ascii_case(&cat))
                        || t.source
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&cat.to_ascii_lowercase())
                })
                .count();
            json!({
                "category": cat,
                "notes": count,
                "links": links,
                "words": words,
                "tasks": related_tasks
            })
        })
        .collect();
    json!({
        "columns": ["Domain / Category", "Notes", "Links", "Words", "Linked Tasks"],
        "rows": rows
    })
}

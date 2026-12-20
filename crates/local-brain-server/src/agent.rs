//! Halos Pro Persistent Personal Agent Harness ("Ask your Mind").
//! Grounded in the user's entire local Mind (Apple Notes, iMessage, Reminders, Things,
//! Obsidian, WhatsApp, Podcasts, Local Folders, Meetings, Tasks, Skills), optionally
//! federated with authorized Rain Enterprise Department Brains via the Cloudflare Edge Bridge.
//! Strictly enforces `PrivacySettings.model_mode` so cloud LLMs are NEVER called in
//! `on_device_only` mode.

use std::fs;
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use workspace_core::WorkspaceVault;

use crate::enterprise::query_enterprise_memory;
use crate::llm::{LlmConfig, maybe_synthesize_summary};
use crate::privacy::load_privacy_settings;

const CHATS_DIR: &str = ".rain/chats";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCitation {
    pub index: usize,
    pub kind: String, // note | meeting | task | skill | enterprise
    pub id: String,
    pub title: String,
    pub source: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolTrace {
    pub tool: String,
    pub summary: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub role: String, // user | assistant
    pub text: String,
    pub created_at: String,
    #[serde(default)]
    pub planner: Option<String>,
    #[serde(default)]
    pub citations: Vec<AgentCitation>,
    #[serde(default)]
    pub tool_calls: Vec<AgentToolTrace>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatThread {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskMindRequest {
    pub prompt: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub include_enterprise: bool,
}

pub fn list_threads(vault_root: &Path) -> Vec<ChatThread> {
    let dir = vault_root.join(CHATS_DIR);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if let Ok(bytes) = fs::read(&p)
            && let Ok(t) = serde_json::from_slice::<ChatThread>(&bytes)
        {
            out.push(t);
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out
}

fn save_thread(vault_root: &Path, thread: &ChatThread) -> Result<(), String> {
    let dir = vault_root.join(CHATS_DIR);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join(format!("{}.json", thread.id));
    fs::write(&p, serde_json::to_vec_pretty(thread).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

pub fn delete_thread(vault_root: &Path, id: &str) -> Result<bool, String> {
    if id.contains('/') || id.contains('\\') || id.contains("..") {
        return Err("Invalid thread id".into());
    }
    let p = vault_root.join(CHATS_DIR).join(format!("{id}.json"));
    if p.exists() {
        fs::remove_file(p).map_err(|e| e.to_string())?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub async fn ask_mind(
    vault: &WorkspaceVault,
    llm_cfg: &LlmConfig,
    req: AskMindRequest,
) -> Result<(ChatThread, ChatMessage), String> {
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err("Prompt cannot be empty.".into());
    }

    let now = Utc::now().to_rfc3339();
    let mut thread = req
        .thread_id
        .as_deref()
        .and_then(|tid| list_threads(vault.root()).into_iter().find(|t| t.id == tid))
        .unwrap_or_else(|| ChatThread {
            id: format!("chat_{}", &Uuid::new_v4().simple().to_string()[..8]),
            title: prompt.chars().take(54).collect(),
            updated_at: now.clone(),
            messages: Vec::new(),
        });

    thread.messages.push(ChatMessage {
        id: format!("msg_{}", &Uuid::new_v4().simple().to_string()[..8]),
        role: "user".into(),
        text: prompt.to_string(),
        created_at: now.clone(),
        planner: None,
        citations: Vec::new(),
        tool_calls: Vec::new(),
    });

    let mut tool_calls = Vec::new();
    let mut citations = Vec::new();
    let mut answer_blocks = Vec::new();
    let lower = prompt.to_ascii_lowercase();

    // Tool 1: Live reminder / task capture ("Remind me ...")
    if lower.starts_with("remind me") || lower.starts_with("add task") || lower.starts_with("create task") {
        let task_title = prompt
            .split_once("remind me")
            .or_else(|| prompt.split_once("Remind me"))
            .or_else(|| prompt.split_once("add task"))
            .or_else(|| prompt.split_once("create task"))
            .map(|(_, rest)| rest.trim().trim_start_matches("to ").trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(prompt);
        match vault.upsert_task(
            None,
            task_title,
            &format!("Created from Ask your Mind: {prompt}"),
            "todo",
            "high",
            None,
            None,
            Some("Ask your Mind".into()),
            None,
            vec!["reminder".into(), "mind-agent".into()],
        ) {
            Ok(task) => {
                tool_calls.push(AgentToolTrace {
                    tool: "create_reminder_task".into(),
                    summary: format!("Created local task '{}' ({})", task.title, task.id),
                    ok: true,
                });
                citations.push(AgentCitation {
                    index: citations.len() + 1,
                    kind: "task".into(),
                    id: task.id.clone(),
                    title: task.title.clone(),
                    source: "Tasks".into(),
                    excerpt: format!("High-priority task saved to {}", task.path),
                });
                answer_blocks.push(format!(
                    "Done. Saved a reminder task in your local Mind: **{}** [{}].",
                    task.title,
                    citations.len()
                ));
            }
            Err(e) => {
                tool_calls.push(AgentToolTrace {
                    tool: "create_reminder_task".into(),
                    summary: e.to_string(),
                    ok: false,
                });
            }
        }
    }

    // Tool 2: Search entire Local Mind via embedded SQLite FTS5
    let hits = vault.search(prompt, 8);
    tool_calls.push(AgentToolTrace {
        tool: "search_local_mind".into(),
        summary: format!("SQLite FTS5 returned {} grounded match(es)", hits.len()),
        ok: true,
    });
    for h in hits.iter().take(5) {
        if citations.iter().any(|c| c.kind == h.kind && c.id == h.id) {
            continue;
        }
        citations.push(AgentCitation {
            index: citations.len() + 1,
            kind: h.kind.clone(),
            id: h.id.clone(),
            title: h.title.clone(),
            source: h.path.clone(),
            excerpt: h.snippet.clone(),
        });
    }

    // Tool 3: Check open tasks / deadlines if user asks about schedule, due, or tasks
    if lower.contains("due")
        || lower.contains("week")
        || lower.contains("today")
        || lower.contains("deadline")
        || lower.contains("task")
        || lower.contains("left")
    {
        let open_tasks: Vec<_> = vault
            .load_tasks()
            .into_iter()
            .filter(|t| t.status != "done" && t.status != "cancelled")
            .take(5)
            .collect();
        tool_calls.push(AgentToolTrace {
            tool: "list_upcoming_tasks".into(),
            summary: format!("Found {} open task(s)", open_tasks.len()),
            ok: true,
        });
        if !open_tasks.is_empty() {
            let mut lines = vec!["Open priorities in your Mind:".to_string()];
            for t in open_tasks {
                let idx = citations.len() + 1;
                citations.push(AgentCitation {
                    index: idx,
                    kind: "task".into(),
                    id: t.id.clone(),
                    title: t.title.clone(),
                    source: t.path.clone(),
                    excerpt: format!(
                        "Priority: {} | Status: {}{}",
                        t.priority,
                        t.status,
                        t.due.as_deref().map(|d| format!(" | Due: {d}")).unwrap_or_default()
                    ),
                });
                lines.push(format!("- **{}** ({}) [{idx}]", t.title, t.priority));
            }
            answer_blocks.push(lines.join("\n"));
        }
    }

    // Tool 4: Optional Federated Rain Enterprise Recall (strictly authorized department brains)
    if req.include_enterprise {
        match query_enterprise_memory(vault.root(), prompt).await {
            Ok(ent_hits) => {
                tool_calls.push(AgentToolTrace {
                    tool: "query_enterprise_brains".into(),
                    summary: format!(
                        "Federated recall across authorized Enterprise brains returned {} result(s)",
                        ent_hits.len()
                    ),
                    ok: true,
                });
                if !ent_hits.is_empty() {
                    let mut ent_lines = vec!["From your authorized Enterprise Department Brains:".to_string()];
                    for item in ent_hits.into_iter().take(4) {
                        let idx = citations.len() + 1;
                        citations.push(AgentCitation {
                            index: idx,
                            kind: "enterprise".into(),
                            id: item.unit_id,
                            title: item.brain_name.clone(),
                            source: format!("Enterprise / {}", item.brain_name),
                            excerpt: item.text.chars().take(180).collect(),
                        });
                        ent_lines.push(format!(
                            "- **{}**: {} [{idx}]",
                            item.brain_name,
                            item.text.chars().take(160).collect::<String>()
                        ));
                    }
                    answer_blocks.push(ent_lines.join("\n"));
                }
            }
            Err(err) => {
                tool_calls.push(AgentToolTrace {
                    tool: "query_enterprise_brains".into(),
                    summary: err,
                    ok: false,
                });
            }
        }
    }

    // Enforce Halos Privacy Model Switch: refuse cloud models when model_mode == "on_device_only"
    let privacy = load_privacy_settings(vault.root());
    let effective_llm = if privacy.model_mode == "on_device_only"
        && matches!(llm_cfg.provider.as_deref(), Some("anthropic") | Some("custom"))
    {
        tool_calls.push(AgentToolTrace {
            tool: "privacy_guard".into(),
            summary: "On-device only mode enforced: blocked cloud model call, stayed local".into(),
            ok: true,
        });
        LlmConfig {
            provider: Some("rust-local".into()),
            ..Default::default()
        }
    } else {
        llm_cfg.clone()
    };

    let context_brief = citations
        .iter()
        .map(|c| format!("[{}] ({}) {}: {}", c.index, c.source, c.title, c.excerpt))
        .collect::<Vec<_>>()
        .join("\n");

    let (planner, llm_text) = if !citations.is_empty() {
        maybe_synthesize_summary(prompt, &context_brief, &effective_llm).await
    } else {
        ("rust-local".into(), None)
    };

    if let Some(synth) = llm_text {
        answer_blocks.insert(0, synth);
    } else if answer_blocks.is_empty() {
        if citations.is_empty() {
            answer_blocks.push(format!(
                "No direct matches found in your local Mind for \"{}\". Try syncing Apple Notes, Obsidian, or Local Folders from Connections, or toggle Enterprise Brains on.",
                prompt
            ));
        } else {
            let mut summary_lines = vec![format!(
                "Grounded answer from {} source(s) in your Mind:",
                citations.len()
            )];
            for c in citations.iter().take(4) {
                summary_lines.push(format!("- **{}** ({}): {} [{}]", c.title, c.source, c.excerpt, c.index));
            }
            answer_blocks.push(summary_lines.join("\n"));
        }
    }

    let reply = ChatMessage {
        id: format!("msg_{}", &Uuid::new_v4().simple().to_string()[..8]),
        role: "assistant".into(),
        text: answer_blocks.join("\n\n"),
        created_at: Utc::now().to_rfc3339(),
        planner: Some(planner),
        citations,
        tool_calls,
    };

    thread.updated_at = reply.created_at.clone();
    thread.messages.push(reply.clone());
    save_thread(vault.root(), &thread)?;

    Ok((thread, reply))
}

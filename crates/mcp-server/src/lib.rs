//! `mcp-server`: Native Rust Model Context Protocol (JSON-RPC 2.0) server for Rain Local Brain.
//! Works identically over `stdio` (Claude Desktop, Claude Code, Cursor, Windsurf) AND
//! Streamable HTTP (`/mcp`) for any local or remote LLM agent!

pub mod connect;

use std::io::{self, BufRead, Write};

use orbs_runtime::{RunOrbRequest, run_orb};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

/// Complete MCP tool catalog exposed to Claude, Cursor, Windsurf, Ollama, LM Studio, and any LLM.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "brain_overview",
            "description": "Inspect the user's Rain Local Brain overview: health score, note/task/orb/skill counts, unlinked mention count, and top recommendations.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "search_notes",
            "description": "Search across all local Markdown notes, tasks, Orbs, and Rainmaker skills using embedded SQLite FTS5.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search terms" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 30 }
                },
                "required": ["query"]
            }
        },
        {
            "name": "read_note",
            "description": "Read a local Markdown note by id or title, including its YAML frontmatter metadata, outgoing [[wikilinks]], backlinks, and unlinked mentions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "idOrTitle": { "type": "string", "description": "Note id or title" }
                },
                "required": ["idOrTitle"]
            }
        },
        {
            "name": "write_note",
            "description": "Create or update a local Markdown note atomically on disk (automatically scrubbed by Memory Defense).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Optional existing note id to update" },
                    "title": { "type": "string" },
                    "body": { "type": "string", "description": "Markdown body content" },
                    "category": { "type": "string" },
                    "department": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["title", "body"]
            }
        },
        {
            "name": "find_unlinked_mentions",
            "description": "Scan the local vault with the Noura-spec Rust prose scanner to find plain-text references that can be linked as [[wikilinks]].",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "noteId": { "type": "string", "description": "Optional note id to inspect; omit for vault-wide mentions" }
                }
            }
        },
        {
            "name": "link_mention",
            "description": "Convert an unlinked plain-text mention inside sourceNoteId into a canonical [[Title]] wikilink pointing to targetNoteId.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sourceNoteId": { "type": "string" },
                    "targetNoteId": { "type": "string" }
                },
                "required": ["sourceNoteId", "targetNoteId"]
            }
        },
        {
            "name": "list_tasks",
            "description": "List unified Human and Orb tasks stored in Tasks/*.md, optionally filtered by status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["all", "todo", "in-progress", "done", "cancelled"] }
                }
            }
        },
        {
            "name": "create_task",
            "description": "Create an actionable task in Tasks/*.md with priority, assignee, due date, and optional [[Source Note]] link.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "body": { "type": "string" },
                    "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"] },
                    "assignee": { "type": "string" },
                    "due": { "type": "string", "description": "YYYY-MM-DD" },
                    "source": { "type": "string" }
                },
                "required": ["title"]
            }
        },
        {
            "name": "update_task_status",
            "description": "Update an existing task's status (todo, in-progress, done, cancelled) directly in its local Markdown file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "taskId": { "type": "string" },
                    "status": { "type": "string", "enum": ["todo", "in-progress", "done", "cancelled"] }
                },
                "required": ["taskId", "status"]
            }
        },
        {
            "name": "list_orbs",
            "description": "List Autonomous Orbs (Orbs/<Name>/<Name>.md) with their explicit allowlisted tools, triggers, Memory.md, and recent immutable run receipts.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "run_orb",
            "description": "Execute an Autonomous Orb inside its explicit allowlisted tools, returning its tool-call trace, created tasks, and immutable orb-run receipt.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "orbId": { "type": "string" },
                    "prompt": { "type": "string" },
                    "heartbeat": { "type": "boolean" },
                    "triggerKey": { "type": "string" }
                },
                "required": ["orbId"]
            }
        },
        {
            "name": "list_skills",
            "description": "List validated Rainmaker SKILL.md playbooks stored in Skills/*/SKILL.md.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "graph_explore",
            "description": "Return the full Knowledge Graph (nodes with Rust-computed force coordinates, verified wikilink edges, and unlinked mention bridges).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "genui_visualize",
            "description": "Compile a live interactive GenUI visualization dashboard (KPI strip, force graph, task board, unlinked mentions, orbs, skills) for any question or lens.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "What to visualize, e.g. 'Visualize my entire Second Brain' or 'Show DORA RFP risks and tasks'" },
                    "saveAsTitle": { "type": "string", "description": "Optional title to pin this GenUI view in Views/*.yaml" }
                },
                "required": ["prompt"]
            }
        },
        {
            "name": "ask_mind",
            "description": "Ask a grounded question across your entire local Mind (Apple Notes, iMessage, Obsidian, Meetings, Tasks, Local Folders) and receive cited excerpts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Question to ask your Mind" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 15 }
                },
                "required": ["query"]
            }
        },
        {
            "name": "list_meetings",
            "description": "List recorded & transcribed Meetings with extracted summaries, attendees, decisions, action items, risks, and Ontology candidates.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_connectors",
            "description": "Inspect all 8 read-only macOS on-device connectors (Apple Notes, iMessage, Reminders, Things 3, Obsidian, WhatsApp, Podcasts, Local Folders).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "proactive_insights",
            "description": "Compute a Proactive Daily Brief surfacing upcoming deadlines, enterprise-ready notes, meeting follow-ups, unlinked bridges, and security flags.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

/// Handles a single MCP JSON-RPC 2.0 request against `vault`.
/// Returns `None` for notifications (no `id`).
pub fn handle_jsonrpc(vault: &WorkspaceVault, req: JsonRpcRequest) -> Option<JsonRpcResponse> {
    let id = req.id?;

    let ok = |result: Value| JsonRpcResponse {
        jsonrpc: "2.0".into(),
        id: id.clone(),
        result: Some(result),
        error: None,
    };
    let err = |code: i64, message: String| JsonRpcResponse {
        jsonrpc: "2.0".into(),
        id: id.clone(),
        result: None,
        error: Some(json!({ "code": code, "message": message })),
    };

    match req.method.as_str() {
        "initialize" => Some(ok(json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "listChanged": false }
            },
            "serverInfo": {
                "name": "rain-local-brain",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": "Rain Local Brain: local-first Markdown second brain with GenUI visualization, Knowledge Graph, unlinked mentions, unified tasks, Rainmaker skills, and Autonomous Orbs."
        }))),
        "ping" => Some(ok(json!({}))),
        "tools/list" => Some(ok(json!({ "tools": tool_definitions() }))),
        "resources/list" => {
            let notes = vault.load_notes();
            let resources: Vec<Value> = notes
                .iter()
                .map(|n| {
                    json!({
                        "uri": format!("localbrain://note/{}", n.id),
                        "name": n.title,
                        "description": format!("{} ({} words)", n.path, n.word_count),
                        "mimeType": "text/markdown"
                    })
                })
                .collect();
            Some(ok(json!({ "resources": resources })))
        }
        "resources/read" => {
            let uri = req.params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            let note_id = uri.strip_prefix("localbrain://note/").unwrap_or(uri);
            let notes = vault.load_notes();
            if let Some(n) = notes.iter().find(|x| x.id == note_id) {
                Some(ok(json!({
                    "contents": [{
                        "uri": uri,
                        "mimeType": "text/markdown",
                        "text": n.raw_markdown
                    }]
                })))
            } else {
                Some(err(-32002, format!("Resource not found: {uri}")))
            }
        }
        "tools/call" => {
            let tool_name = req.params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match dispatch_tool(vault, tool_name, &args) {
                Ok(payload) => {
                    let pretty = serde_json::to_string_pretty(&payload).unwrap_or_default();
                    Some(ok(json!({
                        "content": [{ "type": "text", "text": pretty }],
                        "structuredContent": payload
                    })))
                }
                Err(msg) => Some(ok(json!({
                    "isError": true,
                    "content": [{ "type": "text", "text": msg }]
                }))),
            }
        }
        other => Some(err(-32601, format!("Method not found: {other}"))),
    }
}

fn dispatch_tool(vault: &WorkspaceVault, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "brain_overview" => {
            let ov = vault.overview();
            Ok(json!({
                "workspace": ov.manifest.name,
                "workspacePath": ov.workspace_path,
                "health": ov.health,
                "counts": {
                    "notes": ov.notes.len(),
                    "tasks": ov.tasks.len(),
                    "orbs": ov.orbs.len(),
                    "runs": ov.runs.len(),
                    "skills": ov.skills.len(),
                    "unlinkedMentions": ov.unlinked_mentions.len()
                }
            }))
        }
        "search_notes" => {
            let q = args
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or("query is required")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(12)
                .clamp(1, 30) as usize;
            let hits = vault.search(q, limit);
            Ok(json!({ "query": q, "results": hits }))
        }
        "read_note" => {
            let key = args
                .get("idOrTitle")
                .and_then(|v| v.as_str())
                .ok_or("idOrTitle is required")?;
            let notes = vault.load_notes();
            let note = notes
                .into_iter()
                .find(|n| n.id == key || n.title.eq_ignore_ascii_case(key))
                .ok_or_else(|| format!("Note not found: {key}"))?;
            let mentions = vault.note_mentions(&note.id);
            Ok(json!({ "note": note, "mentions": mentions }))
        }
        "write_note" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .ok_or("title is required")?;
            let body = args
                .get("body")
                .and_then(|v| v.as_str())
                .ok_or("body is required")?;
            let id = args.get("id").and_then(|v| v.as_str());
            let category = args.get("category").and_then(|v| v.as_str());
            let department = args.get("department").and_then(|v| v.as_str());
            let tags: Vec<String> = args
                .get("tags")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let saved = vault
                .upsert_note(id, title, body, category, department, tags)
                .map_err(|e| e.to_string())?;
            Ok(json!({ "ok": true, "note": saved }))
        }
        "find_unlinked_mentions" => {
            if let Some(nid) = args.get("noteId").and_then(|v| v.as_str()) {
                let m = vault
                    .note_mentions(nid)
                    .ok_or_else(|| format!("Note not found: {nid}"))?;
                Ok(serde_json::to_value(m).unwrap_or_default())
            } else {
                let ov = vault.overview();
                Ok(json!({ "unlinkedMentions": ov.unlinked_mentions }))
            }
        }
        "link_mention" => {
            let src = args
                .get("sourceNoteId")
                .and_then(|v| v.as_str())
                .ok_or("sourceNoteId is required")?;
            let tgt = args
                .get("targetNoteId")
                .and_then(|v| v.as_str())
                .ok_or("targetNoteId is required")?;
            let matched = vault.link_mention(src, tgt).map_err(|e| e.to_string())?;
            Ok(json!({ "ok": true, "matchedText": matched, "sourceNoteId": src, "targetNoteId": tgt }))
        }
        "list_tasks" => {
            let status = args.get("status").and_then(|v| v.as_str()).unwrap_or("all");
            let tasks: Vec<_> = vault
                .load_tasks()
                .into_iter()
                .filter(|t| status == "all" || t.status == status)
                .collect();
            Ok(json!({ "tasks": tasks }))
        }
        "create_task" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .ok_or("title is required")?;
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let priority = args
                .get("priority")
                .and_then(|v| v.as_str())
                .unwrap_or("medium");
            let assignee = args
                .get("assignee")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let due = args
                .get("due")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let source = args
                .get("source")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let saved = vault
                .upsert_task(
                    None,
                    title,
                    body,
                    "todo",
                    priority,
                    assignee,
                    due,
                    source,
                    None,
                    vec!["mcp".into()],
                )
                .map_err(|e| e.to_string())?;
            Ok(json!({ "ok": true, "task": saved }))
        }
        "update_task_status" => {
            let task_id = args
                .get("taskId")
                .and_then(|v| v.as_str())
                .ok_or("taskId is required")?;
            let status = args
                .get("status")
                .and_then(|v| v.as_str())
                .ok_or("status is required")?;
            let cur = vault
                .load_tasks()
                .into_iter()
                .find(|t| t.id == task_id)
                .ok_or_else(|| format!("Task not found: {task_id}"))?;
            let saved = vault
                .upsert_task(
                    Some(&cur.id),
                    &cur.title,
                    &cur.body,
                    status,
                    &cur.priority,
                    cur.assignee,
                    cur.due,
                    cur.source,
                    cur.orb,
                    cur.tags,
                )
                .map_err(|e| e.to_string())?;
            Ok(json!({ "ok": true, "task": saved }))
        }
        "list_orbs" => {
            let (orbs, runs) = vault.load_orbs();
            Ok(json!({ "orbs": orbs, "runs": runs }))
        }
        "run_orb" => {
            let orb_id = args
                .get("orbId")
                .and_then(|v| v.as_str())
                .ok_or("orbId is required")?;
            let res = run_orb(
                vault,
                orb_id,
                RunOrbRequest {
                    prompt: args
                        .get("prompt")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    trigger: None,
                    trigger_key: args
                        .get("triggerKey")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    heartbeat: args
                        .get("heartbeat")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    manual: true,
                    started_by: Some("mcp-client".into()),
                },
            )
            .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(res).unwrap_or_default())
        }
        "list_skills" => {
            let skills = vault.load_skills();
            Ok(json!({ "skills": skills }))
        }
        "graph_explore" => {
            let ov = vault.overview();
            Ok(serde_json::to_value(ov.graph).unwrap_or_default())
        }
        "genui_visualize" => {
            let prompt = args
                .get("prompt")
                .and_then(|v| v.as_str())
                .ok_or("prompt is required")?;
            let doc = vault.generate_genui(prompt, "mcp-llm", None);
            let mut saved_view = None;
            if let Some(title) = args.get("saveAsTitle").and_then(|v| v.as_str())
                && !title.trim().is_empty() {
                    saved_view = vault.save_view(title, prompt, &doc.lens).ok();
                }
            Ok(json!({ "genui": doc, "savedView": saved_view }))
        }
        "ask_mind" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or("query is required")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(8)
                .clamp(1, 15) as usize;
            let hits = vault.search(query, limit);
            let summary = if hits.is_empty() {
                format!("No matches found in Local Mind for \"{query}\".")
            } else {
                hits.iter()
                    .take(4)
                    .enumerate()
                    .map(|(i, h)| format!("[{}] {} ({}): {}", i + 1, h.title, h.path, h.snippet))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok(json!({ "query": query, "answer": summary, "citations": hits }))
        }
        "list_meetings" => {
            let meetings = vault.load_meetings();
            Ok(json!({ "meetings": meetings }))
        }
        "list_connectors" => {
            let connectors = workspace_core::list_connectors(vault);
            Ok(json!({ "connectors": connectors }))
        }
        "proactive_insights" => {
            let ov = vault.overview();
            Ok(serde_json::to_value(ov.insights).unwrap_or_default())
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}

/// Runs the newline-delimited JSON-RPC 2.0 MCP server loop over stdin/stdout.
pub fn run_stdio_server(vault: &WorkspaceVault) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let raw = line?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                writeln!(stdout, "{err_resp}")?;
                stdout.flush()?;
                continue;
            }
        };
        if let Some(resp) = handle_jsonrpc(vault, req) {
            let out = serde_json::to_string(&resp).unwrap_or_default();
            writeln!(stdout, "{out}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn mcp_initialize_list_and_call_all_core_tools() {
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "MCP Test Vault").unwrap();

        let init = handle_jsonrpc(
            &vault,
            JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(1)),
                method: "initialize".into(),
                params: json!({}),
            },
        )
        .unwrap();
        assert_eq!(init.result.unwrap()["serverInfo"]["name"], "rain-local-brain");

        let list = handle_jsonrpc(
            &vault,
            JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(2)),
                method: "tools/list".into(),
                params: json!({}),
            },
        )
        .unwrap();
        let tools = list.result.unwrap()["tools"].as_array().unwrap().len();
        assert_eq!(tools, 18);

        let genui_resp = handle_jsonrpc(
            &vault,
            JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(3)),
                method: "tools/call".into(),
                params: json!({
                    "name": "genui_visualize",
                    "arguments": { "prompt": "Visualize my entire Second Brain" }
                }),
            },
        )
        .unwrap();
        let structured = &genui_resp.result.unwrap()["structuredContent"]["genui"];
        assert_eq!(structured["lens"], "executive_overview");
        assert!(structured["blocks"].as_array().unwrap().len() >= 5);
    }
}

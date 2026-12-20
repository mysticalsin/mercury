//! Modular Axum route handlers for:
//! - Apple Notes Studio (folders, smart folders, pinning, AES-256-GCM lock/unlock, checklists, attachments)
//! - Halos Mac On-Device Read-Only Connectors (all 8 connectors)
//! - Halos Pro Meetings & Transcript Intelligence
//! - Halos Pro Persistent Personal Agent ("Ask your Mind")
//! - Halos Pro Privacy Controls & Custom Remote MCP Servers
//! - Rain Enterprise Department Brain Gateway (Routing Rules, Batch Push, Pull Skills, Ontologies, Federated Recall)

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::{
    ConnectorUpdateInput, CreateMeetingInput, CreateRoutingRuleInput, SmartFolder,
    add_routing_rule, compute_routing_suggestions, delete_routing_rule, disconnect_connector,
    list_connectors, load_routing_rules, load_smart_folders, save_smart_folder, sync_connector,
    update_connector,
};

use crate::AppState;
use crate::agent::{AskMindRequest, ask_mind, delete_thread, list_threads};
use crate::custom_mcp::{
    AddCustomMcpRequest, add_custom_mcp_server, delete_custom_mcp_server, invoke_custom_mcp_tool,
    list_custom_mcp_servers,
};
use crate::enterprise::{
    BatchPushRequest, batch_push_to_enterprise, fetch_enterprise_ontologies,
    load_enterprise_status, pull_enterprise_skills, query_enterprise_memory,
};
use crate::privacy::{PrivacySettings, load_privacy_settings, save_privacy_settings};

pub fn gateway_router() -> Router<AppState> {
    Router::new()
        // Apple Notes features
        .route("/api/notes/{id}/pin", post(api_pin_note))
        .route("/api/notes/{id}/folder", post(api_move_note_folder))
        .route("/api/notes/{id}/lock", post(api_lock_note))
        .route("/api/notes/{id}/unlock", post(api_unlock_note))
        .route("/api/notes/{id}/checklist/toggle", post(api_toggle_checkbox))
        .route("/api/notes/{id}/attachments", post(api_add_attachment))
        .route("/api/folders", get(api_list_folders).post(api_create_folder))
        .route("/api/smart-folders", get(api_list_smart_folders).post(api_save_smart_folder))
        // Halos Mac On-Device Connectors
        .route("/api/connectors", get(api_list_connectors))
        .route("/api/connectors/{id}", patch(api_update_connector))
        .route("/api/connectors/{id}/sync", post(api_sync_connector))
        .route("/api/connectors/{id}/disconnect", post(api_disconnect_connector))
        // Halos Pro Meetings
        .route("/api/meetings", get(api_list_meetings).post(api_create_meeting))
        .route("/api/meetings/{id}", delete(api_delete_meeting))
        .route("/api/meetings/{id}/actions-to-tasks", post(api_meeting_actions_to_tasks))
        // Halos Pro Personal Agent ("Ask your Mind")
        .route("/api/agent/threads", get(api_list_threads))
        .route("/api/agent/ask", post(api_ask_mind))
        .route("/api/agent/threads/{id}", delete(api_delete_thread))
        // Proactive Insights & Privacy Controls
        .route("/api/insights", get(api_insights))
        .route("/api/privacy", get(api_get_privacy).post(api_set_privacy))
        // Halos Pro Custom Remote MCP Servers
        .route("/api/custom-mcp", get(api_list_custom_mcp).post(api_add_custom_mcp))
        .route("/api/custom-mcp/{id}", delete(api_delete_custom_mcp))
        .route("/api/custom-mcp/{id}/invoke", post(api_invoke_custom_mcp))
        // Enterprise Department Gateway (Routing Rules, Batch Push, Pull Skills, Ontologies, Recall)
        .route("/api/gateway/rules", get(api_list_rules).post(api_create_rule))
        .route("/api/gateway/rules/{id}", delete(api_delete_rule))
        .route("/api/gateway/suggestions", get(api_gateway_suggestions))
        .route("/api/enterprise/batch-push", post(api_enterprise_batch_push))
        .route("/api/enterprise/pull-skills", post(api_enterprise_pull_skills))
        .route("/api/enterprise/ontologies", get(api_enterprise_ontologies))
        .route("/api/enterprise/recall", post(api_enterprise_recall))
}

#[derive(Deserialize)]
struct PinReq {
    pinned: bool,
}

async fn api_pin_note(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<PinReq>,
) -> Response {
    match st.current_vault().pin_note(&id, req.pinned) {
        Ok(note) => Json(json!({ "ok": true, "note": note })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct FolderMoveReq {
    folder: String,
}

async fn api_move_note_folder(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<FolderMoveReq>,
) -> Response {
    match st.current_vault().move_note_folder(&id, &req.folder) {
        Ok(note) => Json(json!({ "ok": true, "note": note })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct LockReq {
    passphrase: String,
}

async fn api_lock_note(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<LockReq>,
) -> Response {
    match st.current_vault().lock_note(&id, &req.passphrase) {
        Ok(note) => Json(json!({ "ok": true, "note": note })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnlockReq {
    passphrase: String,
    #[serde(default)]
    persist_unlocked: bool,
}

async fn api_unlock_note(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<UnlockReq>,
) -> Response {
    match st.current_vault().unlock_note(&id, &req.passphrase, req.persist_unlocked) {
        Ok(note) => Json(json!({ "ok": true, "note": note })).into_response(),
        Err(e) => (StatusCode::UNAUTHORIZED, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct ToggleCheckboxReq {
    index: usize,
}

async fn api_toggle_checkbox(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<ToggleCheckboxReq>,
) -> Response {
    match st.current_vault().toggle_note_checkbox(&id, req.index) {
        Ok(note) => Json(json!({ "ok": true, "note": note })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddAttachmentReq {
    filename: String,
    #[serde(default = "default_mime")]
    mime: String,
    content_base64: String,
}

fn default_mime() -> String {
    "application/octet-stream".into()
}

async fn api_add_attachment(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<AddAttachmentReq>,
) -> Response {
    let bytes = match B64.decode(req.content_base64.trim()) {
        Ok(b) => b,
        Err(_) => {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Invalid base64 attachment payload" })))
                .into_response();
        }
    };
    match st
        .current_vault()
        .add_note_attachment(&id, &req.filename, &req.mime, &bytes)
    {
        Ok((note, attachment)) => {
            (StatusCode::CREATED, Json(json!({ "ok": true, "note": note, "attachment": attachment })))
                .into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_list_folders(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "folders": st.current_vault().list_folders() }))
}

#[derive(Deserialize)]
struct CreateFolderReq {
    name: String,
}

async fn api_create_folder(
    State(st): State<AppState>,
    Json(req): Json<CreateFolderReq>,
) -> Response {
    match st.current_vault().create_folder(&req.name) {
        Ok(folders) => (StatusCode::CREATED, Json(json!({ "ok": true, "folders": folders }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_list_smart_folders(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "smartFolders": load_smart_folders(st.current_vault().root()) }))
}

async fn api_save_smart_folder(
    State(st): State<AppState>,
    Json(folder): Json<SmartFolder>,
) -> Response {
    match save_smart_folder(st.current_vault().root(), folder) {
        Ok(list) => (StatusCode::CREATED, Json(json!({ "ok": true, "smartFolders": list }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

// ---- Halos Mac On-Device Connectors ----

async fn api_list_connectors(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    Json(json!({
        "platform": std::env::consts::OS,
        "connectors": list_connectors(&vault)
    }))
}

async fn api_update_connector(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<ConnectorUpdateInput>,
) -> Response {
    match update_connector(&st.current_vault(), &id, req) {
        Ok(c) => Json(json!({ "ok": true, "connector": c })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SyncConnectorReq {
    #[serde(default)]
    custom_path: Option<String>,
}

async fn api_sync_connector(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<SyncConnectorReq>>,
) -> Response {
    let override_path = body.and_then(|b| b.0.custom_path);
    match sync_connector(&st.current_vault(), &id, override_path.as_deref()) {
        Ok(report) => Json(json!({ "ok": true, "report": report })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct DisconnectConnectorReq {
    #[serde(default)]
    remove_synced_copies: bool,
}

async fn api_disconnect_connector(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<DisconnectConnectorReq>>,
) -> Response {
    let remove = body.map(|b| b.0.remove_synced_copies).unwrap_or(false);
    match disconnect_connector(&st.current_vault(), &id, remove) {
        Ok(removed) => Json(json!({ "ok": true, "removedCopies": removed })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

// ---- Halos Pro Meetings ----

async fn api_list_meetings(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "meetings": st.current_vault().load_meetings() }))
}

async fn api_create_meeting(
    State(st): State<AppState>,
    Json(req): Json<CreateMeetingInput>,
) -> Response {
    match st.current_vault().create_meeting(req) {
        Ok(meeting) => (StatusCode::CREATED, Json(json!({ "ok": true, "meeting": meeting }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_delete_meeting(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match st.current_vault().delete_meeting(&id) {
        Ok(true) => Json(json!({ "ok": true, "deleted": id })).into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_meeting_actions_to_tasks(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let vault = st.current_vault();
    let Some(mtg) = vault.load_meetings().into_iter().find(|m| m.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "meeting not found" }))).into_response();
    };
    let mut created = Vec::new();
    for item in mtg.action_items.iter().filter(|a| !a.done) {
        if let Ok(task) = vault.upsert_task(
            None,
            &item.text,
            &format!("Action item extracted from meeting '{}'.", mtg.title),
            "todo",
            "high",
            item.owner.clone(),
            item.due.clone(),
            Some(mtg.title.clone()),
            None,
            vec!["meeting-action".into()],
        ) {
            created.push(task);
        }
    }
    Json(json!({ "ok": true, "createdCount": created.len(), "tasks": created })).into_response()
}

// ---- Halos Pro Personal Agent ("Ask your Mind") ----

async fn api_list_threads(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "threads": list_threads(st.current_vault().root()) }))
}

async fn api_ask_mind(
    State(st): State<AppState>,
    Json(req): Json<AskMindRequest>,
) -> Response {
    let vault = st.current_vault();
    let llm_cfg = st.llm_config.read().expect("llm lock").clone();
    match ask_mind(&vault, &llm_cfg, req).await {
        Ok((thread, reply)) => Json(json!({ "ok": true, "thread": thread, "reply": reply })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_delete_thread(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match delete_thread(st.current_vault().root(), &id) {
        Ok(true) => Json(json!({ "ok": true, "deleted": id })).into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

// ---- Proactive Insights & Privacy Controls ----

async fn api_insights(State(st): State<AppState>) -> Json<Value> {
    Json(serde_json::to_value(st.current_vault().overview().insights).unwrap_or_default())
}

async fn api_get_privacy(State(st): State<AppState>) -> Json<Value> {
    Json(serde_json::to_value(load_privacy_settings(st.current_vault().root())).unwrap_or_default())
}

async fn api_set_privacy(
    State(st): State<AppState>,
    Json(req): Json<PrivacySettings>,
) -> Response {
    match save_privacy_settings(st.current_vault().root(), req) {
        Ok(saved) => Json(json!({ "ok": true, "privacy": saved })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

// ---- Custom Remote MCP Servers ----

async fn api_list_custom_mcp(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "servers": list_custom_mcp_servers(st.current_vault().root()) }))
}

async fn api_add_custom_mcp(
    State(st): State<AppState>,
    Json(req): Json<AddCustomMcpRequest>,
) -> Response {
    match add_custom_mcp_server(st.current_vault().root(), req).await {
        Ok(server) => (StatusCode::CREATED, Json(json!({ "ok": true, "server": server }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_delete_custom_mcp(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match delete_custom_mcp_server(st.current_vault().root(), &id) {
        Ok(true) => Json(json!({ "ok": true, "deleted": id })).into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize)]
struct InvokeMcpReq {
    tool: String,
    #[serde(default)]
    arguments: Value,
}

async fn api_invoke_custom_mcp(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<InvokeMcpReq>,
) -> Response {
    match invoke_custom_mcp_tool(st.current_vault().root(), &id, &req.tool, req.arguments).await {
        Ok(result) => Json(json!({ "ok": true, "result": result })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

// ---- Enterprise Department Brain Gateway ----

async fn api_list_rules(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "rules": load_routing_rules(st.current_vault().root()) }))
}

async fn api_create_rule(
    State(st): State<AppState>,
    Json(req): Json<CreateRoutingRuleInput>,
) -> Response {
    match add_routing_rule(st.current_vault().root(), req) {
        Ok(rule) => (StatusCode::CREATED, Json(json!({ "ok": true, "rule": rule }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_delete_rule(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match delete_routing_rule(st.current_vault().root(), &id) {
        Ok(true) => Json(json!({ "ok": true, "deleted": id })).into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_gateway_suggestions(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    let ent = load_enterprise_status(vault.root());
    let rules = load_routing_rules(vault.root());
    let auth_targets: Vec<(String, String)> = ent
        .targets
        .iter()
        .map(|t| (t.brain_id.clone(), t.label.clone()))
        .collect();
    let pushed_ids: Vec<String> = ent
        .recent_pushes
        .iter()
        .filter_map(|p| p.note_id.clone())
        .collect();
    let notes = vault.load_notes();
    let meetings = vault.load_meetings();
    let suggestions =
        compute_routing_suggestions(&rules, &auth_targets, &notes, &meetings, &pushed_ids);
    Json(json!({
        "connected": ent.connected,
        "rules": rules,
        "suggestions": suggestions
    }))
}

async fn api_enterprise_batch_push(
    State(st): State<AppState>,
    Json(req): Json<BatchPushRequest>,
) -> Response {
    match batch_push_to_enterprise(&st.current_vault(), req).await {
        Ok(outcomes) => Json(json!({ "ok": true, "outcomes": outcomes })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_enterprise_pull_skills(State(st): State<AppState>) -> Response {
    match pull_enterprise_skills(&st.current_vault()).await {
        Ok(report) => Json(json!({ "ok": true, "report": report })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_enterprise_ontologies(State(st): State<AppState>) -> Response {
    match fetch_enterprise_ontologies(st.current_vault().root()).await {
        Ok(data) => Json(data).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize)]
struct RecallReq {
    query: String,
}

async fn api_enterprise_recall(
    State(st): State<AppState>,
    Json(req): Json<RecallReq>,
) -> Response {
    match query_enterprise_memory(st.current_vault().root(), &req.query).await {
        Ok(hits) => Json(json!({ "ok": true, "results": hits })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

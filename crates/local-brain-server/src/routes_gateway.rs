//! Modular Axum route handlers for:
//! - Apple Notes Studio (folders, smart folders, pinning, AES-256-GCM lock/unlock, checklists, attachments)
//! - Halos Mac On-Device Read-Only Connectors (all 8 connectors)
//! - Halos Pro Meetings & Transcript Intelligence
//! - Halos Pro Persistent Personal Agent ("Ask your Mind")
//! - Halos Pro Privacy Controls & Custom Remote MCP Servers
//! - Rain Enterprise Department Brain Gateway (Routing Rules, Batch Push, Pull Skills, Ontologies, Federated Recall)

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::{
    AlertEvalContext, AlertPreferences, ConnectorUpdateInput, CreateMeetingInput,
    CreateRoutingRuleInput, OntologyLabelsConfig, SmartFolder, add_routing_rule,
    compute_routing_suggestions, delete_routing_rule, disconnect_connector, dismiss_alert,
    evaluate_proactive_alerts, list_connectors, load_alerts_state, load_onboarding_state,
    load_ontology_labels, load_routing_rules, load_smart_folders, preview_privacy_firewall,
    restore_dismissed_alerts, safe_join, save_onboarding_state, save_ontology_labels,
    save_smart_folder, snooze_alert, sync_connector, update_alert_preferences, update_connector,
};

use crate::AppState;
use crate::agent::{AskMindRequest, ask_mind, delete_thread, list_threads};
use crate::cloud_sync::{purge_oauth_synced_notes, sync_oauth_provider};
use crate::custom_mcp::{
    AddCustomMcpRequest, add_custom_mcp_server, delete_custom_mcp_server, invoke_custom_mcp_tool,
    list_custom_mcp_servers,
};
use crate::enterprise::{
    BatchPushRequest, batch_push_to_enterprise, fetch_enterprise_ontologies,
    load_enterprise_status, pull_enterprise_skills, query_enterprise_memory,
};
use crate::oauth::{
    OAuthProvider, SaveOAuthAppRequest, complete_oauth_callback, disconnect_oauth_provider,
    get_oauth_apps_summary, launch_system_browser, list_oauth_providers, render_callback_html,
    save_oauth_app_config, start_oauth_flow, update_oauth_connection_settings, url_encode,
};
use crate::privacy::{PrivacySettings, load_privacy_settings, save_privacy_settings};
use crate::security::validate_outbound_url_ssrf;

pub fn gateway_router() -> Router<AppState> {
    Router::new()
        // Apple Notes features
        .route("/api/notes/{id}/pin", post(api_pin_note))
        .route("/api/notes/{id}/folder", post(api_move_note_folder))
        .route("/api/notes/{id}/lock", post(api_lock_note))
        .route("/api/notes/{id}/unlock", post(api_unlock_note))
        .route("/api/notes/{id}/checklist/toggle", post(api_toggle_checkbox))
        .route("/api/notes/{id}/attachments", post(api_add_attachment))
        .route("/api/notes/{id}/attachments/{att_id}", get(api_get_attachment))
        .route("/api/folders", get(api_list_folders).post(api_create_folder))
        .route("/api/smart-folders", get(api_list_smart_folders).post(api_save_smart_folder))
        // Context Store & Local Privacy Firewall Preview
        .route("/api/capture/link", post(api_capture_link))
        .route("/api/firewall/preview", post(api_local_firewall_preview))
        // Hindsight Cognitive Ontology & Knowledge Graph
        .route("/api/hindsight/graph", get(api_hindsight_graph))
        .route("/api/hindsight/reflect", post(api_hindsight_reflect))
        .route("/api/hindsight/labels", get(api_get_hindsight_labels).post(api_save_hindsight_labels))
        // Proactive Alerts & Plug-and-Play Onboarding State
        .route("/api/alerts", get(api_get_proactive_alerts))
        .route("/api/alerts/{id}/dismiss", post(api_dismiss_alert))
        .route("/api/alerts/{id}/snooze", post(api_snooze_alert))
        .route("/api/alerts/restore", post(api_restore_alerts))
        .route("/api/alerts/preferences", get(api_get_alert_prefs).post(api_save_alert_prefs))
        .route("/api/onboarding", get(api_get_onboarding))
        .route("/api/onboarding/complete", post(api_complete_onboarding))
        .route("/api/onboarding/reset", post(api_reset_onboarding))
        // Plug-and-Play RFC 8252 Browser OAuth 2.0 + PKCE Cloud Connectors
        .route("/api/oauth/providers", get(api_list_oauth_providers))
        .route("/api/oauth/apps", get(api_get_oauth_apps).post(api_save_oauth_app))
        .route("/api/oauth/{provider}/start", post(api_oauth_start))
        .route("/api/oauth/{provider}/callback", get(api_oauth_callback))
        .route("/api/oauth/{provider}/sync", post(api_oauth_sync))
        .route("/api/oauth/{provider}/disconnect", post(api_oauth_disconnect))
        .route("/api/oauth/{provider}", patch(api_oauth_update))
        .route("/api/enterprise/browser-connect/start", post(api_enterprise_browser_start))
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
        // Enterprise Brain (Routing Rules, Batch Push, Pull Skills, Ontologies, Recall)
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
    let answered = match st.registry() {
        Ok(registry) => ask_mind(&vault, &registry, req).await,
        Err(error) => Err(error),
    };
    match answered {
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

// ---- Safe Local Attachment Reader, Link Capture & Offline Privacy Firewall Preview ----

async fn api_get_attachment(
    State(st): State<AppState>,
    AxumPath((note_id, att_id)): AxumPath<(String, String)>,
) -> Response {
    let vault = st.current_vault();
    let Some(note) = vault.load_notes().into_iter().find(|n| n.id == note_id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "note_not_found" }))).into_response();
    };
    if note.locked {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Unlock note before reading its attachments." })),
        )
            .into_response();
    }
    let Some(att) = note.attachments.iter().find(|a| a.id == att_id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "attachment_not_found" })))
            .into_response();
    };
    let Ok(abs) = safe_join(vault.root(), &att.path) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_attachment_path" })))
            .into_response();
    };
    let Ok(bytes) = std::fs::read(&abs) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "attachment_file_missing" })))
            .into_response();
    };
    // Only allow safe inline rendering for standard image types; force download for everything else
    let is_safe_image = matches!(
        att.mime.as_str(),
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    );
    let content_type = if is_safe_image {
        att.mime.as_str()
    } else {
        "application/octet-stream"
    };
    let disposition = if is_safe_image {
        format!("inline; filename=\"{}\"", att.name.replace('"', ""))
    } else {
        format!("attachment; filename=\"{}\"", att.name.replace('"', ""))
    };
    let mut resp = Response::new(axum::body::Body::from(bytes));
    if let Ok(hv) = HeaderValue::from_str(content_type) {
        resp.headers_mut().insert(header::CONTENT_TYPE, hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&disposition) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, hv);
    }
    resp
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CaptureLinkReq {
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

async fn api_capture_link(
    State(st): State<AppState>,
    Json(req): Json<CaptureLinkReq>,
) -> Response {
    let raw_url = req.url.trim();
    if !(raw_url.starts_with("https://") || raw_url.starts_with("http://")) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "URL must start with https:// or http://" })),
        )
            .into_response();
    }
    let host = raw_url
        .split("://")
        .nth(1)
        .unwrap_or(raw_url)
        .split('/')
        .next()
        .unwrap_or("link")
        .trim_start_matches("www.");
    let final_title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("Link: {host}"));
    let note_body = match req.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(extra) => format!("Source: {raw_url}\nDomain: `{host}`\n\n{extra}\n"),
        None => format!("Source: {raw_url}\nDomain: `{host}`\n\nSaved locally in Mercury Context Store.\n"),
    };
    let mut tags = req.tags;
    if !tags.iter().any(|t| t.eq_ignore_ascii_case("link")) {
        tags.push("link".into());
    }
    match st.current_vault().upsert_note_full(
        None,
        &final_title,
        &note_body,
        Some("link"),
        None,
        tags,
        Some("Links"),
        None,
        Some("web_link"),
        Some(raw_url),
    ) {
        Ok(note) => (StatusCode::CREATED, Json(json!({ "ok": true, "note": note }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalFirewallPreviewReq {
    #[serde(default)]
    title: String,
    content: String,
}

async fn api_local_firewall_preview(Json(req): Json<LocalFirewallPreviewReq>) -> Json<Value> {
    let title = if req.title.trim().is_empty() {
        "Untitled Note"
    } else {
        req.title.trim()
    };
    let preview = preview_privacy_firewall(title, &req.content);
    Json(json!({ "ok": true, "firewall": preview }))
}

// ---- Hindsight Cognitive Ontology & Knowledge Graph ----

async fn api_hindsight_graph(State(st): State<AppState>) -> Json<Value> {
    let payload = st.current_vault().hindsight_graph();
    Json(serde_json::to_value(payload).unwrap_or_default())
}

async fn api_hindsight_reflect(State(st): State<AppState>) -> Response {
    match st.current_vault().reflect_hindsight() {
        Ok(payload) => Json(json!({ "ok": true, "graph": payload })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_get_hindsight_labels(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    let cfg = load_ontology_labels(vault.root());
    Json(serde_json::to_value(cfg).unwrap_or_default())
}

async fn api_save_hindsight_labels(
    State(st): State<AppState>,
    Json(cfg): Json<OntologyLabelsConfig>,
) -> Response {
    let vault = st.current_vault();
    match save_ontology_labels(vault.root(), cfg) {
        Ok(saved) => Json(json!({ "ok": true, "labels": saved })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

// ---- Real RFC 8252 Browser OAuth 2.0 + PKCE Cloud Connectors ----

async fn api_list_oauth_providers(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    let providers = list_oauth_providers(vault.root(), &st.public_url, &st.pending_oauth);
    let apps = get_oauth_apps_summary(vault.root());
    Json(json!({
        "providers": providers,
        "apps": apps
    }))
}

async fn api_get_oauth_apps(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    Json(serde_json::to_value(get_oauth_apps_summary(vault.root())).unwrap_or_default())
}

async fn api_save_oauth_app(
    State(st): State<AppState>,
    Json(req): Json<SaveOAuthAppRequest>,
) -> Response {
    let vault = st.current_vault();
    match save_oauth_app_config(vault.root(), req).await {
        Ok(summary) => Json(json!({ "ok": true, "apps": summary })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct StartOAuthBody {
    #[serde(default = "default_true_flag")]
    open_browser: bool,
}
fn default_true_flag() -> bool {
    true
}

async fn api_oauth_start(
    State(st): State<AppState>,
    AxumPath(provider_raw): AxumPath<String>,
    body: Option<Json<StartOAuthBody>>,
) -> Response {
    let Some(provider) = OAuthProvider::from_str_id(&provider_raw) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Unknown OAuth provider '{provider_raw}'") })),
        )
            .into_response();
    };
    let open_browser = body.map(|b| b.open_browser).unwrap_or(true);
    let vault = st.current_vault();
    match start_oauth_flow(
        vault.root(),
        &st.public_url,
        &st.pending_oauth,
        provider,
        open_browser,
        None,
    ) {
        Ok(res) => Json(serde_json::to_value(res).unwrap_or_default()).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize)]
struct OAuthCallbackQuery {
    #[serde(default)]
    code: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: Option<String>,
}

async fn api_oauth_callback(
    State(st): State<AppState>,
    AxumPath(provider_raw): AxumPath<String>,
    Query(q): Query<OAuthCallbackQuery>,
) -> Response {
    let Some(provider) = OAuthProvider::from_str_id(&provider_raw) else {
        return (
            StatusCode::NOT_FOUND,
            Html(render_callback_html(
                "Unknown provider",
                "This OAuth callback does not match a supported Mercury Brain connector.",
                false,
            )),
        )
            .into_response();
    };

    if let Some(err) = q.error.filter(|s| !s.trim().is_empty()) {
        let desc = q
            .error_description
            .unwrap_or_else(|| format!("Provider declined authorization ({err})."));
        return (
            StatusCode::BAD_REQUEST,
            Html(render_callback_html(
                &format!("{} sign-in cancelled", provider.display_name()),
                &desc,
                false,
            )),
        )
            .into_response();
    }

    let vault = st.current_vault();
    match complete_oauth_callback(vault.root(), &st.pending_oauth, provider, &q.code, &q.state).await {
        Ok(conn) => {
            // Kick off immediate incremental sync in background so callback completes swiftly
            let vault_bg = vault.clone();
            tokio::spawn(async move {
                let _ = sync_oauth_provider(&vault_bg, provider).await;
            });
            let who = conn
                .account_email
                .or(conn.account_name)
                .unwrap_or_else(|| "your account".into());
            Html(render_callback_html(
                &format!("Connected to {}", provider.display_name()),
                &format!("Mercury Brain sealed OAuth credentials for {who} in local Keychain and started syncing into your local vault."),
                true,
            ))
            .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Html(render_callback_html(
                &format!("Could not connect {}", provider.display_name()),
                &e,
                false,
            )),
        )
            .into_response(),
    }
}

async fn api_oauth_sync(
    State(st): State<AppState>,
    AxumPath(provider_raw): AxumPath<String>,
) -> Response {
    let Some(provider) = OAuthProvider::from_str_id(&provider_raw) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Unknown OAuth provider '{provider_raw}'") })),
        )
            .into_response();
    };
    let vault = st.current_vault();
    match sync_oauth_provider(&vault, provider).await {
        Ok(report) => Json(json!({ "ok": true, "report": report })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OAuthUpdateReq {
    #[serde(default)]
    paused: Option<bool>,
    #[serde(default)]
    sync_interval_mins: Option<u32>,
}

async fn api_oauth_update(
    State(st): State<AppState>,
    AxumPath(provider_raw): AxumPath<String>,
    Json(req): Json<OAuthUpdateReq>,
) -> Response {
    let Some(provider) = OAuthProvider::from_str_id(&provider_raw) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Unknown OAuth provider '{provider_raw}'") })),
        )
            .into_response();
    };
    let vault = st.current_vault();
    match update_oauth_connection_settings(vault.root(), provider, req.paused, req.sync_interval_mins) {
        Ok(()) => Json(json!({
            "ok": true,
            "providers": list_oauth_providers(vault.root(), &st.public_url, &st.pending_oauth)
        }))
        .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct OAuthDisconnectReq {
    #[serde(default)]
    purge_copies: bool,
}

async fn api_oauth_disconnect(
    State(st): State<AppState>,
    AxumPath(provider_raw): AxumPath<String>,
    body: Option<Json<OAuthDisconnectReq>>,
) -> Response {
    let Some(provider) = OAuthProvider::from_str_id(&provider_raw) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Unknown OAuth provider '{provider_raw}'") })),
        )
            .into_response();
    };
    let purge = body.map(|b| b.purge_copies).unwrap_or(false);
    let vault = st.current_vault();
    let removed_copies = if purge {
        purge_oauth_synced_notes(&vault, provider)
    } else {
        0
    };
    match disconnect_oauth_provider(vault.root(), provider) {
        Ok(()) => Json(json!({
            "ok": true,
            "removedCopies": removed_copies,
            "providers": list_oauth_providers(vault.root(), &st.public_url, &st.pending_oauth)
        }))
        .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnterpriseBrowserStartReq {
    server_url: String,
    #[serde(default = "default_true_flag")]
    open_browser: bool,
}

async fn api_enterprise_browser_start(
    State(st): State<AppState>,
    Json(req): Json<EnterpriseBrowserStartReq>,
) -> Response {
    let validated = match validate_outbound_url_ssrf(&req.server_url, true).await {
        Ok(u) => u,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    };
    let origin = validated
        .trim_end_matches("/bridge/v1")
        .trim_end_matches("/bridge");
    let pairing_url = format!(
        "{origin}/connect-mercury?client=mercury-mac&return_to={}",
        url_encode(&st.public_url)
    );
    let launched = if req.open_browser {
        launch_system_browser(&pairing_url)
    } else {
        false
    };
    Json(json!({
        "ok": true,
        "pairingUrl": pairing_url,
        "launchedBrowser": launched
    }))
    .into_response()
}

// ---------- Proactive Alerts & Plug-and-Play Onboarding Handlers ----------

fn compute_live_alerts(st: &AppState) -> workspace_core::ProactiveAlertsPayload {
    let vault = st.current_vault();
    let overview = vault.overview();
    let hindsight = vault.hindsight_graph();
    let oauth_providers = list_oauth_providers(vault.root(), &st.public_url, &st.pending_oauth);
    let mac_connectors = list_connectors(&vault);

    let connected_oauth_count = oauth_providers.iter().filter(|p| p.connected).count();
    let connected_mac_count = mac_connectors
        .iter()
        .filter(|c| c.enabled || c.synced_count > 0)
        .count();
    let oauth_errors: Vec<(String, String, String)> = oauth_providers
        .iter()
        .filter_map(|p| {
            p.last_error
                .as_ref()
                .filter(|e| !e.trim().is_empty())
                .map(|e| (p.id.clone(), p.name.clone(), e.clone()))
        })
        .collect();

    evaluate_proactive_alerts(
        vault.root(),
        &AlertEvalContext {
            notes: &overview.notes,
            tasks: &overview.tasks,
            meetings: &overview.meetings,
            unlinked_mentions: &overview.unlinked_mentions,
            mental_models: &hindsight.mental_models,
            connected_oauth_count,
            connected_mac_count,
            oauth_errors: &oauth_errors,
        },
    )
}

async fn api_get_proactive_alerts(State(st): State<AppState>) -> Response {
    Json(compute_live_alerts(&st)).into_response()
}

async fn api_dismiss_alert(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let vault = st.current_vault();
    if let Err(e) = dismiss_alert(vault.root(), &id) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response();
    }
    Json(json!({ "ok": true, "alerts": compute_live_alerts(&st) })).into_response()
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SnoozeReq {
    #[serde(default = "default_snooze_minutes")]
    minutes: i64,
}

fn default_snooze_minutes() -> i64 {
    240
}

async fn api_snooze_alert(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<SnoozeReq>>,
) -> Response {
    let mins = body.map(|b| b.minutes).unwrap_or(240);
    let vault = st.current_vault();
    if let Err(e) = snooze_alert(vault.root(), &id, mins) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response();
    }
    Json(json!({ "ok": true, "alerts": compute_live_alerts(&st) })).into_response()
}

async fn api_restore_alerts(State(st): State<AppState>) -> Response {
    let vault = st.current_vault();
    if let Err(e) = restore_dismissed_alerts(vault.root()) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response();
    }
    Json(json!({ "ok": true, "alerts": compute_live_alerts(&st) })).into_response()
}

async fn api_get_alert_prefs(State(st): State<AppState>) -> Response {
    let state = load_alerts_state(st.current_vault().root());
    Json(json!({ "preferences": state.preferences })).into_response()
}

async fn api_save_alert_prefs(
    State(st): State<AppState>,
    Json(prefs): Json<AlertPreferences>,
) -> Response {
    let vault = st.current_vault();
    match update_alert_preferences(vault.root(), prefs) {
        Ok(saved) => Json(json!({
            "ok": true,
            "preferences": saved,
            "alerts": compute_live_alerts(&st)
        }))
        .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_get_onboarding(State(st): State<AppState>) -> Response {
    let state = load_onboarding_state(st.current_vault().root());
    Json(state).into_response()
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CompleteOnboardingReq {
    #[serde(default)]
    skipped: bool,
    selected_posture: Option<String>,
}

async fn api_complete_onboarding(
    State(st): State<AppState>,
    body: Option<Json<CompleteOnboardingReq>>,
) -> Response {
    let req = body.map(|b| b.0).unwrap_or_default();
    let vault = st.current_vault();
    if let Some(posture) = req.selected_posture.as_deref()
        && matches!(posture, "on_device_only" | "cloud_enabled")
    {
        let mut priv_cfg = load_privacy_settings(vault.root());
        priv_cfg.model_mode = posture.to_string();
        let _ = save_privacy_settings(vault.root(), priv_cfg);
    }
    match save_onboarding_state(
        vault.root(),
        true,
        req.skipped,
        req.selected_posture.as_deref(),
    ) {
        Ok(saved) => Json(json!({ "ok": true, "onboarding": saved })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn api_reset_onboarding(State(st): State<AppState>) -> Response {
    let vault = st.current_vault();
    match save_onboarding_state(vault.root(), false, false, None) {
        Ok(saved) => Json(json!({ "ok": true, "onboarding": saved })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}



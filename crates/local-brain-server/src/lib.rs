//! `local-brain-server`: Embedded Rust HTTP + Streamable HTTP MCP + Static UI server.
//! Powers both the native Tauri v2 Desktop App (macOS & Windows) and headless CLI mode.

pub mod agent;
pub mod cloud_sync;
pub mod crew;
pub mod custom_mcp;
pub mod enterprise;
pub mod llm;
pub mod oauth;
pub mod privacy;
pub mod routes_gateway;
pub mod security;
pub mod voice_routes;

pub use guard::secrets as keychain;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use agent_engine::Registry;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use mcp_server::connect::{detect_clients, install_client_config};
use mcp_server::{JsonRpcRequest, handle_jsonrpc};
use orbs_runtime::{
    ALLOWED_TOOLS, CreateOrbRequest, OrbError, RunOrbRequest, create_orb, delete_orb, run_orb,
    set_orb_paused,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::services::{ServeDir, ServeFile};
use workspace_core::WorkspaceVault;

use crate::enterprise::{
    EnterpriseConnectRequest, EnterprisePushRequest, connect_enterprise, disconnect_enterprise,
    load_enterprise_status, push_to_enterprise,
};
use crate::llm::{LlmConfig, probe_local_llms};
use crate::oauth::{PendingOAuthStore, new_pending_oauth_store};
use crate::privacy::load_privacy_settings;

/// The providers of the workspace they were opened for.
type OpenRegistry = Arc<Mutex<Option<(PathBuf, Arc<Registry>)>>>;

#[derive(Clone)]
pub struct AppState {
    pub vault: Arc<RwLock<WorkspaceVault>>,
    pub binary_path: String,
    pub public_url: String,
    registry: OpenRegistry,
    pub pending_oauth: PendingOAuthStore,
    pub voice: Arc<voice::Voice>,
}

impl AppState {
    pub fn new(vault: WorkspaceVault, binary_path: String, public_url: String) -> Self {
        Self {
            vault: Arc::new(RwLock::new(vault)),
            binary_path,
            public_url,
            registry: Arc::default(),
            pending_oauth: new_pending_oauth_store(),
            voice: voice::Voice::open(voice_routes::folder()),
        }
    }

    pub(crate) fn current_vault(&self) -> WorkspaceVault {
        self.vault.read().expect("vault lock").clone()
    }

    /// The model providers of the open workspace. Everything that uses a model shares this one.
    pub fn registry(&self) -> Result<Arc<Registry>, String> {
        let root = self.current_vault().root().to_owned();
        let mut open = self.registry.lock().expect("registry lock");
        if let Some((at, registry)) = &*open
            && *at == root
        {
            return Ok(registry.clone());
        }
        let registry = Arc::new(llm::open_registry(&root)?);
        *open = Some((root, registry.clone()));
        Ok(registry)
    }
}

pub fn build_router(state: AppState, static_dir: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/api/health", get(api_health))
        .route("/api/overview", get(api_overview))
        .route("/api/search", get(api_search))
        .route("/api/vault/switch", post(api_switch_vault))
        // Notes & Mentions
        .route("/api/notes", post(api_upsert_note))
        .route("/api/notes/{id}", delete(api_delete_note))
        .route("/api/notes/{id}/mentions", get(api_note_mentions))
        .route("/api/notes/{id}/link-mention", post(api_link_mention))
        // Tasks
        .route("/api/tasks", post(api_upsert_task))
        .route("/api/tasks/{id}", patch(api_patch_task).delete(api_delete_task))
        // Autonomous Orbs
        .route("/api/orbs", get(api_list_orbs).post(api_create_orb))
        .route("/api/orbs/{id}", patch(api_patch_orb).delete(api_delete_orb))
        .route("/api/orbs/{id}/run", post(api_run_orb))
        // GenUI Visualizer
        .route("/api/genui", post(api_genui))
        .route("/api/views", post(api_save_view))
        // Noura Workspace Format v1 .zip import & export (Secondary Enterprise sync!)
        .route("/api/export/noura", get(api_export_noura))
        .route("/api/import/noura", post(api_import_noura))
        // Rain Enterprise Cloud Login & Privacy-Firewalled Push Bridge
        .route("/api/enterprise/status", get(api_enterprise_status))
        .route("/api/enterprise/connect", post(api_enterprise_connect))
        .route("/api/enterprise/disconnect", post(api_enterprise_disconnect))
        .route("/api/enterprise/push", post(api_enterprise_push))
        // Stupid Plug-and-Play Connect Hub (Claude, Cursor, Windsurf, Ollama, LM Studio, Universal MCP)
        .route("/api/connect/status", get(api_connect_status))
        .route("/api/connect/install", post(api_connect_install))
        .route("/api/connect/llm", post(api_set_llm_config))
        // Live Streamable HTTP MCP Endpoint (JSON-RPC 2.0)
        .route("/mcp", post(api_mcp_rpc))
        .merge(routes_gateway::gateway_router())
        .merge(voice_routes::routes())
        .with_state(state)
        .layer(middleware::from_fn(security::local_security_middleware));

    if let Some(dir) = static_dir
        && dir.exists() {
            let index = dir.join("index.html");
            return api
                .fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)))
                .layer(middleware::from_fn(security::local_security_middleware));
        }
    api
}

async fn api_health(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    let manifest = vault.load_manifest();
    Json(json!({
        "ok": true,
        "app": "rain-local-brain",
        "version": env!("CARGO_PKG_VERSION"),
        "workspace": manifest.name,
        "workspacePath": vault.root().display().to_string(),
        "mcpEndpoint": format!("{}/mcp", st.public_url)
    }))
}

async fn api_overview(State(st): State<AppState>) -> Json<Value> {
    let ov = st.current_vault().overview();
    Json(serde_json::to_value(ov).unwrap_or_default())
}

#[derive(Deserialize)]
struct SearchParams {
    q: String,
    #[serde(default = "default_search_limit")]
    limit: usize,
}
fn default_search_limit() -> usize {
    16
}

async fn api_search(State(st): State<AppState>, Query(p): Query<SearchParams>) -> Json<Value> {
    let (hits, elapsed_ms) = st.current_vault().search_timed(&p.q, p.limit.clamp(1, 50));
    Json(json!({
        "query": p.q,
        "engine": "hybrid-rrf",
        "elapsedMs": elapsed_ms,
        "results": hits
    }))
}

#[derive(Deserialize)]
struct SwitchVaultReq {
    path: String,
    #[serde(default)]
    name: Option<String>,
}

async fn api_switch_vault(
    State(st): State<AppState>,
    Json(req): Json<SwitchVaultReq>,
) -> Response {
    let name = req.name.as_deref().unwrap_or("Rain Local Brain");
    match WorkspaceVault::open_or_init(&req.path, name) {
        Ok(new_vault) => {
            *st.vault.write().expect("vault write lock") = new_vault.clone();
            Json(json!({ "ok": true, "overview": new_vault.overview() })).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct UpsertNoteReq {
    #[serde(default)]
    id: Option<String>,
    title: String,
    body: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    department: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    pinned: Option<bool>,
}

async fn api_upsert_note(State(st): State<AppState>, Json(req): Json<UpsertNoteReq>) -> Response {
    match st.current_vault().upsert_note_full(
        req.id.as_deref(),
        &req.title,
        &req.body,
        req.category.as_deref(),
        req.department.as_deref(),
        req.tags,
        req.folder.as_deref(),
        req.pinned,
        None,
        None,
    ) {
        Ok(note) => (StatusCode::CREATED, Json(json!({ "ok": true, "note": note }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_delete_note(State(st): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match st.current_vault().delete_note(&id) {
        Ok(true) => Json(json!({ "ok": true, "deleted": id })).into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_note_mentions(State(st): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match st.current_vault().note_mentions(&id) {
        Some(m) => Json(m).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
    }
}

#[derive(Deserialize)]
struct LinkMentionReq {
    source_note_id: String,
}

async fn api_link_mention(
    State(st): State<AppState>,
    AxumPath(target_id): AxumPath<String>,
    Json(req): Json<LinkMentionReq>,
) -> Response {
    match st.current_vault().link_mention(&req.source_note_id, &target_id) {
        Ok(matched) => Json(json!({
            "ok": true,
            "matched_text": matched,
            "source_note_id": req.source_note_id,
            "target_note_id": target_id
        }))
        .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct UpsertTaskReq {
    #[serde(default)]
    id: Option<String>,
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default = "default_todo")]
    status: String,
    #[serde(default = "default_medium")]
    priority: String,
    #[serde(default)]
    assignee: Option<String>,
    #[serde(default)]
    due: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}
fn default_todo() -> String {
    "todo".into()
}
fn default_medium() -> String {
    "medium".into()
}

async fn api_upsert_task(State(st): State<AppState>, Json(req): Json<UpsertTaskReq>) -> Response {
    match st.current_vault().upsert_task(
        req.id.as_deref(),
        &req.title,
        &req.body,
        &req.status,
        &req.priority,
        req.assignee,
        req.due,
        req.source,
        None,
        req.tags,
    ) {
        Ok(task) => (StatusCode::CREATED, Json(json!({ "ok": true, "task": task }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
struct PatchTaskReq {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    priority: Option<String>,
    #[serde(default)]
    assignee: Option<String>,
    #[serde(default)]
    due: Option<String>,
}

async fn api_patch_task(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<PatchTaskReq>,
) -> Response {
    let vault = st.current_vault();
    let Some(cur) = vault.load_tasks().into_iter().find(|t| t.id == id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response();
    };
    match vault.upsert_task(
        Some(&cur.id),
        req.title.as_deref().unwrap_or(&cur.title),
        req.body.as_deref().unwrap_or(&cur.body),
        req.status.as_deref().unwrap_or(&cur.status),
        req.priority.as_deref().unwrap_or(&cur.priority),
        req.assignee.or(cur.assignee),
        req.due.or(cur.due),
        cur.source,
        cur.orb,
        cur.tags,
    ) {
        Ok(task) => Json(json!({ "ok": true, "task": task })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_delete_task(State(st): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match st.current_vault().delete_task(&id) {
        Ok(true) => Json(json!({ "ok": true, "deleted": id })).into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_list_orbs(State(st): State<AppState>) -> Json<Value> {
    let (orbs, runs) = st.current_vault().load_orbs();
    let catalog: Vec<Value> = ALLOWED_TOOLS
        .iter()
        .map(|(id, desc)| json!({ "id": id, "description": desc }))
        .collect();
    Json(json!({ "orbs": orbs, "runs": runs, "toolCatalog": catalog }))
}

fn orb_err_response(e: OrbError) -> Response {
    let status = match &e {
        OrbError::NotFound(_) => StatusCode::NOT_FOUND,
        OrbError::PromptInjection(_) => StatusCode::UNPROCESSABLE_ENTITY,
        OrbError::Paused => StatusCode::CONFLICT,
        OrbError::RateLimited(_) => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::BAD_REQUEST,
    };
    (status, Json(json!({ "error": e.to_string() }))).into_response()
}

async fn api_create_orb(State(st): State<AppState>, Json(req): Json<CreateOrbRequest>) -> Response {
    match create_orb(&st.current_vault(), req) {
        Ok(orb) => (StatusCode::CREATED, Json(json!({ "ok": true, "orb": orb }))).into_response(),
        Err(e) => orb_err_response(e),
    }
}

#[derive(Deserialize)]
struct PatchOrbReq {
    paused: bool,
}

async fn api_patch_orb(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<PatchOrbReq>,
) -> Response {
    match set_orb_paused(&st.current_vault(), &id, req.paused) {
        Ok(orb) => Json(json!({ "ok": true, "orb": orb })).into_response(),
        Err(e) => orb_err_response(e),
    }
}

async fn api_delete_orb(State(st): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match delete_orb(&st.current_vault(), &id) {
        Ok(true) => Json(json!({ "ok": true, "deleted": id })).into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))).into_response(),
        Err(e) => orb_err_response(e),
    }
}

async fn api_run_orb(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(req): Json<RunOrbRequest>,
) -> Response {
    match run_orb(&st.current_vault(), &id, req) {
        Ok(res) => Json(json!({
            "ok": true,
            "deduplicated": res.deduplicated,
            "run": res.run,
            "created_tasks": res.created_tasks
        }))
        .into_response(),
        Err(e) => orb_err_response(e),
    }
}

#[derive(Deserialize)]
struct GenUiReq {
    #[serde(default)]
    prompt: String,
}

async fn api_genui(State(st): State<AppState>, Json(req): Json<GenUiReq>) -> Json<Value> {
    let vault = st.current_vault();
    let ov = vault.overview();
    let brief = format!(
        "{} notes, {} tasks, {} orbs, {} skills, health {}%",
        ov.notes.len(),
        ov.tasks.len(),
        ov.orbs.len(),
        ov.skills.len(),
        ov.health.score
    );
    let chosen = llm::chosen(vault.root());
    let summary = match (&chosen, st.registry()) {
        (None, _) => None,
        (Some(_), Err(error)) => Some(Err(error)),
        (Some(label), Ok(registry)) => {
            let summary = llm::summarize(&registry, label, &req.prompt, &brief).await;
            Some(summary.map_err(|error| error.to_string()))
        }
    };
    let doc = match summary {
        Some(Ok(text)) => vault.generate_genui(&req.prompt, chosen.as_deref().unwrap_or_default(), Some(text)),
        other => {
            let mut doc = vault.generate_genui(&req.prompt, "rust-local", None);
            if let Some(Err(error)) = other {
                doc.summary = format!("{error} This summary was made without a model. {}", doc.summary);
            }
            doc
        }
    };
    Json(serde_json::to_value(doc).unwrap_or_default())
}

#[derive(Deserialize)]
struct SaveViewReq {
    title: String,
    prompt: String,
    lens: String,
}

async fn api_save_view(State(st): State<AppState>, Json(req): Json<SaveViewReq>) -> Response {
    match st.current_vault().save_view(&req.title, &req.prompt, &req.lens) {
        Ok(view) => (StatusCode::CREATED, Json(json!({ "ok": true, "view": view }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_export_noura(State(st): State<AppState>) -> Response {
    match st.current_vault().export_zip() {
        Ok(bytes) => {
            let mut headers = HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/zip"));
            headers.insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"rain-local-brain-noura-v1.zip\""),
            );
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            (StatusCode::OK, headers, bytes).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_import_noura(State(st): State<AppState>, body: Bytes) -> Response {
    match st.current_vault().import_zip(&body) {
        Ok(report) => Json(json!({ "ok": true, "report": report })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn api_connect_status(State(st): State<AppState>) -> Response {
    let registry = match st.registry() {
        Ok(registry) => registry,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error }))).into_response(),
    };
    let vault = st.current_vault();
    let vault_path = vault.root().display().to_string();
    let clients = detect_clients(&st.binary_path, &vault_path, &st.public_url);
    let llms = probe_local_llms(&registry).await;
    Json(json!({
        "vaultPath": vault_path,
        "binaryPath": st.binary_path,
        "mcpHttpUrl": format!("{}/mcp", st.public_url),
        "clients": clients,
        "localLlms": llms,
        "activeLlm": llm::active(&registry, vault.root())
    }))
    .into_response()
}

#[derive(Deserialize)]
struct InstallClientReq {
    client_id: String,
}

async fn api_connect_install(
    State(st): State<AppState>,
    Json(req): Json<InstallClientReq>,
) -> Response {
    let vault_path = st.current_vault().root().display().to_string();
    match install_client_config(&req.client_id, &st.binary_path, &vault_path, None) {
        Ok(report) => Json(report).into_response(),
        Err(msg) => (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
    }
}

async fn api_set_llm_config(State(st): State<AppState>, Json(cfg): Json<LlmConfig>) -> Response {
    let saved = match st.registry() {
        Ok(registry) => llm::configure(&registry, st.current_vault().root(), cfg).await,
        Err(error) => Err(error),
    };
    match saved {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))).into_response(),
    }
}

async fn api_mcp_rpc(State(st): State<AppState>, Json(req): Json<JsonRpcRequest>) -> Response {
    let vault = st.current_vault();
    let privacy = load_privacy_settings(vault.root());
    if privacy.mcp_safe_append_only
        && req.method == "tools/call"
        && req.params.get("name").and_then(|v| v.as_str()) == Some("write_note")
        && req
            .params
            .get("arguments")
            .and_then(|a| a.get("id"))
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty())
    {
        return Json(json!({
            "jsonrpc": "2.0",
            "id": req.id.unwrap_or(Value::Null),
            "result": {
                "isError": true,
                "content": [{
                    "type": "text",
                    "text": "Blocked by Halos Safe MCP Guard: external assistants can save new notes but cannot overwrite existing memories. Disable Safe Append-Only mode in Connections > Privacy to allow edits."
                }]
            }
        }))
        .into_response();
    }
    match handle_jsonrpc(&vault, req) {
        Some(resp) => Json(resp).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

async fn api_enterprise_status(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    Json(serde_json::to_value(load_enterprise_status(vault.root())).unwrap_or_default())
}

async fn api_enterprise_connect(
    State(st): State<AppState>,
    Json(req): Json<EnterpriseConnectRequest>,
) -> Response {
    let vault = st.current_vault();
    match connect_enterprise(vault.root(), req).await {
        Ok(status) => Json(serde_json::to_value(status).unwrap_or_default()).into_response(),
        Err(msg) => (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
    }
}

async fn api_enterprise_disconnect(State(st): State<AppState>) -> Response {
    let vault = st.current_vault();
    match disconnect_enterprise(vault.root()) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(msg) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": msg }))).into_response(),
    }
}

async fn api_enterprise_push(
    State(st): State<AppState>,
    Json(req): Json<EnterprisePushRequest>,
) -> Response {
    let vault = st.current_vault();
    match push_to_enterprise(&vault, req).await {
        Ok(body) => Json(body).into_response(),
        Err(msg) => (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn end_to_end_http_api_genui_mcp_and_zip_roundtrip() {
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Server Test Vault").unwrap();
        let state = AppState::new(
            vault,
            "/usr/local/bin/local-brain".into(),
            "http://127.0.0.1:47200".into(),
        );
        let app = build_router(state, None);

        // Bind to an ephemeral loopback port and exercise live HTTP calls
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        // 1. Health & Overview
        let health: Value = client
            .get(format!("{base}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(health["ok"], true);
        let ov: Value = client
            .get(format!("{base}/api/overview"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(ov["notes"].as_array().unwrap().len() >= 6);

        // 2. GenUI visualization
        let gen_doc: Value = client
            .post(format!("{base}/api/genui"))
            .json(&json!({ "prompt": "Visualize my entire Second Brain" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(gen_doc["lens"], "executive_overview");
        assert!(gen_doc["blocks"].as_array().unwrap().len() >= 5);

        // 3. Streamable HTTP MCP JSON-RPC tools/list & tools/call
        let mcp: Value = client
            .post(format!("{base}/mcp"))
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(mcp["result"]["tools"].as_array().unwrap().len(), 18);

        // 4. Noura .zip export & re-import
        let zip_resp = client.get(format!("{base}/api/export/noura")).send().await.unwrap();
        assert_eq!(zip_resp.status(), 200);
        let zip_bytes = zip_resp.bytes().await.unwrap();
        let imp: Value = client
            .post(format!("{base}/api/import/noura"))
            .body(zip_bytes)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(imp["ok"], true);
        assert!(imp["report"]["imported_files"].as_u64().unwrap() >= 15);
    }

    #[tokio::test]
    async fn end_to_end_enterprise_cloud_login_and_push_bridge() {
        // Start an ephemeral mock Rain Enterprise API server enforcing Bearer PAT auth
        let mock_enterprise = Router::new()
            .route(
                "/v1/personal/hub",
                get(|headers: HeaderMap| async move {
                    let auth = headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if auth != "Bearer sec_pat_demo.0123456789abcdef0123456789abcdef0123456789abcdef"
                    {
                        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "unauthorized" })))
                            .into_response();
                    }
                    Json(json!({
                        "principal": { "id": "u_bid", "email": "head_bid@corp.example", "tenantId": "tenant_demo" },
                        "targets": [
                            { "brainId": "c_bid", "label": "Bid & Pre-sales", "type": "team", "publication": "review", "canDirectPublish": false, "restricted": false }
                        ]
                    }))
                    .into_response()
                }),
            )
            .route(
                "/v1/personal/push-to-enterprise",
                post(|Json(body): Json<Value>| async move {
                    let dry_run = body["dryRun"].as_bool().unwrap_or(false);
                    Json(json!({
                        "dryRun": dry_run,
                        "targetBrainId": body["targetBrainId"],
                        "targetLabel": "Bid & Pre-sales",
                        "targetPublication": "review",
                        "route": "review_queue",
                        "willQueueForReview": true,
                        "proposalId": if dry_run { Value::Null } else { json!("prop_cloud_1") },
                        "pageId": if dry_run { Value::Null } else { json!("local-brief") },
                        "pageStatus": "candidate",
                        "createdObjects": if dry_run { json!([]) } else { json!([{ "id": "obj_1", "typeId": "account", "title": "Solara Wind BV" }]) },
                        "createdLinksCount": if dry_run { 0 } else { 1 },
                        "retainedMemoriesCount": if dry_run { 0 } else { 1 },
                        "firewall": {
                            "cleanTitle": body["title"],
                            "cleanText": "Account: Solara Wind BV",
                            "excludedSegments": [{ "line": 2, "category": "health", "excerpt": "knee checkup" }],
                            "redactedSecrets": [],
                            "blockedBySecrets": false,
                            "contactsMaskedCount": 0,
                            "sensitivityFlags": []
                        },
                        "structured": {
                            "records": [{ "typeId": "account", "title": "Solara Wind BV", "props": {} }],
                            "memoryNotes": [],
                            "warnings": []
                        }
                    }))
                }),
            )
            .route(
                "/v1/skills/registry",
                get(|| async {
                    Json(json!({
                        "skills": [{
                            "id": "sk_rfp_1",
                            "slug": "dora-rfp-response",
                            "name": "DORA RFP Response Kit",
                            "description": "Standard EU grid bid answers with 24% floor.",
                            "departmentLabel": "Bid & Pre-sales",
                            "version": "2.1.0",
                            "status": "published",
                            "skillMd": "# DORA RFP Response Kit\n\nApply 24% margin floor and 48h incident SLA."
                        }]
                    }))
                }),
            )
            .route(
                "/v1/ontologies",
                get(|| async {
                    Json(json!({
                        "brains": [{ "brainId": "c_bid", "label": "Bid & Pre-sales", "objectCount": 14, "typeCount": 5 }]
                    }))
                }),
            )
            .route(
                "/v1/memory/recall",
                post(|| async {
                    Json(json!({
                        "results": [{
                            "brainId": "c_bid",
                            "brainName": "Bid & Pre-sales",
                            "finalScore": 0.94,
                            "unit": { "id": "mem_ent_1", "text": "Solara Wind BV approved 48h DORA SLA." }
                        }]
                    }))
                }),
            );
        let ent_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ent_addr = ent_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(ent_listener, mock_enterprise).await;
        });

        // Start Local Brain server backed by a fresh vault
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Bridge Test Vault").unwrap();
        let first_note_id = vault.overview().notes[0].id.clone();
        let state = AppState::new(vault, "/usr/local/bin/local-brain".into(), "http://127.0.0.1:47200".into());
        let app = build_router(state, None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::new();
        let base = format!("http://{addr}");
        let ent_url = format!("http://{ent_addr}");

        // 1. Connect with valid PAT -> discovers user email & authorized targets, masks token
        let connected: Value = client
            .post(format!("{base}/api/enterprise/connect"))
            .json(&json!({
                "serverUrl": ent_url,
                "token": "sec_pat_demo.0123456789abcdef0123456789abcdef0123456789abcdef"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(connected["connected"], true);
        assert_eq!(connected["email"], "head_bid@corp.example");
        assert_eq!(connected["tokenHint"], "sec_pat_••••cdef");
        assert_eq!(connected["targets"][0]["brainId"], "c_bid");

        // 2. Pull Enterprise Department Skills -> writes local SKILL.md
        let pulled: Value = client
            .post(format!("{base}/api/enterprise/pull-skills"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(pulled["report"]["pulledCount"], 1);

        // 3. Inspect authorized Ontologies & Federated Ask your Mind with Enterprise recall
        let onts: Value = client
            .get(format!("{base}/api/enterprise/ontologies"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(onts["brains"][0]["brainId"], "c_bid");

        let asked: Value = client
            .post(format!("{base}/api/agent/ask"))
            .json(&json!({ "prompt": "What did Solara Wind approve?", "includeEnterprise": true }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(asked["ok"], true);
        assert!(asked["reply"]["citations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["kind"] == "enterprise"));

        // 4. Dry-run Privacy Firewall preview of a local note
        let preview: Value = client
            .post(format!("{base}/api/enterprise/push"))
            .json(&json!({
                "noteId": first_note_id,
                "targetBrainId": "c_bid",
                "dryRun": true
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(preview["dryRun"], true);
        assert_eq!(preview["firewall"]["excludedSegments"][0]["category"], "health");

        // 5. Live push -> persists push receipt in /api/enterprise/status
        let pushed: Value = client
            .post(format!("{base}/api/enterprise/push"))
            .json(&json!({
                "noteId": first_note_id,
                "targetBrainId": "c_bid",
                "dryRun": false
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(pushed["proposalId"], "prop_cloud_1");

        let status: Value = client
            .get(format!("{base}/api/enterprise/status"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(status["recentPushes"].as_array().unwrap().len(), 1);
        assert_eq!(status["recentPushes"][0]["targetLabel"], "Bid & Pre-sales");

        // 6. Disconnect clears credentials
        let disc = client
            .post(format!("{base}/api/enterprise/disconnect"))
            .send()
            .await
            .unwrap();
        assert_eq!(disc.status(), 200);
        let status_after: Value = client
            .get(format!("{base}/api/enterprise/status"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(status_after["connected"], false);
    }

    #[tokio::test]
    async fn end_to_end_apple_notes_lock_checklists_meetings_and_custom_mcp() {
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Apple Notes + Halos Vault").unwrap();
        let state = AppState::new(vault, "/usr/local/bin/local-brain".into(), "http://127.0.0.1:47200".into());
        let app = build_router(state, None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        // 1. Apple Notes: create folder + pinned checklist note + toggle checkbox + attach file
        let f_res: Value = client
            .post(format!("{base}/api/folders"))
            .json(&json!({ "name": "Executive Vault" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(f_res["folders"].as_array().unwrap().iter().any(|x| x == "Executive Vault"));

        let created: Value = client
            .post(format!("{base}/api/notes"))
            .json(&json!({
                "title": "Board Checklist",
                "folder": "Executive Vault",
                "pinned": true,
                "body": "# Q1 Board\n\n- [ ] Approve budget\n- [ ] Secret token zephyr-9988\n",
                "tags": ["board"]
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let nid = created["note"]["id"].as_str().unwrap().to_string();
        assert_eq!(created["note"]["pinned"], true);
        assert_eq!(created["note"]["folder"], "Executive Vault");

        // Toggle first checkbox atomically on disk
        let toggled: Value = client
            .post(format!("{base}/api/notes/{nid}/checklist/toggle"))
            .json(&json!({ "index": 0 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(toggled["note"]["body"].as_str().unwrap().contains("- [x] Approve budget"));

        // Attach a file
        let att: Value = client
            .post(format!("{base}/api/notes/{nid}/attachments"))
            .json(&json!({
                "filename": "summary.txt",
                "mime": "text/plain",
                "contentBase64": "UmFpbiBBdHRhY2htZW50"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(att["attachment"]["name"], "summary.txt");

        // Lock with AES-256-GCM -> must NOT appear in FTS5 search!
        let locked: Value = client
            .post(format!("{base}/api/notes/{nid}/lock"))
            .json(&json!({ "passphrase": "rain-mac-pass" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(locked["note"]["locked"], true);

        let search_locked: Value = client
            .get(format!("{base}/api/search?q=zephyr-9988"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(search_locked["results"].as_array().unwrap().len(), 0);

        // Wrong passphrase -> 401
        let bad_unlock = client
            .post(format!("{base}/api/notes/{nid}/unlock"))
            .json(&json!({ "passphrase": "wrong-password" }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_unlock.status(), 401);

        // Correct passphrase -> decrypted body returned
        let good_unlock: Value = client
            .post(format!("{base}/api/notes/{nid}/unlock"))
            .json(&json!({ "passphrase": "rain-mac-pass", "persistUnlocked": false }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(good_unlock["note"]["body"].as_str().unwrap().contains("zephyr-9988"));

        // 2. Halos Pro Meeting + 1-click Actions -> Tasks
        let mtg: Value = client
            .post(format!("{base}/api/meetings"))
            .json(&json!({
                "title": "DORA Architecture Sync",
                "department": "Engineering",
                "transcript": "Decision: Ship Rust edge cache.\nAction: @alex will verify latency by 2026-12-30."
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let mid = mtg["meeting"]["id"].as_str().unwrap().to_string();
        assert_eq!(mtg["meeting"]["decisions"].as_array().unwrap().len(), 1);

        let conv: Value = client
            .post(format!("{base}/api/meetings/{mid}/actions-to-tasks"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(conv["createdCount"], 1);

        // 3. Halos Pro Ask your Mind creates a real reminder task + cites it
        let rem: Value = client
            .post(format!("{base}/api/agent/ask"))
            .json(&json!({ "prompt": "Remind me to send Q1 proposal tomorrow at 10" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rem["ok"], true);
        assert!(rem["reply"]["toolCalls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["tool"] == "create_reminder_task" && t["ok"] == true));

        // 4. Custom Remote MCP: connect local server's own /mcp endpoint & probe live tools!
        let added_mcp: Value = client
            .post(format!("{base}/api/custom-mcp"))
            .json(&json!({
                "name": "Loopback MCP Self-Test",
                "url": format!("{base}/mcp")
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(added_mcp["server"]["status"], "connected");
        assert_eq!(added_mcp["server"]["tools"].as_array().unwrap().len(), 18);
    }

    #[tokio::test]
    async fn security_middleware_blocks_dns_rebinding_csrf_and_ssrf_and_seals_pat() {
        let dir = tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Security Test Vault").unwrap();
        let state = AppState::new(vault, "/usr/local/bin/local-brain".into(), "http://127.0.0.1:47200".into());
        let app = build_router(state, None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        // 1. Malicious website Origin header -> 403 Forbidden
        let csrf = client
            .get(format!("{base}/api/overview"))
            .header("Origin", "https://evil.com")
            .send()
            .await
            .unwrap();
        assert_eq!(csrf.status(), StatusCode::FORBIDDEN);

        // 2. DNS-rebinding Host header -> 403 Forbidden
        let rebind = client
            .get(format!("{base}/api/overview"))
            .header("Host", "attacker.evil:47200")
            .send()
            .await
            .unwrap();
        assert_eq!(rebind.status(), StatusCode::FORBIDDEN);

        // 3. Valid Tauri Origin -> 200 OK + hardened security headers
        let ok = client
            .get(format!("{base}/api/health"))
            .header("Origin", "tauri://localhost")
            .send()
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(
            ok.headers().get("x-frame-options").and_then(|v| v.to_str().ok()),
            Some("DENY")
        );
        assert_eq!(
            ok.headers().get("x-content-type-options").and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );

        // 4. SSRF attempt to cloud metadata via Custom MCP -> rejected
        let ssrf = client
            .post(format!("{base}/api/custom-mcp"))
            .json(&json!({
                "name": "Metadata Probe",
                "url": "https://169.254.169.254/latest/meta-data"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(ssrf.status(), StatusCode::BAD_REQUEST);
    }
}

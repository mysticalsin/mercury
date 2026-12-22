//! Mercury's local server: the vault, assistants, connectors and the department bridge over
//! HTTP on this computer, and the interface itself. The Mac app and `local-brain serve` use it.

#![forbid(unsafe_code)]

pub mod agent;
mod background;
pub mod cloud_sync;
mod connect_routes;
pub mod custom_mcp;
pub mod enterprise;
pub mod llm;
pub mod oauth;
pub mod reply;
pub mod routes_gateway;
mod search_model;
pub mod security;
mod vault_routes;

pub use guard::secrets as keychain;
pub use workspace_core::privacy;

use std::path::PathBuf;
use std::sync::{Arc, Once, RwLock};

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use mcp_server::connect::detect_clients;
use orbs_runtime::{ALLOWED_TOOLS, EVENTS, CreateOrbRequest, RunOrbRequest, UpdateOrbRequest, create_orb, delete_orb, run_orb, update_orb};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::services::{ServeDir, ServeFile};
use workspace_core::WorkspaceVault;

use crate::enterprise::{EnterpriseConnectRequest, EnterprisePushRequest, connect_enterprise, disconnect_enterprise, load_enterprise_status, push_to_enterprise};
use crate::llm::{LlmConfig, maybe_synthesize_summary, probe_local_llms};
use crate::oauth::{PendingOAuthStore, new_pending_oauth_store};
use crate::reply::{Answer, Fault, Reply};

#[derive(Clone)]
pub struct AppState {
    pub vault: Arc<RwLock<WorkspaceVault>>,
    pub binary_path: String,
    pub public_url: String,
    pub llm_config: Arc<RwLock<LlmConfig>>,
    pub pending_oauth: PendingOAuthStore,
    clock: Arc<Once>,
}

impl AppState {
    pub fn new(vault: WorkspaceVault, binary_path: String, public_url: String) -> Self {
        Self {
            vault: Arc::new(RwLock::new(vault)),
            binary_path,
            public_url,
            llm_config: Arc::new(RwLock::new(LlmConfig::default())),
            pending_oauth: new_pending_oauth_store(),
            clock: Arc::new(Once::new()),
        }
    }

    pub(crate) fn current_vault(&self) -> WorkspaceVault {
        self.vault.read().expect("vault lock").clone()
    }

    /// Works on the vault's files away from the threads that answer requests.
    pub(crate) async fn work<T: Send + 'static>(&self, work: impl FnOnce(&WorkspaceVault) -> Result<T, Fault> + Send + 'static) -> Result<T, Fault> {
        let vault = self.current_vault();
        let done = tokio::task::spawn_blocking(move || work(&vault)).await;
        done.unwrap_or_else(|_| Err(Fault::new(StatusCode::INTERNAL_SERVER_ERROR, "Mercury could not finish this because of an error of its own.")))
    }

    /// Starts the automations that wait for something new.
    pub(crate) fn announce(&self, event: &'static str, id: &str) {
        let (vault, id) = (self.current_vault(), id.to_string());
        tokio::task::spawn_blocking(move || {
            for outcome in orbs_runtime::run_event(&vault, event, &id) {
                if let Err(why) = outcome {
                    tracing::warn!("An automation for {event} did not run: {why}");
                }
            }
        });
    }
}

/// Every route of Mercury's own features. Inside a runtime it also starts the clock for
/// automations and connected apps, once for each state.
pub fn build_router(state: AppState, static_dir: Option<PathBuf>) -> Router {
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let app = state.clone();
        state.clock.call_once(|| drop(runtime.spawn(background::run(app))));
    }
    let api = Router::new()
        .route("/api/health", get(api_health))
        .route("/api/overview", get(api_overview))
        .route("/api/vault/switch", post(api_switch_vault))
        .route("/api/orbs", get(api_list_orbs).post(api_create_orb))
        .route("/api/orbs/{id}", patch(api_patch_orb).delete(api_delete_orb))
        .route("/api/orbs/{id}/run", post(api_run_orb))
        .route("/api/genui", post(api_genui))
        .route("/api/enterprise/status", get(api_enterprise_status))
        .route("/api/enterprise/connect", post(api_enterprise_connect))
        .route("/api/enterprise/disconnect", post(api_enterprise_disconnect))
        .route("/api/enterprise/push", post(api_enterprise_push))
        .route("/api/connect/status", get(api_connect_status))
        .route("/api/connect/llm", post(api_set_llm_config))
        .merge(vault_routes::router())
        .merge(connect_routes::router())
        .merge(routes_gateway::gateway_router())
        .layer(middleware::from_fn_with_state(state.clone(), only_with_the_vault))
        .with_state(state);
    let app = match static_dir.filter(|d| d.exists()) {
        Some(dir) => {
            let index = dir.join("index.html");
            api.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)))
        }
        None => api,
    };
    app.layer(middleware::from_fn(security::local_security_middleware))
}

/// Settings and conversations are files in the vault too.
async fn only_with_the_vault(State(app): State<AppState>, request: axum::extract::Request, next: middleware::Next) -> Response {
    let path = request.uri().path();
    let changes = request.method() != axum::http::Method::GET || path.ends_with("/callback");
    if changes && path.starts_with("/api/") && path != "/api/vault/switch" && let Err(away) = app.work(|v| Ok(v.present()?)).await {
        return away.into_response();
    }
    next.run(request).await
}

async fn api_health(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    let manifest = vault.load_manifest();
    Json(json!({
        "ok": true,
        "app": "mercury",
        "version": env!("CARGO_PKG_VERSION"),
        "workspace": manifest.name,
        "workspacePath": vault.root().display().to_string(),
        "mcpEndpoint": format!("{}/mcp", st.public_url)
    }))
}

fn overview(vault: &WorkspaceVault) -> workspace_core::VaultOverview {
    vault.overview(load_enterprise_status(vault.root()).connected)
}

async fn api_overview(State(st): State<AppState>) -> Answer {
    st.work(|v| Ok(Json(json!(overview(v))))).await
}

#[derive(Deserialize)]
struct SwitchVaultReq {
    path: String,
    #[serde(default)]
    name: Option<String>,
}

async fn api_switch_vault(State(st): State<AppState>, Json(req): Json<SwitchVaultReq>) -> Answer {
    let (vault, overview) = st
        .work(move |_| {
            let path = req.path.trim();
            let path = match path.strip_prefix("~/").and_then(|rest| Some(directories::UserDirs::new()?.home_dir().join(rest))) {
                Some(path) => path,
                None => PathBuf::from(path),
            };
            if !path.is_absolute() {
                return Err(Fault::new(StatusCode::UNPROCESSABLE_ENTITY, "Write the whole path of the folder, starting with / or ~/."));
            }
            let vault = WorkspaceVault::open_or_init(&path, req.name.as_deref().unwrap_or("Mercury"))?;
            let overview = overview(&vault);
            Ok((vault, overview))
        })
        .await?;
    *st.vault.write().expect("vault write lock") = vault;
    Ok(Json(json!({ "ok": true, "overview": overview })))
}

async fn api_list_orbs(State(st): State<AppState>) -> Answer {
    st.work(|v| {
        let (orbs, runs) = v.load_orbs();
        let described = |list: &[(&str, &str)]| -> Vec<Value> { list.iter().map(|(id, about)| json!({ "id": id, "description": about })).collect() };
        Ok(Json(json!({ "orbs": orbs, "runs": runs, "toolCatalog": described(ALLOWED_TOOLS), "events": described(EVENTS) })))
    })
    .await
}

async fn api_create_orb(State(st): State<AppState>, Json(req): Json<CreateOrbRequest>) -> Reply {
    let orb = st.work(move |v| Ok(create_orb(v, req)?)).await?;
    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "orb": orb }))).into_response())
}

async fn api_patch_orb(State(st): State<AppState>, AxumPath(id): AxumPath<String>, Json(req): Json<UpdateOrbRequest>) -> Answer {
    st.work(move |v| Ok(Json(json!({ "ok": true, "orb": update_orb(v, &id, req)? })))).await
}

async fn api_delete_orb(State(st): State<AppState>, AxumPath(id): AxumPath<String>) -> Answer {
    st.work(move |v| if delete_orb(v, &id)? { Ok(Json(json!({ "ok": true, "deleted": id }))) } else { Err(Fault::missing("automation")) }).await
}

async fn api_run_orb(State(st): State<AppState>, AxumPath(id): AxumPath<String>, Json(req): Json<RunOrbRequest>) -> Answer {
    let done = st.work(move |v| Ok(run_orb(v, &id, req)?)).await?;
    Ok(Json(json!({ "ok": true, "deduplicated": done.deduplicated, "run": done.run, "created_tasks": done.created_tasks })))
}

#[derive(Deserialize)]
struct GenUiReq {
    #[serde(default)]
    prompt: String,
}

async fn api_genui(State(st): State<AppState>, Json(req): Json<GenUiReq>) -> Json<Value> {
    let vault = st.current_vault();
    let llm_cfg = st.llm_config.read().expect("llm lock").clone();
    let ov = overview(&vault);
    let brief = format!(
        "{} notes, {} tasks, {} automations, {} skills",
        ov.notes.len(),
        ov.tasks.len(),
        ov.orbs.len(),
        ov.skills.len()
    );
    let (planner, llm_summary) = maybe_synthesize_summary(&req.prompt, &brief, &llm_cfg).await;
    let doc = vault.generate_genui(&req.prompt, &planner, llm_summary);
    Json(serde_json::to_value(doc).unwrap_or_default())
}

async fn api_connect_status(State(st): State<AppState>) -> Json<Value> {
    let vault = st.current_vault();
    let vault_path = vault.root().display().to_string();
    let clients = detect_clients(&st.binary_path, &vault_path, &st.public_url);
    let llms = probe_local_llms().await;
    let active_llm = st.llm_config.read().expect("llm lock").clone();
    Json(json!({
        "vaultPath": vault_path,
        "binaryPath": st.binary_path,
        "mcpHttpUrl": format!("{}/mcp", st.public_url),
        "clients": clients,
        "localLlms": llms,
        "activeLlm": {
            "provider": active_llm.provider.unwrap_or_else(|| "rust-local".into()),
            "endpoint": active_llm.endpoint,
            "model": active_llm.model,
            "hasApiKey": active_llm.api_key.as_deref().map(|s| !s.is_empty()).unwrap_or(false)
        }
    }))
}

async fn api_set_llm_config(State(st): State<AppState>, Json(cfg): Json<LlmConfig>) -> Json<Value> {
    *st.llm_config.write().expect("llm write lock") = cfg;
    Json(json!({ "ok": true }))
}

async fn api_enterprise_status(State(st): State<AppState>) -> Json<Value> {
    Json(json!(load_enterprise_status(st.current_vault().root())))
}

async fn api_enterprise_connect(State(st): State<AppState>, Json(req): Json<EnterpriseConnectRequest>) -> Answer {
    Ok(Json(json!(connect_enterprise(st.current_vault().root(), req).await?)))
}

async fn api_enterprise_disconnect(State(st): State<AppState>) -> Answer {
    disconnect_enterprise(st.current_vault().root())?;
    Ok(Json(json!({ "ok": true })))
}

async fn api_enterprise_push(State(st): State<AppState>, Json(req): Json<EnterprisePushRequest>) -> Answer {
    Ok(Json(push_to_enterprise(&st.current_vault(), req).await?))
}

#[cfg(test)]
mod tests;

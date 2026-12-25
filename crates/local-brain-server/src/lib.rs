//! Mercury's local server: the vault, assistants, connectors and the department bridge over
//! HTTP on this computer, and the interface itself. The Mac app and `local-brain serve` use it.

#![forbid(unsafe_code)]

pub mod agent;
pub mod auth;
mod background;
mod body;
pub mod cloud_sync;
pub mod command_vault;
pub mod crew;
mod connect_routes;
pub mod custom_mcp;
pub mod enterprise;
pub mod enterprise_admin;
pub mod llm;
mod model_routes;
pub mod oauth;
pub mod reply;
pub mod routes_gateway;
mod search_model;
#[cfg(test)]
mod secret_tests;
pub mod security;
pub mod share;
pub mod telemetry;
pub mod tenant_guard;
mod vault_routes;
#[cfg(feature = "voice")]
pub mod voice_routes;

pub use guard::secrets as keychain;
pub use workspace_core::privacy;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once, RwLock};

use agent_engine::Registry;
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
use tokio_util::sync::CancellationToken;
use tower_http::services::{ServeDir, ServeFile};
use workspace_core::WorkspaceVault;
use workspace_core::tenant::{DeploymentMode, LOCAL_TENANT_ID, TenantId, is_blocked_host_path};

use crate::enterprise::{EnterpriseConnectRequest, EnterprisePushRequest, connect_enterprise, disconnect_enterprise, load_enterprise_status, push_to_enterprise};
use crate::llm::{LlmConfig, probe_local_llms};
use crate::oauth::{PendingOAuthStore, new_pending_oauth_store};
use crate::reply::{Answer, Fault, Reply};

/// The providers of the workspace they were opened for.
type OpenRegistry = Arc<Mutex<Option<(PathBuf, Arc<Registry>)>>>;

#[derive(Clone)]
pub struct AppState {
    pub vault: Arc<RwLock<WorkspaceVault>>,
    /// Per-tenant isolated vault pool (`<base_vault>/tenants/<tenant_id>/`) for multi-tenant SaaS & non-local tenants.
    pub tenant_vaults: Arc<RwLock<HashMap<String, WorkspaceVault>>>,
    /// Optional shared Crew store receiving WORM `audit_ledger` entries from Vault/Share/Enterprise routes.
    pub audit_store: Option<Arc<crew_core::Store>>,
    pub binary_path: String,
    pub public_url: String,
    registry: OpenRegistry,
    pub pending_oauth: PendingOAuthStore,
    clock: Arc<Once>,
    #[cfg(feature = "voice")]
    pub voice: Arc<voice::Voice>,
    pub shares: share::ShareRegistry,
    pub deployment_mode: DeploymentMode,
    pub metrics: Arc<telemetry::Metrics>,
    pub unlock_lockout: tenant_guard::UnlockLockout,
    pub closing: CancellationToken,
}

impl AppState {
    pub fn new(vault: WorkspaceVault, binary_path: String, public_url: String) -> Self {
        Self::with_mode_and_metrics(
            vault,
            binary_path,
            public_url,
            DeploymentMode::LocalDesktop,
            telemetry::Metrics::new(DeploymentMode::LocalDesktop),
        )
    }

    pub fn with_mode_and_metrics(
        vault: WorkspaceVault,
        binary_path: String,
        public_url: String,
        deployment_mode: DeploymentMode,
        metrics: Arc<telemetry::Metrics>,
    ) -> Self {
        Self {
            vault: Arc::new(RwLock::new(vault)),
            tenant_vaults: Arc::new(RwLock::new(HashMap::new())),
            audit_store: None,
            binary_path,
            public_url,
            registry: Arc::default(),
            pending_oauth: new_pending_oauth_store(),
            clock: Arc::new(Once::new()),
            #[cfg(feature = "voice")]
            voice: voice::Voice::open(voice_routes::folder()),
            shares: share::ShareRegistry::default(),
            deployment_mode,
            metrics,
            unlock_lockout: tenant_guard::UnlockLockout::new(),
            closing: CancellationToken::new(),
        }
    }

    /// Attaches the Crew SQLite store so Vault/Note/Share/Enterprise routes emit WORM `audit_ledger` receipts.
    pub fn with_audit_store(mut self, store: Arc<crew_core::Store>) -> Self {
        self.audit_store = Some(store);
        self
    }

    /// Resolves the isolated `WorkspaceVault` for the active request's `TenantId`:
    /// - In `LocalDesktop` on `tnt_local`, returns the primary user vault.
    /// - In `SaasMultiTenant` or for any non-local `TenantId`, returns/opens `<base_vault>/tenants/<tid>/`
    ///   so notes, FTS5 search, tasks, meetings, orbs, and attachments are 100% isolated per tenant.
    pub(crate) fn current_vault(&self) -> WorkspaceVault {
        if let Some(tid_raw) = auth::current_tenant_id()
            && (self.deployment_mode == DeploymentMode::SaasMultiTenant || tid_raw != LOCAL_TENANT_ID)
            && let Ok(tid) = TenantId::parse(&tid_raw)
        {
            return self.vault_for_tenant(&tid);
        }
        self.vault.read().expect("vault lock").clone()
    }

    pub fn vault_for_tenant(&self, tid: &TenantId) -> WorkspaceVault {
        if tid.is_local() && self.deployment_mode != DeploymentMode::SaasMultiTenant {
            return self.vault.read().expect("vault lock").clone();
        }
        if let Some(existing) = self
            .tenant_vaults
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(tid.as_str())
            .cloned()
        {
            return existing;
        }
        let base_root = self.vault.read().expect("vault lock").root().to_path_buf();
        let tenant_dir = base_root.join("tenants").join(tid.as_str());
        let label = format!("Mercury ({})", tid.as_str());
        match WorkspaceVault::open_or_init(&tenant_dir, &label) {
            Ok(opened) => {
                let mut map = self.tenant_vaults.write().unwrap_or_else(|e| e.into_inner());
                map.entry(tid.as_str().to_string())
                    .or_insert_with(|| opened.clone())
                    .clone()
            }
            Err(err) => {
                tracing::error!(tenant_id = %tid.as_str(), error = %err, "Failed to open per-tenant vault");
                self.vault.read().expect("vault lock").clone()
            }
        }
    }

    /// Records a tamper-evident WORM audit receipt into `audit_ledger` (no-op when standalone without Crew store).
    pub(crate) fn audit(
        &self,
        action: &'static str,
        resource_kind: &'static str,
        resource_id: impl Into<String>,
        decision: &'static str,
        detail: Value,
    ) {
        if self.audit_store.is_none() {
            return;
        }
        let tid = auth::current_tenant_id().unwrap_or_else(|| LOCAL_TENANT_ID.to_string());
        let actor = auth::current_actor().unwrap_or_else(|| crew_core::workspaces::LOCAL.to_string());
        let auth_method = auth::current_auth_method().unwrap_or_else(|| "session".to_string());
        self.audit_for_tenant(&tid, &actor, &auth_method, action, resource_kind, resource_id, decision, detail);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn audit_for_tenant(
        &self,
        tenant_id: &str,
        actor: &str,
        auth_method: &str,
        action: &'static str,
        resource_kind: &'static str,
        resource_id: impl Into<String>,
        decision: &'static str,
        detail: Value,
    ) {
        let Some(store) = self.audit_store.clone() else {
            return;
        };
        let tid = tenant_id.to_string();
        let actor = actor.to_string();
        let trace = auth::current_trace_id().unwrap_or_else(|| "vault".to_string());
        let auth_method = auth_method.to_string();
        let resource_id = resource_id.into();
        tokio::task::spawn_blocking(move || {
            crew_core::tenancy::record_audit_best_effort(
                &store,
                crew_core::tenancy::AuditEventInput {
                    tenant_id: &tid,
                    trace_id: &trace,
                    workspace_id: "",
                    caller_id: &actor,
                    subject_id: &actor,
                    auth_method: &auth_method,
                    action,
                    resource_kind,
                    resource_id: &resource_id,
                    decision,
                    detail,
                },
            );
        });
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
        .merge(share::router())
        .merge(connect_routes::router())
        .merge(model_routes::router())
        .merge(routes_gateway::gateway_router())
        .layer(middleware::from_fn_with_state(state.clone(), only_with_the_vault));
    #[cfg(feature = "voice")]
    // Speech needs no vault, so it stays outside the check above.
    let api = api.merge(voice_routes::routes());
    let api = api.with_state(state);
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
    let mut out = json!({
        "ok": true,
        "app": "mercury",
        "version": env!("CARGO_PKG_VERSION"),
        "mode": st.deployment_mode.as_str(),
        "workspace": manifest.name,
        "mcpEndpoint": format!("{}/mcp", st.public_url)
    });
    if st.deployment_mode.allows_host_desktop_caps() {
        out["workspacePath"] = json!(vault.root().display().to_string());
    }
    Json(out)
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
    if !st.deployment_mode.allows_host_desktop_caps() {
        return Err(Fault::new(
            StatusCode::FORBIDDEN,
            "Switching arbitrary host vault directories is disabled in On-Prem and SaaS deployments.",
        ));
    }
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
            if let Some(why) = is_blocked_host_path(&path) {
                return Err(Fault::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("That system or credential directory cannot be opened as a Mercury vault ({why})."),
                ));
            }
            crew::launch::workspace_file(&path).map_err(|error| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, error.message))?;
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
    let ov = overview(&vault);
    let brief = format!(
        "{} notes, {} tasks, {} automations, {} skills",
        ov.notes.len(),
        ov.tasks.len(),
        ov.orbs.len(),
        ov.skills.len()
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
    let target = req.target_brain_id.clone();
    let dry_run = req.dry_run;
    match push_to_enterprise(&st.current_vault(), req).await {
        Ok(res) => {
            st.audit(
                "enterprise.push",
                "department_brain",
                target,
                "ALLOW",
                json!({ "dryRun": dry_run }),
            );
            Ok(Json(res))
        }
        Err(err) => {
            st.audit(
                "enterprise.push",
                "department_brain",
                target,
                "DENY",
                json!({ "dryRun": dry_run, "status": err.status.as_u16() }),
            );
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests;

//! Mercury's local server: the vault, assistants, connectors and the department bridge over
//! HTTP on this computer, and the interface itself. The Mac app and `local-brain serve` use it.

#![forbid(unsafe_code)]

/// The first thing a program that serves Mercury does: see `workspace_core::reading`.
pub use crew_core::office::answer_if_asked as answer_if_reading_files;
pub mod admin;
pub mod agent;
pub mod auth;
mod meeting_keep;
mod background;
mod body;
pub mod cloud_sync;
pub mod crew;
mod closed_routes;
pub mod company_link;
mod connect_routes;
mod folder_routes;
pub mod custom_mcp;
pub mod diagnostics;
pub mod door;
pub mod enterprise;
pub mod enterprise_admin;
mod hand;
mod import_routes;
pub mod llm;
pub mod oauth;
mod public;
#[cfg(all(test, feature = "desk"))]
mod policy_tests;
pub mod reply;
mod rest;
pub mod routes_gateway;
mod search_model;
mod step_routes;
pub mod shared_tools;
#[cfg(test)]
mod secret_tests;
pub mod security;
pub mod share;
pub mod telemetry;
pub mod tenant_guard;
mod note_routes;
mod vault_routes;
#[cfg(feature = "desk")]
pub mod voice_routes;

pub use crew_core::proof::Identity;
pub use guard::secrets as keychain;
pub use rest::heard_out;
pub use crew_core::retrieval::{self, Source, Weights};
#[cfg(feature = "desk")]
pub use voice::recorder;
pub use workspace_core::privacy;

/// Tells the server where the desktop app keeps the models it carries, so speech and meaning search can
/// use them without a download once the person asks. Call it before the server opens.
pub fn use_bundled_models(dir: std::path::PathBuf) {
    #[cfg(feature = "desk")]
    voice::models::use_bundled_models(dir.clone());
    workspace_core::embed::use_bundled_models(dir);
}

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once, OnceLock, RwLock};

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

/// Present when a stored key may only be replaced after a proof of identity.
pub(crate) type Due = Option<axum::Extension<crew::identity::ProofDue>>;

/// The providers of the workspace they were opened for.
type OpenRegistry = Arc<Mutex<Option<(PathBuf, Arc<Registry>)>>>;

#[derive(Clone)]
pub struct AppState {
    pub vault: Arc<RwLock<WorkspaceVault>>,
    /// Per-tenant isolated vault pool (`<base_vault>/tenants/<tenant_id>/`) for multi-tenant SaaS & non-local tenants.
    pub tenant_vaults: Arc<RwLock<HashMap<String, WorkspaceVault>>>,
    /// Optional shared Crew store receiving WORM `audit_ledger` entries from Vault/Enterprise routes.
    pub audit_store: Option<Arc<crew_core::Store>>,
    pub binary_path: String,
    pub public_url: String,
    registry: OpenRegistry,
    /// On a server: the company's folder, whose privacy setting counts instead of the vault's own.
    company_settings: Arc<OnceLock<PathBuf>>,
    pub pending_oauth: PendingOAuthStore,
    clock: Arc<Once>,
    #[cfg(feature = "desk")]
    pub voice: Arc<voice::Voice>,
    /// What else has to happen after a note was locked or unlocked.
    pub(crate) note_locks: Arc<OnceLock<NoteLocks>>,
    /// The day in the time zone the person chose. Unset, or `None`, goes by this computer's.
    pub(crate) chosen_day: Arc<OnceLock<ChosenDay>>,
    /// The workspace whose Brain outside tools reach, once one is open.
    pub(crate) company: Arc<OnceLock<shared_tools::Shared>>,
    /// The workspaces and the person that search and Ask answer for, beside the files of the vault.
    person: Arc<OnceLock<(Arc<crew_core::Store>, String)>>,
    /// When a window last asked what changed in the folder.
    pub(crate) asked: Arc<std::sync::Mutex<Option<std::time::Instant>>>,
    /// Held while an archive of this person is sent and unpacked.
    arriving: Arc<tokio::sync::Mutex<()>>,
    pub deployment_mode: DeploymentMode,
    pub metrics: Arc<telemetry::Metrics>,
    pub unlock_lockout: tenant_guard::UnlockLockout,
    shares: share::ShareRegistry,
    pub closing: CancellationToken,
}

pub(crate) type ChosenDay = Box<dyn Fn() -> Option<chrono::NaiveDate> + Send + Sync>;
pub(crate) type NoteLocks = Box<dyn Fn() -> Result<(), String> + Send + Sync>;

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
            company_settings: Arc::default(),
            pending_oauth: new_pending_oauth_store(),
            clock: Arc::new(Once::new()),
            #[cfg(feature = "desk")]
            voice: voice::Voice::open(voice_routes::folder()),
            note_locks: Arc::default(),
            chosen_day: Arc::default(),
            asked: Arc::default(),
            arriving: Arc::default(),
            company: Arc::default(),
            person: Arc::default(),
            deployment_mode,
            metrics,
            unlock_lockout: tenant_guard::UnlockLockout::new(),
            shares: share::ShareRegistry::default(),
            closing: CancellationToken::new(),
        }
    }

    /// Attaches the Crew SQLite store so Vault/Note/Enterprise routes emit WORM `audit_ledger` receipts.
    pub fn with_audit_store(mut self, store: Arc<crew_core::Store>) -> Self {
        self.audit_store = Some(store);
        self
    }

    /// Uses these providers for the open vault instead of reading its own: a server has the company's.
    pub(crate) fn use_registry(&self, registry: Arc<Registry>) {
        let root = self.current_vault().root().to_owned();
        *self.registry.lock().expect("registry lock") = Some((root, registry));
    }

    /// Reads and saves the privacy setting in this folder: a server has one for the company.
    pub(crate) fn use_settings(&self, folder: PathBuf) {
        let _ = self.company_settings.set(folder);
    }

    /// Where the privacy setting of this vault lives.
    pub(crate) fn settings_root(&self, vault: &WorkspaceVault) -> PathBuf {
        self.company_settings.get().cloned().unwrap_or_else(|| vault.root().to_owned())
    }

    /// Whether `new` bytes may come into these notes: the disk has room, and so has the person.
    pub(crate) fn room(&self, new: u64) -> Result<(), Fault> {
        let Some((store, person)) = self.person.get() else { return Ok(()) };
        store.read(|db| crew_core::headroom::ask(db, &store.config, person, new)).map_err(|error| {
            let status = StatusCode::from_u16(error.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            Fault::new(status, error.message)
        })
    }

    /// Lets keys that cover the company Brain reach this workspace, as `actor`.
    pub fn share_workspace(&self, store: Arc<crew_core::Store>, actor: &str) {
        self.answer_for(store.clone(), actor);
        let _ = self.company.set(shared_tools::Shared::App(store, actor.into()));
    }

    /// Lets search and Ask find what `person` may know in the Brain of their workspaces.
    pub(crate) fn answer_for(&self, store: Arc<crew_core::Store>, person: &str) {
        let _ = self.person.set((store, person.into()));
    }

    /// What the one search reads for a question: the person's records in all of their workspaces, the
    /// files of `vault`, and how much each thing counts. Locked notes are not among them.
    pub(crate) fn sources(&self, vault: Option<&WorkspaceVault>, query: &str) -> (Vec<Source>, Weights) {
        let theirs = self.person.get().and_then(|(store, person)| {
            retrieval::gather(store, person, None, vault, query).map_err(|why| tracing::warn!("search: {why}")).ok()
        });
        theirs.unwrap_or_else(|| (vault.map(|vault| retrieval::notes(vault, query)).unwrap_or_default(), Weights::default()))
    }

    /// Adds the person's people, companies and projects to the mind graph.
    pub(crate) fn draw_records(&self, graph: &mut workspace_core::HindsightGraphPayload) {
        let Some((store, person)) = self.person.get() else { return };
        match crew_core::records::drawn(store, person) {
            Ok(records) => workspace_core::add_records(graph, &records),
            Err(why) => tracing::warn!("records in the graph: {why}"),
        }
    }

    pub(crate) fn note_locks_changed(&self) -> Result<(), String> {
        self.note_locks.get().map_or(Ok(()), |tell| tell())
    }

    /// What reads a page here: the running workspace's own rules when there is one.
    pub(crate) fn web_config(&self, vault: &WorkspaceVault) -> Arc<crew_core::Config> {
        match self.company.get() {
            Some(shared_tools::Shared::App(store, _)) if !guard::policy::on_server() => store.config.clone(),
            _ => Arc::new(crew_core::Config { vault: Some(self.settings_root(vault)), ..Default::default() }),
        }
    }

    /// Resolves the isolated `WorkspaceVault` for the active request's `TenantId` fail-closed.
    /// Never falls back to the primary root vault for a non-local tenant if tenant vault open fails.
    pub(crate) fn try_current_vault(&self) -> Result<WorkspaceVault, Fault> {
        if let Some(tid_raw) = auth::current_tenant_id()
            && (self.deployment_mode == DeploymentMode::SaasMultiTenant || tid_raw != LOCAL_TENANT_ID)
        {
            let tid = TenantId::parse(&tid_raw).map_err(|why| Fault::new(StatusCode::BAD_REQUEST, why))?;
            return self.try_vault_for_tenant(&tid);
        }
        Ok(self.vault.read().expect("vault lock").clone())
    }

    pub(crate) fn current_vault(&self) -> WorkspaceVault {
        if let Some(tid_raw) = auth::current_tenant_id()
            && (self.deployment_mode == DeploymentMode::SaasMultiTenant || tid_raw != LOCAL_TENANT_ID)
            && let Ok(tid) = TenantId::parse(&tid_raw)
            && let Ok(v) = self.try_vault_for_tenant(&tid)
        {
            return v;
        }
        self.vault.read().expect("vault lock").clone()
    }

    pub fn try_vault_for_tenant(&self, tid: &TenantId) -> Result<WorkspaceVault, Fault> {
        if tid.is_local() && self.deployment_mode != DeploymentMode::SaasMultiTenant {
            return Ok(self.vault.read().expect("vault lock").clone());
        }
        if let Some(existing) = self
            .tenant_vaults
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(tid.as_str())
            .cloned()
        {
            return Ok(existing);
        }
        let base_root = self.vault.read().expect("vault lock").root().to_path_buf();
        let tenant_dir = base_root.join("tenants").join(tid.as_str());
        let label = format!("Mercury ({})", tid.as_str());
        let opened = WorkspaceVault::open_or_init(&tenant_dir, &label).map_err(|err| {
            tracing::error!(tenant_id = %tid.as_str(), error = %err, "Failed to open per-tenant vault");
            Fault::new(StatusCode::SERVICE_UNAVAILABLE, "Tenant vault could not be opened.")
        })?;
        let mut map = self.tenant_vaults.write().unwrap_or_else(|e| e.into_inner());
        Ok(map.entry(tid.as_str().to_string()).or_insert_with(|| opened.clone()).clone())
    }

    pub fn vault_for_tenant(&self, tid: &TenantId) -> WorkspaceVault {
        self.try_vault_for_tenant(tid)
            .expect("tenant vault initialization failed")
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

    /// The same vault with the person's day. It reads their settings, so not on a thread that
    /// answers requests.
    fn dated(&self, vault: WorkspaceVault) -> WorkspaceVault {
        vault.on_day(self.chosen_day.get().and_then(|day| day()))
    }

    /// The model providers of the open workspace. Everything that uses a model shares this one.
    pub fn registry(&self) -> Result<Arc<Registry>, String> {
        Ok(self.opened_registry()?.1)
    }

    /// The open vault and its own providers. Taken together, so a switch in between cannot pair
    /// the notes of one vault with the privacy setting of another.
    pub(crate) fn opened_registry(&self) -> Result<(WorkspaceVault, Arc<Registry>), String> {
        let vault = self.try_current_vault().map_err(|f| f.message)?;
        let registry = self.registry_of(vault.root())?;
        Ok((vault, registry))
    }

    /// [`AppState::opened_registry`], away from the threads that answer requests.
    pub(crate) async fn opened(&self) -> Result<(WorkspaceVault, Arc<Registry>), String> {
        let app = self.clone();
        let opened = tokio::task::spawn_blocking(move || app.opened_registry().map(|(vault, registry)| (app.dated(vault), registry))).await;
        opened.unwrap_or_else(|_| Err("Mercury could not open the model providers.".into()))
    }

    fn registry_of(&self, root: &std::path::Path) -> Result<Arc<Registry>, String> {
        let mut open = self.registry.lock().expect("registry lock");
        if let Some((at, registry)) = &*open
            && at == root
        {
            return Ok(registry.clone());
        }
        let registry = Arc::new(llm::open_registry(root)?);
        *open = Some((root.to_owned(), registry.clone()));
        Ok(registry)
    }

    /// Works on the vault's files away from the threads that answer requests.
    pub(crate) async fn work<T: Send + 'static>(&self, work: impl FnOnce(&WorkspaceVault) -> Result<T, Fault> + Send + 'static) -> Result<T, Fault> {
        let (app, vault) = (self.clone(), self.try_current_vault()?);
        let done = tokio::task::spawn_blocking(move || work(&app.dated(vault))).await;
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
        state.clock.call_once(|| {
            drop(runtime.spawn(folder_routes::watch(app.clone())));
            #[cfg(feature = "desk")]
            {
                crew::meetings::connect(&app);
                drop(runtime.spawn(crew::meetings::watch(app.clone(), app.voice.events.subscribe())));
            }
            drop(runtime.spawn(background::run(app)));
        });
    }
    let api = api_router(state);
    let app = match static_dir.filter(|d| d.exists()) {
        Some(dir) => {
            let index = dir.join("index.html");
            api.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)))
        }
        None => api,
    };
    app.layer(middleware::from_fn(hand::by_hand)).layer(middleware::from_fn(security::local_security_middleware))
}

/// The routes alone: no clock, and nothing yet that asks who is calling.
pub(crate) fn api_router(state: AppState) -> Router {
    let router = Router::new()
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
        .route("/api/connect/llm", get(api_llm_choice).post(api_set_llm_config))
        .merge(vault_routes::router()) .merge(closed_routes::router()) .merge(note_routes::router()) .merge(folder_routes::router()) .merge(crew::meetings::router())
        .merge(connect_routes::router())
        .merge(share::router())
        .merge(company_link::router())
        .merge(routes_gateway::gateway_router())
        .merge(import_routes::router())
        .layer(middleware::from_fn_with_state(state.clone(), only_with_the_vault));
    // Speech needs no vault, so it stays outside the check above.
    #[cfg(feature = "desk")]
    let router = router.merge(
        voice_routes::routes()
            .route_layer(middleware::from_fn_with_state(state.clone(), hand::speech_rules))
            // Outermost, so that only the app is ever asked a question.
            .route_layer(middleware::from_fn(voice_routes::only_from_the_app)),
    );
    router
        .with_state(state)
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
    let mut overview = vault.overview(load_enterprise_status(vault.root()).connected);
    // Nothing is synced from a computer of the server's own.
    if guard::policy::on_server() {
        overview.smart_folders.retain(|folder| folder.source_app.as_deref() != Some("mac-synced"));
    }
    overview
}

async fn api_overview(State(st): State<AppState>) -> Answer {
    st.work(|v| Ok(Json(folder_routes::light(overview(v))))).await
}

#[derive(Deserialize)]
struct SwitchVaultReq {
    path: String,
    #[serde(default)]
    name: Option<String>,
    /// Which of two folders with one identity is the copy: "this" one or the "other".
    #[serde(default)]
    copy: Option<String>,
}

/// Saves the choice of vault and opens it. Two switches at once would otherwise be able to remember
/// one vault and leave the other open.
fn take_over(open: &RwLock<WorkspaceVault>, vault: WorkspaceVault, remember: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    // The saved choice belongs to the whole process, and so does the turn to change it.
    static SWITCHING: Mutex<()> = Mutex::new(());
    let _turn = SWITCHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    remember(vault.root())?;
    *open.write().expect("vault write lock") = vault;
    Ok(())
}

async fn api_switch_vault(State(st): State<AppState>, Json(req): Json<SwitchVaultReq>) -> Answer {
    if !st.deployment_mode.allows_host_desktop_caps() {
        return Err(Fault::new(
            StatusCode::FORBIDDEN,
            "Switching arbitrary host vault directories is disabled in On-Prem and SaaS deployments.",
        ));
    }
    let app = st.clone();
    let overview = st
        .work(move |old| {
            guard::policy::never_on_a_server("Switching the notes folder")
                .map_err(|why| Fault::new(StatusCode::FORBIDDEN, why.message))?;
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
            // One folder under one name, whatever was typed: its state and its sign-ins go by it.
            let path = workspace_core::state::settled(&path);
            workspace_core::state::keep_apart(&path).map_err(|why| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, why))?;
            crew::launch::workspace_file(&path).map_err(|error| Fault::new(StatusCode::UNPROCESSABLE_ENTITY, error.message))?;
            if let Some(other) = workspace_core::state::twin_of(&path) {
                let Some(copy) = req.copy.as_deref().filter(|copy| ["this", "other"].contains(copy)) else {
                    let question = "These two folders carry the same identity, so one is a copy of the other. Say which one is the copy. It gets an identity of its own, and the other keeps the Brain, sign-ins and locks.";
                    return Err(Fault::new(StatusCode::CONFLICT, question).with("twin", other.display().to_string()));
                };
                workspace_core::state::settle_twin(&path, copy == "this")
                    .map_err(|why| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, format!("The identity of the copy could not be changed. {why}")))?;
            }
            let vault = WorkspaceVault::open_or_init(&path, req.name.as_deref().unwrap_or("Mercury"))?;
            let overview = overview(&vault.on_day(Some(old.today())));
            // Locks that arrived from another computer are recorded while their vault is still open.
            if let Err(why) = app.note_locks_changed() {
                tracing::warn!("Before a switch of vaults: {why}");
            }
            crew_core::actions::carry(app.current_vault().root(), vault.root());
            take_over(&app.vault, vault, workspace_core::state::remember_vault).map_err(|why| {
                Fault::new(StatusCode::INTERNAL_SERVER_ERROR, format!("Your choice of folder could not be saved, so nothing was changed. {why}"))
            })?;
            // Its notes may have been locked while another vault was open.
            if let Err(why) = app.note_locks_changed() {
                tracing::warn!("After a switch of vaults: {why}");
            }
            Ok(overview)
        })
        .await?;
    Ok(Json(json!({ "ok": true, "overview": folder_routes::light(overview) })))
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

/// What a typed question on the Canvas lists: what Ask and the search box would list.
fn canvas_hits(vault: &WorkspaceVault, prompt: &str) -> Vec<workspace_core::search::SearchHit> {
    let sources = retrieval::notes(vault, prompt);
    let hits = if prompt.trim().is_empty() { Vec::new() } else { retrieval::rank(&sources, workspace_core::embed::installed().as_deref(), prompt, Weights::default(), false, 12) };
    hits.into_iter().map(|h| workspace_core::search::SearchHit { kind: h.store, id: h.id, path: h.path, title: h.title, snippet: h.passage, score: h.score, tags: Vec::new() }).collect()
}

async fn api_genui(State(st): State<AppState>, Json(req): Json<GenUiReq>) -> Answer {
    let settings = st.clone();
    let (brief, chosen) = st
        .work(move |v| {
            let ov = overview(v);
            let brief = format!(
                "{} notes, {} tasks, {} automations, {} skills",
                ov.notes.len(),
                ov.tasks.len(),
                ov.orbs.len(),
                ov.skills.len()
            );
            Ok((brief, llm::chosen(&settings.settings_root(v))))
        })
        .await?;
    let (vault, summary) = match &chosen {
        None => (st.current_vault(), None),
        Some(label) => match st.opened().await {
            Ok((vault, registry)) => {
                let summary = llm::summarize(&registry, label, &req.prompt, &brief).await;
                (vault, Some(summary.map_err(|error| error.to_string())))
            }
            Err(error) => (st.current_vault(), Some(Err(error))),
        },
    };
    let asked = req.prompt.clone();
    let hits = st.work(move |v| Ok(canvas_hits(v, &asked))).await?;
    let doc = tokio::task::spawn_blocking(move || match summary {
        Some(Ok(text)) => vault.genui_from(&req.prompt, chosen.as_deref().unwrap_or_default(), Some(text), hits),
        other => {
            let mut doc = vault.genui_from(&req.prompt, "rust-local", None, hits);
            if let Some(Err(error)) = other {
                doc.summary = format!("{error} This summary was made without a model. {}", doc.summary);
            }
            doc
        }
    })
    .await
    .map_err(|_| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, "Mercury could not make this view."))?;
    Ok(Json(serde_json::to_value(doc).unwrap_or_default()))
}

async fn api_connect_status(State(st): State<AppState>) -> Response {
    let (vault, registry) = match st.opened().await {
        Ok(opened) => opened,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error }))).into_response(),
    };
    let vault_path = vault.root().display().to_string();
    let (binary, path, url) = (st.binary_path.clone(), vault_path.clone(), st.public_url.clone());
    // Reads the settings of the other apps on this computer.
    let clients = tokio::task::spawn_blocking(move || detect_clients(&binary, &path, &url)).await.unwrap_or_default();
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

/// The model Ask uses, for a window that may not read the rest of this computer's setup.
async fn api_llm_choice(State(st): State<AppState>) -> Response {
    let (vault, registry) = match st.opened().await {
        Ok(opened) => opened,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": error }))).into_response(),
    };
    Json(json!({ "activeLlm": llm::active(&registry, &st.settings_root(&vault)), "localLlms": [] })).into_response()
}

async fn api_set_llm_config(State(st): State<AppState>, due: Due, Json(asked): Json<Value>) -> Response {
    let cfg: LlmConfig = match reply::settings(asked) {
        Ok(cfg) => cfg,
        Err(refused) => return refused.into_response(),
    };
    if due.is_some()
        && let Ok((_, registry)) = st.opened().await
        && let Some(reason) = llm::key_change(&registry, &cfg)
    {
        return crew::identity::refusal(reason);
    }
    let saved = match st.opened().await {
        Ok((vault, registry)) => llm::configure(&registry, &st.settings_root(&vault), cfg).await,
        Err(error) => Err(error),
    };
    match saved {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, Json(json!({ "error": error }))).into_response(),
    }
}

async fn api_enterprise_status(State(st): State<AppState>) -> Answer {
    st.work(|v| Ok(Json(json!(load_enterprise_status(v.root()))))).await
}

async fn api_enterprise_connect(State(st): State<AppState>, due: Due, Json(req): Json<EnterpriseConnectRequest>) -> Result<Response, Fault> {
    if due.is_some() && load_enterprise_status(st.current_vault().root()).connected {
        return Ok(crew::identity::refusal("replace a stored key"));
    }
    Ok(Json(json!(connect_enterprise(st.current_vault().root(), req).await?)).into_response())
}

async fn api_enterprise_disconnect(State(st): State<AppState>) -> Answer {
    st.work(|v| {
        disconnect_enterprise(v.root())?;
        Ok(Json(json!({ "ok": true })))
    })
    .await
}

async fn api_enterprise_push(State(st): State<AppState>, Json(req): Json<EnterprisePushRequest>) -> Answer {
    let target = req.target_brain_id.clone();
    let dry_run = req.dry_run;
    match push_to_enterprise(&st.try_current_vault()?, req).await {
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

#[cfg(test)]
mod switch_tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn two_switches_at_once_end_with_the_remembered_vault_open() {
        let dir = tempfile::tempdir().unwrap();
        let vault = |name: &str| WorkspaceVault::open_or_init(dir.path().join(name), name).unwrap();
        let open = RwLock::new(vault("first"));
        let remembered = Mutex::new(PathBuf::new());
        let note = |root: &Path| *remembered.lock().unwrap() = root.to_path_buf();
        let (slow, quick) = (vault("slow"), vault("quick"));
        let (entered, started) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                take_over(&open, slow, |root| {
                    note(root);
                    entered.send(()).unwrap();
                    // The other switch comes while this one is between its two steps.
                    std::thread::sleep(Duration::from_millis(500));
                    Ok(())
                })
                .unwrap()
            });
            started.recv_timeout(Duration::from_secs(5)).unwrap();
            take_over(&open, quick, |root| {
                note(root);
                Ok(())
            })
            .unwrap();
        });
        assert_eq!(open.read().unwrap().root(), *remembered.lock().unwrap());
    }
}

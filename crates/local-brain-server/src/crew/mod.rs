//! HTTP for the agent workspace. The local process that starts this server chooses the identity.

mod around;
pub mod coding_chats;
mod sent;
mod company_limits;
mod events;
pub(crate) mod guard;
#[cfg(feature = "desk")]
mod call_help;
#[cfg(feature = "desk")]
pub mod hover;
pub(crate) mod meetings;
pub(crate) mod minutes;
pub mod identity;
pub mod launch;
pub mod models;
pub mod recovery;
pub mod skill_drafts;
pub mod talk;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request};
use axum::handler::HandlerWithoutStateExt;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::middleware::from_fn_with_state;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use crew_core::apps::Hub;
use crew_core::exports::Dispatcher;
use crew_core::folder_sync::Monitor;
use crew_core::local_sessions::{self, Client, Contact};
use crew_core::model_run::Models;
use crew_core::tenancy;
use crew_core::tenant_pool::TenantStorePool;
use crew_core::worker::Worker;
use crew_core::{Config, Ctx, Error, Result, Store, backup, workspaces};
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;
use tower_http::services::ServeDir;
use workspace_core::tenant::{DeploymentMode, LOCAL_TENANT_ID, TenantQuotaPolicy};

const QUOTA_CACHE_TTL: Duration = Duration::from_secs(5);
const MAX_DELTA_REVS_PER_KEY: usize = 8;
const MAX_DELTA_KEYS: usize = 128;

/// Per-(tenant, workspace, actor) snapshot fingerprint at a workspace revision for incremental delta sync.
#[derive(Clone, Debug)]
pub(crate) struct DeltaBaseline {
    pub revision: i64,
    pub meta_hash: u64,
    pub entries: HashMap<String, u64>,
}

/// A sign-in that another part of the server started comes back the same way.
pub(crate) use apps::began;

/// Each feature is a file here with `pub fn routes() -> Router<CrewState>`.
macro_rules! features {
    ($($name:ident),* $(,)?) => {
        $(mod $name;)*
        fn routes() -> Router<CrewState> {
            Router::new()$(.merge($name::routes()))*
        }
    };
}

features! {
    actions, apps, backups, brain_client, company, computer, context, diagnostics, drafting, factory, files, folders, full_backup, model_setup, people, tools, web, worktrees,
}

pub struct Inner {
    pub store: Arc<Store>,
    /// Multi-tenant SQLite store router (`Pooled` shared DB + `Bridged` isolated per-tenant DBs).
    pub tenant_pool: TenantStorePool,
    /// The only identity this process answers for.
    pub actor: String,
    pub client: Client,
    pub deployment_mode: DeploymentMode,
    pub metrics: Arc<crate::telemetry::Metrics>,
    pub rate_limiter: crate::tenant_guard::TenantRateLimiter,
    quota_cache: Mutex<HashMap<String, (Instant, TenantQuotaPolicy)>>,
    delta_cache: Mutex<HashMap<(String, String, String), VecDeque<DeltaBaseline>>>,
    /// Bounded streaming terminal runner per parallel git worktree.
    pub worktrees: crew_core::worktrees::WorktreeTerminalManager,
    /// The saved choice as it was when this server started.
    chosen: computer::Choice,
    pub(crate) instance: String,
    token: guard::Token,
    contact: Contact,
    /// Where agents find their models, once this server runs.
    providers: OnceLock<Arc<models::Providers>>,
    /// What the worker asks, also for a draft of a new agent.
    models: OnceLock<Arc<dyn Models>>,
    /// Control of this Mac, for this identity alone.
    #[cfg(feature = "desk")]
    pub hover: hover::Hover,
    /// The spoken conversation, when the app around this server has a microphone and a voice.
    pub talk: Arc<talk::Talk>,
    closing: CancellationToken,
    /// Why the regular backup of this start could not be made.
    unsaved: Option<Error>,
    /// The proofs the hosting app has seen.
    pub identity: Arc<crew_core::proof::Identity>,
}

#[derive(Clone)]
pub struct CrewState(Arc<Inner>);

impl std::ops::Deref for CrewState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

/// What happens once for one database, however many people use it: opening it, today's backup.
pub(crate) struct Opened {
    pub store: Arc<Store>,
    /// Why the regular backup of this start could not be made.
    unsaved: Option<Error>,
}

pub(crate) fn open_database(db: PathBuf, config: Config) -> Result<Opened> {
    connect_apps(&db, &config)?;
    // A server has its sealed backups instead of open copies.
    let existed = db.is_file() && config.desk_person().is_some();
    let store = Store::open(db, Arc::new(config))?;
    // A workspace made just now has nothing to keep yet.
    let unsaved = existed.then(|| backup::daily(store.path()).err()).flatten();
    if let Some(error) = &unsaved {
        tracing::warn!("{error}");
    }
    if let Some(hub) = store.config.apps.get() {
        hub.record_into(store.path());
    }
    Ok(Opened { store, unsaved })
}

/// The one worker of a database and what follows it.
pub(crate) fn work_on(store: &Arc<Store>, models: Arc<dyn Models>) -> Background {
    let worker = Worker::new(store.clone(), models);
    worker.start();
    let (leader, folder_leader, backup_leader) = (worker.clone(), worker.clone(), worker.clone());
    Background {
        backups: crew_core::keep::Dispatcher::start(store.clone(), move || backup_leader.leading()),
        exports: Dispatcher::start(store.clone(), move || leader.leading()),
        folders: Monitor::start(store.clone(), move || folder_leader.leading()),
        worker,
    }
}

impl CrewState {
    pub(crate) fn remember_delta(&self, tid: &str, wid: &str, actor: &str, baseline: DeltaBaseline) {
        let Ok(mut map) = self.delta_cache.lock() else { return };
        let key = (tid.to_string(), wid.to_string(), actor.to_string());
        if !map.contains_key(&key)
            && map.len() >= MAX_DELTA_KEYS
            && let Some(first_key) = map.keys().next().cloned()
        {
            map.remove(&first_key);
        }
        let ring = map.entry(key).or_default();
        if let Some(pos) = ring.iter().position(|b| b.revision == baseline.revision) {
            ring.remove(pos);
        }
        ring.push_back(baseline);
        while ring.len() > MAX_DELTA_REVS_PER_KEY {
            ring.pop_front();
        }
    }

    pub(crate) fn recall_delta(&self, tid: &str, wid: &str, actor: &str, since: i64) -> Option<DeltaBaseline> {
        let map = self.delta_cache.lock().ok()?;
        let key = (tid.to_string(), wid.to_string(), actor.to_string());
        map.get(&key)?.iter().find(|b| b.revision == since).cloned()
    }

    /// One signed-in person of a server: who they are, on the store that everybody shares. A server
    /// has no local session and no launch token, and nothing here starts or clears any work.
    pub(crate) fn of_person(opened: &Opened, actor: String, instance: String) -> Result<Self> {
        let store = opened.store.clone();
        let tenant_pool = TenantStorePool::new(store.clone());
        let deployment_mode = DeploymentMode::OnPremSilo;
        #[cfg(feature = "desk")]
        let data = store.path().parent().map(PathBuf::from).unwrap_or_default();
        // Nothing ever compares with it: the door lets people in by their own sessions.
        let unused = crew_core::uid();
        #[cfg(feature = "desk")]
        let hover = hover::Hover::new(&data.join("state"), &actor, store.clone());
        Ok(Self(Arc::new(Inner {
            chosen: Default::default(),
            actor,
            client: Client { id: 0, port: 0, epoch: 0 },
            deployment_mode,
            metrics: crate::telemetry::Metrics::new(deployment_mode),
            rate_limiter: crate::tenant_guard::TenantRateLimiter::new(),
            quota_cache: Mutex::new(HashMap::new()),
            delta_cache: Mutex::new(HashMap::new()),
            worktrees: crew_core::worktrees::WorktreeTerminalManager::new(),
            instance,
            token: guard::Token::new(&unused)?,
            contact: Contact::default(),
            providers: OnceLock::new(),
            models: OnceLock::new(),
            #[cfg(feature = "desk")]
            hover,
            talk: Arc::default(),
            closing: CancellationToken::new(),
            unsaved: opened.unsaved.clone(),
            identity: Arc::default(),
            tenant_pool,
            store,
        })))
    }

    /// Where drafting an agent and the like find their models. The worker of a server is not per person.
    pub(crate) fn answer_with(&self, providers: Arc<models::Providers>) {
        let _ = self.models.set(providers.clone());
        self.use_models(providers);
    }

    /// `port` is the one already bound, so a failed launch never touches the running one's session.
    pub fn open(db: PathBuf, config: Config, port: u16, token: &str) -> Result<Self> {
        Self::open_with_mode(
            db,
            config,
            port,
            token,
            DeploymentMode::LocalDesktop,
            crate::telemetry::Metrics::new(DeploymentMode::LocalDesktop),
        )
    }

    pub fn open_with_mode(
        db: PathBuf,
        config: Config,
        port: u16,
        token: &str,
        deployment_mode: DeploymentMode,
        metrics: Arc<crate::telemetry::Metrics>,
    ) -> Result<Self> {
        let actor = workspaces::address(config.desk_person().unwrap_or_default())?;
        // Agents' commands are kept from reaching Mercury's own server.
        crew_core::computer::guard_port(port);
        let mut config = Config { user: actor.clone(), ..config };
        let chosen = computer::apply(&db, &actor, &mut config);
        #[cfg(feature = "desk")]
        let data = db.parent().map(PathBuf::from).unwrap_or_default();
        let Opened { store, unsaved } = open_database(db, config)?;
        let _ = tenancy::sync_egress_policies_from_store(&store, deployment_mode);
        let tenant_pool = TenantStorePool::new(store.clone());
        let (instance, client) = store.write(|db| {
            workspaces::introduce(db, &actor)?;
            crew_core::company::interrupted(db)?;
            if deployment_mode != DeploymentMode::SaasMultiTenant {
                let ts = crew_core::now();
                db.execute(
                    "INSERT OR IGNORE INTO tenant_memberships(tenant_id, address, role, status, created, updated) \
                     VALUES(?, ?, 'owner', 'active', ?, ?)",
                    rusqlite::params![LOCAL_TENANT_ID, &actor, ts, ts],
                )?;
            }
            let instance: String =
                db.query_row("SELECT instance FROM accounts WHERE address=?", [&actor], |r| r.get(0))?;
            Ok((instance, local_sessions::start(db, &actor, port)?))
        })?;
        store.bind(&actor, &instance, client.id);
        // The record of actions of this workspace, for what happens outside it.
        let vault = store.config.open_vault().map(|vault| vault.root().to_path_buf());
        if let Some(vault) = vault.or_else(|| store.config.vault.clone()) {
            crew_core::actions::follow(&vault, store.path(), &actor);
        }
        #[cfg(feature = "desk")]
        let hover = hover::Hover::new(&data, &actor, store.clone());
        Ok(Self(Arc::new(Inner {
            store,
            tenant_pool,
            chosen,
            actor,
            client,
            deployment_mode,
            metrics,
            rate_limiter: crate::tenant_guard::TenantRateLimiter::new(),
            quota_cache: Mutex::new(HashMap::new()),
            delta_cache: Mutex::new(HashMap::new()),
            worktrees: crew_core::worktrees::WorktreeTerminalManager::new(),
            instance,
            token: guard::Token::new(token)?,
            contact: Contact::default(),
            providers: OnceLock::new(),
            models: OnceLock::new(),
            #[cfg(feature = "desk")]
            hover,
            talk: Arc::default(),
            closing: CancellationToken::new(),
            unsaved,
            identity: Arc::default(),
        })))
    }

    /// Authoritative authenticated actor for the current async request (falls back to process actor in LocalDesktop/tests).
    pub fn request_actor(&self) -> String {
        crate::auth::current_actor().unwrap_or_else(|| self.actor.clone())
    }

    /// Authoritative verified `TenantId` for the current async request.
    pub fn request_tenant_id(&self) -> String {
        crate::auth::current_tenant_id().unwrap_or_else(|| LOCAL_TENANT_ID.to_string())
    }

    /// Correlation trace ID for the current request.
    pub fn request_trace_id(&self) -> String {
        crate::auth::current_trace_id().unwrap_or_else(|| "crew".to_string())
    }

    pub fn request_auth_method(&self) -> String {
        crate::auth::current_auth_method().unwrap_or_else(|| "launch_token".to_string())
    }

    /// Fast 5-second cached lookup of `tenant_quotas` so live rate limiting never hits SQLite on every request.
    pub fn quotas_cached(&self, tenant_id: &str) -> TenantQuotaPolicy {
        let now = Instant::now();
        if let Ok(map) = self.quota_cache.lock()
            && let Some((ts, cached)) = map.get(tenant_id)
            && now.saturating_duration_since(*ts) < QUOTA_CACHE_TTL
        {
            return cached.clone();
        }
        let fresh = tenancy::get_quotas(&self.store, tenant_id).unwrap_or_default();
        if let Ok(mut map) = self.quota_cache.lock() {
            map.insert(tenant_id.to_string(), (now, fresh.clone()));
        }
        fresh
    }

    /// Evicts cached quotas immediately after `PUT /api/enterprise/tenants/{tid}/quotas`.
    pub fn invalidate_quota_cache(&self, tenant_id: &str) {
        self.0.invalidate_quota_cache(tenant_id);
    }

    /// Database work never runs on the threads that serve requests.
    pub async fn run<T: Send + 'static>(&self, f: impl FnOnce(&Inner) -> Result<T> + Send + 'static) -> Reply<T> {
        let state = self.clone();
        let result = tokio::task::spawn_blocking(move || f(&state)).await;
        let result = result.unwrap_or_else(|error| {
            tracing::error!("request: {error}");
            Err(Error::new(500, "Something went wrong. Try again."))
        });
        result.map_err(Refusal)
    }

    pub async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection, &Inner) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        self.run(move |s| s.store.read(|db| f(db, s))).await
    }

    pub async fn write<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection, &Inner) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        self.run(move |s| s.store.write(|db| f(db, s))).await
    }

    /// One read as the authenticated member of the workspace (enforcing tenant ownership + Bridged DB routing).
    pub async fn view<T: Send + 'static>(
        &self,
        workspace: String,
        f: impl FnOnce(&Ctx) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        let actor = self.request_actor();
        let tid = self.request_tenant_id();
        self.run(move |s| {
            let store = s.tenant_pool.store_for_tenant(&tid)?;
            if s.deployment_mode == DeploymentMode::SaasMultiTenant || tid != LOCAL_TENANT_ID {
                store.read(|db| tenancy::assert_workspace_in_tenant(db, &tid, &workspace))?;
            }
            store.view(&workspace, &actor, f)
        })
        .await
    }

    /// One write as the authenticated member of the workspace (enforcing tenant ownership + Bridged DB routing).
    pub async fn edit<T: Send + 'static>(
        &self,
        workspace: String,
        f: impl FnOnce(&Ctx) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        let actor = self.request_actor();
        let tid = self.request_tenant_id();
        self.run(move |s| {
            let store = s.tenant_pool.store_for_tenant(&tid)?;
            if s.deployment_mode == DeploymentMode::SaasMultiTenant || tid != LOCAL_TENANT_ID {
                store.read(|db| tenancy::assert_workspace_in_tenant(db, &tid, &workspace))?;
            }
            store.edit(&workspace, &actor, f)
        })
        .await
    }

    /// Records that a window is in contact. Refused once the session is over.
    pub async fn touch(&self) -> Reply<()> {
        let actor = self.request_actor();
        let is_launch = crate::auth::current_principal().is_none_or(|p| p.is_launch_token);
        self.run(move |s| {
            // A server has no local sessions, which have an id from 1 on.
            if s.client.id != 0 && is_launch {
                s.contact.touch(&s.store, &actor, &s.client)?;
            }
            s.store.read(|_| Ok(()))
        })
        .await
    }

    /// Where models are set up and found. Set once by the host process.
    pub fn use_models(&self, providers: Arc<models::Providers>) {
        let _ = self.providers.set(providers);
    }

    /// Work that continues between requests.
    pub fn start(&self, models: Arc<dyn Models>) -> Background {
        #[cfg(feature = "desk")]
        self.hover.connect(models.clone());
        let _ = self.models.set(models.clone());
        work_on(&self.store, models)
    }

    /// Ends open streams and this local session.
    pub fn close(&self) {
        self.closing.cancel();
        #[cfg(feature = "desk")]
        self.hover.shutdown();
        if let Err(error) = local_sessions::stop(&self.store, &self.client) {
            tracing::error!("closing the session: {error}");
        }
    }
}

impl Inner {
    pub fn invalidate_quota_cache(&self, tenant_id: &str) {
        if let Ok(mut map) = self.quota_cache.lock() {
            map.remove(tenant_id);
        }
    }
}

/// Connections live beside the workspace database, in this computer's state folder.
fn connect_apps(db: &std::path::Path, config: &Config) -> Result<()> {
    if config.apps.get().is_some() {
        return Ok(());
    }
    let root = db.parent().map(PathBuf::from).unwrap_or_default();
    let (notebook, vault) = (config.notebook.clone(), config.settings_root().unwrap_or_else(|| root.clone()));
    // The same reading of the privacy setting as for models: anything but "cloud enabled" is strict.
    let strict = move || {
        // The vault that is open now, which a switch changes.
        let open = notebook.as_ref().map(|open| open.read().expect("vault lock").root().to_path_buf());
        let privacy = open.as_deref().unwrap_or(&vault);
        ::guard::policy::on_device_only(Some(privacy))
    };
    let hub = Hub::open(app_directory::Settings::new(root, strict))?;
    let _ = config.apps.set(hub);
    Ok(())
}

pub struct Background {
    exports: Dispatcher,
    folders: Monitor,
    backups: crew_core::keep::Dispatcher,
    worker: Arc<Worker>,
}

impl Background {
    pub fn stop(self) {
        self.worker.stop();
        self.exports.stop();
        self.folders.stop();
        self.backups.stop();
    }
}

async fn missing() -> Refusal {
    Refusal(Error::new(404, "Not Found"))
}

/// Every route of the workspace, without the question who is asking.
fn workspace_routes() -> Router<CrewState> {
    let features = [
        coding_chats::routes(),
        skill_drafts::routes(),
        #[cfg(feature = "desk")]
        hover::routes(),
        talk::routes(),
        events::routes(),
        identity::routes(),
        company_limits::routes(),
        crate::enterprise_admin::routes(),
    ];
    let router = features.into_iter().fold(routes(), Router::merge).route("/api/{*rest}", axum::routing::any(missing));
    router.method_not_allowed_fallback(|| async { Refusal(Error::new(405, "Method Not Allowed")) })
}

/// The workspace routes behind a door that has asked who it is already. Writes keep their size limits.
pub(crate) fn behind_door(state: CrewState) -> Router {
    workspace_routes()
        .layer(DefaultBodyLimit::disable())
        .layer(axum::middleware::from_fn(guard::sized))
        .with_state(state)
}

/// The workspace routes and, for every other path, the interface files. Everything needs the token.
pub fn router(state: CrewState, ui: Option<PathBuf>) -> Router {
    let router = workspace_routes();
    let router = match ui {
        Some(folder) => {
            let files = ServeDir::new(folder).call_fallback_on_method_not_allowed(true);
            router.fallback_service(files.fallback(missing.into_service()))
        }
        None => router.fallback(missing),
    };
    // The guard checks the declared size of every write first.
    router
        .layer(DefaultBodyLimit::disable())
        .layer(from_fn_with_state(state.clone(), guard::check))
        .layer(axum::middleware::from_fn(crate::hand::by_hand))
        .with_state(state)
}

/// The vault's routes behind the sign-in of the workspace they are served with.
pub fn behind_sign_in(state: &CrewState, vault: Router) -> Router {
    vault.layer(from_fn_with_state(state.clone(), guard::check_vault))
}

/// A refusal as the interface reads it: `{"detail": "..."}`.
#[derive(Debug)]
pub struct Refusal(pub Error);

pub type Reply<T = Json<Value>> = std::result::Result<T, Refusal>;

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        Self(error)
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let mut body = json!({"detail": self.0.message});
        // A window shows this one as a banner.
        if self.0.message == crew_core::headroom::FULL {
            body["full"] = true.into();
        }
        let mut response = (status, Json(body)).into_response();
        if let Some(ended) = self.0.ended {
            response.headers_mut().insert("x-session-ended", ended.parse().expect("header"));
        }
        response
    }
}

fn malformed<E>(_: E) -> Refusal {
    Refusal(Error::new(422, "Check the required fields and try again."))
}

/// Typed parts of the path or the query. Anything else gets the same answer as a wrong body.
pub struct Part<E>(pub E);

impl<E: FromRequestParts<S>, S: Send + Sync> FromRequestParts<S> for Part<E> {
    type Rejection = Refusal;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> std::result::Result<Self, Refusal> {
        E::from_request_parts(parts, state).await.map(Part).map_err(malformed)
    }
}

/// A JSON object as request body. Anything else gets one plain answer.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = Refusal;
    async fn from_request(request: Request, state: &S) -> std::result::Result<Self, Refusal> {
        let bytes = Bytes::from_request(request, state).await.unwrap_or_default();
        if !crew_core::fields::few_enough(&bytes) {
            return Err(Error::new(413, "This request holds too many values. Send less at a time.").into());
        }
        let fields: Map<String, Value> = serde_json::from_slice(&bytes).map_err(malformed)?;
        serde_json::from_value(fields.into()).map(Body).map_err(malformed)
    }
}

//! HTTP for the agent workspace. The local process that starts this server chooses the identity.

mod events;
pub(crate) mod folder_config;
mod guard;
pub mod launch;
pub mod models;

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request};
use axum::handler::HandlerWithoutStateExt;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::middleware::from_fn_with_state;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use crew_core::exports::Dispatcher;
use crew_core::folder_sync::Monitor;
use crew_core::local_sessions::{self, Client, Contact};
use crew_core::model_run::Models;
use crew_core::worker::Worker;
use crew_core::{Config, Ctx, Error, Result, Store, workspaces};
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;
use tower_http::services::ServeDir;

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
    brain_client, files, folders, people, tools, web,
}

pub struct Inner {
    pub store: Arc<Store>,
    /// Machine-local connected folder settings persisted beside `workspace.sqlite`.
    pub folder_config: folder_config::FolderConfig,
    /// The only identity this process answers for.
    pub actor: String,
    pub client: Client,
    pub deployment_mode: workspace_core::tenant::DeploymentMode,
    pub metrics: Arc<crate::telemetry::Metrics>,
    pub rate_limiter: crate::tenant_guard::TenantRateLimiter,
    instance: String,
    token: guard::Token,
    contact: Contact,
    closing: CancellationToken,
}

#[derive(Clone)]
pub struct CrewState(Arc<Inner>);

impl std::ops::Deref for CrewState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl CrewState {
    /// `port` is the one already bound, so a failed launch never touches the running one's session.
    pub fn open(db: PathBuf, config: Config, port: u16, token: &str) -> Result<Self> {
        let mode = workspace_core::tenant::DeploymentMode::LocalDesktop;
        Self::open_with_mode(db, config, port, token, mode, crate::telemetry::Metrics::new(mode))
    }

    pub fn open_with_mode(
        db: PathBuf,
        config: Config,
        port: u16,
        token: &str,
        deployment_mode: workspace_core::tenant::DeploymentMode,
        metrics: Arc<crate::telemetry::Metrics>,
    ) -> Result<Self> {
        let actor = workspaces::address(&config.user)?;
        let config = Config { user: actor.clone(), ..config };
        let folder_config = folder_config::FolderConfig::open(&db, &config);
        let store = Store::open(db, Arc::new(config))?;
        let (instance, client) = store.write(|db| {
            workspaces::introduce(db, &actor)?;
            let instance: String =
                db.query_row("SELECT instance FROM accounts WHERE address=?", [&actor], |r| r.get(0))?;
            Ok((instance, local_sessions::start(db, &actor, port)?))
        })?;
        store.bind(&actor, &instance, client.id);
        Ok(Self(Arc::new(Inner {
            store,
            folder_config,
            actor,
            client,
            deployment_mode,
            metrics,
            rate_limiter: crate::tenant_guard::TenantRateLimiter::new(),
            instance,
            token: guard::Token::new(token)?,
            contact: Contact::default(),
            closing: CancellationToken::new(),
        })))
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

    /// One read as this member of the workspace.
    pub async fn view<T: Send + 'static>(
        &self,
        workspace: String,
        f: impl FnOnce(&Ctx) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        self.run(move |s| s.store.view(&workspace, &s.actor, f)).await
    }

    /// One write as this member of the workspace.
    pub async fn edit<T: Send + 'static>(
        &self,
        workspace: String,
        f: impl FnOnce(&Ctx) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        self.run(move |s| s.store.edit(&workspace, &s.actor, f)).await
    }

    /// Records that a window is in contact. Refused once the session is over.
    pub async fn touch(&self) -> Reply<()> {
        self.run(|s| {
            s.contact.touch(&s.store, &s.actor, &s.client)?;
            s.store.read(|_| Ok(()))
        })
        .await
    }

    /// Work that continues between requests.
    pub fn start(&self, models: Arc<dyn Models>) -> Background {
        let worker = Worker::new(self.store.clone(), models);
        worker.start();
        let (leader, folder_leader, web_leader) = (worker.clone(), worker.clone(), worker.clone());
        Background {
            exports: Dispatcher::start(self.store.clone(), move || leader.leading()),
            folders: Monitor::start(self.store.clone(), move || folder_leader.leading()),
            web: web::WebMonitor::start(self.store.clone(), move || web_leader.leading()),
            worker,
        }
    }

    /// Ends open streams and this local session.
    pub fn close(&self) {
        self.closing.cancel();
        if let Err(error) = local_sessions::stop(&self.store, &self.client) {
            tracing::error!("closing the session: {error}");
        }
    }
}

pub struct Background {
    exports: Dispatcher,
    folders: Monitor,
    web: web::WebMonitor,
    worker: Arc<Worker>,
}

impl Background {
    pub fn stop(self) {
        self.worker.stop();
        self.exports.stop();
        self.folders.stop();
        self.web.stop();
    }
}

/// The workspace routes and, for every other path, the interface files. Everything needs the token.
pub fn router(state: CrewState, ui: Option<PathBuf>) -> Router {
    let missing = || async { Refusal(Error::new(404, "Not Found")) };
    let router = routes()
        .merge(events::routes())
        .merge(crate::enterprise_admin::routes())
        .route("/api/{*rest}", axum::routing::any(missing));
    let router = router.method_not_allowed_fallback(|| async { Refusal(Error::new(405, "Method Not Allowed")) });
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
        let mut response = (status, Json(json!({"detail": self.0.message}))).into_response();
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
        let fields: Map<String, Value> = serde_json::from_slice(&bytes).map_err(malformed)?;
        serde_json::from_value(fields.into()).map(Body).map_err(malformed)
    }
}

//! Starting the workspace server from a terminal or from the desktop app.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};

use axum::Router;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use clap::Args;
pub use crew_core::browser_tools::{Answer, Pages};
use crew_core::browser_tools::Browser;
use crew_core::tool_protocol::endpoint;
use crew_core::web::validate_address;
use crew_core::{Config, Error, Result, model_status, valid, vault_id, workspaces};
use directories::UserDirs;
use regex::Regex;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use workspace_core::WorkspaceVault;

use super::models::Providers;
use super::{CrewState, behind_sign_in, recovery, router};
use crate::llm::open_registry;
use crate::{AppState, build_router};

#[derive(Args, Debug)]
pub struct Flags {
    /// Workspace database [default: ~/.mercury-local/workspace.sqlite]
    #[arg(long)]
    pub db: Option<PathBuf>,
    /// Trusted local identity
    #[arg(long, default_value = workspaces::LOCAL)]
    pub user: String,
    #[arg(long, default_value_t = 4173)]
    pub port: u16,
    /// Limit public, read-only website reading to this origin. Can be repeated
    #[arg(long)]
    pub site_origin: Vec<String>,
    /// Allow public Agent Cards and explicitly reviewed A2A text messages on this origin
    #[arg(long)]
    pub agent_origin: Vec<String>,
    /// Allow one exact stateless, local, no-auth read-only MCP endpoint
    #[arg(long)]
    pub tool_url: Vec<String>,
    /// Offer one dedicated directory for private read-only Brain sync
    #[arg(long, value_name = "LABEL=PATH")]
    pub brain_folder: Vec<String>,
    /// Allow separately reviewed new files in a named Brain folder
    #[arg(long, value_name = "LABEL")]
    pub save_folder: Vec<String>,
    /// Folder with the built interface
    #[arg(long)]
    pub ui_dir: Option<PathBuf>,
}

fn home() -> Result<PathBuf> {
    let home = UserDirs::new().map(|dirs| dirs.home_dir().to_path_buf());
    home.ok_or_else(|| Error::new(500, "The home folder is unavailable. Pass --db."))
}

fn folders(specs: &[String]) -> Result<BTreeMap<String, PathBuf>> {
    static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\w[\w .()-]{0,62}$").expect("label"));
    let (mut result, home) = (BTreeMap::<String, PathBuf>::new(), home()?);
    for spec in specs {
        let (name, path) = spec.split_once('=').unwrap_or((spec, ""));
        let taken = result.keys().any(|other| other.to_lowercase() == name.to_lowercase());
        valid(
            !path.is_empty() && name == name.trim() && LABEL.is_match(name) && !taken,
            "Use a unique folder label and path, for example Board=/path/to/board.",
        )?;
        let path = match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None if path == "~" => home.clone(),
            None => PathBuf::from(path),
        };
        let root = std::path::absolute(path).unwrap_or_default();
        valid(root.parent().is_some() && root != home, "Choose a dedicated folder.")?;
        result.insert(name.into(), root);
    }
    Ok(result)
}

fn origins(urls: &[String]) -> Result<Vec<String>> {
    urls.iter().map(|url| validate_address(url)).collect()
}

/// Ollama models named in `MERCURY_OLLAMA_MODELS`, separated by commas. Without it, Mercury looks for models itself.
pub(super) fn named_models() -> Option<String> {
    std::env::var("MERCURY_OLLAMA_MODELS").ok()
}

const KEEP_FREE: u64 = 2_000_000_000;

pub(crate) fn models() -> Vec<String> {
    model_status::labels(named_models().unwrap_or_default().split(','))
}

impl Flags {
    pub fn config(&self, vault: Option<PathBuf>) -> Result<Config> {
        let folders = folders(&self.brain_folder)?;
        let named = self.save_folder.iter().all(|name| folders.contains_key(name));
        valid(named, "A save destination must name a configured Brain folder.")?;
        let mut save_folders = self.save_folder.clone();
        save_folders.sort();
        save_folders.dedup();
        Ok(Config {
            models: RwLock::new(models()),
            meaning: Some(workspace_core::embed::installed),
            keep_free: KEEP_FREE,
            disk: Default::default(),
            measured: Default::default(),
            offers: Default::default(),
            stopped: Default::default(),
            looking_until: Default::default(),
            twins: Default::default(),
            sites: origins(&self.site_origin)?,
            agent_origins: origins(&self.agent_origin)?,
            tool_urls: self.tool_url.iter().map(|url| Ok(endpoint(url)?.into())).collect::<Result<_>>()?,
            added_tool_urls: Default::default(),
            folders,
            save_folders,
            user: self.user.clone(),
            host: Default::default(),
            vault,
            // This workspace is served without notes.
            notebook: None,
            text_reader: None,
            apps: Default::default(),
            browser: Default::default(),
            mac: Default::default(),
            commands: false,
            partial: Default::default(),
            under_way: Default::default(),
        })
    }
}

/// `MERCURY_LAUNCH_TOKEN`, or 32 random bytes.
fn token() -> Result<String> {
    if let Ok(token) = std::env::var("MERCURY_LAUNCH_TOKEN") {
        return Ok(token);
    }
    let mut bytes = [0; 32];
    let filled = SystemRandom::new().fill(&mut bytes);
    filled.map_err(|_| Error::new(500, "This computer can’t create a launch token."))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The path without links. A part that does not exist yet stays as written.
fn settled(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let real = path.ancestors().find_map(|known| Some(known.canonicalize().ok()?.join(path.strip_prefix(known).ok()?)));
    real.unwrap_or(path)
}

/// Whether `file` is inside `folder`, whatever name either goes by.
fn holds(folder: &Path, file: &Path) -> bool {
    settled(file).starts_with(settled(folder))
}

/// Where `serve` keeps the workspace. A synced vault would copy it while it is in use.
pub(crate) fn workspace_file(vault: &Path) -> Result<PathBuf> {
    let file = workspace_core::state::base_dir().join("workspace.sqlite");
    valid(!holds(vault, &file), "Choose a vault outside the application support folder.")?;
    Ok(file)
}

/// The folder with the notes when nobody named one: the one last switched to, or else the usual one.
/// The terminal used another name before the app did.
pub fn default_vault() -> PathBuf {
    let named = ["MERCURY_VAULT", "RAIN_LOCAL_BRAIN_VAULT"].into_iter().find_map(std::env::var_os);
    let chosen = named.map(PathBuf::from).or_else(workspace_core::state::chosen_vault);
    chosen.unwrap_or_else(standard_vault)
}

/// The folder with the notes of someone who never chose one.
pub fn standard_vault() -> PathBuf {
    vault_in(&home().unwrap_or_default())
}

fn vault_in(home: &Path) -> PathBuf {
    let (vault, before) = (home.join("Mercury"), home.join("RainLocalBrain"));
    if !vault.exists() && before.exists() { before } else { vault }
}

pub type Outcome = std::result::Result<(), Box<dyn std::error::Error + Send + Sync>>;

/// Everything Mercury serves from one port.
pub struct Mercury {
    app: Router,
    /// `None` while the workspace file is damaged: only the page about it is served.
    state: Option<CrewState>,
    providers: Arc<Providers>,
    /// Speech comes with the vault.
    #[cfg(feature = "desk")]
    voice: Option<Arc<voice::Voice>>,
    /// The open notes folder, which a switch changes.
    notes: Option<Arc<RwLock<WorkspaceVault>>>,
    app_closing: Option<tokio_util::sync::CancellationToken>,
    token: String,
}

impl Mercury {
    /// The workspace, the vault and the interface behind one sign-in. `port` is the one already bound.
    pub fn open(vault: WorkspaceVault, program: String, port: u16, ui: Option<PathBuf>) -> Result<Self> {
        Self::open_with_mode(vault, program, port, ui, workspace_core::tenant::DeploymentMode::LocalDesktop)
    }

    pub fn open_with_mode(
        vault: WorkspaceVault,
        program: String,
        port: u16,
        ui: Option<PathBuf>,
        mode: workspace_core::tenant::DeploymentMode,
    ) -> Result<Self> {
        let db = workspace_file(vault.root())?;
        Self::open_with_mode_and_db(vault, db, program, port, ui, mode)
    }

    /// Opens Mercury with explicit `DeploymentMode` and SQLite path (hermetic for tests and containers).
    pub fn open_with_mode_and_db(
        vault: WorkspaceVault,
        db: PathBuf,
        program: String,
        port: u16,
        ui: Option<PathBuf>,
        mode: workspace_core::tenant::DeploymentMode,
    ) -> Result<Self> {
        let root = vault.root().to_path_buf();
        let token = token()?;
        if let Some(app) = recovery::router(&db, port, &token)? {
            return Ok(Self::damaged(app, token));
        }
        let metrics = crate::telemetry::Metrics::new(mode);
        vault.warm_background();
        let app_state = AppState::with_mode_and_metrics(
            vault,
            program,
            format!("http://127.0.0.1:{port}"),
            mode,
            metrics.clone(),
        );
        let config = Config {
            models: RwLock::new(models()),
            meaning: Some(workspace_core::embed::installed),
            keep_free: KEEP_FREE,
            user: workspaces::LOCAL.into(),
            vault: Some(root),
            // Shared, so a switch of vaults reaches the agents together with the privacy setting.
            notebook: Some(app_state.vault.clone()),
            ..Config::default()
        };
        let state = CrewState::open_with_mode(db, config, port, &token, mode, metrics.clone())?;
        let app_state = app_state.with_audit_store(state.store.clone());
        if let Ok(home) = home() {
            super::coding_chats::look_in(state.store.path(), home);
        }
        let store = state.store.clone();
        let tell = move || crew_core::note_locks_changed(&store).map_err(|error| error.message);
        // Once at the start too, for locks made while Mercury was closed.
        if let Err(why) = tell() {
            tracing::warn!("Runs that read locked notes could not be checked: {why}");
        }
        let _ = app_state.note_locks.set(Box::new(tell));
        app_state.share_workspace(state.store.clone(), &state.actor);
        // "Today" goes by the time zone chosen in the settings.
        let store = state.store.clone();
        let _ = app_state.chosen_day.set(Box::new(move || store.read(|db| crew_core::settings::chosen_day(db, workspaces::LOCAL)).ok().flatten()));
        let providers = Providers::new({
            let vault = app_state.clone();
            move || vault.opened_registry().map(|(open, registry)| (Some(vault_id(open.root())), registry))
        });
        #[cfg(feature = "desk")]
        let voice = Some(app_state.voice.clone());
        let notes = Some(app_state.vault.clone());
        let app_closing = Some(app_state.closing.clone());
        let protected = behind_sign_in(&state, build_router(app_state, None)).merge(router(state.clone(), ui));
        let app = crate::telemetry::probe_routes(metrics.clone(), Some(state.store.clone()))
            .merge(protected)
            .layer(axum::middleware::from_fn_with_state(
                metrics,
                crate::telemetry::request_trace_middleware,
            ));
        Ok(Self {
            app,
            state: Some(state),
            providers,
            #[cfg(feature = "desk")]
            voice,
            notes,
            app_closing,
            token,
        })
    }

    fn damaged(app: Router, token: String) -> Self {
        let providers = Providers::new(|| Err("The workspace is not open.".into()));
        Self {
            app,
            state: None,
            providers,
            #[cfg(feature = "desk")]
            voice: None,
            notes: None,
            app_closing: None,
            token,
        }
    }

    /// The open notes folder, for whoever serves this and has to follow a switch. `None` when only
    /// the page about a damaged workspace is served.
    pub fn notes(&self) -> Option<Arc<RwLock<WorkspaceVault>>> {
        self.notes.clone()
    }

    /// Gives agents a browser of their own, in windows the host opens.
    pub fn with_browser(self, pages: Arc<dyn Pages>) -> Self {
        if let Some(state) = &self.state {
            let _ = state.store.config.browser.set(Browser::new(pages));
        }
        self
    }

    /// Speech, so that the app can tell whether a meeting is being recorded.
    #[cfg(feature = "desk")]
    pub fn voice(&self) -> Option<Arc<voice::Voice>> {
        self.voice.clone()
    }

    /// The spoken conversation, so that the app can connect its microphone and voice.
    pub fn talk(&self) -> Option<Arc<super::talk::Talk>> {
        self.state.as_ref().map(|state| state.talk.clone())
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Where the hosting app says that its own prompt succeeded. `None` while the workspace is damaged.
    pub fn identity(&self) -> Option<Arc<crew_core::proof::Identity>> {
        self.state.as_ref().map(|state| state.identity.clone())
    }

    /// Serves until `stop` resolves, then drains, stops background work, and checkpoints WAL.
    pub async fn serve(self, listener: TcpListener, stop: impl Future<Output = ()> + Send + 'static) -> Outcome {
        #[cfg(feature = "desk")]
        let voice = self.voice.clone();
        let Self { app, state, providers, app_closing, .. } = self;
        let store_for_checkpoint = state.as_ref().map(|s| s.store.clone());
        let background = state.as_ref().map(|state| {
            providers.first_look(&state.store);
            let background = state.start(providers.clone());
            state.use_models(providers);
            background
        });
        let (silent, speech) = oneshot::channel();
        let stop = async move {
            stop.await;
            if let Some(ref state) = state {
                state.metrics.set_draining(true);
            }
            if let Some(closing) = app_closing {
                closing.cancel();
            }
            // First, because an answer still being heard would keep the server open.
            #[cfg(feature = "desk")]
            let closing = tokio::task::spawn_blocking(move || voice.inspect(|voice| voice.close()));
            #[cfg(not(feature = "desk"))]
            let closing = tokio::task::spawn_blocking(|| ());
            let _ = silent.send(closing);
            // Streams end here, so the server does not wait for them.
            if let Some(state) = state {
                state.close();
            }
        };
        let served = axum::serve(listener, crate::heard_out(app)).with_graceful_shutdown(stop).await;
        if let Some(background) = background {
            tokio::task::spawn_blocking(move || {
                background.stop();
                if let Some(store) = store_for_checkpoint {
                    let _ = store.checkpoint_truncate();
                }
            })
            .await?;
        }
        if let Ok(speech) = speech.await {
            speech.await?;
        }
        Ok(served?)
    }

    /// Prints the address to open (in LocalDesktop mode only — never prints launch tokens in On-Prem/SaaS)
    /// and serves until the process is asked to stop.
    pub async fn serve_process(self, listener: TcpListener) -> Outcome {
        let port = listener.local_addr()?.port();
        let mode = self
            .state
            .as_ref()
            .map(|s| s.deployment_mode)
            .unwrap_or(workspace_core::tenant::DeploymentMode::LocalDesktop);
        if mode == workspace_core::tenant::DeploymentMode::LocalDesktop {
            println!("{}", json!({"url": format!("http://127.0.0.1:{port}/?k={}", self.token)}));
        } else {
            println!(
                "{}",
                json!({
                    "status": "listening",
                    "mode": mode.as_str(),
                    "port": port,
                    "healthz": format!("http://127.0.0.1:{port}/healthz"),
                    "readyz": format!("http://127.0.0.1:{port}/readyz"),
                    "metrics": format!("http://127.0.0.1:{port}/metrics"),
                })
            );
        }
        self.serve(listener, stopped()).await
    }
}

/// The workspace without a vault.
pub async fn run(flags: Flags, vault: Option<PathBuf>) -> Outcome {
    let db = match flags.db.clone() {
        Some(path) => path,
        None => home().map_err(|error| error.message)?.join(".mercury-local/workspace.sqlite"),
    };
    let root = vault.clone().or_else(|| db.parent().map(Path::to_path_buf)).unwrap_or_default();
    let config = flags.config(vault).map_err(|error| error.message)?;
    let registry = Arc::new(open_registry(&root)?);
    let providers = Providers::new(move || Ok((None, registry.clone())));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, flags.port)).await?;
    let port = listener.local_addr()?.port();
    let token = token().map_err(|error| error.message)?;
    if let Some(app) = recovery::router(&db, port, &token).map_err(|error| error.message)? {
        return Mercury::damaged(app, token).serve_process(listener).await;
    }
    let mode = std::env::var("MERCURY_MODE")
        .ok()
        .and_then(|raw| workspace_core::tenant::DeploymentMode::parse(&raw).ok())
        .unwrap_or(workspace_core::tenant::DeploymentMode::LocalDesktop);
    let metrics = crate::telemetry::Metrics::new(mode);
    let state = CrewState::open_with_mode(db, config, port, &token, mode, metrics.clone()).map_err(|error| error.message)?;
    if let Ok(home) = home() {
        super::coding_chats::look_in(state.store.path(), home);
    }
    let app = crate::telemetry::probe_routes(metrics.clone(), Some(state.store.clone()))
        .merge(router(state.clone(), flags.ui_dir))
        .layer(axum::middleware::from_fn_with_state(
            metrics,
            crate::telemetry::request_trace_middleware,
        ));
    Mercury {
        app,
        state: Some(state),
        providers,
        #[cfg(feature = "desk")]
        voice: None,
        notes: None,
        app_closing: None,
        token,
    }
    .serve_process(listener)
    .await
}

pub(crate) async fn stopped() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! { () = interrupt => {}, _ = terminate.recv() => {} }
            return;
        }
    }
    interrupt.await;
}

#[cfg(all(test, feature = "desk"))]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    fn folder(specs: &[&str]) -> Result<BTreeMap<String, PathBuf>> {
        folders(&specs.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn tool_addresses_stay_on_this_computer_without_keys() {
        for good in ["http://127.0.0.1:1024/mcp", "http://127.0.0.1:65535/a/b-c_d/"] {
            assert_eq!(endpoint(good).unwrap(), good);
        }
        for bad in [
            "http://127.0.0.1:1023/mcp", "http://127.0.0.1:65536/mcp", "http://localhost:4000/mcp",
            "https://127.0.0.1:4000/mcp", "http://127.0.0.1:4000", "http://127.0.0.1:4000/mcp?key=1",
            "http://user@127.0.0.1:4000/mcp", "http://127.0.0.1:4000/../mcp",
        ] {
            assert_eq!(endpoint(bad).unwrap_err().status, 422, "{bad}");
        }
    }

    #[test]
    fn brain_folders_need_a_unique_label_and_a_dedicated_path() {
        let home = home().unwrap();
        assert_eq!(folder(&["Board=/work/board"]).unwrap()["Board"], Path::new("/work/board"));
        assert_eq!(folder(&["Board=~/board"]).unwrap()["Board"], home.join("board"));
        for bad in [
            &["Board"][..], &["Board="], &["=/x"], &[" Board=/x"], &["/x=/y"], &["A=/x", "a=/y"], &["Root=/"],
            &["Home=~"],
        ] {
            assert_eq!(folder(bad).unwrap_err().status, 422, "{bad:?}");
        }
    }

    #[test]
    fn notes_from_before_the_app_are_still_found() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(vault_in(home.path()), home.path().join("Mercury"));
        std::fs::create_dir(home.path().join("RainLocalBrain")).unwrap();
        assert_eq!(vault_in(home.path()), home.path().join("RainLocalBrain"));
        std::fs::create_dir(home.path().join("Mercury")).unwrap();
        assert_eq!(vault_in(home.path()), home.path().join("Mercury"));
    }

    #[test]
    fn the_workspace_file_is_never_inside_the_vault() {
        let file = workspace_file(Path::new("/some/vault")).unwrap();
        assert!(file.is_absolute());
        let refused = workspace_file(file.parent().unwrap().parent().unwrap()).unwrap_err();
        assert_eq!(refused.message, "Choose a vault outside the application support folder.");
    }

    /// Remembers that it was closed.
    struct Ear(Arc<AtomicBool>);

    impl voice::Engine for Ear {
        fn choose(&self, _: Option<&str>, _: &str) -> voice::Result<String> {
            Err(voice::Error::Cancelled)
        }
        fn open(&self, _: &str, _: &str, _: voice::CancellationToken) -> voice::Result<Box<dyn voice::Recognizer>> {
            Err(voice::Error::Cancelled)
        }
        fn close(&self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    #[tokio::test]
    async fn stopping_frees_the_speech_model() {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let config = Config { user: workspaces::LOCAL.into(), ..Config::default() };
        let closed = Arc::new(AtomicBool::new(false));
        let models = voice::Models::new(dir.path().join("models"));
        let speech = voice::Voice::with(dir.path().join("voice"), models, Arc::new(Ear(closed.clone())));
        let mercury = Mercury {
            app: Router::new(),
            state: Some(CrewState::open(dir.path().join("workspace.sqlite"), config, port, "token").unwrap()),
            providers: Providers::new(|| Err("No models here.".into())),
            voice: Some(speech),
            notes: None,
            app_closing: None,
            token: "token".into(),
        };
        mercury.serve(listener, async {}).await.unwrap();
        assert!(closed.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn switching_vaults_moves_the_agents_along() {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let first = WorkspaceVault::open_or_init(dir.path().join("first"), "First").unwrap();
        let mercury = Mercury::open(first, "local-brain".into(), address.port(), None).unwrap();
        let (state, token) = (mercury.state.clone().unwrap(), mercury.token().to_owned());
        let (stop, stopped) = oneshot::channel::<()>();
        let served = tokio::spawn(mercury.serve(listener, async { drop(stopped.await) }));
        let second = dir.path().join("second");
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let outsider = http.get(format!("http://{address}/api/overview")).send().await.unwrap();
        assert_eq!(outsider.status(), 401);
        for header in ["x-frame-options", "x-content-type-options", "content-security-policy", "cache-control"] {
            assert!(outsider.headers().contains_key(header), "{header}");
        }
        let origin = format!("http://{address}");
        let switch = http.post(format!("{origin}/api/vault/switch")).bearer_auth(&token).header("Origin", &origin).header("x-mercury", "local");
        let reply = switch.json(&json!({ "path": second })).send().await.unwrap();
        assert_eq!(reply.status(), 200, "{}", reply.text().await.unwrap());
        // The switch writes the folder as the disk names it, without links.
        let second = second.canonicalize().unwrap();
        assert_eq!(state.store.config.open_vault().unwrap().root(), second);
        assert_eq!(default_vault(), second, "and the next start opens it again");
        drop(stop);
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn locking_a_note_ends_the_runs_that_read_it() {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Notes").unwrap();
        let edit = serde_json::from_value(json!({ "title": "Gate", "body": "The gate opens with zephyr-9988" })).unwrap();
        let note = vault.save_note(edit).unwrap().id;
        let root = vault.root().to_path_buf();
        let mercury = Mercury::open(vault, "local-brain".into(), address.port(), None).unwrap();
        let (state, token) = (mercury.state.clone().unwrap(), mercury.token().to_owned());
        let (stop, stopped) = oneshot::channel::<()>();
        let served = tokio::spawn(mercury.serve(listener, async { drop(stopped.await) }));
        let store = state.store.clone();
        let wid = store.write(|db| workspaces::create_workspace(db, &store.config, workspaces::LOCAL, "Studio")).unwrap();
        let run = json!({ "status": "waiting", "wait": "approval", "notes": [&note], "vault": vault_id(&root), "run": "zephyr-9988" });
        let job = store.edit(&wid, workspaces::LOCAL, |ctx| ctx.create("job", run, "private")).unwrap().id;
        let origin = format!("http://{address}");
        let http = reqwest::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(30)).build().unwrap();
        let lock = http.post(format!("{origin}/api/notes/{note}/lock")).bearer_auth(&token).header("Origin", &origin).header("x-mercury", "local");
        let reply = lock.json(&json!({ "passphrase": "rain-mac-pass" })).send().await.unwrap();
        assert_eq!(reply.status(), 200, "{}", reply.text().await.unwrap());
        let kept = store.view(&wid, workspaces::LOCAL, |ctx| ctx.get(&job, "job")).unwrap();
        assert_eq!((kept.text("status"), kept.has("run")), ("failed", false));
        drop(stop);
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_lock_made_elsewhere_is_recorded_before_the_vault_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Notes").unwrap();
        let edit = serde_json::from_value(json!({ "title": "Gate", "body": "The gate opens with zephyr-9988" })).unwrap();
        let note = vault.save_note(edit).unwrap().id;
        let elsewhere = vault.clone();
        let root = vault.root().to_path_buf();
        let mercury = Mercury::open(vault, "local-brain".into(), address.port(), None).unwrap();
        let (state, token) = (mercury.state.clone().unwrap(), mercury.token().to_owned());
        let (stop, stopped) = oneshot::channel::<()>();
        let served = tokio::spawn(mercury.serve(listener, async { drop(stopped.await) }));
        let store = state.store.clone();
        let wid = store.write(|db| workspaces::create_workspace(db, &store.config, workspaces::LOCAL, "Studio")).unwrap();
        let run = json!({ "status": "completed", "notes": [&note], "vault": vault_id(&root), "result": "zephyr-9988" });
        let job = store.edit(&wid, workspaces::LOCAL, |ctx| ctx.create("job", run, "private")).unwrap().id;
        elsewhere.lock_note(&note, "rain-mac-pass").unwrap();
        let origin = format!("http://{address}");
        let http = reqwest::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(30)).build().unwrap();
        let switch = http.post(format!("{origin}/api/vault/switch")).bearer_auth(&token).header("Origin", &origin).header("x-mercury", "local");
        let reply = switch.json(&json!({ "path": dir.path().join("second") })).send().await.unwrap();
        assert_eq!(reply.status(), 200, "{}", reply.text().await.unwrap());
        let kept = store.view(&wid, workspaces::LOCAL, |ctx| ctx.get(&job, "job")).unwrap();
        assert!(kept.has("locked"), "{:?}", kept.data);
        drop(stop);
        served.await.unwrap().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn another_name_for_the_vault_does_not_hide_the_workspace_file() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().canonicalize().unwrap().join("home");
        let (support, link) = (real.join("not/made/yet"), dir.path().join("link"));
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let up = PathBuf::from("../".repeat(real.ancestors().count() + 40));
        for vault in [link.clone(), real.join("../home"), up.join(real.strip_prefix("/").unwrap())] {
            assert!(holds(&vault, &support), "{}", vault.display());
            assert!(holds(&vault, &link.join("not/made/yet")), "{}", vault.display());
        }
        assert!(!holds(&real.join("other"), &support));
        assert!(!holds(&dir.path().join("ho"), &support));
    }
}

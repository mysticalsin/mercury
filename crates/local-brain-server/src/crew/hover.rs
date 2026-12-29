//! Hover, the Mac assistant, run inside Mercury without any window of its own. It controls the
//! computer this process runs on, so it belongs to the one identity this process answers for and
//! is not part of any workspace. See `docs/rebuild/HOVER.md`.

mod brain;
mod chat;
mod gate;
mod places;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::actions::{self, Act};
use crew_core::backup::{self, Known};
use crew_core::mac_tools::Hands;
use crew_core::model_run::Models;
use crew_core::{Error, Event, Result, Store, require, valid};
use reflexdesk::engine::Runtime;
use reflexdesk::guard::Interlock;
use reflexdesk::model::{Mode, Origin};
use reflexdesk::platform::{DesktopDriver, Native};
use reflexdesk::settings::{Keys, Prefs, Speech, Vessel};
use reflexdesk::store::Store as Journal;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use self::brain::MercuryBrain;
use self::gate::{Gate, Grant, Shared};
pub use self::gate::Timing;
use super::{Body, CrewState, Inner, Reply};

const SETTINGS: &str = "mercury.json";
const OFF: &str = "Hover is off. Turn it on first.";

/// The only things kept besides Hover's own journal and memory. No keys.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    enabled: bool,
    model: String,
}

#[derive(Default)]
struct View {
    running: Option<String>,
    steps: VecDeque<Value>,
    answer: String,
    error: String,
}

#[derive(Clone)]
struct Live {
    engine: Arc<Runtime>,
    shared: Arc<Shared>,
    brain: Arc<MercuryBrain>,
}

struct Host {
    models: Arc<dyn Models>,
    device: Arc<dyn DesktopDriver>,
    timing: Timing,
}

pub struct Hover {
    dir: PathBuf,
    actor: String,
    store: Arc<Store>,
    host: OnceLock<Host>,
    /// One for the life of the process: macOS input listening attaches to it once.
    lock: Arc<Interlock>,
    /// Counts stops, so that one pressed before a run has begun still ends it.
    stops: Arc<AtomicU64>,
    live: Mutex<Option<Live>>,
    view: Arc<Mutex<View>>,
    /// Serializes changes of the settings file.
    settings: Mutex<()>,
}

fn saved_at(dir: &std::path::Path) -> Saved {
    let bytes = std::fs::read(dir.join(SETTINGS)).ok();
    bytes.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Where models are told apart: without a readable privacy setting, everything stays on this Mac.
fn on_device(store: &Store) -> bool {
    store.config.open_vault().is_none_or(|v| guard::policy::on_device_only(Some(v.root())))
}

/// Every request of Hover's own client goes to a closed port on this computer. Mercury's models do
/// the thinking, and nothing else of Hover's may reach a network.
fn dead_end() -> Result<reqwest::Client> {
    let nowhere = reqwest::Proxy::all("http://127.0.0.1:9").map_err(|_| broken())?;
    guard::net::client_builder().proxy(nowhere).build().map_err(|_| broken())
}

fn broken() -> Error {
    Error::new(500, "Hover could not start.")
}

/// Hover's messages name its own settings pages, which Mercury does not have.
fn plain(message: &str) -> String {
    if ["Device only", "API key", "Fish", "Firecrawl"].iter().any(|word| message.contains(word)) {
        return "Inside Mercury, Hover opens no web addresses and uses no outside service for research, images or voice.".into();
    }
    message.replace(" in Connections", "")
}

fn reply(value: &Value) -> String {
    if let Some(text) = value["answer"].as_str().or_else(|| value["message"].as_str()) {
        return text.into();
    }
    if value["saved"] == true {
        return "Saved.".into();
    }
    match value["matches"].as_array() {
        Some(found) if found.is_empty() => "Nothing saved matches that.".into(),
        Some(found) => found.iter().filter_map(|m| m["body"].as_str()).collect::<Vec<_>>().join("\n"),
        None => "Done.".into(),
    }
}

impl Hover {
    pub(super) fn new(data: &std::path::Path, actor: &str, store: Arc<Store>) -> Self {
        let own: String = digest(&SHA256, actor.as_bytes()).as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect();
        Self {
            dir: data.join("hover").join(own),
            actor: actor.into(),
            store,
            host: OnceLock::new(),
            lock: Arc::default(),
            stops: Arc::default(),
            live: Mutex::default(),
            view: Arc::default(),
            settings: Mutex::default(),
        }
    }

    /// The models come from the host process. The first call wins.
    pub(super) fn connect(&self, models: Arc<dyn Models>) {
        self.host_on(Host { models, device: Arc::new(Native), timing: Timing::default() });
    }

    /// A stand-in for the Mac, for tests. It must be set before the server starts its background work.
    pub fn install(&self, models: Arc<dyn Models>, device: Arc<dyn DesktopDriver>, timing: Timing) {
        self.host_on(Host { models, device, timing });
    }

    /// The first call wins. Agents reach the same Mac, under the same rules, from their chats.
    fn host_on(&self, host: Host) {
        let (dir, actor, lock, stops) = (self.dir.clone(), self.actor.clone(), self.lock.clone(), self.stops.clone());
        let chat = chat::Chat::new(dir, actor, &self.store, host.device.clone(), host.timing, lock, stops);
        if self.host.set(host).is_ok() {
            let _ = self.store.config.mac.set(Hands(Arc::new(chat)));
        }
    }

    fn saved(&self) -> Saved {
        saved_at(&self.dir)
    }

    fn change(&self, f: impl FnOnce(&mut Saved)) -> Result<Saved> {
        let _one = self.settings.lock().expect("settings");
        let mut saved = self.saved();
        f(&mut saved);
        let failed = || Error::new(500, "Hover's setting could not be saved.");
        std::fs::create_dir_all(&self.dir).map_err(|_| failed())?;
        let bytes = serde_json::to_vec(&saved).map_err(|_| failed())?;
        workspace_core::format::atomic_write(&self.dir.join(SETTINGS), &bytes).map_err(|_| failed())?;
        Ok(saved)
    }

    fn announce(store: &Store, actor: &str) {
        let _ = store.events.send(Event::Hover { owner: actor.into() });
    }

    fn host(&self) -> Result<&Host> {
        self.host.get().ok_or_else(|| Error::new(503, "Hover is not available in this server."))
    }

    /// Screen control needs the app's own loop: a server on its own would wait on macOS for ever.
    fn usable(&self) -> Result<&Host> {
        let host = self.host()?;
        require(host.device.has_app_loop(), 409, "Hover works only inside the Mac app.")?;
        Ok(host)
    }

    fn live(&self) -> Option<Live> {
        self.live.lock().expect("live").clone()
    }

    /// Whether the organization allows Hover, asked again before it is switched on and used.
    fn permitted(&self) -> Result<()> {
        let policy = guard::policy::Policy::current(self.store.config.root().as_deref());
        policy.hover().map_err(|why| Error::new(403, why.message))
    }

    fn build(&self) -> Result<Live> {
        let saved = self.saved();
        require(saved.enabled, 409, OFF)?;
        self.permitted()?;
        let host = self.usable()?;
        let mut live = self.live.lock().expect("live");
        if let Some(live) = &*live {
            return Ok(live.clone());
        }
        let (store, actor) = (self.store.clone(), self.actor.clone());
        let shared = Shared::new(host.timing, move || Self::announce(&store, &actor));
        let brain = {
            let store = self.store.clone();
            Arc::new(MercuryBrain::new(host.models.clone(), saved.model, move || on_device(&store)))
        };
        let (store, actor) = (self.store.clone(), self.actor.clone());
        let _ = shared.record.set(Box::new(move |app: &str, gesture: &str, exactly: &str| {
            let exactly = json!(exactly);
            let act = Act {
                kind: "screen action",
                agent: "Hover",
                destination: app,
                arguments: Some(&exactly),
                decision: "approved",
                outcome: gesture,
                ..Act::default()
            };
            store.write(|db| actions::append(db, &actor, &act)).map_err(anyhow::Error::from)
        }));
        let gate = Arc::new(Gate::new(host.device.clone(), shared.clone()));
        // Hover's own services stay off, and its own address for a local model is a closed port.
        let prefs = Prefs {
            vessel: Vessel::Local,
            local_url: "http://127.0.0.1:9/v1".into(),
            local_model: "mercury".into(),
            local_only: true,
            reflex: false,
            voice: Speech::Text,
            embedding: false,
            workspace: false,
            screen: true,
            pixels: false,
            thumbnails: false,
            incognito_shield: true,
            client_yolo: false,
            control_mode: Mode::Drive,
            ..Prefs::default()
        };
        let sink = self.sink(Arc::downgrade(&shared));
        self.ready()?;
        let mut engine = Runtime::new(self.dir.clone(), gate, Keys::default(), prefs, brain.clone(), sink)
            .map_err(|e| {
                tracing::error!("hover: {e}");
                broken()
            })?;
        engine.http = dead_end()?;
        engine.lock = self.lock.clone();
        *engine.mode.lock().expect("mode") = Mode::Drive;
        let engine = Arc::new(engine);
        let _ = shared.lock.set(engine.lock.clone());
        let made = Live { engine, shared, brain };
        *live = Some(made.clone());
        Ok(made)
    }

    fn sink(&self, shared: Weak<Shared>) -> reflexdesk::engine::Sink {
        let (view, store, actor) = (self.view.clone(), self.store.clone(), self.actor.clone());
        Arc::new(move |name: &str, value: Value| {
            if shared.upgrade().is_none() {
                return;
            }
            if name == "step" {
                let mut view = view.lock().expect("view");
                if view.steps.len() == 100 {
                    view.steps.pop_front();
                }
                view.steps.push_back(json!({"phase": value["phase"], "message": value["message"], "reason": value["reason"]}));
            }
            if matches!(name, "step" | "review" | "dismiss" | "settled" | "halt" | "notice") {
                Self::announce(&store, &actor);
            }
        })
    }

    /// Whether a request is still being worked on.
    pub fn busy(&self) -> bool {
        self.view.lock().expect("view").running.is_some()
    }

    /// Ends the current request at once: waits for approval, model calls and input.
    pub fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
        if let Some(host) = self.host.get() {
            host.device.unpoint();
        }
        if let Some(live) = self.live() {
            live.shared.stop();
            live.brain.cancel.lock().expect("cancel").cancel();
            live.engine.stop();
            live.engine.device.restore_apps();
        }
    }

    pub(super) fn shutdown(&self) {
        let live = self.live();
        if let Some(live) = &live {
            live.shared.enabled.store(false, Ordering::SeqCst);
        }
        self.stop();
        // Also the listener that a step from a chat added, with no request of Hover's own page.
        if let Some(host) = self.host.get() {
            host.device.unmonitor();
        }
        self.live.lock().expect("live").take();
    }

    /// Removes everything Hover keeps for this person: history, conversation and memories.
    pub(super) fn erase(&self) -> Result<()> {
        self.shutdown();
        match std::fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(Error::new(500, "What Hover keeps could not be removed."))
            }
            _ => Ok(()),
        }
    }

    /// Asks for nothing from macOS: reading what is already allowed never prompts.
    fn status(&self) -> Value {
        let saved = self.saved();
        let device = self.host.get().map(|host| host.device.clone());
        let supported = device.as_ref().is_some_and(|d| d.supports().desktop_control);
        let permissions = device.filter(|_| saved.enabled && supported).map(|device| {
            let p = device.permissions();
            json!({"accessibility": p.accessibility, "capture": p.capture, "monitor": p.monitor || p.monitor_allowed})
        });
        let live = self.live();
        let state = live.as_ref().map_or("idle", |l| l.engine.lock.state());
        let pending = live.as_ref().and_then(|l| {
            l.shared.card().or_else(|| {
                l.engine.card().map(|card| {
                    let seen = l.shared.seen.lock().expect("seen");
                    let place = seen.as_ref().map(|s| s.place(Some(card.rect))).unwrap_or_default();
                    let details = format!("{}\n{place}", card.details);
                    json!({"nonce": card.nonce, "label": card.label, "details": details,
                        "reason": card.reason, "expires": card.expires})
                })
            })
        });
        let models: Vec<String> =
            self.store.config.models().into_iter().filter(|m| m != crew_core::model_status::LOCAL).collect();
        let view = self.view.lock().expect("view");
        json!({
            "enabled": saved.enabled && self.permitted().is_ok(),
            "forbidden": self.permitted().is_err(),
            "available": self.usable().is_ok(),
            "supported": supported,
            "permissions": permissions,
            "model": saved.model,
            "models": models,
            "onDeviceOnly": on_device(&self.store),
            "state": state,
            "running": view.running.is_some(),
            "pending": pending,
            "steps": view.steps,
            "answer": view.answer,
            "error": view.error,
        })
    }

    fn approve(&self, nonce: &str, allow: bool) -> Result<()> {
        if allow {
            self.permitted()?;
        }
        let stale = || Error::new(409, "That approval is out of date. Nothing was done.");
        let live = self.live().ok_or_else(stale)?;
        if let Some(done) = live.shared.answer(nonce, allow) {
            return if done { Ok(()) } else { Err(stale()) };
        }
        let card = live.engine.card().filter(|card| card.nonce == nonce).ok_or_else(stale)?;
        if allow {
            let shown = live.shared.seen.lock().expect("seen").clone();
            if let Some(shown) = shown {
                let grant = Grant { label: card.label, details: card.details, at: std::time::Instant::now(), shown };
                *live.shared.grant.lock().expect("grant") = Some(grant);
            }
            // Taken while the run still waits, when mouse movement does not pause it.
            live.shared.settle();
        }
        live.engine.respond(nonce, allow).map_err(|_| {
            live.shared.grant.lock().expect("grant").take();
            stale()
        })
    }

    /// Carries on after the mouse or keyboard paused a run.
    fn resume(&self) -> Result<()> {
        self.permitted()?;
        let paused = || Error::new(409, "Nothing is paused.");
        let live = self.live().ok_or_else(paused)?;
        require(live.engine.lock.state() == "paused", 409, "Nothing is paused.")?;
        live.shared.settle();
        require(live.engine.resume(), 409, "Nothing is paused.")
    }

    /// Starts one request. Progress and questions are read from the status.
    fn ask(&self, text: String) -> Result<String> {
        let live = self.build()?;
        let id = Uuid::new_v4().to_string();
        {
            let mut view = self.view.lock().expect("view");
            require(view.running.is_none(), 409, "Hover is still working on your last request. Stop it first.")?;
            *view = View { running: Some(id.clone()), ..View::default() };
        }
        *live.brain.cancel.lock().expect("cancel") = Default::default();
        live.shared.begin();
        // Stop and Escape twice count from here, though the run begins a moment later.
        let (stops, asked) = (self.stops.clone(), self.stops.load(Ordering::SeqCst));
        let emergencies = live.engine.lock.emergencies();
        let run = Run { view: self.view.clone(), store: self.store.clone(), actor: self.actor.clone(), id: id.clone() };
        tokio::spawn(async move {
            let engine = live.engine.clone();
            let permitted = engine.clone();
            // The listener that pauses on mouse movement and stops on a double Escape.
            let _ = tokio::task::spawn_blocking(move || {
                let device = &permitted.device;
                let p = device.permissions();
                if !p.monitor
                    && (p.accessibility || p.monitor_allowed)
                    && let Err(why) = device.monitor(permitted.lock.clone())
                {
                    tracing::warn!("hover input monitor: {why}");
                }
            })
            .await;
            let stopped = || {
                stops.load(Ordering::SeqCst) != asked || engine.lock.emergencies() != emergencies
            };
            let result = if stopped() {
                Err(anyhow::anyhow!("Stopped. Nothing was done."))
            } else {
                let mut work = std::pin::pin!(engine.run(run.id.clone(), text, Origin::Local));
                loop {
                    tokio::select! {
                        done = &mut work => break done,
                        () = tokio::time::sleep(Duration::from_millis(20)) => if stopped() {
                            live.shared.stop();
                            engine.stop();
                        }
                    }
                }
            };
            live.shared.grant.lock().expect("grant").take();
            let mut view = run.view.lock().expect("view");
            match result {
                Ok(value) => view.answer = reply(&value),
                Err(error) => view.error = plain(&error.to_string()),
            }
        });
        Self::announce(&self.store, &self.actor);
        Ok(id)
    }

    /// Where Hover keeps its memory.
    pub(super) fn database(&self) -> PathBuf {
        self.dir.join("workspace.sqlite")
    }

    pub(super) fn known() -> Known {
        let version = reflexdesk::store::SCHEMA_VERSION;
        Known { what: "Hover memory", version, names: Vec::new(), runs: false }
    }

    /// Before Hover opens its memory: never over a damaged or a newer one, and a copy before an update.
    fn ready(&self) -> Result<()> {
        let (db, known) = (self.database(), Self::known());
        if let Some(why) = backup::trouble(&db, &known)? {
            let next = "Restore a backup in Settings, under Privacy.";
            return Err(Error::new(500, format!("{why} {next}")));
        }
        backup::before_update(&db, &known)?;
        if db.is_file()
            && let Err(error) = backup::daily(&db)
        {
            tracing::warn!("Hover: {error}");
        }
        Ok(())
    }

    fn journal<T>(&self, f: impl FnOnce(&Journal) -> anyhow::Result<T>) -> Result<T> {
        let failed = |_| Error::new(500, "Hover's history could not be read.");
        match self.live() {
            Some(live) => f(&live.engine.store).map_err(failed),
            None => {
                self.ready()?;
                f(&Journal::open(&self.dir).map_err(failed)?).map_err(failed)
            }
        }
    }
}

/// Marks the request over, however its task ends.
struct Run {
    view: Arc<Mutex<View>>,
    store: Arc<Store>,
    actor: String,
    id: String,
}

impl Drop for Run {
    fn drop(&mut self) {
        let mut view = self.view.lock().unwrap_or_else(|e| e.into_inner());
        view.running = None;
        drop(view);
        Hover::announce(&self.store, &self.actor);
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    nonce: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    model: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Permission {
    kind: String,
}

/// A session that has ended can do nothing with this computer.
async fn current(state: &CrewState) -> Reply<()> {
    state.read(|_, _| Ok(())).await
}

async fn done(state: CrewState, f: impl FnOnce(&Inner) -> Result<()> + Send + 'static) -> Reply {
    current(&state).await?;
    let status = state.run(move |s| {
        f(s)?;
        Hover::announce(&s.store, &s.actor);
        Ok(s.hover.status())
    });
    Ok(Json(status.await?))
}

async fn status(State(state): State<CrewState>) -> Reply {
    current(&state).await?;
    Ok(Json(state.run(|s| Ok(s.hover.status())).await?))
}

async fn start(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    done(state, |s| {
        s.hover.permitted()?;
        s.hover.usable()?;
        s.hover.change(|saved| saved.enabled = true).map(drop)
    })
    .await
}

async fn off(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    done(state, |s| {
        s.hover.change(|saved| saved.enabled = false)?;
        s.hover.shutdown();
        Ok(())
    })
    .await
}

async fn stop(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    done(state, |s| {
        s.hover.stop();
        Ok(())
    })
    .await
}

async fn resume(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    done(state, |s| s.hover.resume()).await
}

async fn ask(State(state): State<CrewState>, Body(p): Body<Ask>) -> Reply {
    current(&state).await?;
    let text = p.text.trim().to_string();
    valid(!text.is_empty() && text.len() <= 4000, "Write a short request.")?;
    let id = state.hover.ask(text)?;
    Ok(Json(json!({"id": id})))
}

async fn approve(State(state): State<CrewState>, Body(p): Body<Answer>) -> Reply {
    done(state, move |s| s.hover.approve(&p.nonce, true)).await
}

async fn deny(State(state): State<CrewState>, Body(p): Body<Answer>) -> Reply {
    done(state, move |s| s.hover.approve(&p.nonce, false)).await
}

async fn settings(State(state): State<CrewState>, Body(p): Body<Settings>) -> Reply {
    done(state, move |s| {
        let known = p.model.is_empty()
            || (p.model != crew_core::model_status::LOCAL && s.store.config.models().contains(&p.model));
        valid(known, "That model is not available.")?;
        s.hover.change(|saved| saved.model = p.model.clone())?;
        if let Some(live) = s.hover.live() {
            *live.brain.label.lock().expect("label") = p.model;
        }
        Ok(())
    })
    .await
}

/// The one place where macOS is asked for a permission, and only when the person asks.
async fn permissions(State(state): State<CrewState>, Body(p): Body<Permission>) -> Reply {
    done(state, move |s| {
        valid(matches!(p.kind.as_str(), "accessibility" | "capture" | "monitor"), "Unknown permission.")?;
        let live = s.hover.build()?;
        let asked = live.engine.device.permissions_page(&p.kind);
        asked.map_err(|e| Error::new(422, e.to_string()))
    })
    .await
}

async fn history(State(state): State<CrewState>) -> Reply {
    current(&state).await?;
    let found = state.run(|s| {
        if !s.hover.dir.exists() {
            return Ok(json!([]));
        }
        let entries = s.hover.journal(|journal| journal.history())?;
        let shown = entries.iter().map(|r| json!({"at": r.at, "phase": r.phase, "message": r.message, "reason": r.reason}));
        Ok(shown.collect())
    });
    Ok(Json(found.await?))
}

async fn clear(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    done(state, |s| {
        require(!s.hover.busy(), 409, "Stop the current request first.")?;
        let saved = s.hover.saved();
        s.hover.erase()?;
        s.hover.change(|kept| *kept = saved).map(drop)
    })
    .await
}

pub(super) fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/hover", get(status))
        .route("/api/hover/start", post(start))
        .route("/api/hover/off", post(off))
        .route("/api/hover/stop", post(stop))
        .route("/api/hover/resume", post(resume))
        .route("/api/hover/ask", post(ask))
        .route("/api/hover/approve", post(approve))
        .route("/api/hover/deny", post(deny))
        .route("/api/hover/settings", post(settings))
        .route("/api/hover/permissions", post(permissions))
        .route("/api/hover/history", get(history))
        .route("/api/hover/history/clear", post(clear))
}

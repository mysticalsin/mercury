//! The Mac as agents use it from a chat: the host side of [`crew_core::mac_tools`]. Every step goes
//! through the same [`Gate`] as a request typed on Hover's own page, with the yes already given on
//! the card of the chat, and is confirmed by reading the window again.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use crew_core::Store;
use crew_core::actions::{self, Act};
use crew_core::browser_tools::Answer;
use crew_core::mac_tools::{Control, Done, Mac, Move, Seen, Who};
use reflexdesk::guard::{Interlock, Redactor};
use reflexdesk::model::{Action, Gesture, Target};
use reflexdesk::platform::DesktopDriver;
use serde_json::json;
use uuid::Uuid;

use super::gate::{Gate, Shared, Shown, Timing, Way};

/// Runs whose last look is kept.
const KEPT: usize = 16;
/// How often, and how far apart, the window is read again for the change a step should show.
const READS: [u64; 3] = [200, 500, 1000];

#[derive(Clone)]
struct Looked {
    seen: Arc<Seen>,
    shown: Shown,
    targets: Vec<Target>,
}

struct Inner {
    dir: PathBuf,
    actor: String,
    store: Weak<Store>,
    device: Arc<dyn DesktopDriver>,
    timing: Timing,
    lock: Arc<Interlock>,
    stops: Arc<AtomicU64>,
    looked: Mutex<HashMap<String, Looked>>,
}

pub(super) struct Chat(Arc<Inner>);

impl Chat {
    pub(super) fn new(
        dir: PathBuf,
        actor: String,
        store: &Arc<Store>,
        device: Arc<dyn DesktopDriver>,
        timing: Timing,
        lock: Arc<Interlock>,
        stops: Arc<AtomicU64>,
    ) -> Self {
        let store = Arc::downgrade(store);
        Self(Arc::new(Inner { dir, actor, store, device, timing, lock, stops, looked: Mutex::default() }))
    }
}

fn plain(error: anyhow::Error) -> String {
    super::plain(&error.to_string())
}

impl Inner {
    fn looked(&self, job: &str) -> Result<Looked> {
        let found = self.looked.lock().expect("looked").get(job).cloned();
        found.context("Look at the window with mac_look first.")
    }

    fn on(&self) -> Result<()> {
        ensure!(super::saved_at(&self.dir).enabled, super::OFF);
        let store = self.store.upgrade().context("Mercury is closing.")?;
        let policy = guard::policy::Policy::current(store.config.root().as_deref());
        policy.hover().map_err(|why| anyhow::anyhow!(why.message))
    }

    fn shared(&self) -> (Arc<Shared>, Gate) {
        let shared = Shared::new(self.timing, || {});
        let _ = shared.lock.set(self.lock.clone());
        (shared.clone(), Gate::new(self.device.clone(), shared))
    }

    /// Reads the window in front and keeps what was read for this run.
    fn read(&self, gate: &Gate, job: &str) -> Result<Looked> {
        let (frame, shown) = gate.look(false)?;
        let redactor = Redactor::default();
        let controls = frame.targets.iter().map(|target| Control {
            name: redactor.clean(&target.label),
            role: target.role.trim_start_matches("AX").to_ascii_lowercase(),
            editable: target.editable && !target.protected,
        });
        let pointed = self.device.pointer().and_then(|at| frame.targets.iter().position(|t| t.rect.contains(at)));
        let seen = Arc::new(Seen {
            look: Uuid::new_v4().to_string(),
            app: redactor.clean(&frame.window.app),
            title: redactor.clean(&frame.window.title),
            controls: controls.collect(),
            pointed: pointed.map(|at| at + 1),
            words: frame.spans.iter().map(|span| redactor.clean(&span.text)).collect(),
        });
        let looked = Looked { seen, shown, targets: frame.targets };
        let mut all = self.looked.lock().expect("looked");
        if all.len() >= KEPT && !all.contains_key(job) {
            all.clear();
        }
        all.insert(job.into(), looked.clone());
        Ok(looked)
    }

    fn target(looked: &Looked, number: usize) -> Result<Target> {
        let found = number.checked_sub(1).and_then(|at| looked.targets.get(at));
        found.cloned().context("There is no control with this number. Look at the window again.")
    }

    fn perform(self: &Arc<Self>, job: &str, step: Move, who: Who) -> Result<Done> {
        self.on()?;
        let looked = match &step {
            Move::Open(_) => None,
            _ => Some(self.looked(job)?),
        };
        // Asked before anything is written down: a control without a press of its own waits for a
        // yes to moving the pointer.
        if let (Move::Press { number, pointer: false }, Some(looked)) = (&step, &looked) {
            let target = Self::target(looked, *number)?;
            if !self.device.pressable(looked.shown.window(), &target) {
                return Ok(Done::NoPress);
            }
        }
        let (shared, gate) = self.shared();
        let (store, actor) = (self.store.clone(), self.actor.clone());
        let _ = shared.record.set(Box::new(move |app: &str, gesture: &str, exactly: &str| {
            ensure!((who.still)(), "This run has ended. Nothing was done.");
            let exactly = json!(exactly);
            let act = Act {
                kind: "screen action",
                agent: &who.agent,
                model: &who.model,
                destination: app,
                arguments: Some(&exactly),
                decision: "approved",
                outcome: gesture,
                ..Act::default()
            };
            let store = store.upgrade().context("Mercury is closing.")?;
            store.write(|db| actions::append(db, &actor, &act)).map_err(anyhow::Error::from)
        }));
        if let Some(looked) = &looked
            && let Move::Press { number, .. } | Move::Type { number, .. } | Move::Choose { number, .. } = &step
        {
            let target = Self::target(looked, *number)?;
            let what = match &step {
                Move::Type { .. } => "Typing in",
                Move::Choose { .. } => "Choosing in",
                _ => "Pressing",
            };
            // A Mac that cannot show the pointer still does what was allowed.
            let _ = self.device.point(target.rect, &format!("{what} {}", caption(&target.label)));
        }
        let p = self.device.permissions();
        if !p.monitor && (p.accessibility || p.monitor_allowed) {
            self.device.monitor(self.lock.clone())?;
        }
        // The hand that just answered the card comes to rest before the step begins.
        shared.settle();
        let stops = self.stops.load(Ordering::SeqCst);
        let ticket = self.lock.begin().context("Hover is busy with another request. Nothing was done.")?;
        let over = AtomicBool::new(false);
        let done = std::thread::scope(|scope| {
            // Stop, Escape twice or the person's own mouse ends the step.
            scope.spawn(|| {
                while !over.load(Ordering::SeqCst) {
                    if self.stops.load(Ordering::SeqCst) != stops || self.lock.state() == "paused" {
                        shared.stop();
                        self.lock.stop();
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let done = self.effect(&shared, &gate, looked.as_ref(), &step, ticket);
            let done = done.map(|()| self.confirm(&gate, job, looked.as_ref(), &step));
            over.store(true, Ordering::SeqCst);
            done
        });
        self.lock.finish(ticket);
        self.device.unpoint();
        Ok(if done? { Done::Confirmed } else { Done::Unconfirmed })
    }

    fn effect(&self, shared: &Shared, gate: &Gate, looked: Option<&Looked>, step: &Move, ticket: u64) -> Result<()> {
        let lock = &self.lock;
        if let Move::Open(app) = step {
            return gate.open_step(app, lock, ticket);
        }
        let looked = looked.context("Look at the window with mac_look first.")?;
        let window = looked.shown.window().clone();
        let (action, way) = match step {
            Move::Menu(path) => return gate.menu_step(&looked.shown, path, lock, ticket),
            Move::Press { number, pointer } => {
                let target = Self::target(looked, *number)?;
                (Action { gesture: Gesture::Click, target }, (!pointer).then_some(Way::Press))
            }
            Move::Choose { number, option } => {
                let target = Self::target(looked, *number)?;
                (Action { gesture: Gesture::Click, target }, Some(Way::Choose(option.clone())))
            }
            Move::Type { number, text } => {
                let target = Self::target(looked, *number)?;
                (Action { gesture: Gesture::Type { text: text.clone(), submit: false }, target }, None)
            }
            Move::Scroll { down } => {
                let target = Target {
                    rect: window.bounds,
                    role: "window".into(),
                    label: "window".into(),
                    ..Target::default()
                };
                (Action { gesture: Gesture::Scroll { lines: if *down { -6 } else { 6 } }, target }, None)
            }
            Move::Open(_) => return Ok(()),
        };
        shared.allow(&action, way, looked.shown.clone());
        gate.dispatch(&window, &action, lock, ticket)
    }

    /// Whether reading the Mac again shows that the step did something.
    fn confirm(&self, gate: &Gate, job: &str, before: Option<&Looked>, step: &Move) -> bool {
        for wait in READS {
            std::thread::sleep(self.timing.switch.min(Duration::from_millis(wait)));
            if let Move::Open(app) = step {
                let name = app.trim().trim_end_matches(".app");
                if self.device.front_app().is_ok_and(|front| front.app.eq_ignore_ascii_case(name)) {
                    let _ = self.read(gate, job);
                    return true;
                }
                continue;
            }
            let Some(before) = before else { return false };
            let Ok(now) = self.read(gate, job) else { continue };
            // Another app in front says nothing about this step.
            if now.shown.window().pid != before.shown.window().pid {
                continue;
            }
            let shows = match step {
                // Only the words in a field say that they arrived.
                Move::Type { text, .. } => times(&now.shown, text) > times(&before.shown, text),
                _ => before.shown.differs(&now.shown),
            };
            if shows {
                return true;
            }
        }
        false
    }
}

/// How often the start of `text` stands in the fields of a window.
fn times(shown: &Shown, text: &str) -> usize {
    let start: String = text.chars().take(80).collect();
    shown.typed().iter().map(|value| value.matches(&start).count()).sum()
}

/// A control's name, short enough to stand beside the pointer.
fn caption(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect()
}

fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Answer<T> {
    Box::pin(async move {
        match tokio::task::spawn_blocking(f).await {
            Ok(done) => done.map_err(plain),
            Err(_) => Err("This Mac could not be reached.".into()),
        }
    })
}

impl Mac for Chat {
    fn ready(&self) -> bool {
        let device = &self.0.device;
        self.0.on().is_ok()
            && device.has_app_loop()
            && device.supports().desktop_control
            && device.permissions().accessibility
    }

    fn seen(&self, job: &str) -> Option<Arc<Seen>> {
        self.0.looked(job).ok().map(|looked| looked.seen)
    }

    fn look(&self, job: &str) -> Answer<Arc<Seen>> {
        let (inner, job) = (self.0.clone(), job.to_string());
        blocking(move || {
            inner.on()?;
            let (_, gate) = inner.shared();
            Ok(inner.read(&gate, &job)?.seen)
        })
    }

    fn act(&self, job: &str, step: Move, who: Who) -> Answer<Done> {
        let (inner, job) = (self.0.clone(), job.to_string());
        blocking(move || inner.perform(&job, step, who))
    }

    fn show(&self, job: &str, number: usize, words: &str) -> std::result::Result<(), String> {
        let inner = &self.0;
        let shown = inner.on().and_then(|()| {
            let target = Inner::target(&inner.looked(job)?, number)?;
            inner.device.point(target.rect, &caption(words))
        });
        shown.map_err(plain)
    }
}

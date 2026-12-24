//! Mercury's rules around Hover's Mac control. Hover reaches the screen, keyboard, mouse and apps
//! only through `DesktopDriver`, so every refusal and every question lives here: off means off,
//! private places are never read, and nothing changes before the person said yes to that exact
//! action, which is checked again right before it runs.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use reflexdesk::guard::{self, Interlock, Redactor};
use reflexdesk::model::{Action, Frame, Gesture, Permissions, Rect, Target, WindowInfo};
use reflexdesk::platform::{
    AppIdentity, BrowserPage, Capabilities, ChromeClose, Clipboard, DesktopDriver, Display, LaunchInfo,
};
use regex::Regex;
use serde_json::{Value, json};
use uuid::Uuid;

use crew_core::mac_tools::{NEVER, NOT_A_LIST, PASTES, apple_menu, closes, never, pastes};

use super::places::{self, PRIVATE};

const STOPPED: &str = "Stopped. Nothing was done.";
const OUTDATED: &str = "The window changed while Hover waited, so the approval is out of date. Nothing was done.";
const NO_WEB: &str = "On-device only is on. Inside Mercury, Hover opens no web addresses.";
const FRONT_ONLY: &str = "Hover reads only the window in front.";
const ELSEWHERE: &str = "The browser's focused window is not the one on top, so nothing was read.";
const PASTE_HELD: &str = "The clipboard is marked as private or holds no text, so Hover does not press a Paste control.";
/// A control that pastes, in English, French, Portuguese, Spanish, German, Italian and Vietnamese.
/// The second spellings are the same letters written with separate accents.

/// How long an approval stays open, and how long Hover waits for the person to bring the window it
/// should work in to the front.
#[derive(Clone, Copy)]
pub struct Timing {
    pub approval: Duration,
    pub switch: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { approval: Duration::from_secs(45), switch: Duration::from_secs(15) }
    }
}

struct Asking {
    card: Value,
    nonce: String,
    since: Instant,
    answer: mpsc::Sender<bool>,
}

/// A window as it was read: what a yes is about.
#[derive(Clone)]
pub struct Shown {
    window: WindowInfo,
    document: String,
    focused: String,
    display: String,
    targets: Vec<Target>,
    /// Every word read.
    text: Vec<(String, Rect)>,
    /// The digests of what fields hold and of the strings too long to keep whole.
    values: (String, String, Vec<String>),
}

impl Shown {
    /// What stands on the same line as a control: the row of a list or table.
    fn beside(&self, control: Rect) -> String {
        let mut line: Vec<&(String, Rect)> = self
            .text
            .iter()
            .filter(|(_, r)| *r != control && r.y + r.h / 2. >= control.y && r.y + r.h / 2. <= control.y + control.h)
            .collect();
        line.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        line.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join(" · ")
    }

    /// The lines of a card that say where.
    pub fn place(&self, control: Option<Rect>) -> String {
        // Names come from other apps and pages. On the card each one is a single line that reads as it is written.
        let clean = |text: &str| short(&Redactor::default().clean(&one_line(text)), 200);
        let mut lines = format!("{} · {}", clean(&self.window.app), clean(&self.window.title));
        let beside = control.map(|r| self.beside(r)).unwrap_or_default();
        if !beside.is_empty() {
            lines.push_str(&format!("\nBeside it: {}", clean(&beside)));
        }
        let mut keyboard = self.focused.split('|');
        let (role, name) = (keyboard.next().unwrap_or(""), keyboard.next().unwrap_or(""));
        if !role.is_empty() {
            let name = if name.trim().is_empty() { "an unnamed control".into() } else { clean(name) };
            lines.push_str(&format!("\nKeyboard is in: {name} ({})", clean(role)));
        }
        format!("{lines}\nOn {}", self.display)
    }

    fn same_window(&self, now: &Shown) -> bool {
        self.window.id == now.window.id
            && self.window.pid == now.window.pid
            && self.window.title == now.window.title
            && self.document == now.document
    }

    /// Whether `action` would still do what it would have done when `self` was shown.
    fn same(&self, now: &Shown, action: &Action) -> bool {
        let target = &action.target;
        let listed = matches!(action.gesture, Gesture::Click | Gesture::Double | Gesture::Type { .. } | Gesture::Drag { .. })
            && !matches!(target.role.as_str(), "ocr" | "grid" | "GrokComposer" | "system");
        let there = |shown: &Shown| {
            shown.targets.iter().any(|t| {
                t.label == target.label && t.role == target.role && t.rect == target.rect && !t.protected
            })
        };
        // Anything read may be what the action means: the row, a name above the control, a value,
        // the far end of a drag.
        self.same_window(now)
            && self.focused == now.focused
            && self.text == now.text
            && self.values == now.values
            && self.targets == now.targets
            && (!listed || there(now))
    }
}

/// Without line breaks, control characters and the marks that turn text around.
fn one_line(text: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: String = text.chars().filter(|c| !turns(*c)).map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c }).collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn short(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

impl Shown {
    pub fn window(&self) -> &WindowInfo {
        &self.window
    }

    /// The text of the fields in the window.
    pub fn typed(&self) -> &[String] {
        &self.values.2
    }

    /// Whether anything read is different now.
    pub fn differs(&self, now: &Shown) -> bool {
        !self.same_window(now)
            || self.focused != now.focused
            || self.text != now.text
            || self.values != now.values
            || self.targets != now.targets
    }
}

/// How the one approved effect is carried out, where it is not by the mouse and keyboard.
pub enum Way {
    /// The control's own press.
    Press,
    /// An option of a pop-up list.
    Choose(String),
}

/// A yes to Hover's own card, which covers the one action it showed.
pub struct Grant {
    pub label: String,
    pub details: String,
    pub at: Instant,
    pub shown: Shown,
}

/// Writes `(app, gesture, what exactly)` into the record of actions. Only a hash of the last is kept.
type Recorder = Box<dyn Fn(&str, &str, &str) -> Result<()> + Send + Sync>;

/// What the server and the driver both see.
pub struct Shared {
    pub record: OnceLock<Recorder>,
    pub enabled: AtomicBool,
    /// Set by a no: the same request asks nothing more.
    refused: AtomicBool,
    stops: AtomicU64,
    pub lock: OnceLock<Arc<Interlock>>,
    asking: Mutex<Option<Asking>>,
    pub grant: Mutex<Option<Grant>>,
    /// Set for one step of a chat, and taken by it.
    way: Mutex<Option<Way>>,
    /// The window as last read.
    pub seen: Mutex<Option<Shown>>,
    /// Runs once, right after a yes, so that a test can use the mouse at that moment.
    #[cfg(test)]
    after_yes: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// What this request was already allowed to do as often as it needs, by app.
    allowed: Mutex<HashSet<(&'static str, u32)>>,
    /// Those of them that are in the record of actions.
    recorded: Mutex<HashSet<(&'static str, u32)>>,
    pub timing: Timing,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    pub fn new(timing: Timing, changed: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            record: OnceLock::new(),
            enabled: AtomicBool::new(true),
            refused: AtomicBool::new(false),
            stops: AtomicU64::new(0),
            lock: OnceLock::new(),
            asking: Mutex::default(),
            grant: Mutex::default(),
            way: Mutex::default(),
            seen: Mutex::default(),
            #[cfg(test)]
            after_yes: Mutex::default(),
            allowed: Mutex::default(),
            recorded: Mutex::default(),
            timing,
            changed: Box::new(changed),
        })
    }

    /// Forgets what the request before was told.
    pub fn begin(&self) {
        self.refused.store(false, Ordering::SeqCst);
        self.allowed.lock().expect("allowed").clear();
        self.recorded.lock().expect("recorded").clear();
        self.seen.lock().expect("seen").take();
    }

    /// Ends every wait and forgets every yes.
    pub fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
        self.grant.lock().expect("grant").take();
        self.asking.lock().expect("asking").take();
    }

    pub fn card(&self) -> Option<Value> {
        self.asking.lock().expect("asking").as_ref().map(|a| a.card.clone())
    }

    /// `None` when this is not the question that is open.
    pub fn answer(&self, nonce: &str, allow: bool) -> Option<bool> {
        let mut open = self.asking.lock().expect("asking");
        if open.as_ref().is_none_or(|a| a.nonce != nonce) {
            return None;
        }
        let asked = open.take().expect("checked");
        let fresh = asked.since.elapsed() < self.timing.approval;
        Some(fresh && asked.answer.send(allow).is_ok())
    }

    /// The person said yes to this very step on a card of a chat: the action as `shown` had it,
    /// and bringing its window to the front and scrolling in it.
    pub fn allow(&self, action: &Action, way: Option<Way>, shown: Shown) {
        let pid = shown.window.pid;
        self.allowed.lock().expect("allowed").extend([("front", pid), ("scroll", pid)]);
        let details = format!("{}\n{}", action.description(), shown.window.app);
        let label = Redactor::default().display(&action.label());
        *self.grant.lock().expect("grant") = Some(Grant { label, details, at: Instant::now(), shown });
        *self.way.lock().expect("way") = way;
    }

    fn take_grant(&self, label: &str, description: &str, app: &str) -> Option<Shown> {
        let grant = self.grant.lock().expect("grant").take();
        grant
            .filter(|g| {
                g.label == label
                    && g.details.starts_with(description)
                    && g.details.contains(app)
                    && g.at.elapsed() < self.timing.approval
            })
            .map(|g| g.shown)
    }

    /// Lets the hand that just answered or switched windows come to rest, so that its last
    /// movement does not pause the run it allowed.
    pub fn settle(&self) {
        std::thread::sleep(self.timing.switch.min(Duration::from_millis(800)));
    }
    /// Asks the person and waits. Mouse movement does not pause a run that is waiting for an answer.
    fn ask(&self, label: &str, details: &str) -> Result<()> {
        ensure!(self.enabled.load(Ordering::SeqCst), "Hover is off.");
        ensure!(!self.refused.load(Ordering::SeqCst), "Nothing more is done for this request.");
        let stops = self.stops.load(Ordering::SeqCst);
        let lock = self.lock.get().context(STOPPED)?;
        let ticket = lock.current().context(STOPPED)?;
        ensure!(lock.reviewing(ticket), STOPPED);
        let nonce = Uuid::new_v4().to_string();
        let (answer, reply) = mpsc::channel();
        let expires = chrono::Utc::now().timestamp_millis() + self.timing.approval.as_millis() as i64;
        let card = json!({"nonce": nonce, "label": label, "details": details,
            "reason": "Mercury asks before anything changes", "expires": expires});
        let since = Instant::now();
        *self.asking.lock().expect("asking") = Some(Asking { card, nonce, since, answer });
        (self.changed)();
        let allowed = loop {
            let waited = reply.recv_timeout(Duration::from_millis(20));
            if self.stops.load(Ordering::SeqCst) != stops
                || !lock.belongs(ticket)
                || !self.enabled.load(Ordering::SeqCst)
            {
                break Err(STOPPED);
            }
            match waited {
                Ok(allow) => break if allow { Ok(()) } else { Err("You said no. Nothing was done.") },
                Err(RecvTimeoutError::Timeout) if since.elapsed() < self.timing.approval => {}
                Err(_) => break Err("The approval ran out of time. Nothing was done."),
            }
        };
        self.asking.lock().expect("asking").take();
        (self.changed)();
        if allowed.is_ok() {
            self.settle();
            ensure!(self.stops.load(Ordering::SeqCst) == stops, STOPPED);
        }
        // The run stays alive so that it can report why nothing was done.
        let resumed = lock.approved(ticket);
        if let Err(why) = allowed {
            self.refused.store(true, Ordering::SeqCst);
            bail!(why);
        }
        ensure!(resumed, STOPPED);
        #[cfg(test)]
        if let Some(hook) = self.after_yes.lock().expect("after yes").take() {
            hook();
        }
        Ok(())
    }
}

pub struct Gate {
    inner: Arc<dyn DesktopDriver>,
    shared: Arc<Shared>,
}

impl Gate {
    pub fn new(inner: Arc<dyn DesktopDriver>, shared: Arc<Shared>) -> Self {
        Self { inner, shared }
    }

    fn on(&self) -> Result<()> {
        ensure!(self.shared.enabled.load(Ordering::SeqCst), "Hover is off.");
        Ok(())
    }

    /// What has been stopped so far, to be compared right before an effect.
    fn mark(&self) -> (u64, u64) {
        let emergencies = self.shared.lock.get().map_or(0, |lock| lock.emergencies());
        (self.shared.stops.load(Ordering::SeqCst), emergencies)
    }

    fn unstopped(&self, mark: (u64, u64)) -> Result<()> {
        ensure!(self.mark() == mark, STOPPED);
        self.on()
    }

    /// Reads the run's window while nobody is using the Mac. A pause, also one that lands during
    /// the read, waits for Resume and reads anew.
    fn steady(&self, window: &WindowInfo, lock: &Interlock, ticket: u64) -> Result<Shown> {
        let mark = self.mark();
        let paused = || lock.state() == "paused" && lock.belongs(ticket);
        loop {
            while paused() {
                self.unstopped(mark)?;
                std::thread::sleep(Duration::from_millis(50));
            }
            ensure!(lock.live(ticket), STOPPED);
            let shown = self.look_at(window);
            if !paused() {
                self.unstopped(mark)?;
                ensure!(lock.live(ticket), STOPPED);
                return shown;
            }
        }
    }

    /// The app in front once it is not Mercury, which is in front when a request was just typed.
    fn wait_front(&self) -> Result<AppIdentity> {
        let since = Instant::now();
        let stops = self.shared.stops.load(Ordering::SeqCst);
        // While the person switches windows, their mouse does not pause the run.
        let mut waiting = None;
        let found = loop {
            self.on()?;
            ensure!(self.shared.stops.load(Ordering::SeqCst) == stops, STOPPED);
            let front = self.inner.front_app()?;
            if !places::is_mercury(&front) {
                break Ok(front);
            }
            if since.elapsed() >= self.shared.timing.switch {
                break Err("Bring the window you want Hover to work in to the front, then ask again.");
            }
            if waiting.is_none()
                && let Some(lock) = self.shared.lock.get()
                && let Some(ticket) = lock.current()
                && lock.reviewing(ticket)
            {
                waiting = Some((lock, ticket));
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if let Some((lock, ticket)) = waiting {
            if found.is_ok() {
                self.shared.settle();
            }
            ensure!(lock.approved(ticket), STOPPED);
        }
        found.map_err(anyhow::Error::msg)
    }

    /// Whether the window in front may be read, settled before anything in it is. Returns the app
    /// and, in a browser, the address of the page and the id of the window that shows it.
    fn admit(&self) -> Result<(AppIdentity, String, u32)> {
        ensure!(
            self.inner.permissions().accessibility,
            "Allow Accessibility in Settings, Hover. Without it Hover cannot tell a password field from any other, so nothing is read."
        );
        let app = self.wait_front()?;
        places::admit(&app, "")?;
        // The title is judged before anything in the window is read.
        let page = self.inner.launch_info(Some(app.pid));
        if let Ok(page) = &page
            && page.pid == app.pid
        {
            places::admit(&app, &page.title)?;
        }
        if !places::is_browser(&app) {
            return Ok((app, page.map(|p| p.document).unwrap_or_default(), 0));
        }
        let page = page?;
        ensure!(page.pid == app.pid, OUTDATED);
        places::admit_page(&page.document)?;
        Ok((app, page.document, page.window))
    }

    /// The app a window belongs to, refused when Hover keeps out of it.
    fn admit_window(&self, window: &WindowInfo) -> Result<AppIdentity> {
        let app = self.inner.identity(window.pid)?;
        places::admit(&app, &window.title)?;
        Ok(app)
    }

    /// The browser window in front, by process and id, when its page was admitted. It is the only
    /// browser window whose title Hover may give.
    fn admitted_window(&self) -> Option<(u32, u64)> {
        let app = self.inner.front_app().ok().filter(places::is_browser)?;
        let page = self.inner.launch_info(Some(app.pid)).ok()?;
        let open = page.pid == app.pid
            && page.window != 0
            && places::admit(&app, &page.title).is_ok()
            && places::admit_page(&page.document).is_ok();
        open.then(|| (app.pid, u64::from(page.window)))
    }

    fn screened(&self, mut frame: Frame) -> Result<Frame> {
        self.admit_window(&frame.window)?;
        ensure!(!guard::private_frame(&frame), PRIVATE);
        ensure!(!frame.restricted, "This window has a password or other protected field, so Hover does not read it.");
        ensure!(
            !frame.source.contains("(partial)"),
            "Hover could not read the whole window, so it cannot rule out a password field. Nothing was used."
        );
        // Field contents never leave the driver.
        for target in frame.targets.iter_mut().filter(|t| t.protected) {
            target.label = "Protected field".into();
            target.context.clear();
        }
        Ok(frame)
    }

    pub fn look(&self, pixels: bool) -> Result<(Frame, Shown)> {
        let (app, document, focused) = self.admit()?;
        // The window that would be read is settled before anything in it is.
        let top = self.inner.top_window()?;
        ensure!(top.pid == app.pid, "Another app's window lies over the one in front, so nothing was read.");
        self.admit_window(&top)?;
        ensure!(!places::is_browser(&app) || top.id == u64::from(focused), ELSEWHERE);
        let frame = self.screened(self.inner.observe_window(&top, pixels)?)?;
        ensure!(frame.window.pid == app.pid, "Another window took the front. Nothing was done.");
        self.unchanged(&app, &document, focused)?;
        let display = self
            .inner
            .displays(true)
            .ok()
            .and_then(|screens| {
                screens.into_iter().find(|d| d.windows.iter().any(|w| w.id == frame.window.id)).map(|d| d.name)
            })
            .unwrap_or_else(|| "this display".into());
        let words = frame.targets.iter().map(|t| (t.label.clone(), t.rect));
        let shown = Shown {
            window: frame.window.clone(),
            document,
            focused: self.inner.focused_control(app.pid)?,
            display,
            targets: frame.targets.clone(),
            text: words.chain(frame.spans.iter().map(|s| (s.text.clone(), s.rect))).collect(),
            values: (frame.field_digest.clone(), frame.whole_digest.clone(), frame.field_values.clone()),
        };
        *self.shared.seen.lock().expect("seen") = Some(shown.clone());
        Ok((frame, shown))
    }

    /// Whether the app and the page are still the ones admitted before a read.
    fn unchanged(&self, app: &AppIdentity, document: &str, window: u32) -> Result<()> {
        const MOVED: &str = "The window in front changed while Hover read it, so what was read was dropped.";
        ensure!(self.inner.front_app()?.pid == app.pid, MOVED);
        if places::is_browser(app) {
            let page = self.inner.launch_info(Some(app.pid))?;
            ensure!(page.pid == app.pid && page.document == document && page.window == window, MOVED);
            places::admit(app, &page.title)?;
            places::admit_page(&page.document)?;
        }
        Ok(())
    }

    /// Reads the window a run is working in again, bringing it back to the front first.
    fn look_at(&self, window: &WindowInfo) -> Result<Shown> {
        self.on()?;
        self.inner.focus(window)?;
        let (_, shown) = self.look(false)?;
        ensure!(shown.window.id == window.id && shown.window.pid == window.pid, OUTDATED);
        Ok(shown)
    }

    fn effect(&self, label: &str, details: &str) -> Result<()> {
        self.on()?;
        self.shared.ask(label, details)?;
        self.on()
    }

    /// Right before an approved change is made. When it cannot be written down, it is not made.
    fn acted(&self, app: &str, gesture: &str, exactly: &str) -> Result<()> {
        self.shared.record.get().map_or(Ok(()), |record| record(app, gesture, exactly))
    }

    /// [`Gate::acted`] for what one yes covers many times: tried until it is written down.
    fn acted_once(&self, what: &'static str, pid: u32, app: &str, gesture: &str, exactly: &str) -> Result<()> {
        if !self.shared.recorded.lock().expect("recorded").contains(&(what, pid)) {
            self.acted(app, gesture, exactly)?;
            self.shared.recorded.lock().expect("recorded").insert((what, pid));
        }
        Ok(())
    }

    /// For a change that carries no ticket of its own: waits while the person has paused the run.
    fn rested(&self, mark: (u64, u64)) -> Result<()> {
        let lock = self.shared.lock.get().context(STOPPED)?;
        let ticket = lock.holder().context(STOPPED)?;
        while lock.state() == "paused" && lock.belongs(ticket) {
            self.unstopped(mark)?;
            std::thread::sleep(Duration::from_millis(50));
        }
        self.unstopped(mark)?;
        ensure!(lock.live(ticket), STOPPED);
        Ok(())
    }

    /// Asks for such a change. It waits for Resume both before asking and after the yes.
    fn approve(&self, label: &str, details: &str) -> Result<()> {
        let mark = self.mark();
        self.rested(mark)?;
        self.effect(label, details)?;
        self.rested(mark)
    }

    /// Asks only the first time this request does this in this app.
    fn once(&self, what: &'static str, pid: u32, label: &str, details: &str) -> Result<()> {
        if !self.shared.allowed.lock().expect("allowed").contains(&(what, pid)) {
            self.effect(label, details)?;
            self.shared.allowed.lock().expect("allowed").insert((what, pid));
        }
        Ok(())
    }

    /// The clipboard, when it holds nothing but text.
    fn plain_clipboard(&self) -> Result<Clipboard> {
        let held = self.inner.clipboard()?;
        ensure!(
            held.chars > 0 && !held.other,
            "Hover pastes plain text only. The clipboard holds none, is marked as private, or has files or pictures beside it."
        );
        Ok(held)
    }

    /// Refuses to start a shell or a password app, by the name asked for and by the app that name
    /// leads to. Says whether that app could be told.
    fn may_start(&self, app: &str) -> Result<bool> {
        places::may_open(app)?;
        let bundle = self.inner.app_id(app);
        if let Some(bundle) = &bundle {
            places::may_open_bundle(bundle)?;
        }
        Ok(bundle.is_some())
    }

    /// Refuses a press on a Paste control while the clipboard gives no text: marked as concealed,
    /// which is how the driver hands it over, or holding only something else.
    fn may_press(&self, name: &str) -> Result<()> {
        if pastes(name) {
            let held = self.inner.clipboard()?;
            ensure!(held.chars > 0 || !held.other, PASTE_HELD);
        }
        Ok(())
    }

    fn send(&self, window: &WindowInfo, action: &Action, lock: &Interlock, ticket: u64) -> Result<()> {
        self.on()?;
        ensure!(lock.live(ticket) || (lock.state() == "paused" && lock.belongs(ticket)), STOPPED);
        let app = self.admit_window(window)?;
        let target = &action.target;
        ensure!(!target.protected, places::SECRET);
        match &action.gesture {
            Gesture::OpenUrl { .. } => bail!(NO_WEB),
            Gesture::OpenApp { app } => {
                self.may_start(app)?;
            }
            _ => {}
        }
        // Scrolling only moves what is shown.
        if matches!(action.gesture, Gesture::Scroll { .. }) {
            let shown = self.steady(window, lock, ticket)?;
            let details = format!("Scroll in {}\n{}", app.app, shown.place(None));
            self.once("scroll", window.pid, "Scroll this window", &details)?;
            self.acted_once("scroll", window.pid, &app.app, "scroll", &details)?;
            self.steady(window, lock, ticket)?;
            return self.inner.dispatch(window, action, lock, ticket);
        }
        let paste = matches!(&action.gesture, Gesture::Shortcut { key } if key == "paste");
        // Where the words would go: the control named, or the one that has the keyboard.
        let keyed = paste
            || matches!(&action.gesture, Gesture::Enter)
            || matches!(&action.gesture, Gesture::Shortcut { key } if matches!(key.as_str(), "enter" | "space" | "backspace"));
        let writes = keyed || matches!(action.gesture, Gesture::Type { .. });
        let redactor = Redactor::default();
        let (label, description) = (redactor.display(&action.label()), action.description());
        // Hover's own card cannot show what is on the clipboard, so a paste always asks here.
        let granted = self.shared.take_grant(&label, &description, &window.app).filter(|_| !paste);
        let before = self.steady(window, lock, ticket)?;
        if writes {
            let mut focus = before.focused.split('|');
            let (role, name) = (focus.next().unwrap_or(""), focus.next().unwrap_or(""));
            let field = if keyed {
                format!("{role} {name}")
            } else {
                format!("{} {} {}", target.label, target.context, target.role)
            };
            ensure!(!places::secret_field(&field), places::SECRET);
            ensure!(
                !keyed || !role.trim().is_empty(),
                "Hover cannot tell which control has the keyboard, so it does not press Enter, Space or paste there."
            );
            let unnamed = if keyed {
                name.trim().is_empty()
            } else {
                matches!(target.label.trim(), "" | "Text field") && target.context.trim().is_empty()
            };
            ensure!(
                !(unnamed && places::is_browser(&app)),
                "This field on a web page has no name, so Hover cannot tell what it is for and does not write in it."
            );
        }
        // What a click presses, or what Enter or Space would press.
        let pressed = match &action.gesture {
            Gesture::Click | Gesture::Double => target.label.as_str(),
            _ if keyed && !paste => before.focused.split('|').nth(1).unwrap_or(""),
            _ => "",
        }
        .to_string();
        // Also for Enter and Space on the control that has the keyboard.
        ensure!(!never(&pressed), NEVER);
        if let Some(Way::Choose(option)) = &*self.shared.way.lock().expect("way") {
            ensure!(matches!(target.role.as_str(), "AXPopUpButton" | "AXMenuButton"), NOT_A_LIST);
            ensure!(!never(option) && !pastes(option), NEVER);
        }
        self.may_press(&pressed)?;
        let clipboard = if paste { Some(self.plain_clipboard()?) } else { None };
        let shown = match granted {
            Some(shown) => shown,
            None => {
                let mut details = description.clone();
                if let Some(held) = &clipboard {
                    let text = short(&redactor.clean(&held.text), 200);
                    details.push_str(&format!("\nPastes: {text}\n{} characters in all", held.chars));
                }
                let control = (!keyed).then_some(target.rect);
                let details = format!("{details}\n{}", before.place(control));
                self.effect(&label, &details)?;
                before
            }
        };
        let gesture = match &action.gesture {
            Gesture::Click if matches!(*self.shared.way.lock().expect("way"), Some(Way::Choose(_))) => "choose",
            Gesture::Click => "click",
            Gesture::Double => "double click",
            Gesture::Type { .. } => "typing",
            Gesture::Enter => "enter",
            Gesture::Shortcut { .. } => "shortcut",
            Gesture::OpenApp { .. } => "open app",
            _ => "other input",
        };
        self.acted(&app.app, gesture, &description)?;
        // Writing it down takes time, so the last look comes after it.
        let now = self.steady(window, lock, ticket)?;
        ensure!(shown.same(&now, action), OUTDATED);
        self.may_press(&pressed)?;
        if let Some(held) = clipboard {
            let now = self.plain_clipboard()?;
            ensure!(now.change == held.change && now.text == held.text, OUTDATED);
        }
        let way = self.shared.way.lock().expect("way").take();
        // A control's own press is preferred: the person's pointer stays where it is.
        let way = way.or_else(|| {
            (action.gesture == Gesture::Click && self.inner.pressable(window, target)).then_some(Way::Press)
        });
        match way {
            Some(way) => {
                ensure!(lock.live(ticket), STOPPED);
                match way {
                    Way::Press => self.inner.press(window, target),
                    Way::Choose(option) => self.inner.choose(window, target, &option),
                }
            }
            None => self.inner.dispatch(window, action, lock, ticket),
        }
    }

    /// An item of the menu bar, after a yes on a card of a chat, in the window that card showed.
    pub fn menu_step(&self, shown: &Shown, path: &[String], lock: &Interlock, ticket: u64) -> Result<()> {
        self.on()?;
        ensure!(!apple_menu(path) && !path.iter().any(|name| never(name)), NEVER);
        ensure!(!path.last().is_some_and(|item| closes(item)), NEVER);
        ensure!(!path.iter().any(|name| pastes(name)), PASTES);
        let app = self.admit_window(&shown.window)?;
        // Bringing its window to the front is part of the yes, also when it was given elsewhere.
        self.shared.allowed.lock().expect("allowed").insert(("front", shown.window.pid));
        ensure!(shown.same_window(&self.steady(&shown.window, lock, ticket)?), OUTDATED);
        self.acted(&app.app, "menu", &path.join(" > "))?;
        ensure!(lock.live(ticket), STOPPED);
        self.inner.menu(&shown.window, path)
    }

    /// Opens an app after a yes on a card of a chat.
    pub fn open_step(&self, app: &str, lock: &Interlock, ticket: u64) -> Result<()> {
        self.on()?;
        ensure!(!never(app), NEVER);
        // Judged by what it is, not only by its name. An app that cannot be told is not opened.
        ensure!(self.may_start(app)?, "Mercury cannot tell which app that is, so it did not open it.");
        self.acted(app, "open app", app)?;
        ensure!(lock.live(ticket), STOPPED);
        self.inner.open_app(app)
    }
}

impl DesktopDriver for Gate {
    fn supports(&self) -> Capabilities {
        self.inner.supports()
    }
    fn release_capture(&self) {
        self.inner.release_capture()
    }
    fn permissions(&self) -> Permissions {
        self.inner.permissions()
    }
    fn permissions_page(&self, kind: &str) -> Result<()> {
        self.on()?;
        self.inner.permissions_page(kind)
    }
    fn monitor(&self, lock: Arc<Interlock>) -> Result<()> {
        self.on()?;
        self.inner.monitor(lock)
    }
    fn unmonitor(&self) {
        self.inner.unmonitor()
    }
    fn restore_apps(&self) {
        self.inner.restore_apps()
    }
    fn front_app(&self) -> Result<AppIdentity> {
        self.inner.front_app()
    }
    fn identity(&self, pid: u32) -> Result<AppIdentity> {
        self.inner.identity(pid)
    }
    fn has_app_loop(&self) -> bool {
        self.inner.has_app_loop()
    }
    fn unpoint(&self) {
        self.inner.unpoint()
    }
    fn observe(&self, pixels: bool) -> Result<Frame> {
        self.on()?;
        Ok(self.look(pixels)?.0)
    }
    fn observe_display(&self, _: u32, _: bool) -> Result<Frame> {
        bail!(FRONT_ONLY)
    }
    fn displays(&self, list_windows: bool) -> Result<Vec<Display>> {
        self.on()?;
        let mut screens = self.inner.displays(list_windows)?;
        let admitted = self.admitted_window();
        for screen in &mut screens {
            screen.windows.retain_mut(|w| {
                let Ok(app) = self.admit_window(w) else { return false };
                if places::is_browser(&app) && admitted != Some((w.pid, w.id)) {
                    w.title.clear();
                }
                true
            });
        }
        Ok(screens)
    }
    fn browser_page(&self, read_links: bool) -> Result<Option<BrowserPage>> {
        self.on()?;
        let (app, document, window) = self.admit()?;
        let page = self.inner.browser_page(read_links)?;
        self.unchanged(&app, &document, window)?;
        Ok(page.filter(|p| !p.restricted && self.admit_window(&p.window).is_ok()))
    }
    fn browser_page_on(&self, _: u32) -> Result<Option<BrowserPage>> {
        bail!(FRONT_ONLY)
    }
    fn browser_tab_ids(&self, window: &WindowInfo) -> Result<Vec<u64>> {
        self.on()?;
        self.admit_window(window)?;
        self.inner.browser_tab_ids(window)
    }
    fn chrome_close_target(&self, window: &WindowInfo, title: &str) -> Result<ChromeClose> {
        self.on()?;
        self.admit_window(window)?;
        self.inner.chrome_close_target(window, title)
    }
    fn launch_info(&self, expected_browser: Option<u32>) -> Result<LaunchInfo> {
        self.on()?;
        let app = self.wait_front()?;
        if places::admit(&app, "").is_err() {
            return Ok(LaunchInfo::default());
        }
        let mut info = self.inner.launch_info(expected_browser)?;
        let browser = places::is_browser(&app);
        let page = !browser || info.document.is_empty() || places::admit_page(&info.document).is_ok();
        let open = info.pid == app.pid && places::admit(&app, &info.title).is_ok() && page;
        // With no address the page was not judged, so its title stays behind.
        if browser && info.document.is_empty() {
            info.title.clear();
        }
        Ok(if open { info } else { LaunchInfo::default() })
    }
    fn launch_info_auto(&self) -> Result<LaunchInfo> {
        self.launch_info(None)
    }
    fn post_info(&self, _: u32) -> Result<LaunchInfo> {
        bail!(FRONT_ONLY)
    }
    fn post_frame(&self, _: u32, _: &str) -> Result<Option<Frame>> {
        bail!(FRONT_ONLY)
    }
    fn focus(&self, window: &WindowInfo) -> Result<()> {
        self.on()?;
        let app = self.admit_window(window)?;
        let front = self.inner.front_app()?;
        // Coming back from Mercury, where the yes was given, is not switching apps.
        if front.pid != window.pid && !places::is_mercury(&front) {
            let details = format!("Bring {} · {} to the front", app.app, window.title);
            let mark = self.mark();
            self.rested(mark)?;
            self.once("front", window.pid, &format!("Switch to {}", app.app), &details)?;
            self.acted_once("front", window.pid, &app.app, "switch app", &details)?;
            self.rested(mark)?;
        }
        self.inner.focus(window)
    }
    fn dispatch(&self, window: &WindowInfo, action: &Action, lock: &Interlock, ticket: u64) -> Result<()> {
        self.send(window, action, lock, ticket)
    }
    fn open_url(&self, _: &str) -> Result<()> {
        bail!(NO_WEB)
    }
    fn open_url_in(&self, _: &str, _: Option<&str>) -> Result<()> {
        bail!(NO_WEB)
    }
    fn open_url_window(&self, _: &str, _: &str) -> Result<()> {
        bail!(NO_WEB)
    }
    fn open_post(&self, _: &str, _: Option<&str>) -> Result<()> {
        bail!(NO_WEB)
    }
    fn open_app(&self, app: &str) -> Result<()> {
        self.on()?;
        self.may_start(app)?;
        let mark = self.mark();
        self.approve(&format!("Open {app}"), &format!("Open the app {app}"))?;
        self.acted(app, "open app", app)?;
        self.rested(mark)?;
        self.inner.open_app(app)
    }
    fn system_command(&self, command: &str) -> Result<Option<String>> {
        let mut details = format!("Change a setting of this Mac: {command}");
        let lower = command.to_lowercase();
        if ["dark", "light", "appearance"].iter().any(|word| lower.contains(word)) {
            details.push_str("\nThe first time, macOS asks you to let Mercury control System Events.");
        }
        self.approve(&format!("Mac setting: {command}"), &details)?;
        self.acted("This Mac", "mac setting", command)?;
        self.inner.system_command(command)
    }
    fn window_action(&self, action: &str, display: Option<u32>) -> Result<String> {
        self.on()?;
        ensure!(!never(action) && !action.contains("close") && !action.contains("quit"), NEVER);
        let mark = self.mark();
        self.rested(mark)?;
        let shown = self.look(false)?.1;
        let change = action.replace('_', " ");
        let details = format!("{change} the window in front\n{}", shown.place(None));
        let lock = self.shared.lock.get().context(STOPPED)?;
        let ticket = lock.holder().context(STOPPED)?;
        self.approve(&format!("Window: {change}"), &details)?;
        ensure!(shown.same_window(&self.steady(&shown.window, lock, ticket)?), OUTDATED);
        self.unstopped(mark)?;
        self.acted(&shown.window.app, "window change", &details)?;
        self.inner.window_action_on(&shown.window, action, display)
    }
    fn hide_app(&self, app: &str) -> Result<bool> {
        self.approve(&format!("Hide {app}"), &format!("Hide the app {app}"))?;
        self.acted(app, "hide app", app)?;
        self.inner.hide_app(app)
    }
    fn place_launch(&self, display: u32, info: &LaunchInfo) -> Result<()> {
        self.approve("Move a window", &format!("Move the new {} window to another screen", info.app))?;
        self.acted(&info.app, "window change", &info.app)?;
        self.inner.place_launch(display, info)
    }
    fn press_chrome_close(
        &self,
        window: &WindowInfo,
        title: &str,
        expected: &ChromeClose,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        self.on()?;
        // Hover's own card already named this tab. A yes to it is not asked for again.
        let label = Redactor::default().display(&reflexdesk::model::close_tab_label(title));
        let granted = self.shared.take_grant(&label, reflexdesk::model::CLOSE_TAB_DETAILS, "");
        let shown = match &granted {
            Some(shown) => shown.clone(),
            None => self.steady(window, lock, ticket)?,
        };
        let details = format!("Close the {} tab \"{title}\"\n{}", window.app, shown.place(None));
        if granted.is_none() {
            self.effect(&format!("Close the tab {title}"), &details)?;
        }
        ensure!(shown.same_window(&self.steady(window, lock, ticket)?), OUTDATED);
        self.acted(&window.app, "close tab", &details)?;
        self.inner.press_chrome_close(window, title, expected, lock, ticket)
    }
    fn open_browser_tab(&self, _: &BrowserPage, _: &str, _: bool, _: &Interlock, _: u64) -> Result<()> {
        bail!(NO_WEB)
    }
    fn close_browser_tab(&self, window: &WindowInfo, tab: u64, lock: &Interlock, ticket: u64) -> Result<()> {
        let shown = self.steady(window, lock, ticket)?;
        let details = format!("Close a {} tab that Hover opened\n{}", window.app, shown.place(None));
        self.effect("Close a tab Hover opened", &details)?;
        ensure!(shown.same_window(&self.steady(window, lock, ticket)?), OUTDATED);
        self.acted(&window.app, "close tab", &details)?;
        self.inner.close_browser_tab(window, tab, lock, ticket)
    }
    fn open_browser_window(&self, _: &BrowserPage, _: &str, _: bool, _: &Interlock, _: u64) -> Result<()> {
        bail!(NO_WEB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use reflexdesk::model::{Rect, Target};

    #[test]
    fn a_name_from_a_page_stays_one_line_on_the_card() {
        assert_eq!(one_line("Pay now\nOn Display 1\r\n\u{2028}Beside it:\tCancel"), "Pay now On Display 1 Beside it: Cancel");
        assert_eq!(one_line("invoice\u{202e}fdp.exe"), "invoicefdp.exe");
        assert_eq!(one_line("Réunion d’équipe 你好"), "Réunion d’équipe 你好");
    }

    /// Records what would have reached the Mac.
    #[derive(Default)]
    struct Record {
        done: Mutex<Vec<String>>,
        focused: Mutex<String>,
        clipboard: Mutex<String>,
        files: AtomicBool,
        copies: AtomicU64,
        value: Mutex<String>,
        above: Mutex<Vec<Target>>,
        /// Another window has come on top.
        covered: AtomicBool,
        /// Like `during`, but at the very end of a read.
        late: Mutex<Option<(usize, Hook)>>,
        whole: Mutex<String>,
        browser: AtomicBool,
        document: Mutex<String>,
        /// The browser's focused window is not the one on top.
        focused_elsewhere: AtomicBool,
        screens: Mutex<Vec<Display>>,
        /// Runs once, during the given read from now.
        during: Mutex<Option<(usize, Hook)>>,
    }

    type Hook = Box<dyn FnOnce() + Send>;

    impl DesktopDriver for Record {
        fn supports(&self) -> Capabilities {
            Capabilities::everything()
        }
        fn permissions(&self) -> Permissions {
            Permissions { accessibility: true, ..Permissions::default() }
        }
        fn permissions_page(&self, _: &str) -> Result<()> {
            bail!("no prompts in tests")
        }
        fn monitor(&self, _: Arc<Interlock>) -> Result<()> {
            Ok(())
        }
        fn front_app(&self) -> Result<AppIdentity> {
            self.identity(window().pid)
        }
        fn identity(&self, pid: u32) -> Result<AppIdentity> {
            let bundle = if pid == 11 { "com.bitwarden.desktop" } else { "com.apple.TextEdit" };
            if self.browser.load(Ordering::SeqCst) {
                let (app, bundle) = ("Safari".into(), "com.apple.Safari".into());
                return Ok(AppIdentity { pid, app, bundle, language: "en".into(), web: true });
            }
            Ok(AppIdentity { pid, app: "TextEdit".into(), bundle: bundle.into(), ..Default::default() })
        }
        fn focused_control(&self, _: u32) -> Result<String> {
            Ok(self.focused.lock().unwrap().clone())
        }
        fn clipboard(&self) -> Result<Clipboard> {
            let text = self.clipboard.lock().unwrap().clone();
            let change = self.copies.load(Ordering::SeqCst) as i64;
            Ok(Clipboard { chars: text.chars().count(), text, change, other: self.files.load(Ordering::SeqCst) })
        }
        fn top_window(&self) -> Result<WindowInfo> {
            Ok(window())
        }
        fn window_action(&self, action: &str, _: Option<u32>) -> Result<String> {
            // As a driver does: whatever is on top at that moment.
            let top = if self.covered.load(Ordering::SeqCst) { 99 } else { window().id };
            self.done.lock().unwrap().push(format!("{action} {top}"));
            Ok("moved".into())
        }
        fn window_action_on(&self, on: &WindowInfo, action: &str, _: Option<u32>) -> Result<String> {
            ensure!(!self.covered.load(Ordering::SeqCst) && on.id == window().id, "That window is gone.");
            self.done.lock().unwrap().push(format!("{action} {}", on.id));
            Ok("moved".into())
        }
        fn displays(&self, _: bool) -> Result<Vec<Display>> {
            let mut late = self.late.lock().unwrap();
            if let Some((reads, hook)) = late.take() {
                if reads > 1 {
                    *late = Some((reads - 1, hook));
                } else {
                    hook();
                }
            }
            Ok(self.screens.lock().unwrap().clone())
        }
        fn system_command(&self, command: &str) -> Result<Option<String>> {
            self.done.lock().unwrap().push(command.into());
            Ok(None)
        }
        fn open_app(&self, app: &str) -> Result<()> {
            self.done.lock().unwrap().push(app.into());
            Ok(())
        }
        fn hide_app(&self, app: &str) -> Result<bool> {
            self.done.lock().unwrap().push(app.into());
            Ok(true)
        }
        fn place_launch(&self, _: u32, info: &LaunchInfo) -> Result<()> {
            self.done.lock().unwrap().push(info.app.clone());
            Ok(())
        }
        fn focus(&self, on: &WindowInfo) -> Result<()> {
            // Only a switch to another app is a change.
            if on.pid != window().pid {
                self.done.lock().unwrap().push("switch".into());
            }
            Ok(())
        }
        fn launch_info(&self, _: Option<u32>) -> Result<LaunchInfo> {
            let document = self.document.lock().unwrap().clone();
            let window = if self.focused_elsewhere.load(Ordering::SeqCst) { 4 } else { window().id as u32 };
            Ok(LaunchInfo { app: "Safari".into(), pid: 9, title: "Accounts".into(), document, window })
        }
        fn observe(&self, _: bool) -> Result<Frame> {
            let mut during = self.during.lock().unwrap();
            if let Some((reads, hook)) = during.take() {
                if reads > 1 {
                    *during = Some((reads - 1, hook));
                } else {
                    hook();
                }
            }
            let mut targets = vec![button("Body")];
            targets.extend(self.above.lock().unwrap().clone());
            let whole_digest = self.whole.lock().unwrap().clone();
            let field_values = vec![self.value.lock().unwrap().clone()];
            Ok(Frame { window: window(), targets, field_values, whole_digest, ..Default::default() })
        }
        fn press_chrome_close(&self, _: &WindowInfo, title: &str, _: &ChromeClose, _: &Interlock, _: u64) -> Result<()> {
            self.done.lock().unwrap().push(format!("close {title}"));
            Ok(())
        }
        fn dispatch(&self, _: &WindowInfo, action: &Action, _: &Interlock, _: u64) -> Result<()> {
            self.done.lock().unwrap().push(action.description());
            Ok(())
        }
    }

    fn window() -> WindowInfo {
        WindowInfo { id: 3, pid: 9, app: "TextEdit".into(), title: "Draft".into(), ..Default::default() }
    }

    fn button(label: &str) -> Target {
        Target { label: label.into(), role: "button".into(), rect: Rect { x: 1., y: 1., w: 9., h: 9. }, ..Default::default() }
    }

    fn type_into(label: &str) -> Action {
        Action { gesture: Gesture::Type { text: "hello".into(), submit: false }, target: button(label) }
    }

    struct Rig {
        gate: Gate,
        record: Arc<Record>,
        lock: Arc<Interlock>,
        ticket: u64,
    }

    fn rig() -> Rig {
        let record = Arc::new(Record::default());
        let shared = Shared::new(Timing { approval: Duration::from_millis(200), switch: Duration::ZERO }, || {});
        let lock = Arc::new(Interlock::default());
        let _ = shared.lock.set(lock.clone());
        let ticket = lock.begin().unwrap();
        Rig { gate: Gate::new(record.clone(), shared), record, lock, ticket }
    }

    impl Rig {
        fn send(&self, window: &WindowInfo, action: &Action) -> String {
            let sent = self.gate.dispatch(window, action, &self.lock, self.ticket);
            sent.map_or_else(|e| e.to_string(), |()| "sent".into())
        }
        /// A yes to Hover's own card for exactly this action.
        fn yes(&self, action: &Action) {
            let redactor = Redactor::default();
            let details = format!("{}\n{}", action.description(), window().app);
            let shown = self.gate.look(false).unwrap().1;
            let grant = Grant { label: redactor.display(&action.label()), details, at: Instant::now(), shown };
            *self.gate.shared.grant.lock().unwrap() = Some(grant);
        }
    }

    #[test]
    fn a_yes_to_hovers_card_closes_the_named_tab_without_asking_again() {
        let rig = rig();
        let close = |title: &str| {
            let tab = ChromeClose { ids: vec![1, 2], tab: 1, rect: Rect { x: 1., y: 1., w: 9., h: 9. } };
            let done = rig.gate.press_chrome_close(&window(), title, &tab, &rig.lock, rig.ticket);
            done.map_or_else(|e| e.to_string(), |()| "closed".into())
        };
        let yes = || {
            let shown = rig.gate.look(false).unwrap().1;
            let label = reflexdesk::model::close_tab_label("News");
            let details = reflexdesk::model::CLOSE_TAB_DETAILS.into();
            *rig.gate.shared.grant.lock().unwrap() = Some(Grant { label, details, at: Instant::now(), shown });
        };
        yes();
        assert_eq!(close("News"), "closed");
        // Used up, and never good for another tab.
        assert!(close("News").contains("ran out of time"));
        rig.gate.shared.begin();
        yes();
        assert!(close("Bank").contains("ran out of time"));
        assert_eq!(rig.record.done.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_yes_covers_one_action_and_nothing_else() {
        let rig = rig();
        let action = type_into("Body");
        rig.yes(&action);
        assert_eq!(rig.send(&window(), &action), "sent");
        // Used up: the same action asks again, and unanswered it does not run.
        assert!(rig.send(&window(), &action).contains("ran out of time"));
        assert_eq!(rig.record.done.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_yes_to_other_words_is_no_yes() {
        let rig = rig();
        rig.yes(&type_into("Body"));
        let mut other = type_into("Body");
        other.gesture = Gesture::Type { text: "send the money".into(), submit: true };
        assert!(rig.send(&window(), &other).contains("ran out of time"));
        assert!(rig.record.done.lock().unwrap().is_empty());
    }

    #[test]
    fn destroying_and_quitting_are_refused_whatever_was_said_yes_to() {
        for label in ["Empty Trash", "Empty Bin", "Erase", "Delete Immediately", "Quit TextEdit", "Force Quit", "Vider la corbeille"] {
            let rig = rig();
            for gesture in [Gesture::Click, Gesture::Double] {
                let action = Action { gesture, target: button(label) };
                rig.yes(&action);
                assert_eq!(rig.send(&window(), &action), NEVER, "{label}");
            }
            // Return on that control is the same press.
            *rig.record.focused.lock().unwrap() = format!("AXButton|{label}");
            let enter = Action { gesture: Gesture::Enter, target: button("window") };
            rig.yes(&enter);
            assert_eq!(rig.send(&window(), &enter), NEVER, "{label}");
            assert!(rig.record.done.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn secret_fields_and_private_windows_are_refused_without_a_question() {
        let rig = rig();
        for label in ["Password", "Passcode", "CVC", "Card number", "Verification code", "API key"] {
            let action = type_into(label);
            rig.yes(&action);
            assert!(rig.send(&window(), &action).contains("never types"), "{label}");
        }
        let mut protected = type_into("Body");
        protected.target.protected = true;
        assert!(rig.send(&window(), &protected).contains("never types"));
        let vault = WindowInfo { pid: 11, ..window() };
        assert_eq!(rig.send(&vault, &type_into("Body")), PRIVATE);
        assert!(rig.record.done.lock().unwrap().is_empty());
        assert!(rig.gate.shared.card().is_none());
    }

    #[test]
    fn a_stopped_run_sends_nothing() {
        let rig = rig();
        let action = type_into("Body");
        rig.yes(&action);
        rig.lock.stop();
        assert_eq!(rig.send(&window(), &action), STOPPED);
        assert!(rig.record.done.lock().unwrap().is_empty());
    }

    /// Stands in for the record of actions: keeps what was written down and then does `during`.
    fn written(rig: &Rig, during: impl Fn(usize) -> Result<()> + Send + Sync + 'static) -> Arc<Mutex<Vec<String>>> {
        let rows = Arc::new(Mutex::new(Vec::new()));
        let kept = rows.clone();
        let hook = move |app: &str, gesture: &str, _: &str| {
            let mut rows = kept.lock().unwrap();
            rows.push(format!("{gesture} {app}"));
            during(rows.len())
        };
        let _ = rig.gate.shared.record.set(Box::new(hook));
        rows
    }

    fn scroll() -> Action {
        Action { gesture: Gesture::Scroll { lines: -3 }, target: button("Body") }
    }

    #[test]
    fn what_changes_while_the_row_is_written_stops_the_click() {
        let rig = rig();
        let action = Action { gesture: Gesture::Click, target: button("Body") };
        let record = rig.record.clone();
        written(&rig, move |_| {
            *record.value.lock().unwrap() = "1 000 000".into();
            Ok(())
        });
        rig.yes(&action);
        assert!(rig.send(&window(), &action).contains("out of date"));
        assert!(rig.record.done.lock().unwrap().is_empty());
    }

    #[test]
    fn a_stop_while_the_row_is_written_stops_a_scroll_and_a_switch() {
        let other = WindowInfo { pid: 12, ..window() };
        for switching in [false, true] {
            let rig = rig();
            let (shared, lock) = (rig.gate.shared.clone(), rig.lock.clone());
            written(&rig, move |_| {
                // As the Stop button does: the request and the run.
                shared.stop();
                lock.stop();
                Ok(())
            });
            let asked = yes_to(&rig, || {});
            let done = if switching {
                rig.gate.focus(&other).map_or_else(|e| e.to_string(), |()| "sent".into())
            } else {
                rig.send(&window(), &scroll())
            };
            asked.join().unwrap();
            assert_eq!(done, STOPPED, "{switching}");
            assert!(rig.record.done.lock().unwrap().is_empty(), "{switching}");
        }
    }

    #[test]
    fn a_scroll_that_could_not_be_written_down_is_written_before_the_next_one() {
        let rig = rig();
        let rows = written(&rig, |nth| {
            ensure!(nth > 1, "The disk is full.");
            Ok(())
        });
        let asked = yes_to(&rig, || {});
        assert_eq!(rig.send(&window(), &scroll()), "The disk is full.");
        asked.join().unwrap();
        assert!(rig.record.done.lock().unwrap().is_empty());
        assert_eq!(rig.send(&window(), &scroll()), "sent");
        assert_eq!(rig.send(&window(), &scroll()), "sent");
        assert_eq!(*rows.lock().unwrap(), ["scroll TextEdit", "scroll TextEdit"]);
    }

    #[test]
    fn an_approved_switch_to_another_app_is_written_down() {
        let rig = rig();
        let rows = written(&rig, |_| Ok(()));
        let asked = yes_to(&rig, || {});
        rig.gate.focus(&WindowInfo { pid: 12, ..window() }).unwrap();
        asked.join().unwrap();
        assert_eq!(*rows.lock().unwrap(), ["switch app TextEdit"]);
        assert_eq!(*rig.record.done.lock().unwrap(), ["switch"]);
    }

    #[test]
    fn scrolling_asks_once_in_a_request() {
        let rig = rig();
        let action = Action { gesture: Gesture::Scroll { lines: -3 }, target: button("Body") };
        let shared = rig.gate.shared.clone();
        let answers = std::thread::spawn(move || {
            let mut given = 0;
            for _ in 0..100 {
                if let Some(card) = shared.card() {
                    given += usize::from(shared.answer(card["nonce"].as_str().unwrap(), true) == Some(true));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            given
        });
        assert_eq!(rig.send(&window(), &action), "sent");
        assert_eq!(rig.send(&window(), &action), "sent");
        assert_eq!(answers.join().unwrap(), 1);
    }

    /// Answers yes to the next question, after `between` has changed something.
    fn yes_to(rig: &Rig, between: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<String> {
        let shared = rig.gate.shared.clone();
        std::thread::spawn(move || {
            for _ in 0..200 {
                if let Some(card) = shared.card() {
                    between();
                    shared.answer(card["nonce"].as_str().unwrap(), true);
                    return card["details"].as_str().unwrap().to_string();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            String::new()
        })
    }

    #[test]
    fn a_paste_shows_what_it_pastes_and_dies_when_the_clipboard_changes() {
        let rig = rig();
        let paste = Action { gesture: Gesture::Shortcut { key: "paste".into() }, target: button("window") };
        *rig.record.focused.lock().unwrap() = "AXTextArea|Commentaire".into();
        *rig.record.clipboard.lock().unwrap() = format!("Bonjour {}", "la suite ".repeat(80));
        let asked = yes_to(&rig, || {});
        assert_eq!(rig.send(&window(), &paste), "sent");
        let details = asked.join().unwrap();
        assert!(details.contains("Pastes: Bonjour la suite") && details.len() < 500, "{details}");

        let record = rig.record.clone();
        let asked = yes_to(&rig, move || *record.clipboard.lock().unwrap() = "rm -rf".into());
        assert!(rig.send(&window(), &paste).contains("out of date"));
        asked.join().unwrap();

        *rig.record.focused.lock().unwrap() = "AXTextField|Contraseña".into();
        assert!(rig.send(&window(), &paste).contains("never types"));
    }

    #[test]
    fn a_click_type_or_drag_dies_when_a_value_or_a_name_above_it_changes() {
        let drag = Action { gesture: Gesture::Drag { to: Rect { x: 50., y: 50., w: 9., h: 9. } }, target: button("Body") };
        let click = Action { gesture: Gesture::Click, target: button("Body") };
        for action in [click, type_into("Body"), drag] {
            for value in [true, false] {
                let rig = rig();
                *rig.record.focused.lock().unwrap() = "AXTextArea|Body".into();
                let record = rig.record.clone();
                let asked = yes_to(&rig, move || {
                    if value {
                        *record.value.lock().unwrap() = "1 000 000".into();
                    } else {
                        let mut name = button("Delete account of Ana");
                        name.rect.y = 40.;
                        record.above.lock().unwrap().push(name);
                    }
                });
                assert!(rig.send(&window(), &action).contains("out of date"), "{action:?} {value}");
                asked.join().unwrap();
            }
        }
    }

    #[test]
    fn a_paste_of_files_or_of_a_rewritten_clipboard_is_refused_and_the_card_says_how_long() {
        let rig = rig();
        let paste = Action { gesture: Gesture::Shortcut { key: "paste".into() }, target: button("window") };
        *rig.record.focused.lock().unwrap() = "AXTextArea|Commentaire".into();
        *rig.record.clipboard.lock().unwrap() = "x ".repeat(400);
        let record = rig.record.clone();
        // The same words, copied again.
        let asked = yes_to(&rig, move || {
            record.copies.fetch_add(1, Ordering::SeqCst);
        });
        assert!(rig.send(&window(), &paste).contains("out of date"));
        let details = asked.join().unwrap();
        assert!(details.contains("800 characters") && details.contains("Commentaire"), "{details}");

        rig.record.files.store(true, Ordering::SeqCst);
        assert!(rig.send(&window(), &paste).contains("plain text"));
        rig.record.files.store(false, Ordering::SeqCst);
        rig.record.clipboard.lock().unwrap().clear();
        assert!(rig.send(&window(), &paste).contains("plain text"));
    }

    #[test]
    fn a_stop_during_the_rescan_keeps_the_window_where_it_is() {
        let rig = rig();
        let shared = rig.gate.shared.clone();
        let record = rig.record.clone();
        let asked = yes_to(&rig, move || {
            *record.during.lock().unwrap() = Some((1, Box::new(move || shared.stop())));
        });
        assert!(rig.gate.window_action("left_half", None).is_err());
        asked.join().unwrap();
        assert!(rig.record.done.lock().unwrap().is_empty());
    }

    #[test]
    fn every_change_waits_while_the_person_has_paused_the_run() {
        let other = WindowInfo { pid: 8, ..window() };
        let info = LaunchInfo { app: "placed".into(), pid: 9, window: 3, ..Default::default() };
        for which in 0..6 {
            let rig = rig();
            let (lock, ticket, record) = (rig.lock.clone(), rig.ticket, rig.record.clone());
            let held = Arc::new(Mutex::new(None));
            let seen = held.clone();
            // The mouse moves right after the yes.
            *rig.gate.shared.after_yes.lock().unwrap() = Some(Box::new(move || {
                lock.input(false, 10);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(150));
                    *seen.lock().unwrap() = Some(record.done.lock().unwrap().len());
                    lock.resume(ticket);
                });
            }));
            let asked = yes_to(&rig, || {});
            let done = match which {
                0 => rig.gate.open_app("Calculator"),
                1 => rig.gate.hide_app("Calculator").map(drop),
                2 => rig.gate.system_command("mute").map(drop),
                3 => rig.gate.window_action("left", None).map(drop),
                4 => rig.gate.place_launch(2, &info),
                _ => rig.gate.focus(&other),
            };
            asked.join().unwrap();
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(*held.lock().unwrap(), Some(0), "change {which} ran while paused");
            done.unwrap();
            assert_eq!(rig.record.done.lock().unwrap().len(), 1, "change {which}");
        }
    }

    #[test]
    fn a_change_asked_for_while_paused_waits_for_resume_before_it_asks() {
        let rig = rig();
        rig.lock.input(false, 10);
        let (lock, ticket, shared) = (rig.lock.clone(), rig.ticket, rig.gate.shared.clone());
        let person = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            assert!(shared.card().is_none());
            assert!(lock.resume(ticket));
            for _ in 0..200 {
                if let Some(card) = shared.card() {
                    shared.answer(card["nonce"].as_str().unwrap(), true);
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        rig.gate.open_app("Calculator").unwrap();
        person.join().unwrap();
    }

    #[test]
    fn a_window_action_stays_with_the_window_that_was_shown() {
        let rig = rig();
        let record = rig.record.clone();
        // Another window comes on top at the very end of the last look.
        let asked = yes_to(&rig, move || {
            let covered = record.clone();
            *record.late.lock().unwrap() =
                Some((1, Box::new(move || covered.covered.store(true, Ordering::SeqCst))));
        });
        assert!(rig.gate.window_action("left", None).is_err());
        asked.join().unwrap();
        assert!(rig.record.done.lock().unwrap().is_empty(), "{:?}", rig.record.done.lock().unwrap());
    }

    #[test]
    fn a_yes_is_out_of_date_when_a_long_value_changed_past_what_is_kept() {
        let rig = rig();
        *rig.record.focused.lock().unwrap() = "AXTextArea|Body".into();
        let record = rig.record.clone();
        let asked = yes_to(&rig, move || *record.whole.lock().unwrap() = "another".into());
        assert!(rig.send(&window(), &type_into("Body")).contains("out of date"));
        asked.join().unwrap();
    }

    #[test]
    fn a_bank_address_is_not_passed_on_by_a_lookup() {
        let rig = rig();
        rig.record.browser.store(true, Ordering::SeqCst);
        *rig.record.document.lock().unwrap() = "https://example.com/".into();
        assert_eq!(rig.gate.launch_info(None).unwrap().document, "https://example.com/");
        *rig.record.document.lock().unwrap() = "https://secure.chase.com/web/auth/dashboard".into();
        assert_eq!(rig.gate.launch_info(None).unwrap().document, "");
    }

    #[test]
    fn a_click_on_paste_is_refused_while_the_clipboard_is_marked_private() {
        let rig = rig();
        // What the driver gives for a concealed clipboard: nothing of it.
        rig.record.files.store(true, Ordering::SeqCst);
        for label in ["Paste", "Paste and Match Style", "Coller", "Colar", "Pegar", "Einfügen", "Incolla", "Dán"] {
            for gesture in [Gesture::Click, Gesture::Double] {
                let action = Action { gesture, target: button(label) };
                rig.yes(&action);
                assert!(rig.send(&window(), &action).contains("marked as private"), "{label}");
            }
        }
        // Enter or Space on a focused Paste button is the same click.
        *rig.record.focused.lock().unwrap() = "AXButton|Paste".into();
        let enter = Action { gesture: Gesture::Enter, target: button("window") };
        rig.yes(&enter);
        assert!(rig.send(&window(), &enter).contains("marked as private"));
        assert!(rig.record.done.lock().unwrap().is_empty());
        // Another control, and Paste with plain text on the clipboard, work as before.
        rig.record.above.lock().unwrap().extend([button("Pasteboard settings"), button("Paste")]);
        let other = Action { gesture: Gesture::Click, target: button("Pasteboard settings") };
        rig.yes(&other);
        assert_eq!(rig.send(&window(), &other), "sent");
        rig.record.files.store(false, Ordering::SeqCst);
        *rig.record.clipboard.lock().unwrap() = "Bonjour".into();
        let paste = Action { gesture: Gesture::Click, target: button("Paste") };
        rig.yes(&paste);
        assert_eq!(rig.send(&window(), &paste), "sent");
    }

    #[test]
    fn a_clipboard_marked_private_while_the_card_waits_stops_a_click_on_paste() {
        let rig = rig();
        rig.record.above.lock().unwrap().push(button("Paste"));
        let record = rig.record.clone();
        let asked = yes_to(&rig, move || record.files.store(true, Ordering::SeqCst));
        let paste = Action { gesture: Gesture::Click, target: button("Paste") };
        assert!(rig.send(&window(), &paste).contains("marked as private"));
        asked.join().unwrap();
        assert!(rig.record.done.lock().unwrap().is_empty());
    }

    #[test]
    fn browser_titles_are_given_only_for_the_page_that_was_admitted() {
        let rig = rig();
        rig.record.browser.store(true, Ordering::SeqCst);
        let on = |id, title: &str| WindowInfo { id, title: title.into(), app: "Safari".into(), ..window() };
        let windows = vec![on(3, "Recipes"), on(5, "Ana Ruiz - 4 210,00")];
        rig.record.screens.lock().unwrap().push(Display { id: 1, name: "Built-in".into(), primary: true, widget: false, windows });
        let titles = || {
            let screens = rig.gate.displays(true).unwrap();
            screens[0].windows.iter().map(|w| format!("{}:{}", w.app, w.title)).collect::<Vec<_>>()
        };
        *rig.record.document.lock().unwrap() = "https://example.com/".into();
        assert_eq!(titles(), ["Safari:Recipes", "Safari:"]);
        *rig.record.document.lock().unwrap() = "https://secure.chase.com/web".into();
        assert_eq!(titles(), ["Safari:", "Safari:"]);
        *rig.record.document.lock().unwrap() = String::new();
        assert_eq!(titles(), ["Safari:", "Safari:"]);
        let front = rig.gate.launch_info(None).unwrap();
        assert_eq!((front.app.as_str(), front.pid, front.title.as_str()), ("Safari", 9, ""));
    }

    #[test]
    fn a_page_is_not_read_when_the_focused_window_is_not_the_one_on_top() {
        let rig = rig();
        rig.record.browser.store(true, Ordering::SeqCst);
        *rig.record.document.lock().unwrap() = "https://example.com/".into();
        assert!(rig.gate.observe(false).is_ok());
        rig.record.focused_elsewhere.store(true, Ordering::SeqCst);
        assert!(rig.gate.observe(false).is_err());
    }

    #[test]
    fn a_mouse_move_during_the_rescan_pauses_and_resume_finishes() {
        let rig = rig();
        let (lock, ticket) = (rig.lock.clone(), rig.ticket);
        let record = rig.record.clone();
        let asked = yes_to(&rig, move || {
            *record.during.lock().unwrap() = Some((1, Box::new(move || {
                lock.input(false, 10);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(150));
                    lock.resume(ticket);
                });
            })));
        });
        let action = Action { gesture: Gesture::Click, target: button("Body") };
        assert_eq!(rig.send(&window(), &action), "sent");
        asked.join().unwrap();
    }
}

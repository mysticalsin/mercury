//! Mercury's rules around Hover's Mac control. Hover reaches the screen, keyboard, mouse and apps
//! only through `DesktopDriver`, so every refusal and every question lives here: off means off,
//! private places are never read, and nothing changes before the person said yes to that exact
//! action, which is checked again right before it runs.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use reflexdesk::guard::{self, Interlock, Redactor};
use reflexdesk::model::{Action, Frame, Gesture, Permissions, WindowInfo};
use reflexdesk::platform::{
    BrowserPage, Capabilities, ChromeClose, DesktopDriver, Display, LaunchInfo,
};
use regex::Regex;
use serde_json::{Value, json};
use uuid::Uuid;

/// Apps whose content Hover never reads and never touches. Notes is here because an unlocked
/// locked note looks like any other, so none of them is read.
static PRIVATE_APPS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:notes|passwords|keychain access|lastpass|dashlane|proton pass|nordpass|enpass|keeper.*|strongbox.*|secrets|authy.*|mercury|mercury-desktop)$")
        .expect("pattern")
});
/// Fields Hover never types into, whatever was approved.
static SECRET_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:pass ?word|passcode|passphrase|\bpin\b|cvv|cvc|security code|card ?number|credit card|debit card|expir|one.time|verification code|\botp\b|2fa|secret|api ?key|\btoken\b|recovery (?:code|key)|social security|\bssn\b|\biban\b)")
        .expect("pattern")
});

pub const PRIVATE: &str = "Hover never reads or controls password managers, private browser windows, Notes or Mercury itself.";
const STOPPED: &str = "Stopped. Nothing was done.";
const OUTDATED: &str = "The window changed while Hover waited, so the approval is out of date. Nothing was done.";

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

/// A yes to Hover's own card, which covers the one action it showed.
pub struct Grant {
    pub label: String,
    pub details: String,
    pub at: Instant,
}

/// What the server and the driver both see.
pub struct Shared {
    pub enabled: AtomicBool,
    /// Set by a no: the same request asks nothing more.
    pub refused: AtomicBool,
    stops: AtomicU64,
    pub lock: OnceLock<Arc<Interlock>>,
    asking: Mutex<Option<Asking>>,
    pub grant: Mutex<Option<Grant>>,
    pub timing: Timing,
    on_device: Box<dyn Fn() -> bool + Send + Sync>,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    pub fn new(
        timing: Timing,
        on_device: impl Fn() -> bool + Send + Sync + 'static,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            enabled: AtomicBool::new(true),
            refused: AtomicBool::new(false),
            stops: AtomicU64::new(0),
            lock: OnceLock::new(),
            asking: Mutex::default(),
            grant: Mutex::default(),
            timing,
            on_device: Box::new(on_device),
            changed: Box::new(changed),
        })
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

    fn take_grant(&self, label: &str, description: &str, app: &str) -> bool {
        let grant = self.grant.lock().expect("grant").take();
        grant.is_some_and(|g| {
            g.label == label
                && g.details.starts_with(description)
                && g.details.contains(app)
                && g.at.elapsed() < self.timing.approval
        })
    }

    /// Lets the hand that just answered or switched windows come to rest, so that its last
    /// movement does not pause the run it allowed.
    fn settle(&self) {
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
        Ok(())
    }
}

/// Whether a window belongs to a place Hover keeps out of.
fn private(pid: u32, app: &str, title: &str) -> bool {
    let window = WindowInfo { pid, app: app.into(), title: title.into(), ..Default::default() };
    pid == std::process::id()
        || PRIVATE_APPS.is_match(app.trim().trim_end_matches(".app"))
        || guard::vault_window(&window)
        || guard::browser_private_window(&window)
        // Mercury's own page open in a browser holds the approval buttons.
        || (reflexdesk::navigation::is_browser(app) && title.to_lowercase().contains("mercury"))
}

fn private_window(w: &WindowInfo) -> bool {
    private(w.pid, &w.app, &w.title)
}

/// Mercury's own window is in front when a request was just typed there.
fn own(app: &str, pid: u32, title: &str) -> bool {
    pid == std::process::id()
        || app.eq_ignore_ascii_case("mercury")
        || app.eq_ignore_ascii_case("mercury-desktop")
        || (reflexdesk::navigation::is_browser(app) && title.to_lowercase().contains("mercury"))
}

fn screened(mut frame: Frame) -> Result<Frame> {
    ensure!(!private_window(&frame.window) && !guard::private_frame(&frame), PRIVATE);
    ensure!(!frame.restricted, "This window has a password or other protected field, so Hover does not read it.");
    // Field contents never leave the driver.
    for target in frame.targets.iter_mut().filter(|t| t.protected) {
        target.label = "Protected field".into();
        target.context.clear();
    }
    Ok(frame)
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

    /// Checked by name before anything in the window is read.
    fn clear_front(&self) -> Result<()> {
        let since = Instant::now();
        let stops = self.shared.stops.load(Ordering::SeqCst);
        // While the person switches windows, their mouse does not pause the run.
        let mut waiting = None;
        let found = loop {
            self.on()?;
            ensure!(self.shared.stops.load(Ordering::SeqCst) == stops, STOPPED);
            let front = self.inner.launch_info(None)?;
            if !own(&front.app, front.pid, &front.title) {
                let open = front.pid == 0 || !private(front.pid, &front.app, &front.title);
                break if open { Ok(()) } else { Err(PRIVATE) };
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

    fn front(&self) -> Result<Frame> {
        self.clear_front()?;
        screened(self.inner.observe(false)?)
    }

    /// The window is still the one the person was shown.
    fn unchanged(&self, window: &WindowInfo) -> Result<Frame> {
        self.on()?;
        self.inner.focus(window)?;
        let now = screened(self.inner.observe(false)?)?;
        ensure!(now.window.id == window.id && now.window.pid == window.pid, OUTDATED);
        Ok(now)
    }

    fn web(&self, url: &str) -> Result<()> {
        let parsed = url::Url::parse(url.trim()).ok().context("Hover opens web addresses only.")?;
        ensure!(matches!(parsed.scheme(), "http" | "https"), "Hover opens web addresses only.");
        let local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        ensure!(local || !(self.shared.on_device)(), "On-device only is on, so Hover opens no web address.");
        Ok(())
    }

    fn open(&self, url: &str, details: &str) -> Result<()> {
        self.on()?;
        self.web(url)?;
        self.shared.ask(&format!("Open {url}"), details)?;
        self.on()?;
        self.web(url)
    }

    fn effect(&self, label: &str, details: &str) -> Result<()> {
        self.on()?;
        self.shared.ask(label, details)?;
        self.on()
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
    fn observe(&self, pixels: bool) -> Result<Frame> {
        self.clear_front()?;
        screened(self.inner.observe(pixels)?)
    }
    fn observe_display(&self, display: u32, pixels: bool) -> Result<Frame> {
        self.on()?;
        screened(self.inner.observe_display(display, pixels)?)
    }
    fn displays(&self, list_windows: bool) -> Result<Vec<Display>> {
        self.on()?;
        let mut screens = self.inner.displays(list_windows)?;
        for screen in &mut screens {
            screen.windows.retain(|w| !private_window(w));
        }
        Ok(screens)
    }
    fn browser_page(&self, read_links: bool) -> Result<Option<BrowserPage>> {
        self.clear_front()?;
        Ok(self.inner.browser_page(read_links)?.filter(|p| !p.restricted && !private_window(&p.window)))
    }
    fn browser_page_on(&self, display: u32) -> Result<Option<BrowserPage>> {
        self.on()?;
        Ok(self.inner.browser_page_on(display)?.filter(|p| !p.restricted && !private_window(&p.window)))
    }
    fn browser_tab_ids(&self, window: &WindowInfo) -> Result<Vec<u64>> {
        self.on()?;
        ensure!(!private_window(window), PRIVATE);
        self.inner.browser_tab_ids(window)
    }
    fn chrome_close_target(&self, window: &WindowInfo, title: &str) -> Result<ChromeClose> {
        self.on()?;
        ensure!(!private_window(window), PRIVATE);
        self.inner.chrome_close_target(window, title)
    }
    fn launch_info(&self, expected_browser: Option<u32>) -> Result<LaunchInfo> {
        self.on()?;
        let info = self.inner.launch_info(expected_browser)?;
        Ok(if private(info.pid, &info.app, &info.title) { LaunchInfo::default() } else { info })
    }
    fn launch_info_auto(&self) -> Result<LaunchInfo> {
        self.on()?;
        let info = self.inner.launch_info_auto()?;
        Ok(if private(info.pid, &info.app, &info.title) { LaunchInfo::default() } else { info })
    }
    fn post_info(&self, pid: u32) -> Result<LaunchInfo> {
        self.on()?;
        let info = self.inner.post_info(pid)?;
        Ok(if private(info.pid, &info.app, &info.title) { LaunchInfo::default() } else { info })
    }
    fn post_frame(&self, pid: u32, url: &str) -> Result<Option<Frame>> {
        self.on()?;
        self.inner.post_frame(pid, url)?.map(screened).transpose()
    }
    fn focus(&self, window: &WindowInfo) -> Result<()> {
        self.on()?;
        ensure!(!private_window(window), PRIVATE);
        self.inner.focus(window)
    }

    fn dispatch(&self, window: &WindowInfo, action: &Action, lock: &Interlock, ticket: u64) -> Result<()> {
        self.on()?;
        ensure!(lock.live(ticket), STOPPED);
        ensure!(!private_window(window), PRIVATE);
        let target = &action.target;
        let field = format!("{} {} {}", target.label, target.context, target.role);
        let writes = matches!(action.gesture, Gesture::Type { .. } | Gesture::Enter);
        ensure!(
            !(target.protected || (writes && SECRET_FIELD.is_match(&field))),
            "Hover never types into password, code or card fields."
        );
        if let Gesture::OpenUrl { url } = &action.gesture {
            self.web(url)?;
        }
        // Scrolling only moves what is shown.
        if !matches!(action.gesture, Gesture::Scroll { .. }) {
            let redactor = Redactor::default();
            let (label, description) = (redactor.display(&action.label()), action.description());
            if !self.shared.take_grant(&label, &description, &window.app) {
                let details = format!("{description}\n{} · {}", window.app, window.title);
                self.shared.ask(&label, &details)?;
            }
        }
        let now = self.unchanged(window)?;
        ensure!(
            !matches!(action.gesture, Gesture::Type { .. }) || !now.source.contains("(partial)"),
            "Hover could not read the whole window, so it cannot tell which field would be typed into."
        );
        let listed = matches!(action.gesture, Gesture::Click | Gesture::Double | Gesture::Type { .. } | Gesture::Drag { .. })
            && !matches!(target.role.as_str(), "ocr" | "grid" | "GrokComposer" | "system");
        if listed {
            let there = now.targets.iter().any(|t| t.label == target.label && t.rect == target.rect && !t.protected);
            ensure!(there, OUTDATED);
        }
        ensure!(lock.live(ticket), STOPPED);
        self.inner.dispatch(window, action, lock, ticket)
    }

    fn open_url(&self, url: &str) -> Result<()> {
        self.open(url, &format!("Open {url} in the default browser"))?;
        self.inner.open_url(url)
    }
    fn open_url_in(&self, url: &str, browser: Option<&str>) -> Result<()> {
        self.open(url, &format!("Open {url} in {}", browser.unwrap_or("the default browser")))?;
        self.inner.open_url_in(url, browser)
    }
    fn open_url_window(&self, url: &str, browser: &str) -> Result<()> {
        self.open(url, &format!("Open {url} in a new {browser} window"))?;
        self.inner.open_url_window(url, browser)
    }
    fn open_post(&self, url: &str, browser: Option<&str>) -> Result<()> {
        self.open(url, &format!("Open {url} in {}", browser.unwrap_or("the default browser")))?;
        self.inner.open_post(url, browser)
    }
    fn open_app(&self, app: &str) -> Result<()> {
        self.on()?;
        let name = app.trim().trim_end_matches(".app");
        let probe = WindowInfo { app: name.into(), ..Default::default() };
        ensure!(
            !guard::vault_window(&probe) && (name.eq_ignore_ascii_case("notes") || !PRIVATE_APPS.is_match(name)),
            "Hover does not open password managers."
        );
        self.effect(&format!("Open {app}"), &format!("Open the app {app}"))?;
        self.inner.open_app(app)
    }
    fn system_command(&self, command: &str) -> Result<Option<String>> {
        self.effect(&format!("Mac setting: {command}"), &format!("Change a setting of this Mac: {command}"))?;
        self.inner.system_command(command)
    }
    fn window_action(&self, action: &str, display: Option<u32>) -> Result<String> {
        let front = self.front()?.window;
        let change = action.replace('_', " ");
        self.effect(
            &format!("Window: {change}"),
            &format!("{change} the {} window \"{}\"", front.app, front.title),
        )?;
        self.unchanged(&front)?;
        self.inner.window_action(action, display)
    }
    fn hide_app(&self, app: &str) -> Result<bool> {
        self.effect(&format!("Hide {app}"), &format!("Hide the app {app}"))?;
        self.inner.hide_app(app)
    }
    fn place_launch(&self, display: u32, info: &LaunchInfo) -> Result<()> {
        self.effect("Move a window", &format!("Move the new {} window to another screen", info.app))?;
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
        ensure!(!private_window(window), PRIVATE);
        self.effect(&format!("Close the tab {title}"), &format!("Close the {} tab \"{title}\"", window.app))?;
        self.unchanged(window)?;
        self.inner.press_chrome_close(window, title, expected, lock, ticket)
    }
    fn open_browser_tab(
        &self,
        expected: &BrowserPage,
        url: &str,
        pin_document: bool,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        ensure!(!private_window(&expected.window), PRIVATE);
        self.open(url, &format!("Open {url} in a new {} tab", expected.window.app))?;
        self.unchanged(&expected.window)?;
        self.inner.open_browser_tab(expected, url, pin_document, lock, ticket)
    }
    fn close_browser_tab(&self, window: &WindowInfo, tab: u64, lock: &Interlock, ticket: u64) -> Result<()> {
        ensure!(!private_window(window), PRIVATE);
        self.effect("Close a tab Hover opened", &format!("Close a {} tab that Hover opened", window.app))?;
        self.unchanged(window)?;
        self.inner.close_browser_tab(window, tab, lock, ticket)
    }
    fn open_browser_window(
        &self,
        expected: &BrowserPage,
        url: &str,
        pin_document: bool,
        lock: &Interlock,
        ticket: u64,
    ) -> Result<()> {
        ensure!(!private_window(&expected.window), PRIVATE);
        self.open(url, &format!("Open {url} in a new {} window", expected.window.app))?;
        self.unchanged(&expected.window)?;
        self.inner.open_browser_window(expected, url, pin_document, lock, ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reflexdesk::model::{Rect, Target};

    /// Records what would have reached the Mac.
    #[derive(Default)]
    struct Record(Mutex<Vec<String>>);

    impl DesktopDriver for Record {
        fn supports(&self) -> Capabilities {
            Capabilities::everything()
        }
        fn permissions(&self) -> Permissions {
            Permissions::default()
        }
        fn permissions_page(&self, _: &str) -> Result<()> {
            bail!("no prompts in tests")
        }
        fn monitor(&self, _: Arc<Interlock>) -> Result<()> {
            Ok(())
        }
        fn observe(&self, _: bool) -> Result<Frame> {
            Ok(Frame { window: window(), targets: vec![button("Body")], ..Default::default() })
        }
        fn dispatch(&self, _: &WindowInfo, action: &Action, _: &Interlock, _: u64) -> Result<()> {
            self.0.lock().unwrap().push(action.description());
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
        let shared = Shared::new(Timing { approval: Duration::from_millis(200), switch: Duration::ZERO }, || true, || {});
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
            let grant = Grant { label: redactor.display(&action.label()), details, at: Instant::now() };
            *self.gate.shared.grant.lock().unwrap() = Some(grant);
        }
    }

    #[test]
    fn a_yes_covers_one_action_and_nothing_else() {
        let rig = rig();
        let action = type_into("Body");
        rig.yes(&action);
        assert_eq!(rig.send(&window(), &action), "sent");
        // Used up: the same action asks again, and unanswered it does not run.
        assert!(rig.send(&window(), &action).contains("ran out of time"));
        assert_eq!(rig.record.0.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_yes_to_other_words_is_no_yes() {
        let rig = rig();
        rig.yes(&type_into("Body"));
        let mut other = type_into("Body");
        other.gesture = Gesture::Type { text: "send the money".into(), submit: true };
        assert!(rig.send(&window(), &other).contains("ran out of time"));
        assert!(rig.record.0.lock().unwrap().is_empty());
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
        let vault = WindowInfo { app: "Bitwarden".into(), ..window() };
        assert_eq!(rig.send(&vault, &type_into("Body")), PRIVATE);
        assert!(rig.record.0.lock().unwrap().is_empty());
        assert!(rig.gate.shared.card().is_none());
    }

    #[test]
    fn a_stopped_run_sends_nothing() {
        let rig = rig();
        let action = type_into("Body");
        rig.yes(&action);
        rig.lock.stop();
        assert_eq!(rig.send(&window(), &action), STOPPED);
        assert!(rig.record.0.lock().unwrap().is_empty());
    }
}

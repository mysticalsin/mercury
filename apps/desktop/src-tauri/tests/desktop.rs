//! Runs the real app on a real X display and drives it like a person would.
//!
//! The windows show a page of this test instead of the interface, so a test can run a script in any of
//! them and read the answer. `scripts/desktop-test.sh` starts the display and a session bus
//! and runs these tests one at a time.
#![cfg(target_os = "linux")]

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{Path as Route, State};
use axum::response::Html;
use axum::routing::{get, post};
use serde_json::{Value, json};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const PAGE: &str = r#"<!doctype html><title>Test</title><body style="margin:0;height:100vh"><script>
const view = window.__MERCURY__?.view ?? location.pathname.slice(1)
window.heard = []
window.clicks = []
addEventListener('click', e => clicks.push([e.clientX, e.clientY]))
const T = window.__TAURI_INTERNALS__
const invoke = (command, args) => T.invoke(command, args)
if (window.__MERCURY__) invoke('plugin:event|listen', { event: 'mercury',
  target: { kind: 'WebviewWindow', label: view }, handler: T.transformCallback(e => heard.push(e.payload)) })
const post = (path, body) => fetch(path, { method: 'POST', body: JSON.stringify(body) })
;(async () => {
  for (;;) {
    const task = await (await fetch('/next/' + view)).json().catch(() => null)
    if (!task) { await new Promise(done => setTimeout(done, 40)); continue }
    let reply
    try { reply = { ok: await (new Function('invoke', 'return (async () => {' + task.script + '})()'))(invoke) ?? null } }
    catch (error) { reply = { error: String(error?.message ?? error) } }
    await post('/reply/' + task.id, reply)
  }
})()
</script>"#;

#[derive(Default)]
struct Mail {
    tasks: HashMap<String, VecDeque<Value>>,
    replies: HashMap<u64, Value>,
    next: u64,
}
type Post = Arc<Mutex<Mail>>;

/// Serves [`PAGE`] on every path that is not part of the exchange. Returns the address.
fn pages(mail: Post) -> String {
    let (send, address) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            send.send(format!("http://{}", listener.local_addr().unwrap())).unwrap();
            let next = |State(mail): State<Post>, Route(view): Route<String>| async move {
                mail.lock().unwrap().tasks.get_mut(&view).and_then(VecDeque::pop_front).unwrap_or(Value::Null).to_string()
            };
            let reply = |State(mail): State<Post>, Route(id): Route<u64>, body: String| async move {
                mail.lock().unwrap().replies.insert(id, serde_json::from_str(&body).unwrap());
            };
            let report = || async {
                ([("content-disposition", "attachment; filename=\"report.pdf\""), ("content-type", "application/pdf")], "%PDF")
            };
            let router = Router::new()
                .route("/report", get(report))
                .route("/next/{view}", get(next))
                .route("/reply/{id}", post(reply))
                .fallback(|| async { Html(PAGE) })
                .with_state(mail);
            axum::serve(listener, router).await.unwrap();
        })
    });
    address.recv().unwrap()
}

/// The parts of a desktop that Mercury talks to over the session bus.
#[derive(Clone, Default)]
struct Bus(Arc<Mutex<Seen>>);

#[derive(Default)]
struct Seen {
    notices: Vec<(u32, String, String)>,
    closed: Vec<u32>,
    revealed: Vec<String>,
    tray: Option<String>,
}

struct Notices(Bus);
#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Notices {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        _app: String,
        replaces: u32,
        _icon: String,
        title: String,
        body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _timeout: i32,
    ) -> u32 {
        let mut seen = self.0.0.lock().unwrap();
        let id = if replaces == 0 { seen.notices.len() as u32 + 7 } else { replaces };
        seen.notices.push((id, title, body));
        id
    }
    fn close_notification(&self, id: u32) {
        self.0.0.lock().unwrap().closed.push(id);
    }
}

struct Files(Bus);
#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Files {
    fn show_items(&self, items: Vec<String>, _startup: String) {
        self.0.0.lock().unwrap().revealed.extend(items);
    }
}

struct Tray(Bus);
#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Tray {
    fn register_status_notifier_item(&self, #[zbus(header)] header: zbus::message::Header<'_>, path: String) {
        self.0.0.lock().unwrap().tray = Some(format!("{}{path}", header.sender().unwrap()));
    }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

/// Ends with the test that started it.
struct Program(Child);

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Desktop {
    app: Child,
    _manager: Option<Program>,
    home: tempfile::TempDir,
    mail: Post,
    site: String,
    seen: Bus,
    bus: Connection,
}

#[track_caller]
fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < deadline, "gave up waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn out(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).output().unwrap_or_else(|error| panic!("{program}: {error}"));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Ids of the visible windows with this title.
fn visible(title: &str) -> Option<String> {
    let found = out("xdotool", &["search", "--onlyvisible", "--name", &format!("^{title}$")]);
    found.lines().last().map(str::to_string)
}

/// x, y, width and height of a window on the screen.
fn geometry(window: &str) -> [i32; 4] {
    let info = out("xwininfo", &["-id", window]);
    let field = |name: &str| {
        info.lines().find_map(|line| line.trim().strip_prefix(name)?.trim().parse().ok()).unwrap_or(-9999)
    };
    [field("Absolute upper-left X:"), field("Absolute upper-left Y:"), field("Width:"), field("Height:")]
}

fn press(keys: &str) {
    out("xdotool", &["key", "--clearmodifiers", keys]);
}

fn click(x: i32, y: i32) {
    point(x, y);
    out("xdotool", &["click", "1"]);
}

/// Moves there in two steps, as a hand does, and gives the app time to notice.
fn point(x: i32, y: i32) {
    out("xdotool", &["mousemove", &(x - 3).to_string(), &y.to_string()]);
    out("xdotool", &["mousemove", &x.to_string(), &y.to_string()]);
    std::thread::sleep(Duration::from_millis(250));
}

impl Desktop {
    fn start() -> Self {
        Self::start_in(tempfile::tempdir().unwrap())
    }

    fn start_in(home: tempfile::TempDir) -> Self {
        Self::start_with(home, Some(openbox()))
    }

    fn start_with(home: tempfile::TempDir, manager: Option<Program>) -> Self {
        Self::start_with_notes(home, manager, None)
    }

    fn start_with_notes(home: tempfile::TempDir, manager: Option<Program>, notes: Option<&Path>) -> Self {
        let mail = Post::default();
        let site = pages(mail.clone());
        let bin = home.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let opener = bin.join("xdg-open");
        std::fs::write(&opener, format!("#!/bin/sh\necho \"$1\" >> {}/opened\n", home.path().display())).unwrap();
        Command::new("chmod").arg("+x").arg(&opener).status().unwrap();
        let seen = Bus::default();
        let bus = zbus::blocking::connection::Builder::session()
            .unwrap()
            .name("org.freedesktop.Notifications")
            .unwrap()
            .name("org.freedesktop.FileManager1")
            .unwrap()
            .name("org.kde.StatusNotifierWatcher")
            .unwrap()
            .serve_at("/org/freedesktop/Notifications", Notices(seen.clone()))
            .unwrap()
            .serve_at("/org/freedesktop/FileManager1", Files(seen.clone()))
            .unwrap()
            .serve_at("/StatusNotifierWatcher", Tray(seen.clone()))
            .unwrap()
            .build()
            .unwrap();
        let app = match notes {
            Some(notes) => launch_with_notes(home.path(), &site, notes),
            None => launch(home.path(), &site),
        };
        let desktop = Self { app, _manager: manager, home, mail, site, seen, bus };
        assert_eq!(desktop.run("main", "return view"), "main");
        desktop
    }

    /// Runs a script in a window and waits for what it returns.
    fn ask(&self, view: &str, script: &str) -> Result<Value, String> {
        let id = {
            let mut mail = self.mail.lock().unwrap();
            mail.next += 1;
            let id = mail.next;
            mail.tasks.entry(view.into()).or_default().push_back(json!({ "id": id, "script": script }));
            id
        };
        let mut reply = until(&format!("{view} to run {script}"), || self.mail.lock().unwrap().replies.remove(&id));
        match reply.get("error").and_then(Value::as_str) {
            Some(error) => Err(error.into()),
            None => Ok(reply["ok"].take()),
        }
    }

    fn run(&self, view: &str, script: &str) -> Value {
        self.ask(view, script).unwrap_or_else(|error| panic!("{view}: {script}: {error}"))
    }

    fn sync(&self, change: Value) {
        let desk = desk_with(change);
        assert_eq!(self.run("main", &format!("return invoke('sync', {{ desk: {desk} }})")), json!([]));
    }

    /// Waits until a window heard a signal of this type, and returns it.
    fn heard(&self, view: &str, kind: &str) -> Value {
        until(&format!("{view} to hear {kind}"), || {
            Some(self.run(view, &format!("return heard.findLast(s => s.type === '{kind}')"))).filter(|signal| !signal.is_null())
        })
    }

    fn clicked(&self, view: &str, times: usize) {
        until(&format!("{times} clicks in {view}"), || (self.run(view, "return clicks.length") == times).then_some(()));
    }

    fn opened(&self) -> String {
        std::fs::read_to_string(self.home.path().join("opened")).unwrap_or_default()
    }

    fn running(&mut self) -> bool {
        self.app.try_wait().unwrap().is_none()
    }

    /// Ends the app and keeps its files for the next start.
    fn stop(mut self) -> tempfile::TempDir {
        let _ = self.ask("main", "setTimeout(() => invoke('quit'), 50)");
        until("Mercury to quit", || self.app.try_wait().unwrap());
        std::mem::replace(&mut self.home, tempfile::tempdir().unwrap())
    }

    /// Labels and ids of the menu bar menu.
    fn menu(&self) -> Vec<(i32, String)> {
        type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
        fn collect(value: OwnedValue, found: &mut Vec<(i32, String)>) {
            let (id, mut facts, children): Layout = value.try_into().unwrap();
            if let Some(label) = facts.remove("label") {
                found.push((id, label.try_into().unwrap()));
            }
            children.into_iter().for_each(|child| collect(child, found));
        }
        let (owner, path) = self.menu_path();
        let reply = self
            .bus
            .call_method(Some(owner), path, Some("com.canonical.dbusmenu"), "GetLayout", &(0, -1, Vec::<String>::new()))
            .unwrap();
        let (_, (_, _, children)): (u32, Layout) = reply.body().deserialize().unwrap();
        let mut found = vec![];
        children.into_iter().for_each(|child| collect(child, &mut found));
        found
    }

    fn menu_path(&self) -> (String, OwnedObjectPath) {
        let item = until("the menu bar item", || self.seen.0.lock().unwrap().tray.clone());
        let (owner, path) = item.split_at(item.find('/').unwrap());
        let reply = self
            .bus
            .call_method(
                Some(owner),
                path,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &("org.kde.StatusNotifierItem", "Menu"),
            )
            .unwrap();
        let menu: OwnedValue = reply.body().deserialize().unwrap();
        (owner.into(), menu.try_into().unwrap())
    }

    fn choose(&self, label: &str) {
        let id = until(&format!("{label} in the menu"), || {
            self.menu().into_iter().find(|(_, known)| known.replace('_', "") == label).map(|(id, _)| id)
        });
        let (owner, path) = self.menu_path();
        self.bus
            .call_method(
                Some(owner),
                path,
                Some("com.canonical.dbusmenu"),
                "Event",
                &(id, "clicked", zbus::zvariant::Value::from(0), 0u32),
            )
            .unwrap();
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.app.kill();
        let _ = self.app.wait();
    }
}

fn openbox() -> Program {
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/openbox.xml");
    let manager = Command::new("openbox").arg("--config-file").arg(config).stderr(Stdio::null()).spawn().unwrap();
    let manager = Program(manager);
    until("the window manager", || out("wmctrl", &["-m"]).contains("Openbox").then_some(()));
    manager
}

fn mercury(home: &Path) -> Command {
    let path = format!("{}:{}", home.join("bin").display(), std::env::var("PATH").unwrap());
    let mut command = Command::new(env!("CARGO_BIN_EXE_mercury-desktop"));
    command
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("PATH", path)
        // The throwaway home above is this copy's everyday one.
        .env("MERCURY_STATE_DIR", home.join("data/dev.rain.mercury"))
        .env_remove("MERCURY_VAULT")
        .stdout(Stdio::null());
    command
}

/// The desk the interface sends, from the app's own type, with `change` laid over it.
fn desk_with(change: Value) -> Value {
    let mut desk = mercury_desktop::desk_at_rest();
    desk.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    desk
}


/// Records this computer's yes for cloud in the state folder the desktop app uses.
fn allow_cloud_here(home: &Path, notes: &Path) {
    let id = workspace_core::state::folder_id(notes).expect("vault id");
    let dir = home.join("data/dev.rain.mercury/Vaults").join(&id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("vault.txt"), notes.to_string_lossy().as_bytes()).unwrap();
    std::fs::write(dir.join("cloud-allowed"), id.as_bytes()).unwrap();
}

fn launch(home: &Path, site: &str) -> Child {
    mercury(home).env("MERCURY_DEV_URL", site).env("MERCURY_DEV_SITES", "1").spawn().unwrap()
}

fn launch_with_notes(home: &Path, site: &str, notes: &Path) -> Child {
    mercury(home)
        .env("MERCURY_DEV_URL", site)
        .env("MERCURY_DEV_SITES", "1")
        .env("MERCURY_DEV_NOTES", notes)
        .spawn()
        .unwrap()
}

fn screen() -> [i32; 2] {
    let size = out("xdotool", &["getdisplaygeometry"]);
    let mut sides = size.split(' ').map(|side| side.parse().unwrap());
    [sides.next().unwrap(), sides.next().unwrap()]
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn every_window_opens_our_address_with_the_token_and_knows_what_it_can_do() {
    let desktop = Desktop::start();
    let main = desktop.run("main", "return [location.search, __MERCURY__]");
    assert!(main[0].as_str().unwrap().starts_with("?k="), "{main}");
    let abilities = main[1]["abilities"].as_array().unwrap();
    for ability in ["dock", "notch", "ask", "menuBar", "notifications", "pickFolder", "browser", "quit"] {
        assert!(abilities.contains(&json!(ability)), "{ability}");
    }
    // Only a Mac has these.
    for ability in ["permissions", "keepAwake", "confirm", "computerSound"] {
        assert!(!abilities.contains(&json!(ability)), "{ability}");
        assert!(desktop.ask("main", "return invoke('permission', { kind: 'microphone' })").unwrap_err().contains("Mercury for Mac"));
    }
    desktop.sync(json!({ "dock": "Right" }));
    assert_eq!(desktop.run("dock", "return __MERCURY__.abilities"), json!(["links", "reveal"]));
    assert!(desktop.ask("dock", "return invoke('quit')").unwrap_err().contains("not allowed"));
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn the_dock_and_notch_float_at_their_place_and_go_when_switched_off() {
    let desktop = Desktop::start();
    let [width, height] = screen();
    desktop.sync(json!({ "dock": "Right", "notch": true }));
    let dock = until("the dock", || visible("Agent dock"));
    let notch = until("the notch", || visible("Agent activity"));
    until("the dock to reach its edge", || (geometry(&dock) == [width - 540, 0, 540, height]).then_some(()));
    assert_eq!(geometry(&notch), [(width - 460) / 2, 0, 460, 500]);
    for window in [&dock, &notch] {
        let state = out("xprop", &["-id", window, "_NET_WM_STATE", "_NET_WM_DESKTOP"]);
        for fact in ["_NET_WM_STATE_ABOVE", "_NET_WM_STATE_SKIP_TASKBAR"] {
            assert!(state.contains(fact), "{fact}: {state}");
        }
        assert!(state.contains("STICKY") || state.contains("4294967295"), "on every desktop: {state}");
    }
    desktop.sync(json!({ "dock": "Left", "notch": true }));
    until("the dock to change sides", || (geometry(&dock)[0] == 0).then_some(()));
    desktop.sync(json!({}));
    until("both to close", || (visible("Agent dock").is_none() && visible("Agent activity").is_none()).then_some(()));
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn clicks_pass_through_the_empty_parts_of_a_floating_window() {
    // Openbox puts every window in a frame of its own that takes the clicks the window lets through.
    let desktop = Desktop::start_with(tempfile::tempdir().unwrap(), None);
    let [width, height] = screen();
    desktop.sync(json!({ "dock": "Right" }));
    let dock = until("the dock", || visible("Agent dock"));
    until("the dock to reach its edge", || (geometry(&dock)[0] == width - 540).then_some(()));
    // The page draws its dock in the last 60 points.
    desktop.run("dock", "return invoke('surface', { parts: [{ x: 480, y: 200, width: 60, height: 300 }] })");
    let middle = height / 2;

    click(width - 300, middle);
    desktop.clicked("main", 1);
    assert_eq!(desktop.run("dock", "return clicks.length"), 0);

    click(width - 20, middle.min(400));
    desktop.clicked("dock", 1);
    desktop.clicked("main", 1);
    let pointer = desktop.heard("dock", "pointer");
    assert_eq!((&pointer["inside"], pointer["x"].as_f64()), (&json!(true), Some(520.0)), "{pointer}");
    point(width / 2, middle);
    assert_eq!(desktop.heard("dock", "pointer")["inside"], false);
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn shortcuts_open_the_notch_and_quick_ask_from_another_app() {
    let desktop = Desktop::start();
    // The window manager of these tests holds this one.
    let taken = desk_with(json!({ "notch": true, "notchKey": "Meta+KeyD" }));
    assert_eq!(desktop.run("main", &format!("return invoke('sync', {{ desk: {taken} }})")), json!(["Meta+KeyD"]));
    desktop.sync(json!({ "notch": true, "notchKey": "Alt+Space", "askKey": "Meta+Shift+Space" }));
    until("the notch", || visible("Agent activity"));
    desktop.run("ask", "return 1");
    assert!(visible("Ask Mercury").is_none(), "quick ask waits out of sight");
    let mut other = Command::new("xev").stdout(Stdio::null()).spawn().unwrap();
    let tester = until("another app", || visible("Event Tester"));
    out("xdotool", &["windowactivate", "--sync", &tester]);

    press("super+shift+space");
    let ask = until("quick ask", || visible("Ask Mercury"));
    desktop.heard("ask", "asked");
    until("quick ask to have the keyboard", || (out("xdotool", &["getwindowfocus"]) == ask).then_some(()));
    assert_eq!(desktop.heard("notch", "front")["front"], true);
    let [width, _] = screen();
    assert_eq!(geometry(&ask)[0], (width - 760) / 2);
    press("super+shift+space");
    until("quick ask to close", || visible("Ask Mercury").is_none().then_some(()));

    press("super+shift+space");
    let ask = until("quick ask", || visible("Ask Mercury"));
    // GTK gives the window the keyboard about 50 ms after it shows. Another app used before that
    // loses the keyboard to quick ask again, so wait until quick ask has it, as a person would.
    until("quick ask to have the keyboard", || (out("xdotool", &["getwindowfocus"]) == ask).then_some(()));
    out("xdotool", &["windowactivate", "--sync", &tester]);
    until("quick ask to close when another app is used", || visible("Ask Mercury").is_none().then_some(()));
    assert_eq!(desktop.heard("notch", "front")["front"], false);

    press("alt+space");
    desktop.heard("notch", "toggle");
    // Without a shortcut nothing happens.
    desktop.sync(json!({ "notch": true }));
    desktop.run("notch", "heard.length = 0");
    press("alt+space");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(desktop.run("notch", "return heard.filter(s => s.type === 'toggle').length"), 0);
    let _ = other.kill();
    let _ = other.wait();
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn closing_the_window_keeps_mercury_running_and_a_second_start_shows_it_again() {
    let mut desktop = Desktop::start();
    let main = until("the workspace", || visible("Mercury"));
    out("wmctrl", &["-i", "-c", &main]);
    until("the workspace to close", || visible("Mercury").is_none().then_some(()));
    assert!(desktop.running());
    desktop.heard("main", "closed");

    let mut second = launch(desktop.home.path(), &desktop.site);
    let code = until("the second start to end", || second.try_wait().unwrap());
    assert!(code.success());
    until("the workspace", || visible("Mercury"));

    desktop.run("main", "heard.length = 0");
    out("wmctrl", &["-i", "-c", &main]);
    until("the workspace to close", || visible("Mercury").is_none().then_some(()));
    assert_eq!(desktop.run("main", "return heard.filter(s => s.type === 'closed').length"), 0, "said only once");
    desktop.choose("Open Mercury");
    until("the workspace", || visible("Mercury"));
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn the_window_opens_where_it_was_left() {
    let desktop = Desktop::start();
    let main = until("the workspace", || visible("Mercury"));
    let [width, height] = screen();
    assert_eq!(geometry(&main)[2..], [1728.min(width), 1084.min(height)], "the reference size, or the screen");
    out("xdotool", &["windowsize", "--sync", &main, "1000", "700"]);
    out("xdotool", &["windowmove", "--sync", &main, "140", "90"]);
    out("xdotool", &["windowsize", &main, "300", "200"]);
    std::thread::sleep(Duration::from_millis(400));
    let [_, _, small_width, small_height] = geometry(&main);
    assert!(small_width >= 850 && small_height >= 660, "{small_width} x {small_height}");
    out("xdotool", &["windowsize", "--sync", &main, "1000", "700"]);
    std::thread::sleep(Duration::from_millis(400));
    let left = geometry(&main);
    let home = desktop.stop();
    let desktop = Desktop::start_in(home);
    let main = until("the workspace", || visible("Mercury"));
    until("the same place", || (geometry(&main) == left).then_some(()));
    drop(desktop);
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn the_top_bar_moves_and_zooms_the_window_but_its_buttons_do_not() {
    let desktop = Desktop::start();
    let main = until("the workspace", || visible("Mercury"));
    desktop.run(
        "main",
        "document.body.innerHTML = '<header data-tauri-drag-region=\"deep\" style=\"height:40px\"><button style=\"width:200px;height:40px\">Search</button></header>'",
    );
    let zoomed = || out("xprop", &["-id", &main, "_NET_WM_STATE"]).contains("MAXIMIZED");
    let double_click = |x: i32| {
        let [left, top, ..] = geometry(&main);
        point(left + x, top + 20);
        // As slow as a hand, so that the window manager sees each press end.
        let press = ["mousedown", "1", "sleep", "0.08", "mouseup", "1", "sleep", "0.1"];
        out("xdotool", &[press, press].concat());
        std::thread::sleep(Duration::from_millis(400));
    };
    double_click(100);
    assert!(!zoomed(), "on the button");
    double_click(500);
    until("the window to zoom", || zoomed().then_some(()));
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn quitting_asks_while_agents_work() {
    let mut desktop = Desktop::start();
    let work = json!([{ "id": "job1", "title": "Researcher · Compare suppliers" }]);
    desktop.sync(json!({ "working": work }));
    desktop.run("main", "return invoke('quit')");
    let question = until("the question", || visible("Quit Mercury\\?"));
    out("xdotool", &["windowactivate", "--sync", &question, "key", "Escape"]);
    until("the question to close", || visible("Quit Mercury\\?").is_none().then_some(()));
    assert!(desktop.running());

    desktop.choose("Quit Mercury");
    let question = until("the question", || visible("Quit Mercury\\?"));
    let _ = desktop.ask("main", "invoke('quit')");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(out("xdotool", &["search", "--onlyvisible", "--name", "^Quit Mercury\\?$"]).lines().count(), 1, "asked once");
    out("xdotool", &["windowactivate", "--sync", &question, "key", "Return"]);
    let code = until("Mercury to quit", || desktop.app.try_wait().unwrap());
    assert!(code.success());
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn quitting_does_not_ask_when_nothing_runs_or_the_person_turned_it_off() {
    let mut desktop = Desktop::start();
    desktop.sync(json!({ "working": [{ "id": "job1", "title": "Compare" }], "askBeforeQuitting": false }));
    let _ = desktop.ask("main", "setTimeout(() => invoke('quit'), 50)");
    assert!(until("Mercury to quit", || desktop.app.try_wait().unwrap()).success());
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn the_menu_bar_lists_work_and_acts_on_it() {
    let desktop = Desktop::start();
    let labels = |desktop: &Desktop| desktop.menu().into_iter().map(|(_, label)| label).collect::<Vec<_>>().join("|");
    until("the idle menu", || labels(&desktop).contains("Nothing is running").then_some(()));
    desktop.sync(json!({
        "waiting": [{ "id": "w1", "title": "Approve the invoice" }],
        "working": [{ "id": "r1", "title": "Researcher · Compare suppliers" }],
    }));
    let menu = until("the work", || Some(labels(&desktop)).filter(|menu| menu.contains("Compare suppliers")));
    for text in ["1 task running, 1 waiting for you", "Needs you", "Approve the invoice", "Working", "Pause notifications", "For an hour"] {
        assert!(menu.contains(text), "{text}: {menu}");
    }
    desktop.choose("Approve the invoice");
    assert_eq!(desktop.heard("main", "show")["id"], "w1");
    desktop.choose("Until tomorrow, 9 AM");
    assert_eq!(desktop.heard("main", "pause")["until"], "tomorrow");
    desktop.choose("Settings");
    assert_eq!(desktop.heard("main", "go")["route"], "settings");
    desktop.sync(json!({ "paused": true }));
    desktop.choose("Resume notifications");
    until("resume", || (desktop.heard("main", "pause")["until"] == "off").then_some(()));
    desktop.choose("Ask Mercury");
    until("quick ask", || visible("Ask Mercury"));
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn a_banner_is_shown_replaced_withdrawn_and_opens_its_item() {
    let desktop = Desktop::start();
    let notify = |id: &str, title: &str| {
        desktop.run("main", &format!("return invoke('notify', {{ id: '{id}', title: '{title}', body: 'Body' }})"));
    };
    notify("job1", "An agent finished");
    notify("job1", "An agent needs help");
    notify("job2", "Second");
    let notices = desktop.seen.0.lock().unwrap().notices.clone();
    assert_eq!(notices[0].1, "An agent finished");
    assert_eq!(notices[1], (notices[0].0, "An agent needs help".into(), "Body".into()), "replaces the first");
    assert_ne!(notices[2].0, notices[0].0);
    desktop.run("main", "return invoke('withdraw', { id: 'job2' })");
    assert_eq!(desktop.seen.0.lock().unwrap().closed, [notices[2].0]);

    let main = until("the workspace", || visible("Mercury"));
    out("wmctrl", &["-i", "-c", &main]);
    until("the workspace to close", || visible("Mercury").is_none().then_some(()));
    desktop
        .bus
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "ActionInvoked",
            &(notices[0].0, "default"),
        )
        .unwrap();
    assert_eq!(desktop.heard("main", "show")["id"], "job1");
    until("the workspace", || visible("Mercury"));
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn links_leave_for_the_default_browser_and_never_replace_the_workspace() {
    let desktop = Desktop::start();
    let here = desktop.run("main", "return location.href");
    desktop.run("main", "return invoke('open_link', { url: 'https://example.com/one' })");
    desktop.run("main", "location.href = 'https://example.com/two'");
    until("two links", || (desktop.opened().lines().count() == 2).then_some(()));
    // Opening a window takes a real click.
    desktop.run(
        "main",
        "document.body.innerHTML = '<a href=\"https://example.com/three\" target=\"_blank\" style=\"position:fixed;inset:0\">Three</a>'",
    );
    let [width, height] = screen();
    click(width / 2, height / 2);
    until("three links", || (desktop.opened().lines().count() == 3).then_some(()));
    for link in ["one", "two", "three"] {
        assert!(desktop.opened().contains(&format!("https://example.com/{link}")), "{link}");
    }
    assert_eq!(desktop.run("main", "return location.href"), here);
    assert!(desktop.ask("main", "return invoke('open_link', { url: 'file:///etc/passwd' })").is_err());
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn files_are_shown_in_the_file_manager_and_folders_are_picked_in_a_dialog() {
    let desktop = Desktop::start();
    let file = desktop.home.path().join("report.pdf");
    std::fs::write(&file, "x").unwrap();
    desktop.run("main", &format!("return invoke('reveal', {{ path: {} }})", json!(file)));
    until("the file manager", || {
        desktop.seen.0.lock().unwrap().revealed.iter().any(|item| item.ends_with("/report.pdf")).then_some(())
    });
    assert!(desktop.ask("main", "return invoke('reveal', { path: '/no/such/file' })").is_err());

    desktop.run("main", "invoke('pick_folder', { title: 'Choose a folder' }).then(path => { window.picked = path })");
    let dialog = until("the dialog", || visible("Choose a folder"));
    out("xdotool", &["windowactivate", "--sync", &dialog, "key", "Escape"]);
    assert_eq!(until("an answer", || desktop.run("main", "return [window.picked]").get(0).cloned()), Value::Null);

    let folder: PathBuf = desktop.home.path().join("Plans");
    std::fs::create_dir(&folder).unwrap();
    desktop.run("main", "invoke('pick_folder', { title: 'Choose a folder' }).then(path => { window.picked = path })");
    let dialog = until("the dialog", || visible("Choose a folder"));
    out("xdotool", &["windowactivate", "--sync", &dialog]);
    // The slash opens the field for the name, and what is typed before the field is there gets lost.
    for part in ["/", &folder.display().to_string()[1..]] {
        out("xdotool", &["type", "--delay", "20", part]);
        std::thread::sleep(Duration::from_millis(500));
    }
    // The first Return may only finish the name.
    until("the dialog to close", || {
        press("Return");
        std::thread::sleep(Duration::from_millis(500));
        visible("Choose a folder").is_none().then_some(())
    });
    until("the folder", || (desktop.run("main", "return window.picked") == json!(folder)).then_some(()));
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn opening_at_login_is_a_real_login_item() {
    let desktop = Desktop::start();
    let items = || {
        let folder = desktop.home.path().join(".config/autostart");
        std::fs::read_dir(folder).map(|files| files.count()).unwrap_or_default()
    };
    assert_eq!(desktop.run("main", "return invoke('computer')")["openAtLogin"], false);
    assert_eq!(desktop.run("main", "return invoke('computer', { change: { openAtLogin: true } })")["openAtLogin"], true);
    assert_eq!(items(), 1);
    assert_eq!(desktop.run("main", "return invoke('computer', { change: { openAtLogin: false } })")["openAtLogin"], false);
    assert_eq!(items(), 0);
    assert_eq!(desktop.run("main", "return invoke('computer', { change: { keepAwake: 'always' } })")["keepAwake"], "always");
    let home = desktop.stop();
    let desktop = Desktop::start_in(home);
    assert_eq!(desktop.run("main", "return invoke('computer')")["keepAwake"], "always", "kept for this computer");
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn an_agent_browser_is_separate_and_cannot_reach_mercury() {
    let notes = tempfile::tempdir().unwrap();
    let vault = workspace_core::WorkspaceVault::open_or_init(notes.path(), "Mercury").unwrap();
    let desktop = Desktop::start_with_notes(tempfile::tempdir().unwrap(), Some(openbox()), Some(vault.root()));
    let (one, two) = ("5f0c6f3c8f6b4c2f9d5d0f6f5a1b2c3d", "11111111111141118111111111111111");
    let browse = |agent: &str, page: &str| {
        let url = format!("{}/{page}", desktop.site);
        desktop.run("main", &format!("return invoke('browse', {{ agent: '{agent}', url: '{url}' }})"));
    };
    desktop.run("main", "document.cookie = 'mine=1'; localStorage.mine = 1");
    let blocked = desktop.ask("main", &format!("return invoke('browse', {{ agent: '{one}', url: '{}/first' }})", desktop.site)).unwrap_err();
    assert!(blocked.contains("On-device only"), "{blocked}");
    let allowed = workspace_core::privacy::PrivacySettings {
        model_mode: "cloud_enabled".into(),
        ..workspace_core::privacy::load_privacy_settings(vault.root())
    };
    workspace_core::privacy::save_privacy_settings(vault.root(), allowed).unwrap();
    allow_cloud_here(desktop.home.path(), vault.root());
    browse(one, "first");
    assert_eq!(desktop.run("first", "return [document.cookie, localStorage.length, !!window.__MERCURY__]"), json!(["", 0, false]));
    // The page is on the same address as Mercury here, which is the hardest case.
    for command in ["sync", "browse", "quit", "open_link", "show_main", "plugin:event|listen"] {
        let refused = desktop.ask("first", &format!("return invoke('{command}', {{}})")).unwrap_err();
        assert!(refused.contains("not allowed"), "{command}: {refused}");
    }
    // Websites put parts of themselves in frames without an address of their own.
    let framed = "const told = new Promise(done => addEventListener('message', e => done(e.data)))
        const frame = document.createElement('iframe'), page = '<script>parent.postMessage(\"shown\", \"*\")<\\/script>'
        SOURCE
        document.body.append(frame)
        return Promise.race([told, new Promise(done => setTimeout(done, 3000, 'blocked'))])";
    for source in ["frame.srcdoc = page", "frame.src = URL.createObjectURL(new Blob([page], { type: 'text/html' }))"] {
        assert_eq!(desktop.run("first", &framed.replace("SOURCE", source)), "shown", "{source}");
    }
    // "Are you sure?" on a website waits for the person. An answer that is a promise would always mean yes.
    desktop.run("first", "setTimeout(() => { window.answer = confirm('Delete the account?') }, 50)");
    let browser = until("the agent browser", || visible("127.0.0.1 · Test"));
    std::thread::sleep(Duration::from_millis(600));
    out("xdotool", &["windowactivate", "--sync", &browser, "key", "Escape"]);
    assert_eq!(desktop.run("first", "return answer"), false);
    desktop.run("first", "document.cookie = 'visited=1; max-age=9999'; localStorage.visited = 1");
    browse(two, "second");
    assert_eq!(desktop.run("second", "return [document.cookie, localStorage.length]"), json!(["", 0]), "each agent has its own");
    browse(one, "again");
    assert_eq!(desktop.run("again", "return [document.cookie, localStorage.visited]"), json!(["visited=1", "1"]));

    desktop.run("main", &format!("return invoke('clear_browser', {{ agent: '{one}' }})"));
    std::thread::sleep(Duration::from_millis(500));
    browse(one, "cleared");
    assert_eq!(desktop.run("cleared", "return [document.cookie, localStorage.length]"), json!(["", 0]));
    assert_eq!(desktop.run("main", "return [document.cookie, localStorage.length]"), json!(["mine=1", 1]), "Mercury keeps its own");
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn a_download_says_where_the_file_is_and_never_replaces_one() {
    let desktop = Desktop::start();
    let folder = desktop.home.path().join("Downloads");
    std::fs::create_dir_all(desktop.home.path().join("config")).unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(desktop.home.path().join("config/user-dirs.dirs"), "XDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\n").unwrap();
    for name in ["report.pdf", "report (1).pdf"] {
        desktop.run("main", "heard.length = 0; const link = document.createElement('a'); link.href = '/report'; link.download = ''; link.click()");
        let file = folder.join(name);
        assert_eq!(desktop.heard("main", "downloaded"), json!({ "type": "downloaded", "path": file, "done": true }));
        assert_eq!(std::fs::read_to_string(file).unwrap(), "%PDF");
    }
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn a_test_card_reaches_the_notch_window_from_settings() {
    let desktop = Desktop::start();
    desktop.sync(json!({ "notch": true }));
    desktop.run("notch", "return 1");
    desktop.run("main", "return invoke('test_card')");
    desktop.heard("notch", "test");
    assert!(desktop.ask("notch", "return invoke('test_card')").unwrap_err().contains("not allowed"));
}

#[test]
#[ignore = "needs a display, see scripts/desktop-test.sh"]
fn a_start_that_fails_says_why() {
    let home = tempfile::tempdir().unwrap();
    let _manager = openbox();
    let mut app = Program(mercury(home.path()).env("MERCURY_VAULT", "/dev/null/Mercury").spawn().unwrap());
    // xdotool finds no title with a curly apostrophe.
    let reason = until("the reason", || {
        let windows = out("wmctrl", &["-u", "-l"]);
        windows.lines().find(|line| line.ends_with(" Mercury can’t start"))?.split(' ').next().map(str::to_string)
    });
    assert!(app.0.try_wait().unwrap().is_none(), "it stays until the person has read it");
    out("xdotool", &["windowactivate", "--sync", &reason, "key", "Return"]);
    let code = until("Mercury to end", || app.0.try_wait().unwrap());
    assert_eq!(code.code(), Some(1));
}

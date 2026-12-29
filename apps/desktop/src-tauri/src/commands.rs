//! What the interface may ask for. `capabilities` says which window may call what.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use macos_bridge::{Access, App, Display, Permission, Rect, Sound, SystemAudio};
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager, State, Url, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use crate::instance::Apart;
use crate::shell::{Desk, KeepAwake, MAIN, NOTCH, Shell, Signal, on_main, shell, signal};
use crate::{browser, company, links, look, notices, shortcuts, tray, try_server, windows};

type Reply<T = ()> = Result<T, String>;

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Runs something that waits for a person or for macOS without holding up the windows.
async fn patiently<T: Send + 'static>(f: impl FnOnce() -> Reply<T> + Send + 'static) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(text)?
}

/// Takes over the settings and facts of the interface. Returns the shortcuts another app already uses.
#[tauri::command]
pub async fn sync(app: AppHandle, shell: State<'_, Shell>, desk: Desk) -> Reply<Vec<String>> {
    links::ready(&app);
    // The workspace sends this first when it loads, which may be after the screen was already mirrored.
    look::recall(&app);
    if *shell.desk() == desk {
        return Ok(shortcuts::refused());
    }
    *shell.desk() = desk.clone();
    shell.settle_power();
    let refused = shortcuts::apply(&app, &desk);
    on_main(&app, move |app| {
        look::glass(app).map_err(text)?;
        windows::arrange(app).and_then(|()| tray::update(app, &desk)).map_err(text)
    })??;
    Ok(refused)
}

/// Says which parts of a floating window show something, in its own coordinates.
#[tauri::command]
pub fn surface(app: AppHandle, shell: State<'_, Shell>, window: WebviewWindow, parts: Vec<Rect>) {
    let first = {
        let mut surfaces = shell.surfaces();
        let surface = surfaces.entry(window.label().into()).or_default();
        std::mem::replace(&mut surface.parts, parts).is_empty()
    };
    if first {
        signal(&app, window.label(), Signal::Front { front: shell.front.load(Ordering::Relaxed) });
        look::tell(&app, window.label(), *shell.presenting());
    }
}

/// Hides the quick-ask window, or gives the keyboard back to the app the person was using.
#[tauri::command]
pub async fn let_go(app: AppHandle, window: WebviewWindow) -> Reply {
    on_main(&app, move |app| windows::let_go(app, window.label()).map_err(text))?
}

/// Brings the workspace forward, with an item or a page to show.
#[tauri::command]
pub async fn show_main(app: AppHandle, item: Option<String>, route: Option<String>) -> Reply {
    on_main(&app, move |app| match (item, route) {
        (Some(id), _) => tray::tell(app, Signal::Show { id }),
        (None, Some(route)) => tray::tell(app, Signal::Go { route }),
        (None, None) => windows::show_main(app),
    })
}

#[tauri::command]
pub async fn toggle_ask(app: AppHandle) -> Reply {
    on_main(&app, |app| windows::toggle_ask(app, false).map_err(text))?
}

/// Drops a sample card from the notch.
#[tauri::command]
pub fn test_card(app: AppHandle) {
    signal(&app, NOTCH, Signal::Test);
}

#[tauri::command]
pub async fn notify(app: AppHandle, window: WebviewWindow, id: String, title: String, body: String) -> Reply {
    if company::quiet(window.label(), shell(&app).desk().paused) {
        return Ok(());
    }
    // A company's banner says whose it is.
    let (id, title) = match company::is(window.label()) {
        true => company::banner(&app, window.label(), &id, &title),
        false => (id, title),
    };
    patiently(move || notices::show(&id, &title, &body)).await
}

#[tauri::command]
pub async fn withdraw(window: WebviewWindow, id: String) -> Reply {
    let id = if company::is(window.label()) { company::banner_id(window.label(), &id) } else { id };
    patiently(move || notices::withdraw(&id)).await
}

/// The number of things that wait in a company's window.
#[tauri::command]
pub async fn badge(app: AppHandle, window: WebviewWindow, count: u32) -> Reply {
    on_main(&app, move |app| company::count(app, window.label(), count))?
}

/// Opens the window of a company whose connection was just checked.
#[tauri::command]
pub async fn company_window(app: AppHandle, id: String) -> Reply {
    let opening = local_brain_server::company_link::take(&id).ok_or("Open it from the list of workspaces.")?;
    patiently(move || company::open(&app, opening)).await
}

/// Closes a company's window and removes what it stored.
#[tauri::command]
pub async fn company_forget(app: AppHandle, id: String) -> Reply {
    company::forget(&app, &id).await
}

#[tauri::command]
pub async fn permission(kind: Permission) -> Reply<Access> {
    patiently(move || macos_bridge::access(kind).map_err(text)).await
}

#[tauri::command]
pub async fn ask_permission(shell: State<'_, Shell>, kind: Permission) -> Reply<Access> {
    let can_ask = shell.device().can_ask(kind);
    shell.save();
    patiently(move || {
        // Asking again still puts Mercury on the list in System Settings, where the switch is.
        let access = macos_bridge::request(kind).map_err(text)?;
        if !can_ask && access != Access::Granted {
            macos_bridge::open_settings(kind).map_err(text)?;
        }
        Ok(access)
    })
    .await
}

#[tauri::command]
pub async fn permission_settings(kind: Permission) -> Reply {
    patiently(move || macos_bridge::open_settings(kind).map_err(text)).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Computer {
    open_at_login: bool,
    keep_awake: KeepAwake,
    /// It is being kept awake right now.
    awake: bool,
    hide_from_sharing: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    open_at_login: Option<bool>,
    keep_awake: Option<KeepAwake>,
    hide_from_sharing: Option<bool>,
}

/// The settings that belong to this computer, after an optional change.
#[tauri::command]
pub async fn computer(app: AppHandle, shell: State<'_, Shell>, change: Option<Change>) -> Reply<Computer> {
    if let Some(Change { open_at_login, keep_awake, hide_from_sharing }) = change {
        if open_at_login.is_some() && app.try_state::<Apart>().is_some() {
            return Err("A test copy does not change what opens when you log in.".into());
        }
        match open_at_login {
            Some(true) => app.autolaunch().enable().map_err(text)?,
            Some(false) => app.autolaunch().disable().map_err(text)?,
            None => {}
        }
        if let Some(keep_awake) = keep_awake {
            shell.device().keep_awake = keep_awake;
            shell.save();
        }
        if let Some(hide) = hide_from_sharing {
            // Saved first, so that a window made from now on has it too.
            shell.device().hide_from_sharing = hide;
            shell.save();
            on_main(&app, move |app| windows::hide_from_sharing(app, hide).map_err(text))??;
        }
    }
    let keep_awake = shell.device().keep_awake;
    let hide_from_sharing = shell.device().hide_from_sharing;
    let open_at_login = app.autolaunch().is_enabled().map_err(text)?;
    Ok(Computer { open_at_login, keep_awake, awake: shell.settle_power(), hide_from_sharing })
}

#[tauri::command]
pub async fn open_link(url: Url) -> Reply {
    patiently(move || windows::open_outside(&url)).await
}

#[tauri::command]
pub async fn reveal(path: PathBuf) -> Reply {
    if !path.is_absolute() || !path.exists() {
        return Err("This file is no longer there.".into());
    }
    patiently(move || tauri_plugin_opener::reveal_item_in_dir(path).map_err(text)).await
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle, title: Option<String>) -> Reply<Option<PathBuf>> {
    let mut dialog = app.dialog().file().set_can_create_directories(true);
    if let Some(title) = title {
        dialog = dialog.set_title(title);
    }
    if let Some(main) = app.get_webview_window(MAIN) {
        dialog = dialog.set_parent(&main);
    }
    let picked = patiently(move || Ok(dialog.blocking_pick_folder())).await?;
    picked.map(|path| path.into_path().map_err(text)).transpose()
}

/// Shows a website in the agent's own browser window.
#[tauri::command]
pub async fn browse(app: AppHandle, agent: Uuid, url: String) -> Reply {
    if browser::switched_off(&app) {
        return Err(browser::refusal(&app));
    }
    let url = browser::reachable(&url).await?;
    on_main(&app, move |app| {
        // An address the person types is never held by the fence of an agent's step.
        browser::release(agent);
        browser::open(app, agent, url, true)
    })?
}

/// Shows the agent's browser window, or moves it back, forward or loads the page again.
#[tauri::command]
pub async fn browser_go(app: AppHandle, agent: Uuid, step: String) -> Reply {
    if browser::switched_off(&app) {
        return Err(browser::refusal(&app));
    }
    on_main(&app, move |app| browser::go(app, agent, &step))?
}

/// The websites that keep cookies in one agent's browser.
#[tauri::command]
pub async fn browser_sites(app: AppHandle, agent: Uuid) -> Reply<Vec<String>> {
    browser::sites(&app, agent).await
}

/// Removes the cookies, storage and history of one agent's browser.
#[tauri::command]
pub async fn clear_browser(app: AppHandle, agent: Uuid) -> Reply {
    browser::clear(&app, agent).await
}

/// Asks for Touch ID or the login password, and tells the server when the person passed, unless
/// it was asked only to open Mercury.
#[tauri::command]
pub async fn confirm(app: AppHandle, reason: String, opening: Option<bool>) -> Reply<bool> {
    let passed = patiently(move || macos_bridge::confirm(&reason).map_err(text)).await?;
    if let Some(server) = app.try_state::<crate::server::Running>() {
        server.answered(passed, opening == Some(true));
    }
    Ok(passed)
}

#[tauri::command]
pub async fn front_app() -> Reply<App> {
    macos_bridge::frontmost().map_err(text)
}

/// A display, and whether the window that asks is on it.
#[derive(Serialize)]
pub struct Seen {
    #[serde(flatten)]
    display: Display,
    here: bool,
}

#[tauri::command]
pub async fn displays(app: AppHandle, window: WebviewWindow) -> Reply<Vec<Seen>> {
    // Where Mercury put the window, which is right before the window has moved there.
    let frame = app.state::<Shell>().surfaces().get(window.label()).map(|surface| surface.frame);
    let middle = frame.map(|frame| (frame.x + frame.width / 2.0, frame.y + 1.0));
    on_main(&app, move |_| {
        let displays = macos_bridge::displays().map_err(text)?;
        let seen = |display: Display| Seen { here: middle.is_some_and(|(x, y)| display.frame.contains(x, y)), display };
        Ok(displays.into_iter().map(seen).collect())
    })?
}

/// One light tap on the trackpad, for a press in a floating window.
#[tauri::command]
pub async fn tap(app: AppHandle) -> Reply {
    on_main(&app, |_| macos_bridge::haptic().map_err(text))?
}

/// Keeps quick ask open while its file picker has the keyboard.
#[tauri::command]
pub fn keep_open(shell: State<'_, Shell>, keep: bool) {
    shell.keep_ask.store(keep, Ordering::Relaxed);
}

/// Closes Mercury and opens it again, for a permission that macOS applies only then.
#[tauri::command]
pub fn reopen(app: AppHandle) {
    app.request_restart();
}

/// The capture that is running, so that starting twice never records twice.
#[derive(Default)]
pub struct Listening(std::sync::Mutex<Option<SystemAudio>>);

impl Listening {
    fn replace(&self, capture: Option<SystemAudio>) {
        *self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = capture;
    }

    pub fn stop(&self) {
        self.replace(None);
    }
}

/// Streams what the computer plays as 16 kHz mono samples, 32-bit little-endian floats.
/// An empty message means macOS ended the capture.
#[tauri::command]
pub async fn hear_computer(app: AppHandle, sound: Channel<InvokeResponseBody>) -> Reply {
    patiently(move || {
        let capture = SystemAudio::start(16_000, move |heard| {
            let bytes = match heard {
                Sound::Samples(samples) => samples.iter().flat_map(|sample| sample.to_le_bytes()).collect(),
                Sound::Stopped(reason) => {
                    tracing::warn!("system sound stopped: {reason}");
                    vec![]
                }
            };
            let _ = sound.send(InvokeResponseBody::Raw(bytes));
        })
        .map_err(text)?;
        app.state::<Listening>().replace(Some(capture));
        Ok(())
    })
    .await
}

/// A press in the notch: `toggle`, `stop`, `pause` or `resume`. A start asks about consent first.
#[tauri::command]
pub fn record(app: AppHandle, action: String) {
    crate::recording::act(&app, &action);
}

#[tauri::command]
pub async fn stop_hearing(listening: State<'_, Listening>) -> Reply {
    listening.stop();
    Ok(())
}

#[tauri::command]
pub async fn quit(app: AppHandle) -> Reply {
    on_main(&app, tray::quit)
}

/// Starts or stops "Try a server on this Mac" when `start` says so, and says what listens now.
#[tauri::command]
pub async fn try_server(app: AppHandle, start: Option<bool>) -> Reply<Option<try_server::Listening>> {
    let handle = app.clone();
    patiently(move || {
        let trial = app.state::<try_server::Trial>();
        match start {
            Some(true) => {
                let ui = app.path().resolve("ui", BaseDirectory::Resource).map_err(text)?;
                let test_copy = app.try_state::<Apart>().is_some();
                trial.start(|| try_server::plan(ui, test_copy))?;
            }
            Some(false) => trial.stop(),
            None => {}
        }
        Ok(())
    })
    .await?;
    Ok(handle.state::<try_server::Trial>().look().await)
}

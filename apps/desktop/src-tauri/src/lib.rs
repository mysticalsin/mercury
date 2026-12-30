//! Mercury for Mac: native windows around the local workspace.
#![forbid(unsafe_code)]

pub mod assistant;
mod browser;
mod calls;
mod commands;
mod company;
mod instance;
mod links;
mod look;
mod moving;
mod notices;
mod recording;
mod server;
mod shell;
mod shortcuts;
mod startup;
mod talk;
mod tray;
pub mod try_server;

/// The desk the interface sends before anything is turned on, with every field the `sync` command
/// reads. The desktop tests start from this, so a field added to the desk reaches them too.
pub fn desk_at_rest() -> serde_json::Value {
    serde_json::to_value(shell::Desk::default()).expect("a desk is plain data")
}
mod windows;

use std::time::{Duration, Instant};

use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, RunEvent, Runtime, Wry};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use instance::Apart;
use shell::{MAIN, OVERLAYS, Shell, shell};

const CAPABILITIES: [&str; 2] =
    [include_str!("../capabilities/workspace.json"), include_str!("../capabilities/floating.json")];

/// What a window can do in this build. The interface hides the controls of everything else.
/// `apart` marks a test copy, which leaves alone what opens at login.
fn abilities(label: &str, apart: bool) -> Vec<&'static str> {
    let mac = cfg!(target_os = "macos");
    if label != MAIN {
        return if mac { vec!["links", "reveal", "displays", "haptics"] } else { vec!["links", "reveal"] };
    }
    let mut abilities = vec![
        "dock", "notch", "ask", "menuBar", "shortcuts", "openAtLogin", "links", "reveal", "pickFolder", "browser", "quit",
        "tryServer", "companies",
    ];
    if mac || cfg!(target_os = "linux") {
        abilities.push("notifications");
    }
    if mac {
        abilities.extend(["permissions", "keepAwake", "confirm", "frontApp", "displays", "computerSound", "glass", "reopen"]);
    }
    if apart {
        abilities.retain(|ability| *ability != "openAtLogin");
    }
    abilities
}

fn report<E: std::fmt::Display>(what: &str, result: Result<(), E>) {
    if let Err(error) = result {
        tracing::warn!("{what}: {error}");
    }
}

/// Runs in every page before its own scripts.
///
/// The dialog plugin replaces `alert` and `confirm` with functions that answer later. A website would take that
/// for a yes to "Are you sure?", so two of these put the page's own back.
fn script(name: &'static str, script: &str) -> TauriPlugin<Wry> {
    tauri::plugin::Builder::new(name).js_init_script(script).build()
}

/// The app's configuration. Expanded in one place: it embeds symbols that may exist only once.
fn context() -> tauri::Context<Wry> {
    tauri::generate_context!()
}

/// What a start from this environment would use. See `instance::storage`.
pub fn storage() -> String {
    instance::storage(&context().config().identifier, server::ports)
}

pub fn run() {
    local_brain_server::diagnostics::start(std::io::stdout);
    tracing::info!("storage:\n{}", storage());
    // Words in pictures and scanned pages are read by the Mac itself.
    #[cfg(target_os = "macos")]
    workspace_core::words::set_eye(|data, pdf| if pdf { macos_bridge::read_pages(data) } else { macos_bridge::read_words(data) }.ok());
    let mut context = context();
    // Before any plugin starts: single instance goes by the identifier.
    let apart = Apart::here();
    if let Some(apart) = apart {
        let config = context.config_mut();
        config.identifier = apart.identifier(&config.identifier);
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| windows::show_main(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(script("before-dialog", "window.__own = { alert, confirm }"))
        .plugin(tauri_plugin_dialog::init())
        .plugin(script("after-dialog", "Object.assign(window, window.__own); delete window.__own"))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(commands::Listening::default())
        .manage(try_server::Trial::default())
        .manage(company::Open::default())
        .invoke_handler(tauri::generate_handler![
            commands::sync,
            commands::surface,
            commands::let_go,
            commands::show_main,
            commands::toggle_ask,
            commands::test_card,
            commands::notify,
            commands::withdraw,
            commands::permission,
            commands::ask_permission,
            commands::permission_settings,
            commands::computer,
            commands::open_link,
            commands::reveal,
            commands::pick_folder,
            commands::browse,
            commands::clear_browser,
            commands::browser_go,
            commands::browser_sites,
            commands::confirm,
            commands::front_app,
            commands::displays,
            commands::hear_computer,
            commands::stop_hearing,
            commands::record,
            commands::quit,
            commands::tap,
            commands::keep_open,
            commands::reopen,
            commands::try_server,
            commands::company_window,
            commands::company_forget,
            commands::badge,
        ])
        .setup(move |app| {
            if let Some(apart) = apart {
                app.manage(apart);
            }
            browser::close_when_switched_off(app.handle().clone());
            start(app.handle().clone());
            Ok(())
        })
        .build(context)
        .expect("Mercury could not start");
    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        // The dock and notch windows count as visible, so macOS would leave the workspace closed.
        RunEvent::Reopen { .. } => windows::show_main(app),
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => links::opened(app, &urls),
        // Closing the last window leaves Mercury in the menu bar.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        RunEvent::Exit => put_away(app),
        _ => {}
    });
}

/// Saves and stops. Mercury may be quit while it still says why it can’t start, and then there is nothing here.
fn put_away<R: Runtime>(app: &AppHandle<R>) {
    if let Some(shell) = app.try_state::<Shell>() {
        shell.save();
    }
    if let Some(server) = app.try_state::<server::Running>() {
        server.stop();
    }
    if let Some(trial) = app.try_state::<try_server::Trial>() {
        trial.stop();
    }
}

/// Says why Mercury can’t start, where the person sees it, and ends.
fn give_up(app: &AppHandle, error: &str) {
    tracing::error!("Mercury could not start: {error}");
    app.dialog()
        .message(error)
        .title("Mercury can’t start")
        .kind(MessageDialogKind::Error)
        .show(|_| std::process::exit(1));
}

/// Opens the folder beside the main thread, then puts the app together on it.
fn start(app: AppHandle) {
    std::thread::spawn(move || {
        // Before anything is opened or written.
        moving::offer(&app);
        let opened = startup::open(&app);
        let handle = app.clone();
        let finished = app.run_on_main_thread(move || {
            if let Err(error) = opened.and_then(|(home, running)| finish(&handle, home, running)) {
                give_up(&handle, &error);
            }
        });
        if let Err(error) = finished {
            give_up(&app, &error.to_string());
        }
    });
}

fn finish(app: &AppHandle, home: server::Home, running: server::Running) -> Result<(), String> {
    let text = |error: tauri::Error| error.to_string();
    if let Some(talk) = running.talk() {
        talk.connect(std::sync::Arc::new(talk::Mac(app.clone())));
        app.manage(talk);
    }
    app.manage(running);
    for capability in CAPABILITIES {
        app.add_capability(home.limit(capability)).map_err(text)?;
    }
    let settings = app.path().app_config_dir().map_err(text)?.join("device.json");
    app.manage(Shell::new(home, settings));
    tray::install(app).map_err(text)?;
    report("notifications", notices::install(app));
    windows::open_main(app).map_err(text)?;
    if let Err(error) = macos_bridge::stay_at_work("Mercury serves its agents, schedules and other programs")
        && error != macos_bridge::Error::Unsupported
    {
        tracing::warn!("macOS may slow Mercury down while its windows are hidden: {error}");
    }
    let quitting = app.clone();
    if let Err(error) = macos_bridge::on_quit(move || tray::may_quit(&quitting))
        && error != macos_bridge::Error::Unsupported
    {
        tracing::warn!("quitting from the Dock will not ask first: {error}");
    }
    let handle = app.clone();
    std::thread::spawn(move || watch(&handle));
    Ok(())
}

/// Follows the pointer, the displays and the power source.
fn watch(app: &AppHandle) {
    let mut displays = String::new();
    let mut slow = Instant::now();
    let mut second = Instant::now();
    loop {
        let floating = OVERLAYS.iter().any(|label| app.get_webview_window(label).is_some());
        // Twenty times a second is as slow as a hover can be without feeling late.
        std::thread::sleep(Duration::from_millis(if floating { 50 } else { 500 }));
        if shell::on_main(app, windows::follow_pointer).is_err() {
            return;
        }
        // The running time of a recording moves once a second.
        if second.elapsed() >= Duration::from_secs(1) {
            second = Instant::now();
            recording::tick(app);
        }
        if slow.elapsed() < Duration::from_secs(3) {
            continue;
        }
        slow = Instant::now();
        if shell::on_main(app, look::watch).is_err() {
            return;
        }
        let shell = shell(app);
        let recording = app.try_state::<server::Running>().is_some_and(|server| server.recording());
        shell.recording.store(recording, std::sync::atomic::Ordering::Relaxed);
        calls::watch(app);
        shell.settle_power();
        shell.save();
        let Ok(now) = shell::on_main(app, |app| format!("{:?}", windows::screens(app))) else { return };
        if now != displays {
            if !displays.is_empty() {
                let _ = shell::on_main(app, |app| report("displays", windows::arrange(app)));
                let labels = shell::on_main(app, windows::overlays).unwrap_or_default();
                for label in labels.iter().map(String::as_str).chain([MAIN]) {
                    shell::signal(app, label, shell::Signal::Displays);
                }
            }
            displays = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
    use tauri::webview::InvokeRequest;
    use tauri::{App, WebviewWindow, WebviewWindowBuilder};

    use super::*;
    use crate::server::Home;

    const OWN: &str = "http://127.0.0.1:47200/#agents";

    /// An app with the real permissions whose commands all answer "reached".
    fn app() -> App<MockRuntime> {
        let app = mock_builder()
            .invoke_handler(|invoke| {
                invoke.resolver.resolve("reached");
                true
            })
            // `test` leaves out the Info.plist, which a Mac binary can embed only once.
            .build(tauri::generate_context!(test = true))
            .unwrap();
        let home = Home::new("http://127.0.0.1:47200/".parse().unwrap(), "secret".into());
        for capability in CAPABILITIES {
            app.add_capability(home.limit(capability)).unwrap();
        }
        app
    }

    fn window(app: &App<MockRuntime>, label: &str) -> WebviewWindow<MockRuntime> {
        WebviewWindowBuilder::new(app, label, Default::default()).build().unwrap()
    }

    fn call(window: &WebviewWindow<MockRuntime>, page: &str, command: &str) -> Result<(), Value> {
        let request = InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: page.parse().unwrap(),
            body: InvokeBody::default(),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        get_ipc_response(window, request).map(drop)
    }

    fn commands() -> Vec<String> {
        let build = include_str!("../build.rs");
        let list = build.split("= &[").nth(1).unwrap().split("];").next().unwrap();
        list.split(',').map(|name| name.trim().trim_matches('"').to_string()).filter(|name| !name.is_empty()).collect()
    }

    #[test]
    fn the_workspace_reaches_its_commands_and_floating_windows_only_theirs() {
        let app = app();
        let (main, dock) = (window(&app, "main"), window(&app, "dock"));
        for command in ["sync", "notify", "pick_folder", "browse", "confirm", "quit", "open_link", "company_window", "company_forget"] {
            assert_eq!(call(&main, OWN, command), Ok(()), "{command}");
        }
        for command in ["surface", "let_go", "show_main", "open_link", "reveal"] {
            assert_eq!(call(&dock, OWN, command), Ok(()), "{command}");
        }
        for command in ["sync", "notify", "test_card", "pick_folder", "browse", "browser_go", "browser_sites", "clear_browser", "confirm", "hear_computer", "quit"] {
            assert!(call(&dock, OWN, command).is_err(), "{command}");
        }
        assert!(call(&main, OWN, "surface").is_err());
    }

    #[test]
    fn no_page_from_elsewhere_reaches_a_command() {
        let app = app();
        let main = window(&app, "main");
        for page in ["http://127.0.0.1:47201/", "http://localhost:47200/", "https://example.com/", "tauri://localhost/"] {
            for command in commands() {
                assert!(call(&main, page, &command).is_err(), "{command} from {page}");
            }
        }
    }

    #[test]
    fn an_agent_browser_reaches_nothing_even_on_our_own_address() {
        let app = app();
        let browser = window(&app, "web-5f0c6f3c8f6b4c2f9d5d0f6f5a1b2c3d");
        for command in commands().iter().map(String::as_str).chain(["plugin:event|listen", "plugin:window|close"]) {
            assert!(call(&browser, OWN, command).is_err(), "{command}");
            assert!(call(&browser, "https://example.com/", command).is_err(), "{command}");
        }
    }

    #[test]
    fn a_companys_window_reaches_no_command_but_a_banner_a_link_and_the_number() {
        const THEIRS: &str = "https://mercury.example.com/#agents";
        let app = app();
        app.add_capability(company::capability(&THEIRS.parse().unwrap(), "abc")).unwrap();
        let theirs = window(&app, &company::label("abc"));
        let plugins = ["plugin:event|listen", "plugin:event|emit", "plugin:window|close", "plugin:dialog|open", "plugin:opener|open_path", "plugin:autostart|enable", "plugin:global-shortcut|register", "plugin:webview|create_webview_window"];
        let all = commands().into_iter().chain(plugins.map(String::from));
        for command in all {
            let granted = ["notify", "withdraw", "open_link", "badge"].contains(&command.as_str());
            assert_eq!(call(&theirs, THEIRS, &command).is_ok(), granted, "{command}");
            // Neither a page from elsewhere in that window, nor that address in another window.
            for page in ["https://mercury.example.com:8443/", "https://mercury.example.com.example.org/", "http://mercury.example.com/", "https://example.org/", OWN] {
                assert!(call(&theirs, page, &command).is_err(), "{command} from {page}");
            }
        }
        for label in ["main", "dock", "company-other"] {
            let other = window(&app, label);
            for command in commands() {
                assert!(call(&other, THEIRS, &command).is_err(), "{command} in {label}");
            }
        }
    }

    #[test]
    fn quitting_before_mercury_started_is_harmless() {
        let app = mock_builder().build(tauri::generate_context!(test = true)).unwrap();
        put_away(app.handle());
    }

    #[test]
    fn a_test_copy_leaves_alone_what_opens_at_login() {
        assert!(abilities(MAIN, false).contains(&"openAtLogin"));
        assert!(!abilities(MAIN, true).contains(&"openAtLogin"));
        assert_eq!(abilities(MAIN, true).len() + 1, abilities(MAIN, false).len());
    }

    #[test]
    fn macos_can_say_why_mercury_asks_for_access() {
        let plist = include_str!("../Info.plist");
        for key in [
            "NSMicrophone", "NSScreenCapture", "NSAppleEvents", "NSAppData", "NSDesktopFolder", "NSDocumentsFolder", "NSDownloadsFolder",
            "NSRemovableVolumes", "NSNetworkVolumes",
        ] {
            let (_, after) = plist.split_once(&format!("<key>{key}UsageDescription</key>")).unwrap_or_else(|| panic!("{key}"));
            assert!(after.trim_start().starts_with("<string>Mercury "), "{key}");
        }
    }

    #[test]
    fn every_command_is_granted_to_some_window() {
        // Each company's window gets a copy of its file when it opens.
        let granted = CAPABILITIES.join("") + include_str!("../capabilities/company.json");
        for command in commands() {
            assert!(granted.contains(&format!("\"allow-{}\"", command.replace('_', "-"))), "{command}");
        }
    }
}

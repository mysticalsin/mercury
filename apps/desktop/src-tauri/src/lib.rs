//! Mercury for Mac: native windows around the local workspace.
#![forbid(unsafe_code)]

mod browser;
mod commands;
mod notices;
mod server;
mod shell;
mod shortcuts;
mod tray;
mod windows;

use std::time::{Duration, Instant};

use tauri::path::BaseDirectory;
use tauri::{App, AppHandle, Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;

use shell::{MAIN, OVERLAYS, Shell, shell};

/// What this build can do on this system. The interface hides the controls of everything else.
fn abilities() -> Vec<&'static str> {
    let mut abilities =
        vec!["dock", "notch", "ask", "menuBar", "shortcuts", "openAtLogin", "links", "reveal", "pickFolder", "browser"];
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        abilities.push("notifications");
    }
    if cfg!(target_os = "macos") {
        abilities.extend(["permissions", "keepAwake", "confirm", "frontApp", "displays", "computerSound"]);
    }
    abilities
}

fn report<E: std::fmt::Display>(what: &str, result: Result<(), E>) {
    if let Err(error) = result {
        tracing::warn!("{what}: {error}");
    }
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| windows::show_main(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(commands::Listening::default())
        .invoke_handler(tauri::generate_handler![
            commands::sync,
            commands::surface,
            commands::let_go,
            commands::show_main,
            commands::toggle_ask,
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
            commands::confirm,
            commands::front_app,
            commands::displays,
            commands::hear_computer,
            commands::stop_hearing,
            commands::quit,
        ])
        .setup(|app| Ok(start(app)?))
        .build(tauri::generate_context!())
        .expect("Mercury could not start");
    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { has_visible_windows: false, .. } => windows::show_main(app),
        // Closing the last window leaves Mercury in the menu bar.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        RunEvent::Exit => shell(app).save(),
        _ => {}
    });
}

fn start(app: &mut App) -> Result<(), String> {
    let text = |error: tauri::Error| error.to_string();
    let handle = app.handle().clone();
    let ui = app.path().resolve("ui", BaseDirectory::Resource).map_err(text)?;
    let home = server::start(ui)?;
    for capability in [include_str!("../capabilities/workspace.json"), include_str!("../capabilities/floating.json")] {
        app.add_capability(home.limit(capability)).map_err(text)?;
    }
    let settings = app.path().app_config_dir().map_err(text)?.join("device.json");
    app.manage(Shell::new(home, settings));
    tray::install(&handle).map_err(text)?;
    report("notifications", notices::install(&handle));
    windows::open_main(&handle).map_err(text)?;
    let quitting = handle.clone();
    if let Err(error) = macos_bridge::on_quit(move || tray::may_quit(&quitting))
        && error != macos_bridge::Error::Unsupported
    {
        tracing::warn!("quitting from the Dock will not ask first: {error}");
    }
    std::thread::spawn(move || watch(&handle));
    Ok(())
}

/// Follows the pointer, the displays and the power source.
fn watch(app: &AppHandle) {
    let mut displays = String::new();
    let mut slow = Instant::now();
    loop {
        let floating = OVERLAYS.iter().any(|label| app.get_webview_window(label).is_some());
        // Twenty times a second is as slow as a hover can be without feeling late.
        std::thread::sleep(Duration::from_millis(if floating { 50 } else { 500 }));
        if shell::on_main(app, windows::follow_pointer).is_err() {
            return;
        }
        if slow.elapsed() < Duration::from_secs(3) {
            continue;
        }
        slow = Instant::now();
        let shell = shell(app);
        shell.settle_power();
        shell.save();
        let Ok(now) = shell::on_main(app, |app| format!("{:?}", windows::screens(app))) else { return };
        if now != displays {
            if !displays.is_empty() {
                let _ = shell::on_main(app, |app| report("displays", windows::arrange(app)));
                for label in [MAIN].iter().chain(&OVERLAYS) {
                    shell::signal(app, label, shell::Signal::Displays);
                }
            }
            displays = now;
        }
    }
}

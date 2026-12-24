/// Only these reach the interface, and only the windows that `capabilities` names.
const COMMANDS: &[&str] = &[
    "sync",
    "surface",
    "let_go",
    "show_main",
    "toggle_ask",
    "test_card",
    "notify",
    "withdraw",
    "permission",
    "ask_permission",
    "permission_settings",
    "computer",
    "open_link",
    "reveal",
    "pick_folder",
    "browse",
    "clear_browser",
    "browser_go",
    "browser_sites",
    "confirm",
    "front_app",
    "displays",
    "hear_computer",
    "stop_hearing",
    "record",
    "quit",
    "tap",
    "keep_open",
    "reopen",
    "try_server",
    "company_window",
    "company_forget",
    "badge",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("the app configuration is wrong");
}

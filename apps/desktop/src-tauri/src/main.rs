#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use local_brain_server::{AppState, build_router};
use tauri::{WebviewUrl, WebviewWindowBuilder};
use workspace_core::WorkspaceVault;

fn default_vault_dir() -> PathBuf {
    if let Ok(env_path) = std::env::var("MERCURY_VAULT").or_else(|_| std::env::var("RAIN_LOCAL_BRAIN_VAULT")) {
        return PathBuf::from(env_path);
    }
    if let Some(dirs) = directories::UserDirs::new() {
        return dirs.home_dir().join("Mercury");
    }
    PathBuf::from("./Mercury")
}

fn main() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "mercury_desktop=info,local_brain_server=info".into()),
        )
        .try_init();

    // Start the embedded Rust Axum + Streamable HTTP MCP server on loopback before opening UI.
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let vault_path = default_vault_dir();
    let vault = WorkspaceVault::open_or_init(&vault_path, "Mercury")
        .expect("initialize local Mercury vault");

    let (listener, port) = rt.block_on(async {
        if let Ok(l) = tokio::net::TcpListener::bind("127.0.0.1:47200").await {
            let p = l.local_addr().map(|a| a.port()).unwrap_or(47200);
            (l, p)
        } else {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind loopback port");
            let p = l.local_addr().expect("local addr").port();
            (l, p)
        }
    });

    let public_url = format!("http://127.0.0.1:{port}");
    let binary_path = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "local-brain".to_string());
    let state = AppState::new(vault, binary_path, public_url.clone());
    let router = build_router(state, None);

    rt.spawn(async move {
        if let Err(err) = axum::serve(listener, router).await {
            tracing::error!("embedded server stopped: {err}");
        }
    });

    let init_script = format!("window.__RAIN_API_BASE__ = '{public_url}';");

    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Mercury · by Rain")
                .inner_size(1380.0, 880.0)
                .min_inner_size(960.0, 640.0)
                .initialization_script(&init_script)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error running Mercury desktop app");
}

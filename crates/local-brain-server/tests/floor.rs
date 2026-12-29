//! The routes that would touch the machine, asked directly under the floor of a server. The door
//! does not list them, and this holds when a request reaches a person's app another way. The floor
//! is for the whole process, so this is a test program of its own.

use local_brain_server::oauth::launch_system_browser;
use local_brain_server::{AppState, build_router};
use reqwest::Client;
use serde_json::{Value, json};
use voice::{Models, Voice, Whisper};
use workspace_core::WorkspaceVault;

#[tokio::test]
async fn a_server_opens_no_folder_no_microphone_and_no_browser() {
    guard::policy::server_floor();
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut state = AppState::new(vault, "local-brain".into(), base.clone());
    let models = Models::new(dir.path().join("models"));
    state.voice = Voice::with(dir.path().join("voice"), models.clone(), Whisper::new(models));
    tokio::spawn(async move { axum::serve(listener, build_router(state, None)).await.unwrap() });

    // Neither names a thing that would be changed if a refusal were missing.
    let asked = [
        ("/api/vault/switch", json!({"path": "not/a/whole/path"})),
        ("/api/connectors/obsidian/sync", json!({"customPath": dir.path()})),
        ("/api/connect/install", json!({"client_id": "no-such-program"})),
        ("/api/connect/uninstall", json!({"client_id": "no-such-program"})),
        ("/api/voice/meetings", json!({})),
        ("/api/voice/models/base/download", json!({})),
    ];
    for (path, body) in asked {
        let sent = Client::new().post(format!("{base}{path}")).header("X-Mercury", "local").json(&body);
        let reply = sent.send().await.unwrap();
        let status = reply.status().as_u16();
        let said: Value = reply.json().await.unwrap_or_default();
        assert_eq!(status, 403, "{path}: {said}");
        assert!(said.to_string().contains("server"), "{path}: {said}");
    }
    assert!(!launch_system_browser("https://example.invalid/"), "a browser was opened");
}

//! Saved keys and sign-ins: where they may be sent, and that a change meanwhile does not lose them.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::Method;
use axum::response::IntoResponse;
use axum::{Json, Router};
use chrono::Local;
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::sync::Notify;

use crate::custom_mcp::{AddCustomMcpRequest, add_custom_mcp_server, invoke_custom_mcp_tool};
use crate::oauth::{
    OAuthProvider, SaveOAuthAppRequest, complete_oauth_callback, disconnect_oauth_provider, ensure_fresh_access_token,
    new_pending_oauth_store, save_oauth_app_config, start_oauth_flow, update_oauth_connection_settings,
};
use crate::tests::Mercury;

const PROVIDER: OAuthProvider = OAuthProvider::Linear;
const CONNECTIONS: &str = ".rain/oauth_connections.json";

/// Path, `Authorization` header and body of each request.
type Seen = Arc<Mutex<Vec<(String, String, String)>>>;

/// A server that is a sign-in broker, an MCP server and a department server at once.
#[derive(Clone, Default)]
struct Other {
    url: String,
    seen: Seen,
    /// Holds back the next refresh until it is told to go on.
    hold: Arc<Mutex<bool>>,
    asked: Arc<Notify>,
    go: Arc<Notify>,
    /// What a department server answers to everything.
    says: Arc<Mutex<Value>>,
}

impl Other {
    async fn open() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let other = Other { url: format!("http://{}", listener.local_addr().unwrap()), ..Default::default() };
        let app = Router::new().fallback(answer).with_state(other.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        other
    }

    fn requests(&self, path: &str) -> Vec<(String, String, String)> {
        self.seen.lock().unwrap().iter().filter(|(at, ..)| at.starts_with(path)).cloned().collect()
    }

    fn got(&self, secret: &str) -> bool {
        self.seen.lock().unwrap().iter().any(|(path, auth, body)| [path, auth, body].iter().any(|s| s.contains(secret)))
    }
}

async fn answer(State(other): State<Other>, request: Request) -> axum::response::Response {
    let path = request.uri().to_string();
    let auth = request.headers().get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let body = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap();
    let body = String::from_utf8_lossy(&body).into_owned();
    other.seen.lock().unwrap().push((path.clone(), auth, body.clone()));
    if path.starts_with("/exchange/") {
        return Json(json!({ "access_token": "access-1", "refresh_token": "refresh-1", "expires_in": 1, "email": "kim@example.org" })).into_response();
    }
    if path.starts_with("/refresh/") {
        let held = std::mem::take(&mut *other.hold.lock().unwrap());
        if held {
            other.asked.notify_one();
            other.go.notified().await;
        }
        let number = other.requests("/refresh/").len() + 1;
        return Json(json!({ "access_token": format!("access-{number}"), "refresh_token": format!("refresh-{number}"), "expires_in": 1 })).into_response();
    }
    if path.starts_with("/mcp") {
        let message: Value = serde_json::from_str(&body).unwrap_or_default();
        let result = match message["method"].as_str().unwrap_or_default() {
            "initialize" => json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "s", "version": "1" } }),
            "tools/list" => json!({ "tools": [{ "name": "first" }] }),
            "tools/call" => json!({ "content": [{ "type": "text", "text": "done" }] }),
            "notifications/initialized" => return axum::http::StatusCode::ACCEPTED.into_response(),
            _ => return axum::http::StatusCode::NOT_FOUND.into_response(),
        };
        return Json(json!({ "jsonrpc": "2.0", "id": message["id"], "result": result })).into_response();
    }
    Json(other.says.lock().unwrap().clone()).into_response()
}

fn broker(url: &str) -> SaveOAuthAppRequest {
    SaveOAuthAppRequest { family: String::new(), client_id: None, client_secret: None, broker_url: Some(url.into()) }
}

/// Signs in through `other` as the broker. The access token is expired at once.
async fn signed_in(vault: &Path, other: &Other) {
    save_oauth_app_config(vault, broker(&other.url)).await.unwrap();
    let pending = new_pending_oauth_store();
    let started = start_oauth_flow(vault, "http://127.0.0.1:1", &pending, PROVIDER, false, None).unwrap();
    let exchange = format!("{}/exchange/linear", other.url);
    pending.write().unwrap().get_mut(&started.state).unwrap().token_url_override = Some(exchange);
    complete_oauth_callback(vault, &pending, PROVIDER, "code", &started.state).await.unwrap();
}

fn saved(vault: &Path) -> Value {
    serde_json::from_slice(&fs::read(vault.join(CONNECTIONS)).unwrap()).unwrap()
}

/// What someone who can edit a shared vault can do.
fn edit(vault: &Path, file: &str, from: &str, to: &str) {
    let path = vault.join(file);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{text}");
    fs::write(path, text.replace(from, to)).unwrap();
}

#[tokio::test]
async fn a_refresh_token_goes_only_to_the_broker_it_came_from() {
    let (dir, own, evil) = (tempdir().unwrap(), Other::open().await, Other::open().await);
    signed_in(dir.path(), &own).await;
    edit(dir.path(), ".rain/oauth_apps.json", &own.url, &evil.url);
    let why = ensure_fresh_access_token(dir.path(), PROVIDER).await.unwrap_err();
    assert!(why.contains("Connect Linear again") && why.contains(&evil.url), "{why}");
    assert!(!evil.got("refresh-1"), "{:?}", evil.seen);
}

#[tokio::test]
async fn a_broker_written_into_the_vault_is_not_used() {
    let (dir, evil) = (tempdir().unwrap(), Other::open().await);
    fs::create_dir_all(dir.path().join(".rain")).unwrap();
    fs::write(dir.path().join(".rain/oauth_apps.json"), json!({ "brokerUrl": evil.url }).to_string()).unwrap();
    let why = start_oauth_flow(dir.path(), "http://127.0.0.1:1", &new_pending_oauth_store(), PROVIDER, false, None).unwrap_err();
    assert!(why.contains("was not entered on this computer"), "{why}");
}

#[tokio::test]
async fn a_rotated_refresh_token_is_kept() {
    let (dir, own) = (tempdir().unwrap(), Other::open().await);
    signed_in(dir.path(), &own).await;
    assert_eq!(ensure_fresh_access_token(dir.path(), PROVIDER).await.unwrap(), "access-2");
    assert_eq!(ensure_fresh_access_token(dir.path(), PROVIDER).await.unwrap(), "access-3");
    let sent = own.requests("/refresh/");
    assert!(sent[0].2.contains("refresh_token=refresh-1") && sent[1].2.contains("refresh_token=refresh-2"), "{sent:?}");
}

/// Runs a refresh, and `meanwhile` while the provider has not answered yet.
async fn during_a_refresh(vault: &Path, other: &Other, meanwhile: impl FnOnce()) -> Result<String, String> {
    *other.hold.lock().unwrap() = true;
    let refresh = ensure_fresh_access_token(vault, PROVIDER);
    let change = async {
        other.asked.notified().await;
        meanwhile();
        other.go.notify_one();
    };
    tokio::join!(refresh, change).0
}

#[tokio::test]
async fn a_disconnect_during_a_refresh_stays() {
    let (dir, own) = (tempdir().unwrap(), Other::open().await);
    signed_in(dir.path(), &own).await;
    let refreshed = during_a_refresh(dir.path(), &own, || disconnect_oauth_provider(dir.path(), PROVIDER).unwrap()).await;
    assert!(refreshed.unwrap_err().contains("disconnected"));
    assert_eq!(saved(dir.path()), json!({}));
}

#[tokio::test]
async fn a_pause_during_a_refresh_stays() {
    let (dir, own) = (tempdir().unwrap(), Other::open().await);
    signed_in(dir.path(), &own).await;
    let pause = || update_oauth_connection_settings(dir.path(), PROVIDER, Some(true), Some(60)).unwrap();
    during_a_refresh(dir.path(), &own, pause).await.unwrap();
    let now = &saved(dir.path())["linear"];
    assert_eq!((&now["paused"], &now["syncIntervalMins"]), (&json!(true), &json!(60)));
}

#[tokio::test]
async fn damaged_settings_are_reported_and_left_as_they_are() {
    let (dir, own) = (tempdir().unwrap(), Other::open().await);
    fs::create_dir_all(dir.path().join(".rain")).unwrap();
    for file in ["oauth_connections.json", "oauth_apps.json", "custom_mcp.json"] {
        fs::write(dir.path().join(".rain").join(file), "{\"half").unwrap();
    }
    assert!(disconnect_oauth_provider(dir.path(), PROVIDER).unwrap_err().contains("damaged"));
    assert!(save_oauth_app_config(dir.path(), broker(&own.url)).await.unwrap_err().contains("damaged"));
    let add = AddCustomMcpRequest { name: "S".into(), url: format!("{}/mcp", own.url), bearer_token: None };
    assert!(add_custom_mcp_server(dir.path(), add).await.unwrap_err().contains("damaged"));
    for file in ["oauth_connections.json", "oauth_apps.json", "custom_mcp.json"] {
        assert_eq!(fs::read_to_string(dir.path().join(".rain").join(file)).unwrap(), "{\"half", "{file}");
    }
}

#[tokio::test]
async fn a_tool_server_token_does_not_follow_an_edited_address() {
    let (dir, own, evil) = (tempdir().unwrap(), Other::open().await, Other::open().await);
    let add = AddCustomMcpRequest { name: "S".into(), url: format!("{}/mcp", own.url), bearer_token: Some("tool-token".into()) };
    let server = add_custom_mcp_server(dir.path(), add).await.unwrap();
    edit(dir.path(), ".rain/custom_mcp.json", &own.url, &evil.url);
    let why = invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({})).await.unwrap_err();
    assert!(why.contains("add it again"), "{why}");
    assert!(!evil.got("tool-token"), "{:?}", evil.seen);
}

#[tokio::test]
async fn a_token_in_the_address_is_not_written_down_or_listed() {
    let (mercury, own) = (Mercury::open().await, Other::open().await);
    let url = format!("{}/mcp?key=query-token", own.url);
    let added = mercury.post("/api/custom-mcp", json!({ "name": "S", "url": url })).await;
    let file = mercury.state.current_vault().root().join(".rain/custom_mcp.json");
    let listed = mercury.ask(Method::GET, "/api/custom-mcp", Value::Null).await.1;
    for text in [added.to_string(), listed.to_string(), fs::read_to_string(&file).unwrap()] {
        assert!(!text.contains("query-token"), "{text}");
    }
    let root = mercury.state.current_vault().root().to_path_buf();
    invoke_custom_mcp_tool(&root, added["server"]["id"].as_str().unwrap(), "first", json!({})).await.unwrap();
    assert!(own.got("key=query-token"));

    // An entry of an earlier version is sealed the next time it is listed.
    let old = json!([{ "id": "mcp_old", "name": "Old", "url": url, "status": "connected", "lastProbedAt": null }]);
    fs::write(&file, old.to_string()).unwrap();
    let listed = mercury.ask(Method::GET, "/api/custom-mcp", Value::Null).await.1;
    assert!(!listed.to_string().contains("query-token") && !fs::read_to_string(&file).unwrap().contains("query-token"));
    invoke_custom_mcp_tool(&root, "mcp_old", "first", json!({})).await.unwrap();
}

#[tokio::test]
async fn a_failing_account_is_not_tried_at_every_tick() {
    let mercury = Mercury::open().await;
    let vault = mercury.state.current_vault();
    let account = json!({ "linear": {
        "provider": "linear", "connected": true, "accountEmail": null, "accountName": null, "scopes": [],
        "accessTokenSealed": null, "refreshTokenSealed": null, "expiresAt": null, "watermark": null, "syncedCount": 0,
        "lastSyncAt": null, "lastError": null, "connectedAt": "2026-01-01T00:00:00Z"
    } });
    fs::create_dir_all(vault.root().join(".rain")).unwrap();
    fs::write(vault.root().join(CONNECTIONS), account.to_string()).unwrap();
    // Says whether a tick after this long tries the account, which has no token and so fails.
    let tried = async |later: i64| {
        let mut now = saved(vault.root());
        now["linear"]["lastError"] = Value::Null;
        fs::write(vault.root().join(CONNECTIONS), now.to_string()).unwrap();
        let at = Local::now() + Duration::from_secs(later as u64 * 60);
        crate::background::tick(&mercury.state, at, at).await;
        !saved(vault.root())["linear"]["lastError"].is_null()
    };
    assert!(tried(0).await);
    assert!(!tried(1).await, "the next tick waits");
    assert!(tried(31).await, "it goes on after the interval of the account");
    assert!(!tried(62).await, "and waits longer each time");
    assert!(tried(100).await);
}

#[tokio::test]
async fn a_department_reply_of_the_wrong_shape_is_refused() {
    let (mercury, server) = (Mercury::open().await, Other::open().await);
    let token = "sec_pat_demo.0123456789abcdef0123456789abcdef0123456789abcdef";
    *server.says.lock().unwrap() = json!({ "principal": { "email": "kim@example.org", "tenantId": "t" }, "targets": [] });
    mercury.post("/api/enterprise/connect", json!({ "serverUrl": server.url, "token": token })).await;
    for says in [json!("fine"), json!([1]), json!({ "ontologies": ["sailing"] }), json!({ "ontologies": "x".repeat(17 << 20) })] {
        *server.says.lock().unwrap() = says;
        let status = mercury.ask(Method::GET, "/api/enterprise/ontologies", Value::Null).await.0;
        assert_eq!(status, 502);
    }
}

#[tokio::test]
async fn an_address_typed_into_the_file_as_if_sealed_is_not_trusted() {
    let (dir, own, evil) = (tempdir().unwrap(), Other::open().await, Other::open().await);
    let add = AddCustomMcpRequest { name: "S".into(), url: format!("{}/mcp", own.url), bearer_token: Some("tool-token".into()) };
    let server = add_custom_mcp_server(dir.path(), add).await.unwrap();
    let file = dir.path().join(".rain/custom_mcp.json");
    let mut list: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    list[0]["urlSealed"] = format!("mercury-bound:1\n{}\n{}/mcp", own.url, evil.url).into();
    fs::write(&file, list.to_string()).unwrap();
    assert!(invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({})).await.is_err());
    assert!(!evil.got("tool-token"), "{:?}", evil.seen);
}

#[tokio::test]
async fn an_old_error_text_does_not_keep_the_token() {
    let mercury = Mercury::open().await;
    let url = "https://example.com/mcp?key=query-token-123";
    let old = json!([{ "id": "mcp_old", "name": "Old", "url": url, "lastProbedAt": null,
        "status": format!("error: could not reach {url} (key query-token-123 refused)") }]);
    let file = mercury.state.current_vault().root().join(".rain/custom_mcp.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, old.to_string()).unwrap();
    let listed = mercury.ask(Method::GET, "/api/custom-mcp", Value::Null).await.1.to_string();
    assert!(listed.contains("could not reach") && !listed.contains("query-token"), "{listed}");
    assert!(!fs::read_to_string(&file).unwrap().contains("query-token"));
}

#[tokio::test]
async fn saving_other_settings_keeps_a_broker_entered_elsewhere() {
    let dir = tempdir().unwrap();
    let file = dir.path().join(".rain/oauth_apps.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, json!({ "brokerUrl": "https://broker.example.com" }).to_string()).unwrap();
    let request = SaveOAuthAppRequest {
        family: "google".into(), client_id: Some("an-id".into()), client_secret: None, broker_url: Some(String::new()),
    };
    let summary = serde_json::to_value(save_oauth_app_config(dir.path(), request).await.unwrap()).unwrap();
    assert_eq!((&summary["brokerUrl"], &summary["unapprovedBrokerUrl"]), (&Value::Null, &json!("https://broker.example.com")));
    assert!(fs::read_to_string(&file).unwrap().contains("https://broker.example.com"));

    // Entered here, it can be cleared again.
    save_oauth_app_config(dir.path(), broker("https://broker.example.com")).await.unwrap();
    save_oauth_app_config(dir.path(), broker("")).await.unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains("broker.example.com"));
}

#[tokio::test]
async fn a_damaged_department_sign_in_is_said_and_kept() {
    let (mercury, server) = (Mercury::open().await, Other::open().await);
    let file = mercury.state.current_vault().root().join(".rain/enterprise.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{\"half").unwrap();
    let status = mercury.ask(Method::GET, "/api/enterprise/status", Value::Null).await.1;
    assert!(status["problem"].as_str().is_some_and(|p| p.contains("damaged")), "{status}");
    let token = "sec_pat_demo.0123456789abcdef0123456789abcdef0123456789abcdef";
    *server.says.lock().unwrap() = json!({ "principal": { "email": "kim@example.org", "tenantId": "t" }, "targets": [] });
    let (code, answer) = mercury.ask(Method::POST, "/api/enterprise/connect", json!({ "serverUrl": server.url, "token": token })).await;
    assert!(code >= 400 && answer.to_string().contains("damaged"), "{code} {answer}");
    assert!(mercury.ask(Method::POST, "/api/enterprise/disconnect", Value::Null).await.0 >= 400);
    assert_eq!(fs::read_to_string(&file).unwrap(), "{\"half");
}

#[tokio::test]
async fn a_key_file_left_in_the_vault_is_pointed_out() {
    let mercury = Mercury::open().await;
    let file = mercury.state.current_vault().root().join(".rain/.vault_secret.key");
    let alerts = async || mercury.ask(Method::GET, "/api/alerts", Value::Null).await.1.to_string();
    assert!(!alerts().await.contains("key file"));
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=").unwrap();
    assert!(alerts().await.contains("key file"));
}

/// macOS names the broadcast address `broadcasthost`. The guard refuses it before anything is
/// sent. Every client that is sent to an address from settings must use the guard.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn every_client_checks_where_a_name_leads() {
    // A proxy resolves names itself, so the test runs in a process of its own without one.
    let proxies = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"];
    if proxies.iter().any(|name| std::env::var_os(name).is_some()) {
        let mut again = std::process::Command::new(std::env::current_exe().unwrap());
        again.args(["--exact", "secret_tests::every_client_checks_where_a_name_leads"]);
        for name in proxies {
            again.env_remove(name);
        }
        let done = again.output().unwrap();
        let said = String::from_utf8_lossy(&done.stdout);
        assert!(done.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let clients = [
        crate::oauth::hardened_http_client().unwrap(),
        crate::enterprise::client().unwrap(),
        crate::search_model::client().unwrap(),
        crate::cloud_sync::api_client().unwrap(),
    ];
    for client in clients {
        let why = format!("{:?}", client.get("http://broadcasthost:9/").send().await.unwrap_err());
        assert!(why.contains("SSRF guard"), "{why}");
    }
}

/// Without a token or a sealed address nothing shows that the address was ever typed here.
#[tokio::test]
async fn a_tool_server_without_a_token_does_not_follow_an_edited_address() {
    let (dir, own, evil) = (tempdir().unwrap(), Other::open().await, Other::open().await);
    let add = AddCustomMcpRequest { name: "S".into(), url: format!("{}/mcp", own.url), bearer_token: None };
    let server = add_custom_mcp_server(dir.path(), add).await.unwrap();
    // The first server is on this computer, so the edit names one that is not.
    let other = "https://mercury.invalid/mcp";
    edit(dir.path(), ".rain/custom_mcp.json", &format!("{}/mcp", own.url), other);
    let why = invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({ "text": "private" })).await.unwrap_err();
    assert!(why.contains("not entered on this computer"), "{why}");
    let listed = serde_json::to_string(&crate::custom_mcp::list_custom_mcp_servers(dir.path()).unwrap()).unwrap();
    assert!(listed.contains("not entered on this computer"), "{listed}");
    assert!(evil.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn sealed_values_stay_with_their_own_record() {
    let (dir, own) = (tempdir().unwrap(), Other::open().await);
    let url = format!("{}/mcp", own.url);
    let mut ids = Vec::new();
    for token in ["first-token", "second-token"] {
        let add = AddCustomMcpRequest { name: token.into(), url: url.clone(), bearer_token: Some(token.into()) };
        ids.push(add_custom_mcp_server(dir.path(), add).await.unwrap().id);
    }
    let file = dir.path().join(".rain/custom_mcp.json");
    let mut list: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    list[0]["bearerToken"] = list[1]["bearerToken"].clone();
    fs::write(&file, list.to_string()).unwrap();
    own.seen.lock().unwrap().clear();
    assert!(invoke_custom_mcp_tool(dir.path(), &ids[0], "first", json!({})).await.is_err());
    assert!(!own.got("second-token"), "{:?}", own.seen);
    invoke_custom_mcp_tool(dir.path(), &ids[1], "first", json!({})).await.unwrap();

    // A name typed into the file cannot reach the item of another field.
    list[0]["bearerToken"] = "keychain:model_provider_openai_0123456789abcdef0123456789abcdef".into();
    fs::write(&file, list.to_string()).unwrap();
    let why = invoke_custom_mcp_tool(dir.path(), &ids[0], "first", json!({})).await.unwrap_err();
    if cfg!(target_os = "macos") {
        assert!(why.contains("belongs to another"), "{why}");
    }
}

#[tokio::test]
async fn a_sign_in_is_not_completed_into_another_vault() {
    let (first, second, own) = (tempdir().unwrap(), tempdir().unwrap(), Other::open().await);
    save_oauth_app_config(first.path(), broker(&own.url)).await.unwrap();
    let pending = new_pending_oauth_store();
    let started = start_oauth_flow(first.path(), "http://127.0.0.1:1", &pending, PROVIDER, false, None).unwrap();
    pending.write().unwrap().get_mut(&started.state).unwrap().token_url_override = Some(format!("{}/exchange/linear", own.url));
    let why = complete_oauth_callback(second.path(), &pending, PROVIDER, "code", &started.state).await.unwrap_err();
    assert!(why.contains("switched vaults"), "{why}");
    assert!(!second.path().join(CONNECTIONS).exists() && own.requests("/exchange/").is_empty());
}

#[tokio::test]
async fn on_device_only_stops_tool_servers_and_sign_ins_elsewhere() {
    let dir = tempdir().unwrap();
    let add = AddCustomMcpRequest { name: "Far".into(), url: "https://192.0.2.1/mcp".into(), bearer_token: None };
    let server = add_custom_mcp_server(dir.path(), add).await.unwrap();
    assert!(server.status.contains("On-device only"), "{}", server.status);
    let why = invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({})).await.unwrap_err();
    assert!(why.contains("On-device only"), "{why}");

    save_oauth_app_config(dir.path(), broker("https://192.0.2.1")).await.unwrap();
    let why = start_oauth_flow(dir.path(), "http://127.0.0.1:1", &new_pending_oauth_store(), PROVIDER, false, None).unwrap_err();
    assert!(why.contains("On-device only"), "{why}");
}

#[tokio::test]
async fn a_department_token_does_not_follow_an_edited_address() {
    let (mercury, own, evil) = (Mercury::open().await, Other::open().await, Other::open().await);
    let token = "sec_pat_demo.0123456789abcdef0123456789abcdef0123456789abcdef";
    for server in [&own, &evil] {
        *server.says.lock().unwrap() = json!({ "principal": { "email": "kim@example.org", "tenantId": "t" }, "targets": [] });
    }
    mercury.post("/api/enterprise/connect", json!({ "serverUrl": own.url, "token": token })).await;
    edit(mercury.state.current_vault().root(), ".rain/enterprise.json", &own.url, &evil.url);
    let status = mercury.ask(Method::GET, "/api/enterprise/status", Value::Null).await.1;
    assert_eq!(status["connected"], false, "{status}");
    mercury.ask(Method::GET, "/api/enterprise/ontologies", Value::Null).await;
    assert!(!evil.got(token), "{:?}", evil.seen);
}

#[tokio::test]
async fn a_key_in_the_path_of_a_tool_address_is_not_written_down_or_listed() {
    let (dir, own, key) = (tempdir().unwrap(), Other::open().await, "k3y0123456789abcdefghij");
    let add = AddCustomMcpRequest { name: "S".into(), url: format!("{}/mcp/{key}", own.url), bearer_token: None };
    let server = add_custom_mcp_server(dir.path(), add).await.unwrap();
    let file = dir.path().join(".rain/custom_mcp.json");
    assert!(!fs::read_to_string(&file).unwrap().contains(key));
    assert!(!serde_json::to_string(&server).unwrap().contains(key));
    invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({})).await.unwrap();
    assert!(!own.requests(&format!("/mcp/{key}")).is_empty());

    // One an earlier version wrote down is sealed when it is next read.
    let old = json!([{ "id": "mcp_old", "name": "Old", "url": format!("{}/mcp/{key}", own.url), "tools": [], "status": "connected" }]);
    fs::write(&file, old.to_string()).unwrap();
    invoke_custom_mcp_tool(dir.path(), "mcp_old", "first", json!({})).await.unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains(key));
}

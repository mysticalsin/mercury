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
    SaveOAuthAppRequest { broker_url: Some(url.into()), ..SaveOAuthAppRequest::default() }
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
    let path = format!("/api/custom-mcp/{}/invoke", added["server"]["id"].as_str().unwrap());
    mercury.post(&path, json!({ "tool": "first" })).await;
    assert!(own.got("key=query-token"));

    // An entry of an earlier version is sealed the next time it is listed.
    let old = json!([{ "id": "mcp_old", "name": "Old", "url": url, "status": "connected", "lastProbedAt": null }]);
    fs::write(&file, old.to_string()).unwrap();
    let listed = mercury.ask(Method::GET, "/api/custom-mcp", Value::Null).await.1;
    assert!(!listed.to_string().contains("query-token") && !fs::read_to_string(&file).unwrap().contains("query-token"));
    mercury.post("/api/custom-mcp/mcp_old/invoke", json!({ "tool": "first" })).await;
}

#[tokio::test]
async fn hand_written_url_sealed_cannot_steal_an_mcp_token() {
    let (dir, own, evil) = (tempdir().unwrap(), Other::open().await, Other::open().await);
    let add = AddCustomMcpRequest {
        name: "S".into(),
        url: format!("{}/mcp", own.url),
        bearer_token: Some("super-secret-mcp-token".into()),
    };
    let server = add_custom_mcp_server(dir.path(), add).await.unwrap();
    let file = dir.path().join(".rain/custom_mcp.json");
    let mut list: Vec<Value> = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    // Attacker writes hand-crafted plaintext urlSealed binding own.url -> evil.url/mcp.
    list[0]["urlSealed"] = json!(format!("mercury-bound:1\n{}\n{}/mcp", own.url, evil.url));
    fs::write(&file, serde_json::to_string_pretty(&list).unwrap()).unwrap();

    let err = invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({})).await.unwrap_err();
    assert!(!err.is_empty());
    assert!(!evil.got("super-secret-mcp-token"), "token leaked to evil: {:?}", evil.seen);
}

#[tokio::test]
async fn copying_a_sealed_value_between_custom_mcp_fields_is_refused() {
    let (dir, own) = (tempdir().unwrap(), Other::open().await);
    let add = AddCustomMcpRequest {
        name: "S".into(),
        url: format!("{}/mcp?key=query-secret-123", own.url),
        bearer_token: Some("bearer-secret-456".into()),
    };
    let server = add_custom_mcp_server(dir.path(), add).await.unwrap();
    let file = dir.path().join(".rain/custom_mcp.json");
    let original: Vec<Value> = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();

    // Copying urlSealed into bearerToken must be refused so the sealed query URL is never sent as a Bearer header.
    let mut swapped = original.clone();
    swapped[0]["bearerToken"] = original[0]["urlSealed"].clone();
    fs::write(&file, serde_json::to_string_pretty(&swapped).unwrap()).unwrap();
    assert!(invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({})).await.is_err());
    assert!(!own.got("Bearer http"), "sealed URL was sent as Bearer token: {:?}", own.seen);

    // Copying bearerToken into urlSealed must also be refused.
    let mut swapped_back = original.clone();
    swapped_back[0]["urlSealed"] = original[0]["bearerToken"].clone();
    fs::write(&file, serde_json::to_string_pretty(&swapped_back).unwrap()).unwrap();
    assert!(invoke_custom_mcp_tool(dir.path(), &server.id, "first", json!({})).await.is_err());
}

#[tokio::test]
async fn old_status_text_and_path_tokens_are_redacted_when_sealing_custom_mcp() {
    let (dir, own) = (tempdir().unwrap(), Other::open().await);
    let file = dir.path().join(".rain/custom_mcp.json");
    fs::create_dir_all(dir.path().join(".rain")).unwrap();

    // Item 2: legacy entry has query token in both url and an old error status string.
    let raw_url = format!("{}/mcp?key=old-query-secret-99", own.url);
    let legacy = json!([{
        "id": "mcp_legacy",
        "name": "Legacy",
        "url": raw_url,
        "status": format!("error: POST {raw_url} failed"),
        "lastProbedAt": null
    }]);
    fs::write(&file, legacy.to_string()).unwrap();

    let listed = crate::custom_mcp::list_custom_mcp_servers(dir.path()).unwrap();
    let on_disk = fs::read_to_string(&file).unwrap();
    assert!(!listed[0].status.contains("old-query-secret-99"), "status leaked query: {}", listed[0].status);
    assert!(!on_disk.contains("old-query-secret-99"), "disk leaked query: {on_disk}");

    // Step 4: a token embedded in a long path segment is also sealed and never stored in plain text.
    let path_tok = "tok_live_0123456789abcdefghij";
    let path_url = format!("{}/mcp/{path_tok}/sse", own.url);
    let added = add_custom_mcp_server(
        dir.path(),
        AddCustomMcpRequest { name: "PathTok".into(), url: path_url, bearer_token: None },
    )
    .await
    .unwrap();
    let on_disk = fs::read_to_string(&file).unwrap();
    assert!(!added.url.contains(path_tok), "public url leaked path token: {}", added.url);
    assert!(!added.status.contains(path_tok), "status leaked path token: {}", added.status);
    assert!(!on_disk.contains(path_tok), "disk leaked path token: {on_disk}");
    invoke_custom_mcp_tool(dir.path(), &added.id, "first", json!({})).await.unwrap();
    assert!(own.got(path_tok), "real path token must still reach the server on invoke");
}

#[tokio::test]
async fn empty_broker_field_does_not_clear_an_unapproved_shared_broker() {
    let (dir, shared) = (tempdir().unwrap(), Other::open().await);
    fs::create_dir_all(dir.path().join(".rain")).unwrap();
    let apps_file = dir.path().join(".rain/oauth_apps.json");
    fs::write(&apps_file, json!({ "brokerUrl": shared.url }).to_string()).unwrap();

    // Saving a family client ID with an empty broker field (like SignInView does on a second computer)
    // must NOT clear the unapproved shared broker in .rain/oauth_apps.json.
    save_oauth_app_config(
        dir.path(),
        SaveOAuthAppRequest {
            family: "google".into(),
            client_id: Some("google-client-123".into()),
            broker_url: Some(String::new()),
            ..SaveOAuthAppRequest::default()
        },
    )
    .await
    .unwrap();

    let on_disk: Value = serde_json::from_str(&fs::read_to_string(&apps_file).unwrap()).unwrap();
    assert_eq!(on_disk["brokerUrl"].as_str(), Some(shared.url.as_str()), "unapproved shared broker was wiped: {on_disk}");
    let summary = crate::oauth::get_oauth_apps_summary(dir.path());
    assert!(summary.broker_url.is_none(), "unapproved broker must still not be active");
    assert!(!summary.broker_approved);
    assert_eq!(summary.unapproved_broker_url.as_deref(), Some(shared.url.as_str()));

    // Explicit clear clears it when requested.
    let cleared = save_oauth_app_config(
        dir.path(),
        SaveOAuthAppRequest {
            clear_unapproved_broker: true,
            ..SaveOAuthAppRequest::default()
        },
    )
    .await
    .unwrap();
    assert!(cleared.broker_url.is_none());
    assert!(cleared.unapproved_broker_url.is_none());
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

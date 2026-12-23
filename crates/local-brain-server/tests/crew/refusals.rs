//! Every way a request can be turned away before a route sees it.

use std::fs;

use reqwest::Method;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::case::{Case, OWNER, Server, TOKEN, config, refused};

async fn session_with(me: &Server, name: &str, value: &str) -> reqwest::Response {
    me.request(Method::GET, "/api/session").header(name, value).send().await.unwrap()
}

/// The status line of a request written byte for byte.
async fn raw(me: &Server, request: String) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", me.port)).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    reply.lines().next().unwrap().to_string()
}

#[tokio::test]
async fn the_launch_token_is_needed_for_every_path() {
    let case = Case::new();
    fs::create_dir(case.folder().join("ui")).unwrap();
    fs::write(case.folder().join("ui/index.html"), "<title>Mercury</title>").unwrap();
    let me = case.serve_with(config(OWNER), 0, Some(case.folder().join("ui"))).await;
    for path in ["/", "/index.html", "/api/session", "/api/events", "/?k=wrong", "/?k="] {
        let reply = me.http.get(format!("{}{path}", me.base)).send().await.unwrap();
        refused(reply, 401).await;
    }
    for value in ["Bearer wrong", "Bearer ", TOKEN, "Basic x"] {
        let reply = me.http.get(format!("{}/api/session", me.base)).header("authorization", value).send().await;
        refused(reply.unwrap(), 401).await;
    }
    let page = me.try_get("/").await;
    assert_eq!((page.status().as_u16(), page.text().await.unwrap()), (200, "<title>Mercury</title>".into()));
    refused(me.try_get("/api/unknown").await, 404).await;
}

#[tokio::test]
async fn opening_the_address_trades_the_token_for_a_cookie() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let open = |path: &str| me.http.get(format!("{}{path}", me.base));
    let entered = open(&format!("/?k={TOKEN}")).send().await.unwrap();
    assert_eq!(entered.status(), 303);
    assert_eq!(entered.headers()["location"], "/");
    let cookie = entered.headers()["set-cookie"].to_str().unwrap().to_string();
    assert_eq!(cookie, format!("mercury_{}={TOKEN}; HttpOnly; SameSite=Strict; Path=/", me.port));
    let pair = cookie.split(';').next().unwrap().to_string();
    let known = open("/api/session").header("cookie", format!("theme=dark; {pair}")).send().await.unwrap();
    assert_eq!(known.status(), 200);
    // The cookie of another local server, or the right name with another value, opens nothing.
    for cookie in [format!("mercury_1={TOKEN}"), format!("mercury_{}=wrong", me.port)] {
        refused(open("/api/session").header("cookie", cookie).send().await.unwrap(), 401).await;
    }
    // The token in an address works nowhere else and does not excuse a foreign origin.
    refused(open(&format!("/api/session?k={TOKEN}")).send().await.unwrap(), 401).await;
    let foreign = open(&format!("/?k={TOKEN}")).header("origin", "https://other.invalid").send().await.unwrap();
    assert!(!foreign.headers().contains_key("set-cookie"));
    refused(foreign, 403).await;
}

#[tokio::test]
async fn only_this_computers_own_window_is_served() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let host = format!("127.0.0.1:{}", me.port);
    for bad in ["other.invalid", "localhost.other.invalid", "127.0.0.1.other.invalid", "127.0.0.1:1:2", "[::1]:80"] {
        assert_eq!(refused(session_with(&me, "host", bad).await, 403).await, "Use the local app window.");
    }
    for bad in ["https://other.invalid", "null", "http://127.0.0.1:1", "http://localhost", &format!("https://{host}")] {
        refused(session_with(&me, "origin", bad).await, 403).await;
    }
    for bad in ["cross-site", "same-site"] {
        refused(session_with(&me, "sec-fetch-site", bad).await, 403).await;
    }
    for (name, value) in [("host", "localhost"), ("origin", &format!("http://{host}")), ("sec-fetch-site", "same-origin")]
    {
        assert_eq!(session_with(&me, name, value).await.status(), 200, "{name}");
    }
    let lines = format!("GET /api/session HTTP/1.0\r\nauthorization: Bearer {TOKEN}\r\n\r\n");
    assert!(raw(&me, lines).await.contains("403"), "a request without a Host");
}

#[tokio::test]
async fn an_old_window_cannot_continue_as_a_new_account_or_session() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let session = me.get("/api/session").await;
    let instance = session["user"]["instance"].as_str().unwrap();
    assert_eq!(session_with(&me, "x-account-instance", instance).await.status(), 200);
    assert_eq!(session_with(&me, "x-session-epoch", "0").await.status(), 200);
    let message = refused(session_with(&me, "x-account-instance", "another").await, 410).await;
    assert_eq!(message, "The local account changed. This session has ended.");
    let ended = session_with(&me, "x-session-epoch", "7").await;
    assert_eq!(ended.headers()["x-session-ended"], "signed-out");
    assert_eq!(refused(ended, 410).await, "This session has ended.");
}

#[tokio::test]
async fn writes_need_the_app_header_and_a_known_size() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let bare = me.http.post(format!("{}/api/workspaces", me.base)).bearer_auth(TOKEN).json(&json!({"name": "No"}));
    assert_eq!(refused(bare.send().await.unwrap(), 403).await, "Open the app to make changes.");

    let head = format!("host: 127.0.0.1\r\nauthorization: Bearer {TOKEN}\r\nx-mercury: local\r\nconnection: close\r\n");
    let post = |path: &str, rest: &str| raw(&me, format!("POST {path} HTTP/1.1\r\n{head}{rest}\r\n\r\n"));
    let chunked = "transfer-encoding: chunked\r\n\r\n2\r\n{}\r\n0";
    for (path, rest) in [
        ("/api/workspaces", ""),
        ("/api/workspaces", "content-length: 2000001"),
        ("/api/w/x/action/upload.other", "content-length: 2000001"),
        ("/api/w/x/upload", "content-length: 102000001"),
        ("/api/workspaces", chunked),
    ] {
        let status = post(path, rest).await;
        assert!(status.contains("413"), "{path} {rest}: {status}");
    }
    let large = "x".repeat(1_990_000);
    let reply = me.try_post("/api/workspaces", json!({"name": large})).await;
    assert_eq!(refused(reply, 422).await, "Check the required fields and try again.");
    assert_eq!(me.get("/api/session").await["workspaces"], json!([]));
}

#[tokio::test]
async fn every_answer_carries_the_browser_rules() {
    let case = Case::new();
    let me = case.serve(OWNER).await;
    let refusal = me.http.get(format!("{}/", me.base)).send().await.unwrap();
    for reply in [me.try_get("/api/session").await, me.try_get("/missing").await, refusal] {
        let headers = reply.headers();
        assert_eq!(headers["cache-control"], "no-store");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["x-frame-options"], "DENY");
        assert_eq!(headers["referrer-policy"], "no-referrer");
        assert_eq!(headers["cross-origin-resource-policy"], "same-origin");
        let policy = "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; \
                      style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' ipc: http://ipc.localhost; \
                      object-src 'none'; base-uri 'none'; \
                      frame-ancestors 'none'; form-action 'self'";
        assert_eq!(headers["content-security-policy"], policy);
        assert!(!headers.contains_key("access-control-allow-origin"));
    }
}

#[tokio::test]
async fn a_path_or_method_that_does_not_exist_is_refused_like_everything_else() {
    let case = Case::new();
    fs::create_dir(case.folder().join("ui")).unwrap();
    let with_ui = case.serve_with(config(OWNER), 0, Some(case.folder().join("ui"))).await;
    let me = case.serve(OWNER).await;
    for server in [&me, &with_ui] {
        for (method, path) in [
            (Method::DELETE, "/api/session"), (Method::PUT, "/api/w/x/action/agent.hire"),
            (Method::GET, "/api/workspaces"), (Method::POST, "/api/events"),
        ] {
            let reply = server.request(method, path).json(&json!({})).send().await.unwrap();
            assert_eq!(refused(reply, 405).await, "Method Not Allowed", "{path}");
        }
        for path in ["/api/unknown", "/missing.js", "/api/w/%ff", "/api/w/x/item/%fe%00", "/%ff"] {
            assert_eq!(refused(server.try_get(path).await, 404).await, "Not Found", "{path}");
        }
        assert_eq!(refused(server.try_post("/missing", json!({})).await, 404).await, "Not Found");
    }
}

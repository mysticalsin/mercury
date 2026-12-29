//! The host name, the table, the origin and the pages.

use reqwest::Method;
use serde_json::{Value, json};

use crate::case::{Case, MEMBER, OWNER, PASSWORD, Start, code, refused};

#[tokio::test]
async fn nothing_is_answered_without_a_sign_in() {
    let case = Case::new().await;
    let stranger = case.browser();
    for path in ["/api/session", "/api/events", "/api/search?q=a"] {
        assert_eq!(refused(stranger.try_get(path).await, 401).await["signIn"], true, "{path}");
    }
    let body = refused(stranger.try_post("/api/workspaces", json!({"name": "Mine"})).await, 401).await;
    assert_eq!(body["signIn"], true);
    // A key that was never given out is no better.
    let forged = stranger.request(Method::GET, "/api/session").bearer_auth("abc.def").send().await.unwrap();
    refused(forged, 401).await;

    let server = stranger.get("/api/server").await;
    assert_eq!((&server["owned"], &server["features"]), (&json!(false), &json!([])));
    // What the Mac app asks before it connects: which handshake this server speaks.
    assert_eq!(server["connect"], json!(local_brain_server::company_link::CONNECT));
    assert_eq!(server.as_object().unwrap().len(), 5);
    let link = case.door.owner_link().unwrap().unwrap();
    assert!(link.starts_with(&format!("{}/join#", case.public)), "{link}");
    assert_eq!(stranger.post("/api/door/link", json!({"code": code(&link)})).await, json!({"for": "owner"}));
    let owner = case.owner().await;
    assert_eq!(stranger.get("/api/server").await["owned"], true);
    assert_eq!(case.door.owner_link().unwrap(), None);

    let session = owner.get("/api/session").await;
    assert_eq!(session["user"]["address"], OWNER);
    assert_eq!(session["server"]["owner"], true);
    assert_eq!(session["server"]["name"], owner.host.as_str());
    assert_eq!(session["capabilities"]["desk"], false);
    assert_eq!(session["local"]["port"], Value::Null);
    assert_eq!(session["local"]["id"], session["local"]["epoch"]);
}

#[tokio::test]
async fn only_paths_of_the_table_exist_and_only_for_whom_it_says() {
    let case = Case::new().await;
    let (owner, member, _) = case.two().await;
    // Not in the table, or never: nothing is there, also for the owner.
    for path in ["/api/overview", "/api/computer", "/api/hover", "/api/nothing"] {
        let response = owner.try_get(path).await;
        assert_eq!(response.status(), 404, "{path}");
    }
    refused(owner.try_get("/api/computer").await, 404).await;
    // AI tools post here with a key of their own. There is no stream to open, whoever asks.
    assert_eq!(owner.try_get("/mcp").await.status(), 405);
    refused(member.try_get("/api/model-setup").await, 403).await;
    // It gets through to the inner route, which has no models to offer here.
    let through = refused(owner.try_get("/api/model-setup").await, 422).await;
    assert_eq!(through["detail"], "No models in this test.");
    // A write of a row that says `fresh`, ten minutes after signing in.
    case.let_pass(11 * 60_000);
    let body = refused(owner.try_post("/api/orbs", json!({})).await, 403).await;
    assert!(body["proof"].is_string(), "{body}");
    assert_eq!(owner.try_get("/api/orbs").await.status(), 200);
}

#[tokio::test]
async fn a_dangerous_step_asks_for_the_password_again() {
    let case = Case::new().await;
    let (owner, member, workspace) = case.two().await;
    case.let_pass(11 * 60_000);
    let invite = format!("/api/w/{workspace}/action/people.invite");
    let newcomer = json!({"address": "new@example.invalid"});
    let body = refused(owner.try_post(&invite, newcomer.clone()).await, 403).await;
    assert!(body["proof"].is_string(), "{body}");
    // The same words as the Mac's prompt, also for a download.
    let export = refused(owner.try_get(&format!("/api/w/{workspace}/export")).await, 403).await;
    assert_eq!(export["proof"], "export your data");
    refused(owner.try_post("/api/door/device-code", json!({})).await, 403).await;
    refused(member.try_post("/api/door/confirm", json!({"password": "not the password"})).await, 401).await;
    assert_eq!(owner.post("/api/door/confirm", json!({"password": PASSWORD})).await, json!({}));
    owner.post(&invite, newcomer).await;
    let made = owner.post("/api/door/device-code", json!({})).await;
    assert!(made["code"].as_str().unwrap().len() == 9 && made["until"].is_i64(), "{made}");

    // A program uses the code once and gets a key instead of a cookie.
    let mut program = case.browser();
    let body = json!({"code": made["code"], "device": "Mac", "program": true});
    let response = program.try_post("/api/door/device", body.clone()).await;
    assert!(response.headers().get("set-cookie").is_none());
    let signed = program.keep(response).await;
    assert_eq!(signed["person"]["address"], OWNER);
    refused(program.try_post("/api/door/device", body).await, 404).await;
    // It names no page, so it needs no origin.
    let token = signed["token"].as_str().unwrap();
    let write = program.bare(Method::POST, "/api/workspaces").header("x-mercury", "local").bearer_auth(token);
    assert_eq!(write.json(&json!({"name": "From the Mac"})).send().await.unwrap().status(), 200);
}

#[tokio::test]
async fn another_host_or_page_gets_nothing_but_the_pages() {
    let case = Case::new().await;
    let owner = case.owner().await;
    let health = owner.bare(Method::GET, "/healthz").header("host", "elsewhere.invalid");
    let health = owner_without_host(health).await;
    assert_eq!(health, (200, "ok".to_string()));

    let mut wrong = owner.clone();
    wrong.host = "elsewhere.invalid".into();
    for path in ["/api/session", "/api/server", "/", "/join"] {
        refused(wrong.try_get(path).await, 403).await;
    }

    let make = || owner.bare(Method::POST, "/api/workspaces").json(&json!({"name": "Mine"}));
    let send = |request: reqwest::RequestBuilder| async { request.send().await.unwrap() };
    let foreign = make().header("x-mercury", "local").header("origin", "https://evil.invalid");
    refused(send(foreign).await, 403).await;
    refused(send(make().header("x-mercury", "local")).await, 403).await;
    refused(send(make().header("origin", &owner.origin)).await, 403).await;
    for site in ["cross-site", "same-site"] {
        let asked = owner.request(Method::GET, "/api/session").header("sec-fetch-site", site);
        refused(send(asked).await, 403).await;
    }

    // A link in a mail opens a page, without the cookie, which stays with its own site.
    let stranger = case.browser();
    for (path, page) in [("/join", "join.html"), ("/sign-in", "sign-in.html"), ("/?note=abc", "index.html")] {
        let opened = stranger.bare(Method::GET, path).header("sec-fetch-site", "cross-site");
        let response = send(opened).await;
        assert_eq!(response.status(), 200, "{path}");
        assert_eq!(response.headers()["x-frame-options"], "DENY");
        assert_eq!(response.headers()["cross-origin-opener-policy"], "same-origin");
        assert!(response.text().await.unwrap().contains(page), "{path}");
    }
    // The page then asks the server itself, and there the cookie is.
    let landed = owner.request(Method::GET, "/api/session").header("sec-fetch-site", "same-origin");
    assert_eq!(send(landed).await.status(), 200);
}

/// A phone asks for these before anybody is signed in, to put Mercury on its home screen.
#[tokio::test]
async fn what_a_home_screen_needs_is_given_without_a_sign_in() {
    let case = Case::new().await;
    let ui = case.data().parent().unwrap().join("ui");
    let files: [(&str, &[u8], &str); 4] = [
        ("mercury.webmanifest", include_bytes!("../../../../apps/desktop/public/mercury.webmanifest"), "application/manifest+json"),
        ("icon-180.png", include_bytes!("../../../../apps/desktop/public/icon-180.png"), "image/png"),
        ("icon-192.png", include_bytes!("../../../../apps/desktop/public/icon-192.png"), "image/png"),
        ("icon-512.png", include_bytes!("../../../../apps/desktop/public/icon-512.png"), "image/png"),
    ];
    let stranger = case.browser();
    for (name, bytes, kind) in files {
        std::fs::write(ui.join(name), bytes).unwrap();
        let response = stranger.bare(Method::GET, &format!("/{name}")).send().await.unwrap();
        assert_eq!(response.status(), 200, "{name}");
        assert_eq!(response.headers()["content-type"], kind, "{name}");
        assert_eq!(response.bytes().await.unwrap(), bytes, "{name}");
    }
}

/// A request whose `Host` was set twice keeps the first, so this one is built from nothing.
async fn owner_without_host(request: reqwest::RequestBuilder) -> (u16, String) {
    let response = request.send().await.unwrap();
    (response.status().as_u16(), response.text().await.unwrap())
}

#[tokio::test]
async fn on_https_the_cookie_is_bound_to_the_host() {
    let case = Case::with(Start { https: true, ..Start::default() }).await;
    let link = case.door.owner_link().unwrap().unwrap();
    let browser = case.browser();
    let body = json!({"code": code(&link), "address": OWNER, "name": "Robin", "password": PASSWORD, "device": "Laptop"});
    let response = browser.try_post("/api/door/join", body).await;
    assert_eq!(response.headers()["strict-transport-security"], "max-age=31536000");
    let cookie = response.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(cookie.starts_with("__Host-mercury="), "{cookie}");
    for part in ["; Secure", "; HttpOnly", "; SameSite=Strict", "; Path=/"] {
        assert!(cookie.contains(part), "{cookie}");
    }
}

#[tokio::test]
async fn one_visitor_guessing_does_not_slow_another_behind_the_same_proxy() {
    for configured in [true, false] {
        let case = Case::with(Start { visitor_header: configured, ..Start::default() }).await;
        let (_owner, _member, _) = case.two().await;
        let stranger = case.browser();
        let tries = |visitor: &str, password: &str| {
            let body = json!({"address": MEMBER, "password": password, "device": "x"});
            let request = stranger.request(Method::POST, "/api/door/sign-in").header("x-forwarded-for", visitor);
            request.json(&body).send()
        };
        for _ in 0..8 {
            tries("198.51.100.1", "not the password").await.unwrap();
        }
        assert_eq!(tries("198.51.100.1", "not the password").await.unwrap().status(), 429);
        // What stands before the proxy's own entry, the visitor wrote.
        let other = tries("198.51.100.1, 198.51.100.2", PASSWORD).await.unwrap();
        assert_eq!(other.status(), if configured { 200 } else { 429 }, "configured: {configured}");
    }
}

/// A home or a rented machine gets a whole IPv6 network, so its addresses are one visitor.
#[tokio::test]
async fn the_addresses_of_one_network_wait_together() {
    let case = Case::with(Start { visitor_header: true, ..Start::default() }).await;
    let _people = case.two().await;
    let stranger = case.browser();
    let tries = async |visitor: String, password: &str| {
        let body = json!({"address": MEMBER, "password": password, "device": "x"});
        let request = stranger.request(Method::POST, "/api/door/sign-in").header("x-forwarded-for", visitor);
        request.json(&body).send().await.unwrap().status()
    };
    for n in 0..8 {
        tries(format!("2001:db8:1:2::{n}"), "not the password").await;
    }
    assert_eq!(tries("2001:db8:1:2:aaaa::9".into(), "not the password").await, 429);
    assert_eq!(tries("2001:db8:1:3::1".into(), PASSWORD).await, 200);
    for _ in 0..8 {
        tries("::ffff:198.51.100.7".into(), "not the password").await;
    }
    assert_eq!(tries("198.51.100.7".into(), "not the password").await, 429);
}

/// The program serves plain HTTP, so on https every visitor arrives from the proxy's address. With
/// no header that names the visitor, that address must not count as one visitor.
#[tokio::test]
async fn a_stranger_guessing_through_an_unnamed_proxy_does_not_block_everybody() {
    let case = Case::with(Start { https: true, ..Start::default() }).await;
    let _owner = case.owner().await;
    let stranger = case.browser();
    for n in 0..20 {
        let body = json!({"address": format!("made{n}@example.invalid"), "password": PASSWORD, "device": "x"});
        stranger.try_post("/api/door/sign-in", body).await;
    }
    let body = json!({"address": OWNER, "password": PASSWORD, "device": "Laptop"});
    assert_eq!(case.browser().try_post("/api/door/sign-in", body).await.status(), 200);
}

/// The table that ships, so that two of its paths that can't stand together are seen here.
#[tokio::test]
async fn the_real_table_can_be_registered() {
    let dir = tempfile::tempdir().unwrap();
    let options = local_brain_server::door::Options {
        providers: Some(local_brain_server::crew::models::Providers::new(|| Err("none".into()))),
        ..Default::default()
    };
    let door = local_brain_server::door::Door::start(dir.path(), "http://localhost:47300", 47300, options).unwrap();
    let _ = door.router();
    // Nothing else has to remember it: an open server runs no programs and opens no folders.
    assert!(guard::policy::on_server());
    door.close().await;
}

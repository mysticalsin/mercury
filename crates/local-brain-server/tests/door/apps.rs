//! Connected apps on a server: each person's own, signed in from their own browser, and kept up to
//! date with every window closed. The vendor is a small server of the test's own.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use app_directory::http::Limits;
use app_directory::{Catalog, Settings};
use axum::Router;
use axum::http::Uri;
use crew_core::apps::Hub;
use reqwest::Method;
use serde_json::{Value, json};

use crate::case::{Browser, Case, MEMBER, Start, refused};
use crate::vendor::{Era, KEY, Vendor};

struct Server {
    case: Case,
    vendor: Vendor,
    owner: Browser,
    member: Browser,
    _folder: tempfile::TempDir,
}

fn hub(folder: &tempfile::TempDir, catalog: Catalog) -> Arc<Hub> {
    let mut settings = Settings::new(folder.path(), || false);
    settings.catalog = catalog;
    settings.limits = Limits::new(20, 200_000);
    Hub::open(settings).unwrap()
}

async fn server() -> Server {
    let vendor = Vendor::start(Era::Modern).await;
    guard::policy::stand_in_for_test(&vendor.base);
    let folder = tempfile::tempdir().unwrap();
    let apps = Some(hub(&folder, vendor.catalog()));
    let case = Case::with(Start { apps, real_rules: true, ..Start::default() }).await;
    let (owner, member, _) = case.two().await;
    Server { case, vendor, owner, member, _folder: folder }
}

/// A sign-in as the person's browser has it after pressing Connect.
struct Began {
    /// The cookie of this one attempt.
    cookie: String,
    /// Where the vendor sends the browser back to: path and query.
    back: String,
}

impl Server {
    async fn began(&self, person: &Browser, path: &str, body: Value) -> Began {
        let response = person.try_post(path, body).await;
        let status = response.status();
        let cookie = response.headers().get("set-cookie").map(|v| v.to_str().unwrap().to_string());
        let answer: Value = response.json().await.unwrap();
        assert!(status.is_success(), "{answer}");
        let cookie = cookie.expect("a cookie for this attempt");
        for part in ["SameSite=Lax", "Max-Age=600", "HttpOnly"] {
            assert!(cookie.contains(part), "{cookie}");
        }
        let page = answer["signIn"]["url"].as_str().unwrap_or_else(|| panic!("{answer}"));
        // The vendor's own page, which sends the browser back.
        let browser = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let sent = browser.get(page).send().await.unwrap();
        let next = sent.headers()["location"].to_str().unwrap().to_string();
        let back = next.strip_prefix(&self.case.public).unwrap_or_else(|| panic!("{next}")).to_string();
        assert!(back.starts_with("/api/oauth/return?"), "{back}");
        Began { cookie: cookie.split(';').next().unwrap().to_string(), back }
    }

    async fn connect(&self, person: &Browser) -> Began {
        self.began(person, "/api/connections", json!({"app": "Acme Desk", "method": "mcp", "values": {}})).await
    }

    /// As a browser comes back from another site: the attempt's cookie is sent, the session's is not.
    async fn come_back(&self, back: &str, cookie: Option<&str>) -> (u16, String) {
        let mut nobody = self.case.browser();
        nobody.cookie = cookie.map(String::from);
        let request = nobody.bare(Method::GET, back).header("sec-fetch-site", "cross-site");
        let response = request.send().await.unwrap();
        (response.status().as_u16(), response.text().await.unwrap())
    }
}

fn privacy(company: &std::path::Path, mode: &str) {
    use workspace_core::privacy::{PrivacySettings, load_privacy_settings, remember_cloud_yes, save_privacy_settings};
    let settings = PrivacySettings { model_mode: mode.into(), ..load_privacy_settings(company) };
    save_privacy_settings(company, settings).unwrap();
    remember_cloud_yes(company, mode == "cloud_enabled").unwrap();
}

async fn connections(person: &Browser) -> Vec<Value> {
    person.get("/api/connections").await["connections"].as_array().unwrap().clone()
}

#[tokio::test]
async fn one_person_never_sees_the_others_connection() {
    let s = server().await;
    let body = json!({"app": "Acme Desk", "method": "key", "values": {"token": KEY}});
    let made = s.member.post("/api/connections", body).await;
    let id = made["connection"]["id"].as_str().unwrap().to_string();
    assert_eq!(connections(&s.member).await.len(), 1);
    assert!(connections(&s.owner).await.is_empty());
    refused(s.owner.try_get(&format!("/api/connections/{id}")).await, 404).await;
    let path = format!("/api/connections/{id}/disconnect");
    refused(s.owner.try_post(&path, json!({})).await, 404).await;
    assert_eq!(connections(&s.member).await.len(), 1);
}

#[tokio::test]
async fn a_sign_in_comes_back_to_one_address_and_is_taken_once() {
    let s = server().await;
    let began = s.connect(&s.member).await;
    let registered = s.vendor.mock().registered[0].clone();
    assert_eq!(registered["redirect_uris"], json!([format!("{}/api/oauth/return", s.case.public)]));

    let (status, page) = s.come_back(&began.back, Some(&began.cookie)).await;
    assert_eq!(status, 200, "{page}");
    assert!(page.contains("Acme Desk is connected"), "{page}");
    assert_eq!(connections(&s.member).await.len(), 1);
    assert!(connections(&s.owner).await.is_empty());

    let (status, _) = s.come_back(&began.back, Some(&began.cookie)).await;
    assert_eq!(status, 404);
    assert_eq!(connections(&s.member).await.len(), 1);
}

#[tokio::test]
async fn an_answer_from_the_wrong_browser_late_or_from_another_issuer_stores_nothing() {
    let s = server().await;
    let (member, owner) = (s.member.clone(), s.owner.clone());
    let neither = async || {
        assert!(connections(&member).await.is_empty());
        assert!(connections(&owner).await.is_empty());
    };

    // Started by one person, finished in the browser of another: with their session, with a sign-in
    // of their own under way, or with nothing at all.
    let began = s.connect(&s.member).await;
    let theirs = s.connect(&s.owner).await;
    for cookie in [None, s.owner.cookie.as_deref(), Some(theirs.cookie.as_str()), s.member.cookie.as_deref()] {
        let (status, page) = s.come_back(&began.back, cookie).await;
        assert_eq!(status, 404, "{cookie:?} {page}");
    }
    neither().await;

    // Late.
    s.case.let_pass(11 * 60_000);
    assert_eq!(s.come_back(&began.back, Some(&began.cookie)).await.0, 404);
    neither().await;

    // The answer names another sign-in service than the one that was asked.
    s.vendor.mock().sends_issuer = Some("https://evil.example".into());
    let began = s.connect(&s.member).await;
    assert_eq!(s.come_back(&began.back, Some(&began.cookie)).await.0, 400);
    neither().await;
}

#[tokio::test]
async fn a_member_uses_the_companys_app_registration_in_their_own_browser() {
    let s = server().await;
    // On-device only is the company's to switch off. Nothing below goes to the vendor.
    let company = s.case.data().join("company");
    refused(s.member.try_post("/api/oauth/github/start", json!({})).await, 400).await;
    privacy(&company, "cloud_enabled");
    let app = json!({"family": "github", "clientId": "the-companys-client"});
    s.owner.post("/api/oauth/apps", app).await;
    refused(s.member.try_post("/api/oauth/apps", json!({"family": "github", "clientId": "mine"})).await, 403).await;

    let response = s.member.try_post("/api/oauth/github/start", json!({})).await;
    let cookie = response.headers().get("set-cookie").map(|v| v.to_str().unwrap().to_string());
    let started: Value = response.json().await.unwrap();
    let page = url::Url::parse(started["authorizeUrl"].as_str().unwrap_or_else(|| panic!("{started}"))).unwrap();
    let of = |name: &str| page.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).unwrap_or_default();
    assert_eq!(of("client_id"), "the-companys-client");
    assert_eq!(of("redirect_uri"), format!("{}/api/oauth/return", s.case.public));
    let cookie = cookie.expect("a cookie for this attempt");
    let cookie = cookie.split(';').next().unwrap();

    // The person pressed "no" at the vendor. Only their own browser hears of it.
    let back = format!("/api/oauth/return?error=access_denied&state={}", of("state"));
    assert!(s.come_back(&back, None).await.1.contains("Nothing was connected"));
    let (status, page) = s.come_back(&back, Some(cookie)).await;
    assert_eq!(status, 400);
    assert!(page.contains("did not allow the sign-in"), "{page}");
}

#[tokio::test]
async fn what_only_a_mac_can_connect_says_so() {
    let s = server().await;
    let catalog = s.member.get("/api/apps").await;
    let methods = catalog["apps"][0]["methods"].as_array().unwrap();
    let fixed = methods.iter().find(|m| m["id"] == "fixed").unwrap();
    assert_eq!(fixed["signIn"], "mac_only", "{fixed}");
    assert!(fixed["needs"].as_str().unwrap().starts_with("On a Mac only"), "{fixed}");
    let body = json!({"app": "Acme Desk", "method": "fixed", "values": {"client_id": "a", "client_secret": "b"}});
    let response = s.member.try_post("/api/connections", body).await;
    assert!(response.status().is_client_error());
    assert!(response.text().await.unwrap().contains("on a Mac"));
    assert!(connections(&s.member).await.is_empty());
}

#[tokio::test]
async fn a_server_runs_no_tool_programs_and_contacts_no_unnamed_address_inside() {
    let s = server().await;
    for person in [&s.owner, &s.member] {
        let program = json!({"name": "Files", "program": "/bin/cat", "args": []});
        // The door does not even have the address.
        refused(person.try_post("/api/connections/program", program).await, 404).await;
        for url in ["http://10.9.8.7/mcp", "http://127.0.0.1:9/mcp"] {
            let response = person.try_post("/api/connections/server", json!({"name": "Inside", "url": url})).await;
            assert!(response.status().is_client_error(), "{url}");
        }
        assert!(connections(person).await.is_empty());
    }
}

#[tokio::test]
async fn the_address_named_for_the_model_is_closed_to_everything_a_member_types() {
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    let model = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let named = format!("http://{}", model.local_addr().unwrap());
    let router = Router::new().fallback(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        async { axum::Json(json!({"name": "Ana"})) }
    });
    tokio::spawn(async move { axum::serve(model, router).await.unwrap() });
    // As a server is started with `--inside`.
    guard::policy::allow_inside(&named).unwrap();
    let catalog = serde_json::from_value(json!({"apps": [{"name": "Gmail", "category": "Email", "methods": [
        {"id": "key", "label": "key", "kind": "api", "url": named, "docs": "https://example.com/docs",
         "auth": {"type": "key", "headers": {"X-Key": "{token}"}}, "fields": [{"id": "token", "label": "key", "kind": "secret"}],
         "probe": {"path": "/me", "account": "/name"}}]}]}))
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let case = Case::with(Start { apps: Some(hub(&folder, catalog)), real_rules: true, ..Start::default() }).await;
    let (_, member, studio) = case.two().await;

    let key = json!({"app": "Gmail", "method": "key", "values": {"token": "test-key"}});
    let server = json!({"name": "Inside", "url": format!("{named}/mcp")});
    let agent = json!({"url": format!("{named}/card.json"), "allow": true});
    for (path, body) in [("/api/connections".to_string(), key), ("/api/connections/server".to_string(), server),
        (format!("/api/w/{studio}/outside-look"), agent)]
    {
        let response = member.try_post(&path, body).await;
        let status = response.status();
        assert!(status.is_client_error(), "{path}: {status} {}", response.text().await.unwrap());
    }
    assert_eq!(asked.load(Ordering::SeqCst), 0, "the address was asked");
}

#[tokio::test]
async fn an_earlier_tool_server_that_wants_a_sign_in_can_be_finished_after_moving_it() {
    let s = server().await;
    s.vendor.mock().open = true;
    let address = format!("{}/mcp", s.vendor.base);
    let old = s.owner.post("/api/custom-mcp", json!({"name": "Desk", "url": address})).await;
    let old = old["server"]["id"].as_str().unwrap().to_string();
    s.vendor.mock().open = false;
    let began = s.began(&s.owner, &format!("/api/custom-mcp/{old}/move"), json!({})).await;
    let (status, page) = s.come_back(&began.back, Some(&began.cookie)).await;
    assert_eq!(status, 200, "{page}");
    assert_eq!(connections(&s.owner).await.len(), 1);
}

/// A mail service that has one question for whoever asks.
async fn post(read: Arc<AtomicUsize>) -> String {
    let answer = move |uri: Uri| {
        let read = read.clone();
        async move {
            let at = chrono::Utc::now().timestamp_millis() - 3_600_000;
            let headers = json!([{"name": "From", "value": "Ann <ann@client.example>"}, {"name": "To", "value": MEMBER},
                {"name": "Subject", "value": "Can you send the plan?"}, {"name": "Message-ID", "value": "<a1@x>"}]);
            axum::Json(match uri.path() {
                "/me" => json!({"name": MEMBER}),
                "/gmail/v1/users/me/messages" => {
                    read.fetch_add(1, Ordering::SeqCst);
                    json!({"messages": [{"id": "a1", "threadId": "a1"}]})
                }
                _ => json!({"messages": [{"id": "a1", "labelIds": ["INBOX"], "snippet": "Hello",
                    "internalDate": at.to_string(), "payload": {"headers": headers}}]}),
            })
        }
    };
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", tcp.local_addr().unwrap());
    let router = Router::new().fallback(answer);
    tokio::spawn(async move { axum::serve(tcp, router).await.unwrap() });
    base
}

#[tokio::test]
async fn with_every_window_closed_something_new_is_found_and_shown() {
    let read = Arc::new(AtomicUsize::new(0));
    let base = post(read.clone()).await;
    guard::policy::stand_in_for_test(&base);
    let catalog = serde_json::from_value(json!({"apps": [{"name": "Gmail", "category": "Email", "methods": [
        {"id": "key", "label": "key", "kind": "api", "url": base, "docs": "https://example.com/docs",
         "auth": {"type": "key", "headers": {"X-Key": "{token}"}}, "fields": [{"id": "token", "label": "key", "kind": "secret"}],
         "probe": {"path": "/me", "account": "/name"}}]}]}))
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let case = Case::with(Start { apps: Some(hub(&folder, catalog)), real_rules: true, ..Start::default() }).await;
    let (owner, member, studio) = case.two().await;
    let body = json!({"app": "Gmail", "method": "key", "values": {"token": "test-key"}});
    let account = member.post("/api/connections", body).await["connection"]["id"].clone();
    member.act(&studio, "inbox.watch", json!({"account": account, "on": true})).await;

    // Nobody asks the server anything until it has read on its own.
    for _ in 0..200 {
        if read.load(Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(read.load(Ordering::SeqCst) > 0, "nothing was read");
    let mut shown = Value::Null;
    for _ in 0..100 {
        shown = member.get(&format!("/api/w/{studio}")).await;
        if shown.to_string().contains("Can you send the plan?") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(shown.to_string().contains("Can you send the plan?"));
    assert!(!owner.get(&format!("/api/w/{studio}")).await.to_string().contains("Can you send the plan?"));
}

#[tokio::test]
async fn copies_run_on_the_servers_clock_under_the_companys_privacy() {
    let s = server().await;
    let company = s.case.data().join("company");
    privacy(&company, "on_device_only");
    // The member's notes are made the first time they are asked for.
    s.member.get("/api/oauth/providers").await;
    let notes = s.case.data().join("people").join(s.case.account(MEMBER)).join("notes/.rain");
    assert!(notes.parent().unwrap().is_dir());
    std::fs::create_dir_all(&notes).unwrap();
    let seeded = json!({"github": {"provider": "github", "connected": true, "scopes": [], "syncedCount": 0,
        "connectedAt": chrono::Utc::now().to_rfc3339(), "accountEmail": null, "accountName": "sam",
        "accessTokenSealed": null, "refreshTokenSealed": null, "expiresAt": null, "watermark": null,
        "lastSyncAt": null, "lastError": null}});
    std::fs::write(notes.join("oauth_connections.json"), seeded.to_string()).unwrap();

    // No request of any browser starts this.
    let recorded = || std::fs::read_to_string(notes.join("oauth_connections.json")).unwrap();
    for _ in 0..100 {
        if recorded().contains("On-device only") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(recorded().contains("On-device only"), "{}", recorded());
    let other = s.case.account(crate::case::OWNER);
    assert!(!s.case.data().join("people").join(other).join("notes/.rain/oauth_connections.json").exists());
}

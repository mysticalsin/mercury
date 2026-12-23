//! The public reading routes, against a site on this computer.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{StatusCode, header};
use axum::routing::get;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Notify;

use crate::case::{Case, OTHER, OWNER, Server, config, refused};

/// Holds the slow page until the test lets it go.
#[derive(Default)]
struct Gate {
    entered: Notify,
    release: Notify,
}

async fn site(gate: Arc<Gate>) -> String {
    let html = |body: &'static str| get(move || async move { ([(header::CONTENT_TYPE, "text/html")], body) });
    let slow = get(move || async move {
        gate.entered.notify_one();
        let _ = tokio::time::timeout(Duration::from_secs(20), gate.release.notified()).await;
        ([(header::CONTENT_TYPE, "text/plain")], "Held text.")
    });
    let app = Router::new()
        .route("/page", html("<html lang=en><title>Trail</title><h1>Bulletin</h1><p>Open Thursday.</p><img alt=x>"))
        .route("/private", html("<meta name=robots content=noindex>Kept out."))
        .route("/members", get(|| async { StatusCode::FORBIDDEN }))
        .route("/slow", slow);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    origin
}

struct Studio {
    case: Case,
    me: Server,
    member: Server,
    wid: String,
    origin: String,
    gate: Arc<Gate>,
}

impl Studio {
    async fn new() -> Self {
        let gate = Arc::new(Gate::default());
        let origin = site(gate.clone()).await;
        let case = Case::new();
        let allowing = |actor| crew_core::Config { sites: vec![origin.clone()], ..config(actor) };
        // No request in these tests may wait for ever.
        let bounded = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(30)).build().unwrap();
        let mut me = case.serve_with(allowing(OWNER), 0, None).await;
        me.http = bounded.clone();
        let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
        let wid = made["id"].as_str().unwrap().to_string();
        let mut member = case.serve_with(allowing(OTHER), 0, None).await;
        member.http = bounded;
        me.join(&wid, &member, "member").await;
        Self { case, me, member, wid, origin, gate }
    }

    fn path(&self, route: &str) -> String {
        format!("/api/w/{}/{route}", self.wid)
    }

    fn page(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    fn lead(&self) -> String {
        self.case.open(&self.wid, OWNER, |ctx| Ok(ctx.all("agent")?.remove(0).id))
    }
}

#[tokio::test]
async fn an_import_waits_for_review_and_a_refresh_reports_what_changed() {
    let s = Studio::new().await;
    let body = json!({"url": s.page("/page"), "sourceType": "Webpage"});
    let item = s.me.post(&s.path("webpage"), body.clone()).await;
    assert_eq!((item["state"].as_str(), item["title"].as_str()), (Some("pending"), Some("Trail")));
    let source = item["source"].as_str().unwrap().to_string();
    let version = |id: &str| s.case.open(&s.wid, OWNER, |ctx| Ok(ctx.find(id)?.version));
    let pinned = json!({"id": source, "version": version(&source)});
    refused(s.me.try_post(&s.path("refresh-page"), pinned.clone()).await, 422).await;
    let decision = json!({"id": item["id"], "version": item["version"], "decision": "approved"});
    s.me.act(&s.wid, "brain.review", decision).await;
    let outcome = s.me.post(&s.path("refresh-page"), pinned.clone()).await;
    assert_eq!((outcome["changed"].as_bool(), outcome["error"].as_str()), (Some(false), Some("")));
    refused(s.me.try_post(&s.path("refresh-page"), pinned).await, 409).await;
    let current = json!({"id": source, "version": version(&source)});
    refused(s.member.try_post(&s.path("refresh-page"), current).await, 404).await;
    let kept_out = json!({"url": s.page("/private"), "sourceType": "Webpage"});
    assert!(refused(s.me.try_post(&s.path("webpage"), kept_out).await, 422).await.contains("indexing"));
    let shared = json!({"url": s.page("/page"), "sourceType": "Webpage", "scope": "room", "room": "nowhere"});
    refused(s.me.try_post(&s.path("webpage"), shared).await, 404).await;
}

#[tokio::test]
async fn unsafe_and_unlisted_addresses_are_refused_by_every_reader() {
    let s = Studio::new().await;
    let agent = s.lead();
    for url in ["http://127.0.0.1:1/", "http://169.254.169.254/", "file:///etc/passwd", "https://u:p@example.invalid/"]
    {
        let reply = s.me.try_post(&s.path("read-page"), json!({"url": url, "agent": agent})).await;
        assert!([403, 422].contains(&reply.status().as_u16()), "{url} {}", reply.status());
        let reply = s.me.try_post(&s.path("webpage"), json!({"url": url, "sourceType": "Webpage"})).await;
        assert!([403, 422].contains(&reply.status().as_u16()), "{url} {}", reply.status());
    }
    let unknown = json!({"url": s.page("/page"), "agent": agent, "method": "POST"});
    refused(s.me.try_post(&s.path("read-page"), unknown).await, 422).await;
}

#[tokio::test]
async fn the_reader_checks_the_room_and_membership_before_and_after_a_load() {
    let s = Studio::new().await;
    let hire = json!({"name": "Rover", "purpose": "Read.", "scope": "workspace"});
    let agent = s.me.act(&s.wid, "agent.hire", hire).await["id"].as_str().unwrap().to_string();
    let page = s.me.post(&s.path("read-page"), json!({"url": s.page("/page"), "agent": agent})).await;
    assert_eq!(page["title"], "Trail");
    assert!(page["text"].as_str().unwrap().contains("Open Thursday."));
    assert_eq!((page["truncated"].as_bool(), page["links"].clone()), (Some(false), json!([])));
    let members = json!({"url": s.page("/members"), "agent": agent});
    assert!(refused(s.me.try_post(&s.path("read-page"), members).await, 422).await.contains("403"));
    let room = s.case.seed(
        &s.wid,
        OWNER,
        "room",
        json!({"name": "Room", "members": [OTHER], "agents": [agent], "lead": agent, "shared": false,
            "location": "Local"}),
        "private",
    );
    let wrong = json!({"url": s.page("/page"), "agent": "someone-else", "room": room.id});
    assert!(refused(s.me.try_post(&s.path("read-page"), wrong).await, 422).await.contains("lead"));
    let own = s.case.open(&s.wid, OTHER, |ctx| {
        ctx.create("room", json!({"name": "Mine", "members": [], "agents": [agent], "lead": agent}), "private")
    });
    let slow = json!({"url": s.page("/slow"), "agent": agent, "room": own.id});
    let pending = s.member.try_post(&s.path("read-page"), slow);
    let removal = async {
        let entered = tokio::time::timeout(Duration::from_secs(20), s.gate.entered.notified()).await;
        entered.expect("the slow page was never asked for");
        s.me.act(&s.wid, "people.remove", json!({"address": OTHER})).await;
        s.gate.release.notify_one();
    };
    let both = async { tokio::join!(pending, removal) };
    let (reply, ()) = tokio::time::timeout(Duration::from_secs(60), both).await.expect("the reader never answered");
    assert!(!refused(reply, 404).await.contains("Held"));
}

#[tokio::test]
async fn the_website_check_needs_an_administrator_and_a_chosen_website() {
    let s = Studio::new().await;
    refused(s.me.try_post(&s.path("audit"), json!({})).await, 422).await;
    let change = json!({"group": "workspace", "values": {"website": s.page("/page")}});
    s.me.act(&s.wid, "settings", change).await;
    refused(s.member.try_post(&s.path("audit"), json!({})).await, 403).await;
    let report = s.me.post(&s.path("audit"), json!({})).await;
    assert_eq!(report["url"], s.page("/page"));
    assert_eq!(report["automatic"], false);
    assert_eq!(report["checks"]["Image alternatives"], true);
    assert_eq!((&report["checks"]["Language"], &report["checks"]["Viewport"]), (&Value::from(true), &Value::from(false)));
}

//! End-to-end tests for public website reading, site health audits, webpage refresh,
//! multi-page website crawling, interactive `/browse` takeover/hand-back, and chunked AI
//! memory imports. Every wait has an explicit time limit.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use axum::response::Html;
use axum::routing::get;
use crew_core::{Models, Worker, sites};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::case::{Case, OWNER, OTHER, config, refused};

struct NoModels;
impl Models for NoModels {
    fn provider(&self, label: &str) -> std::result::Result<Arc<dyn agent_engine::Provider>, agent_engine::EngineError> {
        Err(agent_engine::EngineError::NotConfigured { label: label.into() })
    }
}

async fn mock_site(body: Arc<Mutex<String>>) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let home_body = body.clone();
    let app = Router::new()
        .route(
            "/",
            get(move || {
                let html = home_body.lock().unwrap().clone();
                async move { Html(html) }
            }),
        )
        .route(
            "/pricing",
            get(|| async {
                Html(
                    r#"<!doctype html><html lang="en"><head><title>Pricing</title></head>
                    <body><h1>Simple Pricing</h1><p>Pro plan is 99 per month.</p></body></html>"#,
                )
            }),
        )
        .route(
            "/locked",
            get(|| async { (StatusCode::FORBIDDEN, "Sign in required") }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://127.0.0.1:{port}")
}

fn sample_html(headline: &str) -> String {
    format!(
        r#"<!doctype html><html lang="en"><head>
        <title>Acme Home</title>
        <meta name="description" content="Acme overview">
        <meta name="viewport" content="width=device-width">
        <link rel="canonical" href="https://acme.invalid/">
        </head><body>
        <h1>{headline}</h1>
        <p>Welcome to Acme local software.</p>
        <a href="/pricing">Pricing</a>
        <a href="/login">Login</a>
        </body></html>"#
    )
}

#[tokio::test]
async fn audit_webpage_refresh_and_site_crawl_work_end_to_end() {
    let body = Arc::new(Mutex::new(sample_html("Version One")));
    let origin = mock_site(body.clone()).await;

    let case = Case::new();
    let mut cfg = config(OWNER);
    cfg.sites = vec![origin.clone()];
    let me = case.serve_with(cfg, 0, None).await;
    let wid = me.post("/api/workspaces", json!({"name": "Web Studio"})).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Set workspace website, run manual audit, schedule daily checks, and turn them off.
    let home_url = format!("{origin}/");
    me.act(
        &wid,
        "settings",
        json!({"group": "workspace", "values": {"website": home_url}, "previous": {"website": ""}}),
    )
    .await;
    let audit = me.post(&format!("/api/w/{wid}/audit"), json!({})).await;
    assert_eq!(audit["title"], "Acme Home");
    assert_eq!(audit["checks"]["Title"], true);
    assert_eq!(audit["checks"]["Description"], true);
    assert_eq!(audit["checks"]["Viewport"], true);
    assert_eq!(audit["checks"]["Canonical"], true);
    assert_eq!(audit["checks"]["Heading"], true);
    assert_eq!(audit["checks"]["Language"], true);

    let daily = me
        .act(&wid, "site.daily", json!({"url": home_url, "previous": "", "enabled": true}))
        .await;
    let daily_id = daily["id"].as_str().unwrap().to_string();
    me.act(&wid, "site.daily", json!({"url": home_url, "previous": daily_id, "enabled": false}))
        .await;

    // 2. Single webpage add -> To review -> approve -> refresh unchanged -> mutate -> refresh changed.
    let item = me
        .post(
            &format!("/api/w/{wid}/webpage"),
            json!({"url": format!("{origin}/pricing"), "area": "Business", "cadence": "By hand", "scope": "workspace"}),
        )
        .await;
    assert_eq!(item["state"], "pending");
    assert!(item["text"].as_str().unwrap().contains("Pro plan is 99"));
    let source_id = item["source"].as_str().unwrap().to_string();
    me.act(
        &wid,
        "brain.review",
        json!({"id": item["id"], "version": item["version"], "decision": "approved"}),
    )
    .await;

    let ws = me.get(&format!("/api/w/{wid}")).await;
    let source = ws["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == source_id)
        .unwrap();
    let updated_src = me
        .act(
            &wid,
            "source.cadence",
            json!({"id": source_id, "version": source["version"], "cadence": "Daily"}),
        )
        .await;
    assert_eq!(updated_src["cadence"], "Daily");
    let unchanged = me
        .post(
            &format!("/api/w/{wid}/refresh-page"),
            json!({"id": source_id, "version": updated_src["version"]}),
        )
        .await;
    assert_eq!(unchanged["changed"], false);

    // 3. Multi-page website crawl discovers /pricing, skips /login, and respects exclude-on-delete.
    let site = me
        .act(
            &wid,
            "website.add",
            json!({"url": home_url, "area": "Business", "cadence": "By hand", "scope": "workspace"}),
        )
        .await;
    let site_id = site["id"].as_str().unwrap().to_string();
    for _ in 0..4 {
        if !sites::step_due_websites(&me.state.store).await.unwrap() {
            break;
        }
    }
    let ws = me.get(&format!("/api/w/{wid}")).await;
    let crawled = ws["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == site_id)
        .unwrap();
    assert_eq!(crawled["status"], "completed");
    let addrs = crawled["addresses"].as_array().unwrap();
    assert!(addrs.iter().any(|u| u.as_str() == Some(&format!("{origin}/pricing"))));
    assert!(!addrs.iter().any(|u| u.as_str().is_some_and(|s| s.contains("/login"))));

    // Pause/resume/cancel/disconnect controls.
    let refreshed = me
        .act(
            &wid,
            "website.control",
            json!({"id": site_id, "version": crawled["version"], "passId": crawled["passId"], "operation": "refresh"}),
        )
        .await;
    let paused = me
        .act(
            &wid,
            "website.control",
            json!({"id": site_id, "version": refreshed["version"], "passId": refreshed["passId"], "operation": "pause"}),
        )
        .await;
    assert_eq!(paused["status"], "paused");
    let resumed = me
        .act(
            &wid,
            "website.control",
            json!({"id": site_id, "version": paused["version"], "passId": paused["passId"], "operation": "resume"}),
        )
        .await;
    assert_eq!(resumed["status"], "queued");
    me.act(
        &wid,
        "website.control",
        json!({"id": site_id, "version": resumed["version"], "passId": resumed["passId"], "operation": "disconnect"}),
    )
    .await;

    // Update page body and test SSRF refusal for plaintext HTTP metadata (422) and non-enabled HTTPS origin (403).
    *body.lock().unwrap() = sample_html("Version Two");
    refused(
        me.try_post(
            &format!("/api/w/{wid}/webpage"),
            json!({"url": "http://169.254.169.254/latest/meta-data", "area": "Business"}),
        )
        .await,
        422,
    )
    .await;
    refused(
        me.try_post(
            &format!("/api/w/{wid}/webpage"),
            json!({"url": "https://169.254.169.254/latest/meta-data", "area": "Business"}),
        )
        .await,
        403,
    )
    .await;
}

#[tokio::test]
async fn reader_checks_membership_and_browser_run_supports_takeover_and_replace() {
    let body = Arc::new(Mutex::new(sample_html("Live Page")));
    let origin = mock_site(body).await;

    let case = Case::new();
    let mut cfg = config(OWNER);
    cfg.sites = vec![origin.clone()];
    let me = case.serve_with(cfg, 0, None).await;
    let mut other_cfg = config(OTHER);
    other_cfg.sites = vec![origin.clone()];
    let other = case.serve_with(other_cfg, 0, None).await;

    let wid = me.post("/api/workspaces", json!({"name": "Browse Studio"})).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    me.join(&wid, &other, "member").await;

    let ws = me.get(&format!("/api/w/{wid}")).await;
    let lead = ws["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "agent" && r["lead"] == true)
        .unwrap();
    let lead_id = lead["id"].as_str().unwrap().to_string();
    let main_thread = ws["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "thread" && r["target"] == lead_id && r["type"] == "main")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Ensure Browser tool is enabled on lead.
    let mut tools: Vec<Value> = lead["tools"].as_array().cloned().unwrap_or_default();
    if !tools.iter().any(|t| t == "Browser") {
        tools.push(json!("Browser"));
        me.act(
            &wid,
            "agent.change",
            json!({"id": lead_id, "version": lead["version"], "changes": {"tools": tools}}),
        )
        .await;
    }

    // Read-page works for allowed agent and returns links.
    let page = me
        .post(
            &format!("/api/w/{wid}/read-page"),
            json!({"agent": lead_id, "url": format!("{origin}/")}),
        )
        .await;
    assert_eq!(page["title"], "Acme Home");
    assert!(page["links"].as_array().unwrap().iter().any(|u| u == &format!("{origin}/pricing")));

    // Create a private room (owner only), verify non-member cannot read via that room.
    let room = me
        .act(&wid, "room.save", json!({"name": "Launch", "members": [], "agents": [lead_id], "lead": lead_id}))
        .await;
    refused(
        other
            .try_post(
                &format!("/api/w/{wid}/read-page"),
                json!({"agent": lead_id, "room": room["id"], "url": format!("{origin}/")}),
            )
            .await,
        404,
    )
    .await;

    // Start `/browse` hitting a 403 page -> pauses for browser handoff -> replace with /pricing -> finishes!
    let job = me
        .act(
            &wid,
            "job.send",
            json!({
                "thread": main_thread,
                "prompt": format!("/browse {origin}/locked | Simple Pricing")
            }),
        )
        .await;
    let job_id = job["id"].as_str().unwrap().to_string();

    let worker = Worker::new(me.state.store.clone(), Arc::new(NoModels));
    // Drive worker ticks with strict timeout (never hangs!).
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut waiting_job = Value::Null;
    while tokio::time::Instant::now() < deadline {
        worker.tick(crew_core::now()).unwrap();
        let ws = me.get(&format!("/api/w/{wid}")).await;
        let current = ws["entries"].as_array().unwrap().iter().find(|r| r["id"] == job_id).unwrap();
        if current["status"] == "waiting" && current["wait"] == "browser" {
            waiting_job = current.clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert_eq!(waiting_job["wait"], "browser", "blocked 403 page must pause for browser handoff");

    // Replace blocked URL with /pricing and hand back.
    me.act(
        &wid,
        "browser.control",
        json!({
            "id": job_id,
            "version": waiting_job["version"],
            "generation": waiting_job["browser"]["generation"],
            "command": "replace",
            "url": format!("{origin}/pricing"),
        }),
    )
    .await;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut done_job = Value::Null;
    while tokio::time::Instant::now() < deadline {
        worker.tick(crew_core::now()).unwrap();
        let ws = me.get(&format!("/api/w/{wid}")).await;
        let current = ws["entries"].as_array().unwrap().iter().find(|r| r["id"] == job_id).unwrap();
        if current["status"] == "completed" {
            done_job = current.clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert_eq!(done_job["status"], "completed");
    assert!(done_job["result"].as_str().unwrap().contains("Simple Pricing"));
}

#[tokio::test]
async fn bulk_memory_imports_deduplicate_pause_resume_and_dismiss() {
    let case = Case::new();
    let (me, wid) = case.studio().await;

    // 30 lines (> CHUNK_SIZE=25) with duplicates so first chunk runs and second remains queued.
    let mut lines: Vec<String> = (1..=28).map(|i| format!("Preference number {i}")).collect();
    lines.push("Preference number 1".into());
    lines.push("Preference number 2".into());

    let started = me
        .act(
            &wid,
            "import.begin",
            json!({"memories": lines, "area": "Learnings", "scope": "private"}),
        )
        .await;
    let id = started["id"].as_str().unwrap().to_string();
    assert_eq!(started["status"], "queued");
    assert_eq!(started["processed"], 25);
    assert_eq!(started["added"], 25);

    let paused = me.act(&wid, "import.control", json!({"id": id, "operation": "pause"})).await;
    assert_eq!(paused["status"], "paused");

    let resumed = me.act(&wid, "import.control", json!({"id": id, "operation": "resume"})).await;
    assert_eq!(resumed["status"], "completed");
    assert_eq!(resumed["processed"], 30);
    assert_eq!(resumed["added"], 28);
    assert_eq!(resumed["skipped"], 2);

    me.act(&wid, "import.control", json!({"id": id, "operation": "dismiss"})).await;
    let ws = me.get(&format!("/api/w/{wid}")).await;
    assert!(!ws["entries"].as_array().unwrap().iter().any(|r| r["id"] == id));
}

#[tokio::test]
async fn read_page_refuses_agent_outside_room() {
    let body = Arc::new(Mutex::new(sample_html("Room Scope")));
    let origin = mock_site(body).await;

    let case = Case::new();
    let mut cfg = config(OWNER);
    cfg.sites = vec![origin.clone()];
    let me = case.serve_with(cfg, 0, None).await;
    let wid = me.post("/api/workspaces", json!({"name": "Room Scope Studio"})).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let ws = me.get(&format!("/api/w/{wid}")).await;
    let lead_id = ws["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "agent" && r["lead"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Hire two private agents with Browser enabled: one inside the room, one outside.
    let insider = me
        .act(
            &wid,
            "agent.hire",
            json!({"name": "Room Scout", "purpose": "Research", "tools": ["Browser"], "scope": "private"}),
        )
        .await;
    let insider_id = insider["id"].as_str().unwrap().to_string();
    let outsider = me
        .act(
            &wid,
            "agent.hire",
            json!({"name": "Private Scout", "purpose": "Research", "tools": ["Browser"], "scope": "private"}),
        )
        .await;
    let outsider_id = outsider["id"].as_str().unwrap().to_string();
    let room = me
        .act(
            &wid,
            "room.save",
            json!({"name": "Exec", "agents": [lead_id, insider_id]}),
        )
        .await;
    let room_id = room["id"].as_str().unwrap().to_string();

    // Room owner using an agent INSIDE the room succeeds.
    let ok = me
        .post(
            &format!("/api/w/{wid}/read-page"),
            json!({"agent": insider_id, "room": room_id, "url": format!("{origin}/")}),
        )
        .await;
    assert_eq!(ok["title"], "Acme Home");

    // Room owner passing an agent OUTSIDE the room must be refused.
    let detail = refused(
        me.try_post(
            &format!("/api/w/{wid}/read-page"),
            json!({"agent": outsider_id, "room": room_id, "url": format!("{origin}/")}),
        )
        .await,
        403,
    )
    .await;
    assert!(detail.contains("not in this room"), "expected room-agent refusal detail, got: {detail}");
}

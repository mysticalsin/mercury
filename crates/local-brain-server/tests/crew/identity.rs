//! Sensitive changes wait for the proof that only the hosting app can give.

use std::time::{Duration, SystemTime};

use reqwest::Method;
use serde_json::{Value, json};

use crate::case::{Case, OTHER};

async fn asked(response: impl Future<Output = reqwest::Response>) -> String {
    let response = response.await;
    assert_eq!(response.status(), 403, "{}", response.url());
    let body: Value = response.json().await.unwrap();
    body["proof"].as_str().expect("asks for a proof").to_string()
}

#[tokio::test]
async fn without_the_mac_app_nothing_more_is_asked() {
    let case = Case::new();
    let (me, _) = case.studio().await;
    assert_eq!(me.get("/api/identity").await, json!({"available": false, "on": true, "mayChange": true}));
    assert_eq!(me.post("/api/exports", json!({})).await["state"], "queued");
}

#[tokio::test]
async fn sensitive_changes_need_a_proof_no_older_than_ten_minutes() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    me.state.identity.attach(|| true);
    let role = format!("/api/w/{wid}/action/people.role");
    let change = json!({"address": OTHER, "role": "admin"});
    assert_eq!(asked(me.try_post(&role, change.clone())).await, "change a role");
    // Writing the name another way reaches the same action, so it is asked too.
    let dotted = format!("/api/w/{wid}/action/people%2Erole");
    asked(me.try_post(&dotted, change.clone())).await;
    for (path, body) in [
        (format!("/api/w/{wid}/action/people.remove"), json!({"address": OTHER})),
        (format!("/api/w/{wid}/action/workspace.delete"), json!({"name": "Studio", "revision": 1})),
        ("/api/account/removal".to_string(), json!({})),
        ("/api/exports".to_string(), json!({})),
        ("/api/backups/restore".to_string(), json!({"database": "workspace", "file": "x"})),
        ("/api/backups/cancel".to_string(), json!({})),
        ("/api/connections/abc/disconnect".to_string(), json!({})),
        ("/api/connectors/abc/disconnect".to_string(), json!({})),
        // A key for another program is lasting access to the notes.
        ("/api/connect/clients".to_string(), json!({"name": "Claude Code"})),
        ("/api/connect/install".to_string(), json!({"client_id": "claude-desktop"})),
        ("/api/identity".to_string(), json!({"on": false})),
        ("/api/identity/check".to_string(), json!({})),
    ] {
        asked(me.try_post(&path, body)).await;
    }
    asked(me.try_get(&format!("/api/w/{wid}/export"))).await;
    asked(me.try_get("/api/exports/abc")).await;
    // The whole notes vault is an export too.
    asked(me.try_get("/api/export/noura")).await;
    // No request can claim a proof.
    let claimed = me.request(Method::POST, "/api/exports").header("x-mercury-proved", "1").json(&json!({"proved": true}));
    asked(async { claimed.send().await.unwrap() }).await;
    let wider = me.request(Method::PATCH, "/api/connect/clients/abc").json(&json!({"access": "full"}));
    asked(async { wider.send().await.unwrap() }).await;
    // Other work goes on.
    me.act(&wid, "people.report", json!({"address": OTHER})).await;

    me.state.identity.proved_at(SystemTime::now() - Duration::from_secs(11 * 60));
    asked(me.try_post(&role, change.clone())).await;
    me.state.identity.proved();
    me.act(&wid, "people.role", change).await;
}

#[tokio::test]
async fn the_owner_can_switch_it_off_only_with_a_proof() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    me.state.identity.attach(|| true);
    asked(me.try_post("/api/identity", json!({"on": false}))).await;
    me.state.identity.proved();
    me.post("/api/identity", json!({"on": false})).await;
    me.state.identity.proved_at(SystemTime::UNIX_EPOCH);
    assert_eq!(me.get("/api/identity").await["on"], false);
    me.get(&format!("/api/w/{wid}/export")).await;
    me.post("/api/identity", json!({"on": true})).await;
    asked(me.try_get(&format!("/api/w/{wid}/export"))).await;
}

//! Local server lifetime, isolation and stale-window behavior.

use std::time::Duration;

use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, Server, config, refused};

impl Case {
    async fn port(&self, actor: &str, port: u16) -> Server {
        self.serve_with(config(actor), port, None).await
    }
}

impl Server {
    fn id(&self) -> i64 {
        self.local["id"].as_i64().unwrap()
    }
    async fn end(&self, mode: &str, targets: &[i64], confirm: &str, current: i64) -> reqwest::Response {
        let body = json!({"current": current, "mode": mode, "targets": targets, "confirm": confirm});
        self.try_post("/api/account/sign-out", body).await
    }
    async fn ended(&self, mode: &str, targets: &[i64]) {
        let reply = self.end(mode, targets, OWNER, self.id()).await;
        assert_eq!(reply.status(), 200);
        let expected = json!({"here": mode == "here", "ended": targets.len().max(1)});
        assert_eq!(reply.json::<Value>().await.unwrap(), expected);
    }
    async fn sessions(&self) -> Vec<Value> {
        self.get("/api/account/sessions").await.as_array().unwrap().clone()
    }
}

#[tokio::test]
async fn close_blocks_old_reads_writes_worker_and_reopened_tab() {
    let case = Case::new();
    let a = case.port(OWNER, 4100).await;
    let wid = a.post("/api/workspaces", json!({"name": "Studio"})).await["id"].as_str().unwrap().to_string();
    refused(a.end("here", &[a.id()], OWNER, a.id()).await, 422).await;
    a.ended("here", &[]).await;
    let workspace = [format!("w/{wid}"), format!("w/{wid}/revision")];
    let account = ["session", "catalog", "account/removal", "account/sessions", "exports", "models", "events"];
    for target in account.into_iter().chain(workspace.iter().map(String::as_str)) {
        let denial = a.try_get(&format!("/api/{target}")).await;
        assert_eq!(denial.headers().get("x-session-ended").unwrap(), "signed-out", "{target}");
        assert_eq!(refused(denial, 410).await, "This local server has been signed out.");
    }
    refused(a.try_post("/api/workspaces", json!({"name": "Stale"})).await, 410).await;
    // The worker of that process uses the same store.
    assert_eq!(a.state.store.write(|_| Ok(())).unwrap_err().ended, Some("signed-out"));
    let again = case.port(OWNER, 4100).await;
    assert_ne!(again.local["epoch"], a.local["epoch"]);
    assert_eq!(again.sessions().await.len(), 1);
    let old = a.local["epoch"].to_string();
    let tab = again.request(reqwest::Method::GET, "/api/session").header("x-session-epoch", old).send().await;
    refused(tab.unwrap(), 410).await;
    assert_eq!(again.get("/api/session").await["workspaces"][0]["id"], wid);
    refused(again.end("here", &[], OWNER, a.id()).await, 409).await;
    again.ended("here", &[]).await;
    let kept = "SELECT count(*) FROM local_sessions WHERE ended>0";
    assert_eq!(case.store.read(|db| Ok(db.query_row(kept, [], |r| r.get::<_, i64>(0))?)).unwrap(), 1);
}

#[tokio::test]
async fn sign_out_another_listener_or_everywhere_else_checks_exact_set() {
    let case = Case::new();
    let me = case.port(OWNER, 4100).await;
    let peer = case.port(OWNER, 4101).await;
    let other = case.port(OTHER, 4102).await;
    let records = me.sessions().await;
    assert_eq!(records.iter().map(|r| r["port"].clone()).collect::<Vec<_>>(), [4100, 4101]);
    assert_eq!(records.iter().map(|r| r["here"].clone()).collect::<Vec<_>>(), [true, false]);
    assert!(records.iter().all(|r| r["active"].as_i64() >= r["started"].as_i64()));
    refused(me.end("other", &[peer.id()], OTHER, me.id()).await, 422).await;
    refused(me.end("other", &[me.id()], OWNER, me.id()).await, 422).await;
    refused(me.end("other", &[other.id()], OWNER, me.id()).await, 409).await;
    refused(me.end("elsewhere", &[peer.id(), other.id()], OWNER, me.id()).await, 409).await;
    let third = case.port(OWNER, 4103).await;
    refused(me.end("elsewhere", &[peer.id()], OWNER, me.id()).await, 409).await;
    assert_eq!(peer.sessions().await.len(), 3);
    me.ended("other", &[peer.id()]).await;
    refused(me.end("other", &[peer.id()], OWNER, me.id()).await, 409).await;
    refused(peer.try_get("/api/session").await, 410).await;
    assert_eq!(third.sessions().await.len(), 2);
    let fourth = case.port(OWNER, 4104).await;
    me.ended("elsewhere", &[third.id(), fourth.id()]).await;
    assert_eq!((me.sessions().await.len(), other.sessions().await.len()), (1, 1));
    for closed in [&third, &fourth] {
        refused(closed.try_get("/api/session").await, 410).await;
    }
}

#[tokio::test]
async fn normal_restart_preserves_epoch_and_closed_window_cannot_end_replacement() {
    let case = Case::new();
    let first = case.port(OWNER, 4100).await;
    let second = case.port(OWNER, 4101).await;
    assert_eq!(first.sessions().await.len(), 2);
    second.state.close();
    assert_eq!(first.sessions().await.len(), 1);
    let replacement = case.port(OWNER, 4101).await;
    assert_eq!(replacement.local["epoch"], second.local["epoch"]);
    assert_ne!(replacement.id(), second.id());
    refused(first.end("other", &[second.id()], OWNER, first.id()).await, 409).await;
    assert_eq!(first.sessions().await.len(), 2);
}

#[tokio::test]
async fn contact_is_recorded_at_most_every_few_seconds() {
    let case = Case::new();
    let me = case.port(OWNER, 4100).await;
    let active = me.sessions().await[0]["active"].clone();
    tokio::time::sleep(Duration::from_millis(20)).await;
    me.get("/api/session").await;
    assert_eq!(me.sessions().await[0]["active"], active);
}

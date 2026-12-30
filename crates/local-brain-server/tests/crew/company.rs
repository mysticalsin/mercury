//! Reading the company's pages for its profile, started over HTTP and finished on its own.

use std::time::Duration;

use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, refused};

const HOME: &str = "https://fern.invalid/";

#[tokio::test(flavor = "multi_thread")]
async fn a_reading_goes_on_after_the_request_is_answered() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let read = format!("/api/w/{wid}/company/read");
    let model = json!({"model": "Local tools"});
    let why = refused(me.try_post(&read, model.clone()).await, 422).await;
    assert_eq!(why, "Mercury has not read any page of your website yet.");

    me.act(&wid, "settings", json!({"group": "workspace", "values": {"website": HOME}})).await;
    let site = case.seed(&wid, OWNER, "website", json!({"url": HOME, "status": "completed"}), "workspace");
    let source = json!({"url": HOME, "title": "Fern Ledger", "enabled": true, "site": site.id, "type": "Webpage",
        "agent": "", "room": "", "folder": ""});
    let source = case.seed(&wid, OWNER, "source", source, "workspace");
    let text = json!({"source": source.id, "area": "Business", "slot": "", "title": "Fern Ledger",
        "text": "Write to hello@fern.invalid.", "state": "pending", "agent": "", "room": ""});
    case.seed(&wid, OWNER, "knowledge", text, "workspace");

    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    refused(other.try_post(&read, model.clone()).await, 403).await;

    me.post(&read, model).await;
    let profile = async {
        loop {
            let workspace = me.get(&format!("/api/w/{wid}")).await;
            let entries = workspace["entries"].as_array().unwrap();
            let found = entries.iter().find(|entry| entry["kind"] == "company" && entry["status"] == "done");
            if let Some(found) = found {
                break found.clone();
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    };
    let profile: Value = tokio::time::timeout(Duration::from_secs(10), profile).await.unwrap();
    assert_eq!(profile["facts"][1]["text"], "hello@fern.invalid");
    me.act(&wid, "company.keep", json!({"ids": [profile["facts"][1]["id"]]})).await;
    let workspace = me.get(&format!("/api/w/{wid}")).await;
    let entries = workspace["entries"].as_array().unwrap();
    let kept = entries.iter().find(|entry| entry["kind"] == "company").unwrap();
    let told = kept["told"].as_str().unwrap();
    assert!(told.contains("Contact: hello@fern.invalid"), "{told}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reading_cut_off_by_a_quit_is_not_shown_as_still_going() {
    let case = Case::new();
    let (_, wid) = case.studio().await;
    let cut = json!({"facts": [], "status": "reading", "run": "gone", "started": 1});
    case.seed(&wid, OWNER, "company", cut, "workspace");
    let me = case.serve(OWNER).await;
    let workspace = me.get(&format!("/api/w/{wid}")).await;
    let entries = workspace["entries"].as_array().unwrap();
    let profile = entries.iter().find(|entry| entry["kind"] == "company").unwrap();
    assert_eq!(profile["status"], "stopped");
}

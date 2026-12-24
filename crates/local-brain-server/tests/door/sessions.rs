//! A session that ends takes its open streams with it, also in the middle of an answer.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crew_core::now;
use crew_core::sign_in::Accounts;
use serde_json::json;

use crate::case::{Browser, Case, Feed, MEMBER, PASSWORD, Start, refused};

/// Writes without a pause, so that every open stream of the workspace is busy.
fn keep_busy(owner: &Browser, workspace: &str) -> Arc<AtomicBool> {
    let (owner, workspace, stop) = (owner.clone(), workspace.to_string(), Arc::new(AtomicBool::new(false)));
    let stopped = stop.clone();
    tokio::spawn(async move {
        while !stopped.load(Ordering::Relaxed) {
            owner.tell_all(&workspace).await;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    stop
}

#[tokio::test]
async fn signing_out_ends_a_busy_stream_of_that_device_only() {
    let case = Case::new().await;
    let (owner, member, workspace) = case.two().await;
    let mut phone = case.browser();
    phone.sign_in(MEMBER, "Phone").await;
    let (mut at_desk, mut on_phone) = (Feed::open(&member).await, Feed::open(&phone).await);
    let stop = keep_busy(&owner, &workspace);
    for _ in 0..3 {
        assert!(on_phone.next().await.is_some());
    }
    let devices = member.get("/api/door/devices").await;
    let device = devices.as_array().unwrap().iter().find(|d| d["name"] == "Phone").unwrap();
    assert_eq!(device["here"], false);
    member.post(&format!("/api/door/devices/{}/end", device["id"].as_str().unwrap()), json!({})).await;
    assert!(on_phone.ends().await, "the phone still gets events");
    assert!(at_desk.next().await.is_some());
    refused(phone.try_get("/api/session").await, 401).await;

    let out = member.try_post("/api/door/sign-out", json!({})).await;
    assert!(out.headers()["set-cookie"].to_str().unwrap().contains("Max-Age=0"));
    assert!(at_desk.ends().await, "a signed-out window still gets events");
    refused(member.try_get("/api/session").await, 401).await;
    stop.store(true, Ordering::Relaxed);
}

#[tokio::test]
async fn a_session_ended_on_the_console_ends_a_quiet_stream() {
    let case = Case::new().await;
    let (_owner, member, _) = case.two().await;
    let mut feed = Feed::open(&member).await;
    let console = Accounts::with_rounds(case.store(), NonZeroU32::new(10).unwrap());
    console.end_sessions(Some(MEMBER), now()).unwrap();
    assert!(feed.ends().await, "the stream outlived its session");
}

#[tokio::test]
async fn a_new_password_ends_every_other_session() {
    let case = Case::new().await;
    let (_owner, member, _) = case.two().await;
    let mut phone = case.browser();
    phone.sign_in(MEMBER, "Phone").await;
    let mut feed = Feed::open(&phone).await;
    member.post("/api/door/password", json!({"password": "a brand new password"})).await;
    assert!(feed.ends().await);
    member.get("/api/session").await;
    refused(phone.try_get("/api/session").await, 401).await;
    let old = json!({"address": MEMBER, "password": PASSWORD, "device": "x"});
    refused(case.browser().try_post("/api/door/sign-in", old).await, 401).await;
}

#[tokio::test]
async fn a_tab_from_before_gets_410() {
    let case = Case::new().await;
    let owner = case.owner().await;
    let request = owner.request(reqwest::Method::GET, "/api/session").header("x-session-epoch", "from-before");
    let response = request.send().await.unwrap();
    assert_eq!(response.headers()["x-session-ended"], "signed-out");
    refused(response, 410).await;
}

#[tokio::test]
async fn the_owner_of_the_server_keeps_restore_after_handing_a_workspace_over() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (owner, _, studio) = case.two().await;
    owner.act(&studio, "people.role", json!({"address": MEMBER, "role": "owner"})).await;
    let gone = json!({"database": "workspace", "file": "nope"});
    // Past the check of who asks: that file is simply not there.
    refused(owner.try_post("/api/backups/restore", gone).await, 422).await;
    owner.post("/api/backups/cancel", json!({})).await;
}

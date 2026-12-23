//! The organisation's settings and On-device only on the workspace's routes.

use std::sync::Arc;

use app_directory::Settings;
use crew_core::Config;
use crew_core::apps::Hub;
use guard::policy::{Policy, set_for_test};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::case::{Case, OWNER, Server, config, refused};

/// A server with a vault, so that On-device only is on, as it is for a new one.
async fn server(case: &Case, vault: &TempDir, change: impl FnOnce(&mut Config)) -> (Server, String) {
    let mut config = Config {
        vault: Some(vault.path().into()),
        ..config(OWNER)
    };
    change(&mut config);
    let me = case.serve_with(config, 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
    (me, made["id"].as_str().unwrap().to_string())
}

async fn by_the_organisation(reply: reqwest::Response) {
    let why = refused(reply, 403).await;
    assert!(why.contains("organisation"), "{why}");
}

#[tokio::test]
async fn a_page_is_read_by_hand_only_after_a_yes_to_its_address() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, wid) = server(&case, &vault, |_| {}).await;
    let agent = case.open(&wid, OWNER, |ctx| Ok(ctx.all("agent")?.remove(0).id));
    let path = format!("/api/w/{wid}/read-page");
    let body = json!({"url": "https://example.com/page", "agent": agent});
    let reply = me.try_post(&path, body.clone()).await;
    assert_eq!(reply.status(), 403);
    let asked: Value = reply.json().await.unwrap();
    assert_eq!(asked["ask"], "https://example.com/page", "{asked}");

    // Unattended reads, such as a schedule's, are refused without a question.
    let unattended = crew_core::web::fetch(&me.state.store.config, "https://example.com/page").await;
    let why = unattended.unwrap_err().error;
    assert_eq!(why.status, 403);
    assert!(why.message.starts_with("On-device only is on"), "{}", why.message);
    // A refusal says how to change it.
    assert!(why.message.contains("Mind, Connections, Models"), "{}", why.message);

    set_for_test(
        vault.path(),
        Policy {
            on_device_only: true,
            ..Policy::default()
        },
    );
    by_the_organisation(me.try_post(&path, body).await).await;
}

#[tokio::test]
async fn an_outside_agent_is_a_server_the_organisation_can_forbid() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, wid) = server(&case, &vault, |config| {
        config.agent_origins = vec!["http://127.0.0.1:9".into()]
    })
    .await;
    set_for_test(
        vault.path(),
        Policy {
            no_custom_servers: true,
            ..Policy::default()
        },
    );
    let card = json!({"url": "http://127.0.0.1:9/card"});
    by_the_organisation(me.try_post(&format!("/api/w/{wid}/outside"), card).await).await;
}

#[tokio::test]
async fn apps_programs_and_own_servers_follow_the_organisation() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let hub = Hub::open(Settings::new(case.folder(), || false)).unwrap();
    let (me, _) = server(&case, &vault, |config| {
        assert!(config.apps.set(Arc::clone(&hub)).is_ok())
    })
    .await;
    let strict = Policy {
        allowed_apps: Some(Vec::new()),
        no_custom_servers: true,
        no_programs: true,
        ..Policy::default()
    };
    set_for_test(&case.folder(), strict);
    let app = json!({"app": "GitHub", "method": "token", "values": {}});
    by_the_organisation(me.try_post("/api/connections", app).await).await;
    let own = json!({"name": "Here", "url": "http://127.0.0.1:1/mcp"});
    by_the_organisation(me.try_post("/api/connections/server", own).await).await;
    let program = json!({"name": "Tool", "program": "/usr/bin/true"});
    by_the_organisation(me.try_post("/api/connections/program", program).await).await;
    let shown = me.get("/api/connections").await;
    assert_eq!(
        (shown["noCustomServers"].as_bool(), shown["noPrograms"].as_bool()),
        (Some(true), Some(true))
    );
}

#[tokio::test]
async fn hover_cannot_be_switched_on_when_the_organisation_says_no() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, _) = server(&case, &vault, |_| {}).await;
    // Hover looks the policy up by the open vault, else the one named at the start.
    set_for_test(
        vault.path(),
        Policy {
            no_hover: true,
            ..Policy::default()
        },
    );
    by_the_organisation(me.try_post("/api/hover/start", json!({})).await).await;
    assert_eq!(me.get("/api/hover").await["forbidden"], true);
}

#[tokio::test]
async fn only_folders_the_organisation_allows_can_be_connected() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, _) = server(&case, &vault, |_| {}).await;
    // Not a hidden name, which is refused for its own reason.
    let shared = tempfile::Builder::new().prefix("shared-").tempdir().unwrap();
    let choice = json!({"folders": {"Board": shared.path()}, "saveFolders": [], "toolUrls": []});
    set_for_test(
        vault.path(),
        Policy {
            allowed_folders: Some(Vec::new()),
            ..Policy::default()
        },
    );
    by_the_organisation(me.try_post("/api/computer", choice.clone()).await).await;
    set_for_test(
        vault.path(),
        Policy {
            allowed_folders: Some(vec![shared.path().into()]),
            ..Policy::default()
        },
    );
    me.post("/api/computer", choice).await;
}

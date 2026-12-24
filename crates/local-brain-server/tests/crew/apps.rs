use std::sync::{Arc, RwLock};

use app_directory::Settings;
use app_directory::http::Limits;
use crew_core::Config;
use crew_core::apps::Hub;
use reqwest::Method;
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;
use workspace_core::privacy::{PrivacySettings, load_privacy_settings, remember_cloud_yes, save_privacy_settings};

use crate::case::{Case, OTHER, OWNER, Server, config, refused};
use crate::vendor::{Era, KEY, Vendor, browse};

/// Settings of a server whose directory holds the vendor on this computer.
fn settings(case: &Case, vendor: &Vendor, actor: &str, strict: bool) -> Config {
    let mut wanted = Settings::new(case.folder(), move || strict);
    wanted.catalog = vendor.catalog();
    wanted.limits = Limits::new(3, 200_000);
    let config = config(actor);
    config.apps.set(Hub::open(wanted).unwrap()).unwrap();
    config
}

async fn studio(case: &Case, vendor: &Vendor) -> (Server, String) {
    let me = case.serve_with(settings(case, vendor, OWNER, false), 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
    (me, made["id"].as_str().unwrap().to_string())
}

async fn with_key(me: &Server) -> String {
    let made = me.post("/api/connections", json!({"app": "Acme Desk", "method": "key", "values": {"token": KEY}})).await;
    made["connection"]["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn the_directory_can_be_searched_and_says_what_an_app_needs() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, _) = studio(&case, &vendor).await;
    let all = me.get("/api/apps").await;
    assert_eq!((all["apps"].as_array().unwrap().len(), all["onDeviceOnly"].as_bool()), (2, Some(false)));
    let found = me.get("/api/apps?q=other").await;
    assert_eq!(found["apps"][0]["name"], "Other Desk");
    let way = &found["apps"][0]["methods"][0];
    assert_eq!(way["signIn"], "own_client");
    assert!(way["needs"].as_str().unwrap().contains("register there yourself"));
    assert!(way["redirect"].as_str().unwrap().ends_with("/callback"));
}

#[tokio::test]
async fn a_key_connects_and_no_answer_ever_repeats_it() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, _) = studio(&case, &vendor).await;
    let wrong = me.try_post("/api/connections", json!({"app": "Acme Desk", "method": "key", "values": {"token": "nope-nope-nope"}}));
    refused(wrong.await, 409).await;
    let missing = me.try_post("/api/connections", json!({"app": "Acme Desk", "method": "key"}));
    refused(missing.await, 422).await;
    let id = with_key(&me).await;
    for path in ["/api/connections".to_string(), format!("/api/connections/{id}")] {
        let text = me.get(&path).await.to_string();
        assert!(text.contains(&id) && !text.contains(KEY), "{text}");
    }
    let page = me.get(&format!("/api/connections/{id}")).await;
    assert_eq!(page["connection"]["account"], "Ada");
    let names: Vec<&str> = page["tools"].as_array().unwrap().iter().map(|t| t["tool"].as_str().unwrap()).collect();
    assert_eq!(names, ["read", "write", "change"]);
    let checked = me.post(&format!("/api/connections/{id}/check"), json!({})).await;
    assert_eq!(checked["connection"]["status"], "connected");
    let again = me.post(&format!("/api/connections/{id}/reconnect"), json!({})).await;
    assert_eq!(again["connection"]["id"], id.as_str());
    let off = me.post(&format!("/api/connections/{id}/tools"), json!({"name": "acme_desk_write", "on": false})).await;
    assert_eq!(off["tools"][1]["on"], false);
    let gone = me.post(&format!("/api/connections/{id}/disconnect"), json!({})).await;
    assert_eq!((gone["revoked"].as_bool(), gone["manage"].as_str()), (Some(false), Some("https://example.com/keys")));
    refused(me.try_get(&format!("/api/connections/{id}")).await, 404).await;
}

#[tokio::test]
async fn a_browser_sign_in_is_waited_for_and_can_be_cancelled() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, _) = studio(&case, &vendor).await;
    let started = me.post("/api/connections", json!({"app": "Acme Desk", "method": "mcp", "values": {}})).await;
    let sign_in = started["signIn"]["id"].as_str().unwrap().to_string();
    assert_eq!(me.get("/api/connections").await["pending"][0]["id"], sign_in.as_str());
    let waiting = me.try_post(&format!("/api/sign-ins/{sign_in}/finish"), json!({}));
    let url = started["signIn"]["url"].as_str().unwrap();
    let (done, _) = tokio::join!(waiting, browse(url));
    let done: Value = done.json().await.unwrap();
    assert_eq!(done["connection"]["status"], "connected", "{done}");
    assert_eq!(me.get("/api/connections").await["pending"], json!([]));

    let started = me.post("/api/connections/server", json!({"name": "Mine", "url": format!("{}/mcp", vendor.base)})).await;
    let sign_in = started["signIn"]["id"].as_str().unwrap().to_string();
    me.post(&format!("/api/sign-ins/{sign_in}/cancel"), json!({})).await;
    refused(me.try_post(&format!("/api/sign-ins/{sign_in}/finish"), json!({})).await, 404).await;
    assert_eq!(me.get("/api/connections").await["connections"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn own_servers_and_programs_are_added_or_refused_plainly() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, _) = studio(&case, &vendor).await;
    vendor.mock().open = true;
    let added = me.post("/api/connections/server", json!({"name": "Mine", "url": format!("{}/mcp", vendor.base)})).await;
    assert_eq!((added["connection"]["kind"].as_str(), added["connection"]["status"].as_str()), (Some("server"), Some("connected")));
    let none = me.try_post("/api/connections/program", json!({"name": "P", "program": "/no/such/program"}));
    assert!(!none.await.status().is_success());
    let private = me.try_post("/api/connections/server", json!({"name": "Lan", "url": "http://10.0.0.1/mcp"}));
    assert!(!private.await.status().is_success());
    let extra = me.try_post("/api/connections/server", json!({"name": "X", "url": "x", "owner": OTHER}));
    refused(extra.await, 422).await;
}

#[tokio::test]
async fn on_device_only_refuses_what_leaves_this_computer() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let me = case.serve_with(settings(&case, &vendor, OWNER, true), 0, None).await;
    assert_eq!(me.get("/api/apps").await["onDeviceOnly"], true);
    let far = me.try_post("/api/connections/server", json!({"name": "Far", "url": "https://mcp.invalid/mcp"}));
    assert!(refused(far.await, 403).await.contains("On-device only"));
    let program = me.try_post("/api/connections/program", json!({"name": "P", "program": "npx"}));
    assert!(refused(program.await, 403).await.contains("On-device only"));
}

#[tokio::test]
async fn another_member_gets_nothing_and_an_agent_must_be_your_own() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, wid) = studio(&case, &vendor).await;
    let them = case.serve_with(settings(&case, &vendor, OTHER, false), 0, None).await;
    me.join(&wid, &them, "member").await;
    let id = with_key(&me).await;

    assert_eq!(them.get("/api/connections").await["connections"], json!([]));
    refused(them.try_get(&format!("/api/connections/{id}")).await, 404).await;
    let body = json!({"name": "acme_desk_read", "on": false});
    refused(them.try_post(&format!("/api/connections/{id}/tools"), body).await, 404).await;
    for action in ["check", "disconnect", "reconnect"] {
        refused(them.try_post(&format!("/api/connections/{id}/{action}"), json!({})).await, 404).await;
    }

    let theirs = them.get(&format!("/api/w/{wid}")).await;
    let agent = theirs["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "agent" && e["owner"] == OTHER);
    let agent = agent.unwrap()["id"].as_str().unwrap().to_string();
    let allow = |agent: &str| json!({"workspace": wid, "agent": agent, "allowed": true});
    let path = format!("/api/connections/{id}/agents");
    assert!(me.try_post(&path, allow(&agent)).await.status().is_client_error());
    let mine = me.get(&format!("/api/w/{wid}")).await;
    let lead = mine["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "agent" && e["owner"] == OWNER);
    let lead = lead.unwrap()["id"].as_str().unwrap().to_string();
    assert_eq!(me.post(&path, allow(&lead)).await["agents"], json!([lead]));
}

#[tokio::test]
async fn connections_need_the_token_and_the_app_window() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, _) = studio(&case, &vendor).await;
    let bare = reqwest::Client::builder().no_proxy().build().unwrap();
    for path in ["/api/apps", "/api/connections"] {
        assert_eq!(bare.get(format!("{}{path}", me.base)).send().await.unwrap().status(), 401);
    }
    let outside = me.request(Method::POST, "/api/connections").header("origin", "https://evil.example").json(&json!({}));
    assert_eq!(outside.send().await.unwrap().status(), 403);
}

#[tokio::test]
async fn connections_survive_a_restart_and_go_with_the_account() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, _) = studio(&case, &vendor).await;
    let id = with_key(&me).await;
    me.state.close();
    let again = case.serve_with(settings(&case, &vendor, OWNER, false), 0, None).await;
    assert_eq!(again.get("/api/connections").await["connections"][0]["id"], id.as_str());

    let preview = again.get("/api/account/removal").await;
    again.post("/api/account/removal", json!({"email": OWNER, "review": preview})).await;
    let folder = case.folder().join(".rain/connections");
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
}

/// The arguments of the local MCP program the tests run.
fn program(case: &Case) -> Vec<String> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../app-directory/tests/common/program.sh");
    vec![script.into(), case.folder().join("pid").display().to_string(), case.folder().join("calls").display().to_string()]
}

#[cfg(unix)]
#[tokio::test]
async fn a_switch_to_an_on_device_only_vault_stops_programs_and_refuses_calls() {
    let case = Case::new();
    let open = WorkspaceVault::open_or_init(case.folder().join("open"), "Open").unwrap();
    let cloud = PrivacySettings { model_mode: "cloud_enabled".into(), ..load_privacy_settings(open.root()) };
    save_privacy_settings(open.root(), cloud).unwrap();
    remember_cloud_yes(open.root(), true).unwrap();
    let strict = WorkspaceVault::open_or_init(case.folder().join("strict"), "Strict").unwrap();
    let notebook = Arc::new(RwLock::new(open.clone()));
    let wanted = Config { vault: Some(open.root().into()), notebook: Some(notebook.clone()), ..config(OWNER) };
    let me = case.serve_with(wanted, 0, None).await;

    let body = json!({"name": "Files", "program": "/bin/sh", "args": program(&case)});
    let id = me.post("/api/connections/program", body).await["connection"]["id"].as_str().unwrap().to_string();
    let pid = std::fs::read_to_string(case.folder().join("pid")).unwrap().trim().to_string();
    let running = || std::process::Command::new("kill").args(["-0", &pid]).output().unwrap().status.success();
    assert!(running());

    *notebook.write().unwrap() = strict;
    assert_eq!(me.get("/api/connections").await["onDeviceOnly"], true);
    refused(me.try_post(&format!("/api/connections/{id}/check"), json!({})).await, 403).await;
    for _ in 0..100 {
        if !running() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(!running(), "the program kept running");
}

#[tokio::test]
async fn a_tool_is_accepted_only_as_it_was_shown() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, _) = studio(&case, &vendor).await;
    vendor.mock().open = true;
    let added = me.post("/api/connections/server", json!({"name": "Mine", "url": format!("{}/mcp", vendor.base)})).await;
    let path = format!("/api/connections/{}", added["connection"]["id"].as_str().unwrap());
    let tool = |page: Value| page["tools"].as_array().unwrap().iter().find(|t| t["tool"] == "in_region").cloned().unwrap();
    let shown = tool(me.get(&path).await);
    vendor.mock().header_changed = true;
    let now = tool(me.get(&path).await);
    assert_eq!(now["state"], "changed");

    let accept = |pin: Value| json!({"name": "mine__in_region", "on": true, "pin": pin});
    let tools = format!("{path}/tools");
    refused(me.try_post(&tools, accept(shown["pin"].clone())).await, 409).await;
    refused(me.try_post(&tools, json!({"name": "mine__in_region", "on": true})).await, 409).await;
    assert_eq!(tool(me.get(&path).await)["state"], "changed");
    assert_eq!(tool(me.post(&tools, accept(now["pin"].clone())).await)["state"], Value::Null);
}

#[tokio::test]
async fn a_damaged_connection_can_be_removed() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, _) = studio(&case, &vendor).await;
    let id = with_key(&me).await;
    let file = case.folder().join(format!(".rain/connections/{id}.json"));
    std::fs::write(&file, "{half").unwrap();
    let listed = me.get("/api/connections").await;
    assert_eq!(listed["damaged"], json!([id]), "{listed}");
    me.post(&format!("/api/connections/{id}/disconnect"), json!({})).await;
    assert!(!file.exists());
    assert_eq!(me.get("/api/connections").await["damaged"], json!([]));
}

#[tokio::test]
async fn one_value_says_how_far_an_agent_may_go_and_an_account_can_be_the_default() {
    let (case, vendor) = (Case::new(), Vendor::start(Era::Modern).await);
    let (me, wid) = studio(&case, &vendor).await;
    let mine = me.get(&format!("/api/w/{wid}")).await;
    let lead = mine["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "agent" && e["owner"] == OWNER);
    let lead = lead.unwrap()["id"].as_str().unwrap().to_string();
    let id = with_key(&me).await;
    let path = format!("/api/connections/{id}/agents");
    let set = me.post(&path, json!({"workspace": wid, "agent": lead, "level": "read"})).await;
    assert_eq!((set["levels"][&lead].as_str(), &set["agents"]), (Some("read"), &json!([lead])));
    let off = me.post(&path, json!({"workspace": wid, "agent": lead, "allowed": false})).await;
    assert_eq!((&off["levels"], &off["agents"]), (&json!({}), &json!([])));
    refused(me.try_post(&path, json!({"workspace": wid, "agent": lead, "level": "admin"})).await, 422).await;

    let second = with_key(&me).await;
    let chosen = me.post(&format!("/api/connections/{second}/default"), json!({})).await;
    assert_eq!(chosen["connection"]["isDefault"], true);
    let first = me.get(&format!("/api/connections/{id}")).await;
    assert_eq!((first["connection"]["isDefault"].as_bool(), first["connection"]["accounts"].as_u64()), (Some(false), Some(2)));
}

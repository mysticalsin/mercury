use std::io::{Cursor, Read};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};

use crew_core::{Config, exports, now};
use reqwest::Method;
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;
use zip::ZipArchive;

use crate::case::{Case, OTHER, OWNER, config, refused};

fn build(case: &Case) {
    assert!(exports::step(&case.store, now(), exports::ARCHIVE_LIMIT, &AtomicBool::new(false)).unwrap());
}

#[tokio::test]
async fn an_account_download_is_private_and_can_be_withdrawn() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    // More than the connection can hold, so a download is still under way when it is withdrawn.
    let noise: Vec<u8> = (0..24_000_000u32).map(|n| (n >> 7) as u8).collect();
    let file = case.seed(&wid, OWNER, "artifact", json!({"name": "noise.bin", "uploaded": true}), "private");
    let insert = "INSERT INTO binaries VALUES(?,?)";
    case.open(&wid, OWNER, |ctx| Ok(ctx.db.execute(insert, (&file.id, &noise))?));
    let queued = me.post("/api/exports", json!({})).await;
    refused(me.try_post("/api/exports", json!({"previous": queued["id"]})).await, 409).await;
    let url = format!("/api/exports/{}", queued["id"].as_str().unwrap());
    refused(me.try_get(&url).await, 404).await;
    build(&case);
    let ready = me.get("/api/exports").await;
    assert_eq!((&ready["state"], &me.get("/api/session").await["archive"]), (&json!("ready"), &ready));
    assert_eq!(other.get("/api/exports").await, json!({"state": "none"}));
    refused(other.try_get(&url).await, 404).await;
    refused(other.try_post(&format!("{url}/remove"), json!({})).await, 404).await;
    let reply = me.try_get(&url).await;
    assert_eq!(reply.headers()["content-type"], "application/zip");
    assert_eq!(reply.headers()["cache-control"], "no-store");
    assert_eq!(reply.headers()["content-disposition"], "attachment; filename=\"local-data.zip\"");
    let data = reply.bytes().await.unwrap();
    assert_eq!(ready["size"], data.len());
    let mut zip = ZipArchive::new(Cursor::new(data)).unwrap();
    let mut copy = vec![];
    let name = format!("workspaces/{wid}/files/{}-noise.bin", file.id);
    zip.by_name(&name).unwrap().read_to_end(&mut copy).unwrap();
    assert!(copy == noise);

    // Withdraw it while a download is under way.
    let mut download = me.try_get(&url).await;
    assert!(download.chunk().await.unwrap().is_some());
    assert_eq!(me.post(&format!("{url}/remove"), json!({})).await, json!({"state": "none"}));
    let broken = loop {
        match download.chunk().await {
            Ok(Some(_)) => {}
            Ok(None) => break false,
            Err(_) => break true,
        }
    };
    assert!(broken, "a withdrawn download must not look complete");
    refused(me.try_get(&url).await, 404).await;
}

#[tokio::test]
async fn the_workspace_download_holds_no_sealed_secret() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let data = json!({"name": "Desk key", "address": "https://api.example.com", "agents": [], "apps": [],
        "keyField": "secret_field1", "key": "rain-lock-v1:sealedvalue"});
    case.seed(&wid, OWNER, "secret", data, "private");
    let download = me.get(&format!("/api/w/{wid}/export")).await.to_string();
    assert!(download.contains("Desk key"), "{download}");
    for held in ["sealedvalue", "secret_field1", "keyField"] {
        assert!(!download.contains(held), "{held}: {download}");
    }
}

#[tokio::test]
async fn an_export_follows_the_account_not_one_workspace() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let second = me.post("/api/workspaces", json!({"name": "Second"})).await;
    case.seed(second["id"].as_str().unwrap(), OWNER, "knowledge", json!({"title": "T", "text": "Second note"}), "private");
    me.post("/api/exports", json!({})).await;
    build(&case);
    let id = me.get("/api/exports").await["id"].as_str().unwrap().to_string();
    let data = me.try_get(&format!("/api/exports/{id}")).await.bytes().await.unwrap();
    let mut zip = ZipArchive::new(Cursor::new(data)).unwrap();
    let account: Value = serde_json::from_reader(zip.by_name("account.json").unwrap()).unwrap();
    assert_eq!(account["workspaces"], json!([wid, second["id"]]));
}

#[tokio::test]
async fn the_words_of_a_locked_note_stay_out_of_the_json_download_and_a_repeated_send() {
    let (case, notes) = (Case::new(), tempfile::tempdir().unwrap());
    let vault = WorkspaceVault::open_or_init(notes.path().join("vault"), "Notes").unwrap();
    let edit = serde_json::from_value(json!({"title": "Gate", "body": "zephyr-9988"})).unwrap();
    let note = vault.save_note(edit).unwrap().id;
    let notebook = Some(Arc::new(RwLock::new(vault.clone())));
    let me = case.serve_with(Config { notebook, ..config(OWNER) }, 0, None).await;
    let wid = me.post("/api/workspaces", json!({"name": "Studio"})).await["id"].as_str().unwrap().to_string();
    let run = json!({"status": "completed", "notes": [&note], "result": "zephyr-9988"});
    let job = case.seed(&wid, OWNER, "job", run, "private").id;
    case.open(&wid, OWNER, |ctx| {
        let row = (&wid, OWNER, "client-event-123", &job);
        Ok(ctx.db.execute("INSERT INTO submissions VALUES(?,?,?,?)", row)?)
    });
    vault.lock_note(&note, "a long passphrase").unwrap();

    let download = me.get(&format!("/api/w/{wid}/export")).await.to_string();
    assert!(download.contains("locked now") && !download.contains("zephyr-9988"), "{download}");
    let again = me.request(Method::POST, &format!("/api/w/{wid}/action/job.send"));
    let again = again.header("x-request-id", "client-event-123").json(&json!({})).send().await.unwrap();
    let again: Value = again.json().await.unwrap();
    assert_eq!(again["id"], json!(job), "{again}");
    assert!(!again.to_string().contains("zephyr-9988"), "{again}");
}

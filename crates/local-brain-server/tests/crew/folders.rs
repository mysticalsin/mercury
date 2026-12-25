//! Listing and live runtime configuration of connected folders.

use std::fs;

use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, config, refused};

#[tokio::test]
async fn the_listing_shows_only_a_configured_folder_to_its_own_identity() {
    let case = Case::new();
    let (plain, wid) = case.studio().await;
    let path = format!("/api/w/{wid}/folder-files");
    refused(plain.try_post(&path, json!({"name": "Board"})).await, 403).await;

    let root = case.folder().join("reading");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("Costs.txt"), "Pier entry").unwrap();
    let configured = config(OWNER);
    configured.add_folder("Board", root.clone(), false);
    let me = case.serve_with(configured, 0, None).await;
    for name in ["Not configured", "../Board", "/etc"] {
        refused(me.try_post(&path, json!({"name": name})).await, 403).await;
    }
    refused(me.try_post(&path, json!({"name": "Board", "path": "/etc"})).await, 422).await;
    let reply = me.try_post(&path, json!({"name": "Board"})).await;
    assert_eq!(reply.status(), 200);
    let text = reply.text().await.unwrap();
    assert!(!text.contains(case.folder().to_str().unwrap()) && !text.contains("Pier entry"));
    assert!(text.contains(r#""path":"Costs.txt""#));
    assert!(!me.get("/api/session").await.to_string().contains("reading"));

    let elsewhere = config(OTHER);
    elsewhere.add_folder("Board", root, false);
    let other = case.serve_with(elsewhere, 0, None).await;
    me.join(&wid, &other, "member").await;
    other.post(&path, json!({"name": "Board"})).await;
}

#[tokio::test]
async fn machine_local_configured_folders_persist_enforce_boundaries_and_update_live() {
    let case = Case::new();
    let vault_dir = tempfile::tempdir().unwrap();
    let docs_dir = tempfile::tempdir().unwrap();
    let cli_dir = tempfile::tempdir().unwrap();
    let ssh_dir = tempfile::tempdir().unwrap();
    let ssh_sub = ssh_dir.path().join(".ssh");
    fs::create_dir(&ssh_sub).unwrap();
    fs::write(docs_dir.path().join("Memo.md"), "Board agenda").unwrap();
    let single_file = docs_dir.path().join("single.txt");
    fs::write(&single_file, "file").unwrap();

    let mut cfg = config(OWNER);
    cfg.vault = Some(vault_dir.path().to_path_buf());
    cfg.add_folder("PinnedCli", cli_dir.path().to_path_buf(), false);
    let me = case.serve_with(cfg, 0, None).await;
    let wid = me.post("/api/workspaces", json!({"name": "Folders Studio"})).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Starts with CLI folder only.
    let initial = me.get("/api/folders/configured").await;
    assert_eq!(initial["folders"].as_array().unwrap().len(), 1);
    assert_eq!(initial["folders"][0]["label"], "PinnedCli");
    assert_eq!(initial["folders"][0]["fromCli"], true);

    // Refuses unsafe/invalid folders: system path, .ssh, vault overlap, file, missing path, unknown field.
    for bad in [
        json!({"label": "Etc", "path": "/etc"}),
        json!({"label": "Keys", "path": ssh_sub.to_str().unwrap()}),
        json!({"label": "VaultOverlap", "path": vault_dir.path().to_str().unwrap()}),
        json!({"label": "NotADir", "path": single_file.to_str().unwrap()}),
        json!({"label": "Missing", "path": docs_dir.path().join("nope").to_str().unwrap()}),
        json!({"label": "BadLabel!", "path": docs_dir.path().to_str().unwrap()}),
        json!({"label": "Extra", "path": docs_dir.path().to_str().unwrap(), "bogus": true}),
    ] {
        refused(me.try_post("/api/folders/configured", bad).await, 422).await;
    }

    // Add a real folder live without restarting.
    let added = me
        .post(
            "/api/folders/configured",
            json!({"label": "BoardDocs", "path": docs_dir.path().to_str().unwrap(), "allowSave": false}),
        )
        .await;
    assert_eq!(added["folder"]["label"], "BoardDocs");
    assert_eq!(added["folder"]["allowSave"], false);
    assert_eq!(added["folder"]["fromCli"], false);

    // Duplicate label (case-insensitive) and duplicate path under new label are both refused.
    refused(
        me.try_post(
            "/api/folders/configured",
            json!({"label": "boarddocs", "path": docs_dir.path().to_str().unwrap()}),
        )
        .await,
        422,
    )
    .await;
    refused(
        me.try_post(
            "/api/folders/configured",
            json!({"label": "DuplicatePath", "path": docs_dir.path().to_str().unwrap()}),
        )
        .await,
        422,
    )
    .await;

    // Session capabilities immediately expose the new label (never the OS path!) and /folder-files works.
    let session = me.get("/api/session").await;
    assert!(session["capabilities"]["folders"].as_array().unwrap().contains(&json!("BoardDocs")));
    assert!(!session["capabilities"]["saveFolders"].as_array().unwrap().contains(&json!("BoardDocs")));
    assert!(!session.to_string().contains(docs_dir.path().to_str().unwrap()));

    let listing = me.post(&format!("/api/w/{wid}/folder-files"), json!({"name": "BoardDocs"})).await;
    assert!(listing["files"].as_array().unwrap().iter().any(|f| f["path"] == "Memo.md"));

    // Toggle allowSave on via PATCH -> reflected immediately in session capabilities.
    let patched: Value = me
        .request(reqwest::Method::PATCH, "/api/folders/configured/BoardDocs")
        .json(&json!({"allowSave": true}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(patched["folder"]["allowSave"], true);
    let session_after = me.get("/api/session").await;
    assert!(session_after["capabilities"]["saveFolders"].as_array().unwrap().contains(&json!("BoardDocs")));

    // CLI-pinned folder cannot be modified or deleted through HTTP.
    let cli_patch = me
        .request(reqwest::Method::PATCH, "/api/folders/configured/PinnedCli")
        .json(&json!({"allowSave": true}))
        .send()
        .await
        .unwrap();
    refused(cli_patch, 422).await;
    let cli_del = me
        .request(reqwest::Method::DELETE, "/api/folders/configured/PinnedCli")
        .send()
        .await
        .unwrap();
    refused(cli_del, 422).await;

    // Persistence across restart: a fresh server for OWNER loads BoardDocs automatically, while OTHER does not.
    let restarted = case.serve_with(config(OWNER), 0, None).await;
    let restarted_caps = restarted.get("/api/session").await["capabilities"].clone();
    assert!(restarted_caps["folders"].as_array().unwrap().contains(&json!("BoardDocs")));
    assert!(restarted_caps["saveFolders"].as_array().unwrap().contains(&json!("BoardDocs")));

    let other = case.serve_with(config(OTHER), 0, None).await;
    assert!(other.get("/api/session").await["capabilities"]["folders"].as_array().unwrap().is_empty());

    // Delete removes BoardDocs live and immediately blocks /folder-files with 403.
    let del = restarted
        .request(reqwest::Method::DELETE, "/api/folders/configured/BoardDocs")
        .send()
        .await
        .unwrap();
    assert_eq!(del.status(), 200);
    assert!(restarted.get("/api/session").await["capabilities"]["folders"].as_array().unwrap().is_empty());
    refused(
        restarted.try_post(&format!("/api/w/{wid}/folder-files"), json!({"name": "BoardDocs"})).await,
        403,
    )
    .await;
}

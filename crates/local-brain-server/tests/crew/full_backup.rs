//! The full backup as a window asks for it.

use std::fs;

use serde_json::{Value, json};
use workspace_core::WorkspaceVault;

use crate::case::{Case, OWNER, config, refused};

#[tokio::test]
async fn the_recovery_key_is_answered_once_and_the_backup_is_in_the_chosen_folder() {
    let case = Case::new();
    let (me, _) = case.studio().await;
    let disk = tempfile::tempdir().unwrap();
    assert_eq!(me.get("/api/keep").await["on"], false);
    let key = me.post("/api/keep/on", json!({"folder": disk.path()})).await["recoveryKey"].as_str().unwrap().to_string();
    assert_eq!(key.len(), 39);
    let status = me.post("/api/keep/now", json!({})).await;
    assert_eq!((&status["on"], &status["problem"]), (&json!(true), &json!("")), "{status}");
    assert_eq!(status["archives"].as_array().unwrap().len(), 1);
    assert!(!me.get("/api/keep").await.to_string().contains(&key));
    // Neither the key nor its settings lie in the folder.
    assert_eq!(fs::read_dir(disk.path()).unwrap().count(), 1);
    let listed = me.post("/api/keep/list", json!({"folder": disk.path().canonicalize().unwrap()})).await;
    assert_eq!(listed["archives"], status["archives"]);

    let made = me.post("/api/keep/everything", json!({"folder": disk.path()})).await;
    assert!(made["file"].as_str().unwrap().ends_with(".zip"), "{made}");
    assert_eq!(me.post("/api/keep/off", json!({})).await["on"], false);
    assert_eq!(fs::read_dir(disk.path()).unwrap().count(), 2, "switching off removes nothing");
    let why = refused(me.try_post("/api/keep/on", json!({"folder": disk.path().join("gone")})).await, 503).await;
    assert!(why.contains("not there"), "{why}");

    // With Touch ID on, taking everything out needs a proof.
    me.state.identity.attach(|| true);
    for path in ["/api/keep/everything", "/api/keep/on", "/api/keep/bring"] {
        let response = me.try_post(path, json!({"folder": disk.path()})).await;
        assert_eq!(response.status(), 403);
        assert!(response.json::<Value>().await.unwrap()["proof"].is_string(), "{path}");
    }
}

/// On-device only is what a new notes folder has, and the yes has to reach the thread that writes.
#[tokio::test]
async fn a_cloud_folder_is_asked_about_and_the_yes_counts() {
    let case = Case::new();
    let vault = WorkspaceVault::open_or_init(case.folder().join("notes"), "Test").unwrap();
    let mut with_notes = config(OWNER);
    with_notes.vault = Some(vault.root().to_path_buf());
    let me = case.serve_with(with_notes, 0, None).await;
    // Outside the server's own folder.
    let drive = tempfile::tempdir().unwrap();
    let cloud = drive.path().join("Library/CloudStorage/Drive");
    fs::create_dir_all(&cloud).unwrap();
    for (path, done) in [("/api/keep/everything", "file"), ("/api/keep/on", "recoveryKey")] {
        let response = me.try_post(path, json!({"folder": cloud})).await;
        assert_eq!(response.status(), 403, "{path}");
        let asked: Value = response.json().await.unwrap();
        let address = asked["ask"].as_str().unwrap_or_else(|| panic!("nobody is asked: {asked}"));
        let yes = me.request(reqwest::Method::POST, path).header("x-mercury-allow", address).json(&json!({"folder": cloud}));
        let response = yes.send().await.unwrap();
        assert_eq!(response.status(), 200, "{path}");
        assert!(response.json::<Value>().await.unwrap()[done].is_string(), "{path}");
    }
}

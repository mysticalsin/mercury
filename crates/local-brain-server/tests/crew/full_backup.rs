//! The full backup as a window asks for it.

use std::fs;

use serde_json::{Value, json};

use crate::case::{Case, refused};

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
    let listed = me.post("/api/keep/list", json!({"folder": disk.path()})).await;
    assert_eq!(listed["archives"], status["archives"]);

    let made = me.post("/api/keep/everything", json!({"folder": disk.path()})).await;
    assert!(made["file"].as_str().unwrap().ends_with(".zip"), "{made}");
    assert_eq!(me.post("/api/keep/off", json!({})).await["on"], false);
    assert_eq!(fs::read_dir(disk.path()).unwrap().count(), 2, "switching off removes nothing");
    let why = refused(me.try_post("/api/keep/on", json!({"folder": disk.path().join("gone")})).await, 503).await;
    assert!(why.contains("not there"), "{why}");

    // With Touch ID on, taking everything out needs a proof.
    me.state.identity.attach(|| true);
    for path in ["/api/keep/everything", "/api/keep/on"] {
        let response = me.try_post(path, json!({"folder": disk.path()})).await;
        assert_eq!(response.status(), 403);
        assert!(response.json::<Value>().await.unwrap()["proof"].is_string(), "{path}");
    }
}

//! Listing a configured folder.

use std::fs;

use serde_json::json;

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
    let mut configured = config(OWNER);
    configured.folders.insert("Board".into(), root.clone());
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

    let mut elsewhere = config(OTHER);
    elsewhere.folders.insert("Board".into(), root);
    let other = case.serve_with(elsewhere, 0, None).await;
    me.join(&wid, &other, "member").await;
    other.post(&path, json!({"name": "Board"})).await;
}

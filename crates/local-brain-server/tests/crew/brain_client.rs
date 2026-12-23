//! The preview of the read-only Brain client.

use serde_json::json;

use crate::case::{Case, OTHER, refused};

#[tokio::test]
async fn only_an_administrator_sees_what_a_brain_client_may_read() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let shared = json!({"title": "Shared", "text": "Refund period", "scope": "workspace"});
    me.act(&wid, "brain.add", shared).await;
    me.act(&wid, "brain.add", json!({"title": "Mine", "text": "Private"})).await;
    let path = format!("/api/w/{wid}/brain-client");
    let shown = me.get(&path).await;
    assert_eq!(shown["knowledge"].as_array().unwrap().len(), 1);
    assert_eq!((&shown["knowledge"][0]["title"], &shown["knowledge"][0]["type"]), (&json!("Shared"), &json!("Memory")));
    assert_eq!(shown["skills"], json!([]));
    assert!(shown["revision"].is_i64());
    let other = case.serve(OTHER).await;
    me.join(&wid, &other, "member").await;
    refused(other.try_get(&path).await, 403).await;
}

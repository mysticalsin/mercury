//! The record of actions over HTTP.

use reqwest::Method;
use serde_json::json;

use super::case::{Case, refused};

#[tokio::test]
async fn the_record_is_listed_filtered_checked_exported_and_kept_as_chosen() {
    let case = Case::new();
    let me = case.serve(super::case::OWNER).await;
    assert_eq!(me.post("/api/actions/keep", json!({"days": 90})).await["days"], 90);
    refused(me.try_post("/api/actions/keep", json!({"days": 5})).await, 422).await;
    me.post("/api/actions/keep", json!({"days": 0})).await;

    let page = me.get("/api/actions?kind=setting&limit=1").await;
    assert_eq!(page["days"], 0);
    assert_eq!(page["entries"].as_array().unwrap().len(), 1);
    assert_eq!(page["entries"][0]["outcome"], "Kept forever");
    let older = me.get(&format!("/api/actions?limit=1&before={}", page["next"])).await;
    assert_eq!(older["entries"][0]["outcome"], "Kept for 90 days");
    assert_eq!(me.get("/api/actions?kind=send").await["entries"], json!([]));
    assert_eq!(me.get("/api/actions?to=1").await["entries"], json!([]));

    assert_eq!(me.post("/api/actions/verify", json!({})).await["ok"], true);
    let export = me.try_get("/api/actions/export").await;
    assert_eq!(export.headers()["content-type"], "application/x-ndjson");
    assert_eq!(export.text().await.unwrap().lines().count(), 3);

    let stranger = me.http.request(Method::GET, format!("{}/api/actions", me.base)).send().await.unwrap();
    refused(stranger, 401).await;
}

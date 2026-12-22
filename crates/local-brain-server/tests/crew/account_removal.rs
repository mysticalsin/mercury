use serde_json::json;

use crate::case::{Case, OTHER, OWNER, refused};

#[tokio::test]
async fn an_old_window_stays_closed_after_the_address_is_used_again() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let old = me.get("/api/account/removal").await;
    let retire = |address: &str, review: &serde_json::Value| {
        me.try_post("/api/account/removal", json!({"email": address, "review": review}))
    };
    let message = refused(retire(OTHER, &old).await, 422).await;
    assert_eq!(message, "Type your local account email exactly.");
    let message = refused(retire(OWNER, &json!("reviewed")).await, 422).await;
    assert_eq!(message, "Check the required fields and try again.");
    me.act(&wid, "agent.hire", json!({"name": "Later", "purpose": "Changes the review"})).await;
    let message = refused(retire(OWNER, &old).await, 409).await;
    assert_eq!(message, "The account changed. Review deletion again.");
    let review = me.get("/api/account/removal").await;
    let gone = retire(OWNER, &review).await;
    assert_eq!(gone.json::<serde_json::Value>().await.unwrap(), json!({"deleted": true}));
    for target in ["session", "account/removal", "exports", &format!("w/{wid}")] {
        let denial = me.try_get(&format!("/api/{target}")).await;
        assert_eq!(refused(denial, 410).await, "This local account was deleted. Its session has ended.");
    }
    let again = case.serve(OWNER).await;
    let fresh = again.get("/api/account/removal").await;
    assert_ne!(old["instance"], fresh["instance"]);
    assert_eq!(again.get("/api/session").await["workspaces"], json!([]));
    refused(me.try_get("/api/session").await, 410).await;
    refused(me.try_post("/api/workspaces", json!({"name": "Stale"})).await, 410).await;
    let instance = old["instance"].as_str().unwrap();
    let tab = again.request(reqwest::Method::GET, "/api/session").header("x-account-instance", instance);
    refused(tab.send().await.unwrap(), 410).await;
    refused(again.try_post("/api/account/removal", json!({"email": OWNER, "review": old})).await, 409).await;
}

//! What belongs to the whole server, asked through a person's own app.

use reqwest::Method;
use serde_json::json;

use crate::case::{Case, Start, refused};

/// The folder of the company is the one that agents and models obey.
#[tokio::test]
async fn where_models_run_is_the_companys_and_the_owners_to_say() {
    let case = Case::new().await;
    let (owner, member, _) = case.two().await;
    let company = case.data().join("company");
    let cloud = json!({"modelMode": "cloud_enabled"});

    refused(member.try_post("/api/privacy", cloud.clone()).await, 403).await;
    let posture = json!({"selectedPosture": "cloud_enabled"});
    refused(member.try_post("/api/onboarding/complete", posture).await, 403).await;
    assert_eq!(member.get("/api/privacy").await["modelMode"], "on_device_only");

    let saved = owner.post("/api/privacy", cloud).await;
    assert_eq!(saved["privacy"]["modelMode"], "cloud_enabled");
    let obeyed = workspace_core::privacy::load_privacy_settings(&company);
    assert_eq!(obeyed.model_mode, "cloud_enabled");
    assert_eq!(member.get("/api/privacy").await["modelMode"], "cloud_enabled");
    // The change is in the record of whoever made it.
    let record = owner.get("/api/actions").await.to_string();
    assert!(record.contains("Cloud models allowed"), "{record}");
    // Nothing was written beside anybody's notes.
    for person in std::fs::read_dir(case.data().join("people")).unwrap() {
        let kept = person.unwrap().path().join("notes/.rain/privacy.json");
        assert!(!kept.exists(), "{}", kept.display());
    }
}

#[tokio::test]
async fn how_long_a_members_transcripts_stay_is_obeyed() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (_, member, _) = case.two().await;
    let input = json!({"title": "Old", "date": "2020-01-06", "transcript": "[00:01] Ada: Keep the kiln."});
    member.post("/api/meetings", input).await;
    let limit = json!({"transcriptDays": 30, "confirmed": true});
    let saved = member.request(Method::PUT, "/api/meetings/keep").json(&limit).send().await.unwrap();
    assert_eq!(saved.status(), 200);
    for _ in 0..100 {
        let listed = member.get("/api/meetings").await;
        if listed["meetings"][0]["transcript"].as_str().unwrap().starts_with("(The transcript was removed") {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the old transcript of a member is still there");
}

#[tokio::test]
async fn a_misspelt_setting_is_refused_and_one_left_out_stays() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let owner = case.owner().await;
    owner.post("/api/privacy", json!({"mcpSafeAppendOnly": false})).await;
    for body in [json!({"modelMode": "on_device_only", "bogus": true}), json!({"modelMode": "nonsense"})] {
        refused(owner.try_post("/api/privacy", body).await, 422).await;
    }
    owner.post("/api/privacy", json!({})).await;
    owner.post("/api/privacy", json!({"modelMode": "on_device_only"})).await;
    assert_eq!(owner.get("/api/privacy").await["mcpSafeAppendOnly"], false);
    let llm = json!({"provider": "rust-local", "bogus": 1});
    refused(owner.try_post("/api/connect/llm", llm).await, 422).await;
    for body in [json!({"skipped": true, "bogus": 1}), json!({"selectedPosture": "nonsense"})] {
        refused(owner.try_post("/api/onboarding/complete", body).await, 422).await;
    }
}

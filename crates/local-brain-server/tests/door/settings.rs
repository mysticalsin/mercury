//! What belongs to the whole server, asked through a person's own app.

use serde_json::json;

use crate::case::{Case, refused};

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

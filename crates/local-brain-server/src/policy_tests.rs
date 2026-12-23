//! What the organisation's settings and On-device only refuse, asked over HTTP as the interface
//! does. Nothing here reaches another computer: every case stops before a request is made.

use guard::policy::{Policy, set_for_test};
use reqwest::Method;
use serde_json::{Value, json};
use workspace_core::privacy::{PrivacySettings, save_privacy_settings};

use crate::tests::Mercury;

fn set(mercury: &Mercury, policy: Policy) {
    set_for_test(mercury.vault().root(), policy);
}

/// Posts as the app does, with the address the person allowed.
async fn post(mercury: &Mercury, path: &str, body: Value, allow: Option<&str>) -> (u16, Value) {
    let mut request = mercury
        .http
        .post(format!("{}{path}", mercury.base))
        .header("x-mercury", "local")
        .json(&body);
    if let Some(address) = allow {
        request = request.header(
            "x-mercury-allow",
            percent_encoding::utf8_percent_encode(address, percent_encoding::NON_ALPHANUMERIC).to_string(),
        );
    }
    let answer = request.send().await.unwrap();
    (answer.status().as_u16(), answer.json().await.unwrap_or_default())
}

fn refused((status, body): (u16, Value)) -> Value {
    assert!(status == 403, "{status} {body}");
    body
}

fn by_the_organisation(answer: (u16, Value)) {
    let body = refused(answer);
    assert!(body["detail"].as_str().unwrap().contains("organisation"), "{body}");
    assert!(body["ask"].is_null(), "{body}");
}

#[tokio::test]
async fn only_listed_providers_and_models_can_be_chosen() {
    let mercury = Mercury::open().await;
    set(
        &mercury,
        Policy {
            allowed_providers: Some(vec!["ollama".into()]),
            allowed_models: Some(vec!["listed".into()]),
            ..Policy::default()
        },
    );
    let other = json!({ "provider": "anthropic", "model": "listed" });
    by_the_organisation(post(&mercury, "/api/connect/llm", other, None).await);
    let unlisted = json!({ "provider": "ollama", "model": "unlisted" });
    by_the_organisation(post(&mercury, "/api/connect/llm", unlisted, None).await);
    let (status, body) = post(
        &mercury,
        "/api/connect/llm",
        json!({ "provider": "ollama", "model": "listed" }),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
async fn own_tool_servers_can_be_switched_off() {
    let mercury = Mercury::open().await;
    set(
        &mercury,
        Policy {
            no_custom_servers: true,
            ..Policy::default()
        },
    );
    let server = json!({ "name": "Here", "url": "http://127.0.0.1:1/mcp" });
    by_the_organisation(post(&mercury, "/api/custom-mcp", server, None).await);
}

#[tokio::test]
async fn only_listed_account_apps_can_be_used() {
    let mercury = Mercury::open().await;
    set(
        &mercury,
        Policy {
            allowed_apps: Some(vec!["GitHub".into()]),
            ..Policy::default()
        },
    );
    let root = mercury.vault().root().to_path_buf();
    assert!(crate::oauth::may_use(&root, crate::oauth::OAuthProvider::Github).is_ok());
    let why = crate::oauth::may_use(&root, crate::oauth::OAuthProvider::Slack).unwrap_err();
    assert!(why.contains("organisation"), "{why}");
}

#[tokio::test]
async fn a_managed_on_device_only_cannot_be_switched_off() {
    let mercury = Mercury::open().await;
    set(
        &mercury,
        Policy {
            on_device_only: true,
            ..Policy::default()
        },
    );
    let cloud = json!({ "modelMode": "cloud_enabled" });
    by_the_organisation(post(&mercury, "/api/privacy", cloud, None).await);
    let finished = json!({ "selectedPosture": "cloud_enabled" });
    by_the_organisation(post(&mercury, "/api/onboarding/complete", finished, None).await);
    let (_, shown) = mercury.ask(Method::GET, "/api/privacy", Value::Null).await;
    assert_eq!(
        (shown["modelMode"].as_str(), shown["managed"].as_bool()),
        (Some("on_device_only"), Some(true))
    );
    let (_, set) = mercury.ask(Method::GET, "/api/policy", Value::Null).await;
    assert_eq!(
        (set["onDeviceOnly"].as_bool(), set["allowHover"].as_bool()),
        (Some(true), Some(true))
    );
}

#[tokio::test]
async fn downloads_ask_once_and_name_the_address() {
    let mercury = Mercury::open().await;
    let search = "https://huggingface.co/minishlab/potion-base-8M";
    let body = refused(post(&mercury, "/api/search/model", json!({ "agreed": true }), None).await);
    assert_eq!(body["ask"], search, "{body}");
    // A yes to another address is not a yes to this one.
    let body = refused(
        post(
            &mercury,
            "/api/search/model",
            json!({ "agreed": true }),
            Some("https://huggingface.co/"),
        )
        .await,
    );
    assert_eq!(body["ask"], search, "{body}");

    let listed = mercury.state.voice.models.list();
    let path = format!("/api/voice/models/{}/download", listed[0].model.id);
    let body = refused(post(&mercury, &path, Value::Null, None).await);
    assert_eq!(body["ask"], listed[0].url.as_str(), "{body}");
    assert!(body["detail"].as_str().unwrap().contains("delivery servers"), "{body}");
    // The same model under another spelling of its name is asked about too.
    let id = &listed[0].model.id;
    let spelled = format!("/api/voice/models/%{:02X}{}/download", id.as_bytes()[0], &id[1..]);
    let body = refused(post(&mercury, &spelled, Value::Null, None).await);
    assert_eq!(body["ask"], listed[0].url.as_str(), "{body}");

    set(
        &mercury,
        Policy {
            on_device_only: true,
            ..Policy::default()
        },
    );
    by_the_organisation(post(&mercury, &path, Value::Null, Some(&listed[0].url)).await);
    by_the_organisation(post(&mercury, &spelled, Value::Null, Some(&listed[0].url)).await);
}

#[tokio::test]
async fn cloud_allowed_in_the_folder_counts_only_after_a_yes_on_this_mac() {
    let mercury = Mercury::open().await;
    let root = mercury.vault().root().to_path_buf();
    // The file as it arrives with a shared or synced folder.
    let cloud = PrivacySettings {
        model_mode: "cloud_enabled".into(),
        ..PrivacySettings::default()
    };
    save_privacy_settings(&root, cloud.clone()).unwrap();
    let shown = async || {
        let (_, shown) = mercury.ask(Method::GET, "/api/privacy", Value::Null).await;
        (shown["modelMode"].as_str().unwrap().to_owned(), shown["askAgain"].as_bool().unwrap())
    };
    let is = |mode: &str, asks: bool| (mode.to_owned(), asks);
    assert_eq!(shown().await, is("on_device_only", true));
    refused(post(&mercury, "/api/search/model", json!({ "agreed": true }), None).await);

    let choose = async |mode: &str| {
        let (status, body) = post(&mercury, "/api/privacy", json!({ "modelMode": mode }), None).await;
        assert_eq!(status, 200, "{body}");
    };
    choose("cloud_enabled").await;
    assert_eq!(shown().await, is("cloud_enabled", false));

    // A no drops the yes, so the folder cannot bring it back.
    choose("on_device_only").await;
    assert_eq!(shown().await, is("on_device_only", false));
    save_privacy_settings(&root, cloud).unwrap();
    assert_eq!(shown().await, is("on_device_only", true));

    let finished = json!({ "selectedPosture": "cloud_enabled" });
    let (status, body) = post(&mercury, "/api/onboarding/complete", finished, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(shown().await, is("cloud_enabled", false));
}

#[tokio::test]
async fn dictation_and_recording_can_be_switched_off() {
    let mercury = Mercury::open().await;
    set(
        &mercury,
        Policy {
            no_dictation: true,
            ..Policy::default()
        },
    );
    for path in ["/api/voice/dictation", "/api/voice/transcribe", "/api/voice/meetings"] {
        by_the_organisation(post(&mercury, path, Value::Null, None).await);
    }
}

#[tokio::test]
async fn the_company_server_is_the_one_named_or_the_one_the_person_confirms() {
    let mercury = Mercury::open().await;
    let token = "sec_pat_demo.0123456789abcdef0123456789abcdef0123456789abcdef";
    let connect = |url: &str| json!({ "serverUrl": url, "token": token });
    let server = "https://brain.example/bridge";

    let body = refused(
        post(
            &mercury,
            "/api/enterprise/connect",
            connect("https://brain.example"),
            None,
        )
        .await,
    );
    assert_eq!(body["ask"], server, "{body}");
    // One yes answers both, so the question has to say both.
    let asked = body["detail"].as_str().unwrap();
    assert!(
        asked.contains("On-device only is on") && asked.contains("token"),
        "{asked}"
    );

    set(
        &mercury,
        Policy {
            enterprise_server: Some(server.into()),
            ..Policy::default()
        },
    );
    by_the_organisation(
        post(
            &mercury,
            "/api/enterprise/connect",
            connect("https://other.example/bridge"),
            None,
        )
        .await,
    );
    // The named one needs no confirmation of the server, but On-device only still asks.
    let body = refused(post(&mercury, "/api/enterprise/connect", connect(server), None).await);
    assert!(
        body["detail"].as_str().unwrap().starts_with("On-device only is on"),
        "{body}"
    );

    set(
        &mercury,
        Policy {
            on_device_only: true,
            ..Policy::default()
        },
    );
    by_the_organisation(post(&mercury, "/api/enterprise/connect", connect(server), Some(server)).await);
}

#[tokio::test]
async fn changing_only_the_switch_for_assistants_does_not_answer_the_cloud_question() {
    let mercury = Mercury::open().await;
    let root = mercury.vault().root().to_path_buf();
    let cloud = PrivacySettings {
        model_mode: "cloud_enabled".into(),
        ..PrivacySettings::default()
    };
    save_privacy_settings(&root, cloud).unwrap();
    let switch = async |on: bool| {
        let (status, body) = post(&mercury, "/api/privacy", json!({ "mcpSafeAppendOnly": on }), None).await;
        assert_eq!(status, 200, "{body}");
        let (_, shown) = mercury.ask(Method::GET, "/api/privacy", Value::Null).await;
        assert_eq!(shown["mcpSafeAppendOnly"].as_bool(), Some(on), "{shown}");
        let folder = std::fs::read_to_string(root.join(".rain/privacy.json")).unwrap();
        assert!(folder.contains("cloud_enabled"), "{folder}");
        (shown["modelMode"].as_str().unwrap().to_owned(), shown["askAgain"].as_bool().unwrap())
    };
    assert_eq!(switch(false).await, ("on_device_only".to_owned(), true));

    // With the yes given, the same switch leaves it in place.
    let (status, body) = post(&mercury, "/api/privacy", json!({ "modelMode": "cloud_enabled" }), None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(switch(false).await, ("cloud_enabled".to_owned(), false));
}

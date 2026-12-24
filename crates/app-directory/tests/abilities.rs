//! A server of the person's own with its own header or client ID, and a sign-in that can only send.

mod common;

use app_directory::*;
use common::*;
use serde_json::json;

#[tokio::test]
async fn a_key_travels_under_the_header_the_person_named() {
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().open = true;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let address = format!("{}/mcp", vendor.base);
    let add = |token, header| apps.add_server_with("me", "Keyed", &address, token, header, None);
    for bad in ["Host", "Mcp-Session-Id", "a b"] {
        assert!(matches!(add(Some("my-own-key-1234"), Some(bad)).await, Err(Error::Invalid(_))), "{bad}");
    }
    assert!(add(None, Some("X-API-Key")).await.is_err(), "a header without a key");
    let added = connected(add(Some("my-own-key-1234"), Some("X-API-Key")).await.unwrap());
    let seen = vendor.mock().seen.last().unwrap().1.clone();
    assert_eq!(seen.get("x-api-key").unwrap(), "my-own-key-1234");
    assert!(seen.get("authorization").is_none());
    apps.call("me", &added.id, "keyed__look", &json!({})).await.unwrap();
    for file in std::fs::read_dir(dir.path().join(".rain/connections")).unwrap().flatten() {
        assert!(!std::fs::read_to_string(file.path()).unwrap().contains("my-own-key-1234"));
    }
}

#[tokio::test]
async fn a_client_id_of_the_servers_team_signs_in() {
    let vendor = Vendor::start(Era::Modern).await;
    vendor.mock().no_registration = true;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let address = format!("{}/mcp", vendor.base);
    let both = apps.add_server_with("me", "Team", &address, Some("t"), None, Some("own")).await;
    assert!(both.is_err());
    let sign_in = opened(apps.add_server_with("me", "Team", &address, None, None, Some("own")).await.unwrap());
    assert!(sign_in.url.contains("client_id=own"), "{}", sign_in.url);
    browse(&sign_in.url).await;
    let signed = apps.finish("me", &sign_in.id).await.unwrap();
    assert_eq!(signed.status, Status::Connected);
    for file in std::fs::read_dir(dir.path().join(".rain/connections")).unwrap().flatten() {
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert!(!text.contains("\"own\""), "the client ID is kept with the secrets: {text}");
    }
}

#[tokio::test]
async fn a_sign_in_that_was_only_allowed_to_send_is_known() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(dir.path(), || false);
    settings.catalog = vendor.catalog();
    let own = settings.catalog.apps[0].methods.iter_mut().find(|m| m.id == "own").unwrap();
    if let Auth::Oauth { scopes, .. } = &mut own.auth {
        *scopes = vec!["mail.read".into(), "mail.send".into()];
    }
    let apps = Apps::open(settings).unwrap();
    vendor.mock().grants = Some("mail.send");
    let sends = signed_in(&apps, "own").await;
    assert!(apps.send_only(&sends));
    vendor.mock().grants = Some("mail.send mail.read");
    assert!(!apps.send_only(&signed_in(&apps, "own").await));
}

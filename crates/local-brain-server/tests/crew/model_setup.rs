//! Keys and programs over real requests. The provider is a server on this computer.

use std::path::Path;
use std::sync::Arc;

use agent_engine::Registry;
use axum::http::StatusCode;
use local_brain_server::crew::models::Providers;
use serde_json::{Value, json};

use crate::case::{Case, OWNER, Server, config};

/// A provider that answers every request with `status` and `body`.
async fn provider(status: u16, body: &'static str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let status = StatusCode::from_u16(status).unwrap();
    let app = axum::Router::new().fallback(move || async move { (status, body) });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

async fn served(case: &Case, vault: &Path, on_device_only: bool) -> (Server, Arc<Registry>) {
    let me = case.serve_with(config(OWNER), 0, None).await;
    let registry = Arc::new(Registry::open_with(vault, Arc::new(move || on_device_only), vec![]).unwrap());
    let kept = registry.clone();
    me.state.use_models(Providers::new(move || Ok((None, kept.clone()))));
    (me, registry)
}

#[tokio::test]
async fn a_key_is_checked_then_saved_and_only_its_end_is_shown() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, registry) = served(&case, vault.path(), false).await;
    let address = provider(200, r#"{"data":[{"id":"m1"}]}"#).await;
    let body = json!({ "kind": "custom", "address": address, "key": "local-test-key-77aa" });
    let saved = me.post("/api/model-setup/key", body).await;
    assert_eq!((&saved["saved"], &saved["checked"]), (&json!(true), &json!(true)), "{saved}");

    let setup = me.get("/api/model-setup").await;
    let row = &setup["others"][0];
    assert_eq!((&row["tail"], &row["refused"], &row["name"]), (&json!("77aa"), &json!(false), &json!("Another server")));
    assert!(!setup.to_string().contains("local-test-key"), "{setup}");
    assert_eq!(setup["keys"].as_array().unwrap().len(), 8);

    let tested = me.post("/api/model-setup/test", json!({ "id": saved["id"] })).await;
    assert_eq!(tested["working"], true, "{tested}");
    me.post("/api/model-setup/remove", json!({ "id": saved["id"] })).await;
    assert!(!registry.list().iter().any(|view| view.has_key));
}

#[tokio::test]
async fn a_refused_or_foreign_key_is_not_saved() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, registry) = served(&case, vault.path(), false).await;
    let address = provider(401, "{}").await;
    for (body, part) in [
        (json!({ "kind": "custom", "address": address, "key": "wrong-key-000000" }), "did not accept this key"),
        (json!({ "kind": "openai", "key": "sk-ant-api03-abcdef" }), "looks like a key from Anthropic, not from OpenAI"),
        (json!({ "kind": "anthropic", "key": "" }), "Paste the key first"),
        (json!({ "kind": "codex", "key": "x" }), "takes a key"),
    ] {
        let reply = me.try_post("/api/model-setup/key", body).await;
        assert_eq!(reply.status(), 422);
        let said: Value = reply.json().await.unwrap();
        assert!(said["detail"].as_str().unwrap().contains(part), "{said}");
    }
    assert!(!registry.list().iter().any(|view| view.has_key));
}

#[tokio::test]
async fn offline_is_told_apart_and_saving_without_a_check_is_possible() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, registry) = served(&case, vault.path(), false).await;
    // Nothing listens on this port.
    let body = json!({ "kind": "custom", "address": "http://127.0.0.1:1/v1", "key": "kept-key-12345678" });
    let tried = me.post("/api/model-setup/key", body.clone()).await;
    assert_eq!((&tried["saved"], &tried["offline"]), (&json!(false), &json!(true)), "{tried}");
    assert!(!registry.list().iter().any(|view| view.has_key));
    let mut anyway = body;
    anyway["unchecked"] = true.into();
    assert_eq!(me.post("/api/model-setup/key", anyway).await["saved"], true);
}

#[tokio::test]
async fn on_device_only_asks_before_a_key_goes_anywhere() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, registry) = served(&case, vault.path(), true).await;
    let reply = me.try_post("/api/model-setup/key", json!({ "kind": "openai", "key": "sk-proj-not-a-real-key" })).await;
    assert_eq!(reply.status(), 403);
    let said: Value = reply.json().await.unwrap();
    assert_eq!(said["ask"], "https://api.openai.com/v1", "{said}");
    assert!(!registry.list().iter().any(|view| view.has_key));
}

#[tokio::test]
async fn a_provider_that_refuses_its_key_is_remembered_as_stopped() {
    let vault = tempfile::tempdir().unwrap();
    let registry = Arc::new(Registry::open_with(vault.path(), Arc::new(|| false), vec![]).unwrap());
    // Nothing on this computer is asked but the stand-in below.
    for view in registry.list() {
        registry.remove(&view.id).unwrap();
    }
    let input = agent_engine::ProviderInput {
        kind: Some(agent_engine::registry::Kind::Custom),
        name: Some("Stand-in".into()),
        endpoint: Some(provider(401, "{}").await),
        key: Some("refused-key-000000".into()),
        ..Default::default()
    };
    registry.save(input).await.unwrap();
    let config = config(OWNER);
    Providers::new(move || Ok((None, registry.clone()))).refresh(&config).await;
    assert!(config.stopped.read().unwrap().contains("Stand-in"));
}

#[tokio::test]
async fn a_stored_key_is_replaced_or_removed_only_with_a_proof() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, registry) = served(&case, vault.path(), false).await;
    me.state.identity.attach(|| true);
    let address = provider(200, r#"{"data":[{"id":"m1"}]}"#).await;
    let first = json!({ "kind": "custom", "address": address, "key": "local-test-key-77aa" });
    let id = me.post("/api/model-setup/key", first).await["id"].clone();
    let other = json!({ "kind": "custom", "id": id, "address": address, "key": "other-test-key-88bb" });
    let moved = json!({ "kind": "custom", "id": id, "address": "http://127.0.0.1:1/v1", "unchecked": true });
    let gone = json!({ "id": id });
    for (path, body, reason) in [
        ("/api/model-setup/key", &other, "replace a stored key"),
        ("/api/model-setup/key", &moved, "remove a stored key"),
        ("/api/model-setup/remove", &gone, "remove a stored key"),
    ] {
        let reply = me.try_post(path, body.clone()).await;
        assert_eq!(reply.status(), 403, "{path}");
        assert_eq!(reply.json::<Value>().await.unwrap()["proof"], reason);
    }
    let kept = registry.list().into_iter().find(|view| view.has_key).expect("still there");
    assert_eq!(kept.tail.as_deref(), Some("77aa"));
    // With no key to lose, nothing is asked.
    let open = json!({ "kind": "custom", "address": provider(200, r#"{"data":[]}"#).await, "name": "Open one" });
    let open = me.post("/api/model-setup/key", open).await["id"].clone();
    me.post("/api/model-setup/remove", json!({ "id": open })).await;

    me.state.identity.proved();
    me.post("/api/model-setup/key", other).await;
    me.post("/api/model-setup/remove", gone).await;
    assert!(!registry.list().iter().any(|view| view.has_key));
}

/// A provider that answers only a request carrying `key`.
async fn locked(key: &'static str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let app = axum::Router::new().fallback(move |headers: axum::http::HeaderMap| async move {
        let sent = headers.get("authorization").and_then(|value| value.to_str().ok());
        if sent == Some(format!("Bearer {key}").as_str()) {
            (StatusCode::OK, r#"{"data":[{"id":"m1"}]}"#)
        } else {
            (StatusCode::UNAUTHORIZED, "{}")
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

#[tokio::test]
async fn a_blank_key_keeps_the_saved_one_for_its_own_address_only() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, registry) = served(&case, vault.path(), false).await;
    let address = locked("local-test-key-77aa").await;
    let first = json!({ "kind": "custom", "address": address, "key": "local-test-key-77aa" });
    let id = me.post("/api/model-setup/key", first).await["id"].clone();
    let renamed = json!({ "kind": "custom", "id": id, "address": address, "name": "Renamed" });
    let saved = me.post("/api/model-setup/key", renamed).await;
    assert_eq!((&saved["saved"], &saved["checked"]), (&json!(true), &json!(true)), "{saved}");

    // This one would accept the saved key, so the refusal shows that the key was never sent to it.
    let moved = json!({ "kind": "custom", "id": id, "address": locked("local-test-key-77aa").await });
    let reply = me.try_post("/api/model-setup/key", moved).await;
    assert_eq!(reply.status(), 422);
    let said: Value = reply.json().await.unwrap();
    assert!(said["detail"].as_str().unwrap().contains("paste it again"), "{said}");

    let kept = registry.list().into_iter().find(|view| view.has_key).expect("still there");
    assert_eq!((kept.name.as_str(), kept.tail.as_deref()), ("Renamed", Some("77aa")));
    assert_eq!(kept.endpoint, address);
}

#[tokio::test]
async fn words_that_are_no_address_are_refused_before_anything_is_asked() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, _) = served(&case, vault.path(), true).await;
    for address in ["not an address", "ftp://example.com", "localhost:1234"] {
        let reply = me.try_post("/api/model-setup/key", json!({ "kind": "custom", "address": address })).await;
        assert_eq!(reply.status(), 422, "{address}");
        let said: Value = reply.json().await.unwrap();
        assert!(said["detail"].as_str().unwrap().contains("That is not an address"), "{said}");
    }
}

#[tokio::test]
async fn one_service_under_two_names_is_listed_once() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let (me, registry) = served(&case, vault.path(), false).await;
    for view in registry.list() {
        registry.remove(&view.id).unwrap();
    }
    let address = provider(200, r#"{"data":[{"id":"m1"}]}"#).await;
    for (name, endpoint) in [("First", address.clone()), ("Second", address.replace("127.0.0.1", "localhost"))] {
        let input = agent_engine::ProviderInput {
            kind: Some(agent_engine::registry::Kind::Custom),
            name: Some(name.into()),
            endpoint: Some(endpoint),
            ..Default::default()
        };
        registry.save(input).await.unwrap();
    }
    let found = me.get("/api/models").await;
    assert_eq!(found["models"], json!(["Local tools", "First · m1"]), "{found}");
}

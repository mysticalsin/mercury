//! Requests to an app's API.

mod common;

use std::sync::Arc;

use agent_engine::Risk;
use app_directory::*;
use common::*;
use serde_json::{Value, json};

async fn keyed(method: &str) -> (Vendor, tempfile::TempDir, Arc<Apps>, Connection) {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    let connection = connected(
        apps.connect("me", "Acme Desk", method, &values(&[("token", KEY)]))
            .await
            .unwrap(),
    );
    (vendor, dir, apps, connection)
}

async fn get(apps: &Arc<Apps>, connection: &Connection, path: &str) -> Result<Answer> {
    apps.request("me", &connection.id, "GET", path, &values(&[]), None)
        .await
}

#[tokio::test]
async fn a_key_is_proven_before_it_is_stored() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    for (method, wrong) in [("key", "wrong-key"), ("path", "wrong-key")] {
        let error = apps
            .connect("me", "Acme Desk", method, &values(&[("token", wrong)]))
            .await
            .unwrap_err();
        assert_eq!(error, Error::SignIn("Acme Desk".into()), "{method}");
    }
    assert_eq!(
        apps.connect("me", "Acme Desk", "key", &values(&[]))
            .await
            .unwrap_err(),
        Error::Invalid("Enter token.".into())
    );
    assert!(
        apps.connect("me", "Nobody", "key", &values(&[]))
            .await
            .is_err()
    );
    assert!(apps.list("me").is_empty());
    let connection = connected(
        apps.connect("me", "Acme Desk", "key", &values(&[("token", KEY)]))
            .await
            .unwrap(),
    );
    assert_eq!(connection.account.as_deref(), Some("Ada"));
}

#[tokio::test]
async fn a_request_carries_the_credential_and_hides_it_in_the_answer() {
    let (vendor, _dir, apps, connection) = keyed("key").await;
    let answer = apps
        .request(
            "me",
            &connection.id,
            "GET",
            "/echo",
            &values(&[("q", "a b&c"), ("x", "é")]),
            None,
        )
        .await
        .unwrap();
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(
        body,
        json!({ "method": "GET", "query": { "q": "a b&c", "x": "é" }, "key": "[hidden]", "accept": "application/json" })
    );
    assert_eq!(vendor.mock().seen.last().unwrap().1["x-key"], KEY);
    let missing = get(&apps, &connection, "/missing").await.unwrap();
    assert_eq!(
        (missing.status, missing.body.as_str()),
        (404, "{\"message\":\"no such item\"}")
    );
    let sent = apps
        .request(
            "me",
            &connection.id,
            "POST",
            "/drafts",
            &values(&[]),
            Some(json!({ "a": 1 })),
        )
        .await
        .unwrap();
    assert_eq!((sent.status, sent.body.as_str()), (201, "{\"a\":1}"));
}

#[tokio::test]
async fn a_name_and_password_are_hidden_the_way_they_travel() {
    let (_vendor, _dir, apps, connection) = keyed("basic").await;
    let answer = get(&apps, &connection, "/headers").await.unwrap();
    assert_eq!(answer.body, "Basic [hidden]");
}

#[tokio::test]
async fn requests_stay_on_the_apps_hosts() {
    let (vendor, _dir, apps, connection) = keyed("key").await;
    let before = vendor.mock().seen.len();
    for path in [
        "//evil.com/x",
        "https://evil.com/x",
        "http://127.0.0.1:1/x",
        "/../register",
        "/a/%2e%2e/%2e%2e/register",
        "/me?x=1",
        "/me#x",
        "@evil.com/",
        "/\\evil.com",
    ] {
        assert!(
            matches!(get(&apps, &connection, path).await, Err(Error::Refused(_))),
            "{path}"
        );
    }
    assert!(
        apps.request(
            "me",
            &connection.id,
            "GET",
            "/me",
            &values(&[("_method", "DELETE")]),
            None
        )
        .await
        .is_err()
    );
    assert!(
        apps.request(
            "me",
            &connection.id,
            "GET",
            "/me",
            &values(&[]),
            Some(json!({}))
        )
        .await
        .is_err()
    );
    assert!(
        apps.request("me", &connection.id, "TRACE", "/me", &values(&[]), None)
            .await
            .is_err()
    );
    assert_eq!(vendor.mock().seen.len(), before, "nothing was sent");
    assert_eq!(
        get(&apps, &connection, "/away").await.unwrap_err(),
        Error::Redirected("127.0.0.1".into())
    );
}

#[tokio::test]
async fn slow_oversized_and_binary_answers_are_refused() {
    let (_vendor, _dir, apps, connection) = keyed("key").await;
    let started = std::time::Instant::now();
    assert_eq!(
        get(&apps, &connection, "/slow").await.unwrap_err(),
        Error::Timeout("127.0.0.1".into())
    );
    assert!(started.elapsed().as_secs() < 8);
    assert_eq!(
        get(&apps, &connection, "/huge").await.unwrap_err(),
        Error::TooLarge("127.0.0.1".into())
    );
    assert!(
        get(&apps, &connection, "/file")
            .await
            .unwrap_err()
            .to_string()
            .contains("a file")
    );
}

#[tokio::test]
async fn one_closed_path_is_not_a_lost_connection() {
    let (_vendor, _dir, apps, connection) = keyed("key").await;
    assert_eq!(
        get(&apps, &connection, "/closed").await.unwrap().status,
        401
    );
    assert_eq!(
        apps.get("me", &connection.id).unwrap().status,
        Status::Connected
    );
}

#[tokio::test]
async fn a_secret_in_the_address_never_shows() {
    let (_vendor, _dir, apps, connection) = keyed("path").await;
    assert_eq!(get(&apps, &connection, "/me").await.unwrap().status, 200);
    let tools = serde_json::to_string(&apps.tools("me", &connection.id).await.unwrap()).unwrap();
    assert!(!tools.contains(KEY));
    for path in ["/away", "/slow", "/huge"] {
        assert!(
            !get(&apps, &connection, path)
                .await
                .unwrap_err()
                .to_string()
                .contains(KEY)
        );
    }
    // GET sends messages in such an API, so only the named paths count as reading.
    assert_eq!(
        apps.risk("me", &connection.id, "GET", "/me").unwrap(),
        Risk::Read
    );
    assert_eq!(
        apps.risk("me", &connection.id, "GET", "/sendMessage")
            .unwrap(),
        Risk::High
    );
    let refused = apps
        .call(
            "me",
            &connection.id,
            "acme_desk_read",
            &json!({ "path": "/sendMessage" }),
        )
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("acme_desk_change"),
        "{refused}"
    );
}

#[tokio::test]
async fn an_explanation_never_repeats_the_credential() {
    let (vendor, dir, apps, keyed) = keyed("key").await;
    let signed = signed_in(&apps, "mcp").await;
    vendor.mock().chatty = true;
    let mut words = Vec::new();
    for id in [&keyed.id, &signed.id] {
        words.push(apps.check("me", id).await.unwrap().error.unwrap());
        let file = dir.path().join(format!(".rain/connections/{id}.json"));
        words.push(std::fs::read_to_string(file).unwrap());
    }
    // Renewing the sign-in fails too, with the renewal token in the explanation.
    vendor.mock().access.clear();
    words.push(
        apps.call("me", &signed.id, "acme_desk_2__look", &json!({}))
            .await
            .unwrap_err()
            .to_string(),
    );
    for (method, given) in [
        ("key", values(&[("token", KEY)])),
        (
            "client",
            values(&[("client_id", "own"), ("client_secret", "own-secret")]),
        ),
    ] {
        let error = apps.connect("me", "Acme Desk", method, &given).await;
        words.push(error.unwrap_err().to_string());
    }
    for text in words {
        assert!(text.contains("[hidden]"), "{text}");
        for secret in [KEY, "access-token", "refresh-token", "own-secret"] {
            assert!(!text.contains(secret), "{text}");
        }
    }
}

/// Not a test of its own: the next one starts this binary again behind a proxy that does not exist.
#[tokio::test]
async fn behind_a_proxy() {
    if std::env::var("BEHIND_A_PROXY").is_ok() {
        keyed("key").await;
    }
}

#[test]
fn a_request_to_this_computer_never_goes_through_a_proxy() {
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "behind_a_proxy"])
        .env("BEHIND_A_PROXY", "1")
        .env("http_proxy", "http://127.0.0.1:9")
        .env_remove("no_proxy")
        .env_remove("NO_PROXY")
        .output()
        .unwrap();
    let words = String::from_utf8_lossy(&child.stdout);
    assert!(
        child.status.success() && words.contains("1 passed"),
        "{words}"
    );
}

#[tokio::test]
async fn credentials_inside_a_form() {
    let vendor = Vendor::start(Era::Modern).await;
    let dir = tempfile::tempdir().unwrap();
    let apps = vendor.apps(dir.path());
    assert!(
        apps.connect(
            "me",
            "Acme Desk",
            "form",
            &values(&[("user", "acme-user-01"), ("secret", "bad")])
        )
        .await
        .is_err()
    );
    let connection = connected(
        apps.connect(
            "me",
            "Acme Desk",
            "form",
            &values(&[("user", "acme-user-01"), ("secret", KEY)]),
        )
        .await
        .unwrap(),
    );
    // A caller cannot replace the credential.
    let answer = apps
        .request(
            "me",
            &connection.id,
            "POST",
            "",
            &values(&[]),
            Some(json!({ "type": "report", "credentials": { "user": "x" } })),
        )
        .await
        .unwrap();
    assert_eq!(answer.body, "{\"code\":200,\"type\":\"report\"}");
    assert!(get(&apps, &connection, "").await.is_err());
    let names: Vec<String> = apps
        .tools("me", &connection.id)
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, ["acme_desk_change"]);
}

#[tokio::test]
async fn tools_hold_the_class_they_were_approved_for() {
    let (vendor, _dir, apps, connection) = keyed("key").await;
    let tools = apps.tools("me", &connection.id).await.unwrap();
    let classes: Vec<(&str, Risk)> = tools.iter().map(|t| (t.name.as_str(), t.risk)).collect();
    assert_eq!(
        classes,
        [
            ("acme_desk_read", Risk::Read),
            ("acme_desk_write", Risk::Write),
            ("acme_desk_change", Risk::High)
        ]
    );
    assert!(
        tools[0].description.contains("127.0.0.1")
            && tools[0].input_schema["properties"].get("method").is_none()
    );

    let call = |tool: &'static str, input: Value| {
        let (apps, id) = (apps.clone(), connection.id.clone());
        async move { apps.call("me", &id, tool, &input).await }
    };
    assert!(
        call(
            "acme_desk_read",
            json!({ "path": "/echo", "query": { "n": 5 } })
        )
        .await
        .unwrap()
        .content
        .contains("\"n\":\"5\"")
    );
    assert!(
        call(
            "acme_desk_write",
            json!({ "path": "/drafts", "method": "POST", "body": { "a": 1 } })
        )
        .await
        .is_ok()
    );
    let before = vendor.mock().seen.len();
    for (tool, input) in [
        (
            "acme_desk_read",
            json!({ "path": "/drafts", "method": "POST" }),
        ),
        (
            "acme_desk_read",
            json!({ "path": "/me", "method": "DELETE" }),
        ),
        (
            "acme_desk_write",
            json!({ "path": "/me", "method": "DELETE" }),
        ),
        (
            "acme_desk_write",
            json!({ "path": "/drafts/1", "method": "POST" }),
        ),
    ] {
        assert!(
            matches!(call(tool, input.clone()).await, Err(Error::Refused(_))),
            "{tool} {input}"
        );
    }
    assert!(matches!(
        call("acme_desk_other", json!({})).await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(vendor.mock().seen.len(), before, "nothing was sent");
    let missing = call("acme_desk_read", json!({ "path": "/missing" }))
        .await
        .unwrap();
    assert!(missing.is_error && missing.content.starts_with("HTTP 404"));
}

#[tokio::test]
async fn a_key_can_be_replaced() {
    let (_vendor, _dir, apps, connection) = keyed("key").await;
    assert_eq!(
        apps.reconnect("me", &connection.id, &values(&[("token", "bad")]))
            .await
            .unwrap_err(),
        Error::SignIn("Acme Desk".into())
    );
    // The working key stays when the new one fails.
    assert_eq!(get(&apps, &connection, "/me").await.unwrap().status, 200);
    let same = connected(
        apps.reconnect("me", &connection.id, &values(&[("token", KEY)]))
            .await
            .unwrap(),
    );
    assert_eq!(same.id, connection.id);
    assert_eq!(same.connected, connection.connected);
}

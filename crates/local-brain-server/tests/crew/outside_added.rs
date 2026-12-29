//! An outside agent added from the window: a yes, its own description, a sealed key, and removal.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use crew_core::Config;
use serde_json::{Value, json};

use crate::case::{Case, OWNER, config, refused};

type Seen = Arc<Mutex<Vec<String>>>;

/// A small agent server of our own. `moved` sends every message on to another address.
fn server(schemes: Value, moved: Option<String>) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let locked = schemes.as_object().is_some_and(|all| !all.is_empty());
    let mut card = json!({"name": "Echo", "url": format!("{origin}/a2a"), "description": "Repeats text.",
        "securitySchemes": schemes});
    if locked {
        card["security"] = json!([{"key": []}]);
    }
    let seen: Seen = Arc::default();
    let requests = seen.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().map_while(Result::ok) {
            let (mut request, mut buffer) = (String::new(), [0; 8192]);
            while !request.contains("\r\n\r\n") || (request.starts_with("POST") && !request.ends_with('}')) {
                let size = stream.read(&mut buffer).unwrap();
                request += &String::from_utf8_lossy(&buffer[..size]);
            }
            let message = request.starts_with("POST");
            let mut body = card.clone();
            if message {
                let sent: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
                let parts = json!([{"kind": "text", "text": "Fixture reply"}]);
                body = json!({"id": sent["id"], "result": {"kind": "message", "role": "agent", "parts": parts}});
            }
            requests.lock().unwrap().push(request);
            let body = body.to_string();
            let status = match &moved {
                Some(to) if message => format!("307 Moved\r\nlocation: {to}"),
                _ => "200 OK".into(),
            };
            let head = format!("HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {}", body.len());
            let _ = stream.write_all(format!("{head}\r\n\r\n{body}").as_bytes());
        }
    });
    (origin, seen)
}

fn bearer() -> Value {
    json!({"key": {"type": "http", "scheme": "bearer"}})
}

#[tokio::test]
async fn a_yes_shows_what_it_says_and_its_key_goes_only_to_it() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let (origin, seen) = server(bearer(), None);
    let (url, card) = (format!("/api/w/{wid}/outside"), format!("{origin}/card.json"));
    let look = format!("/api/w/{wid}/outside-look");

    // Nothing is asked of the server before the yes.
    refused(me.try_post(&look, json!({"url": card})).await, 403).await;
    assert!(seen.lock().unwrap().is_empty());
    let about = me.post(&look, json!({"url": card, "allow": true})).await;
    assert_eq!((&about["name"], &about["wants"]), (&json!("Echo"), &json!(["bearer"])));
    assert!(me.get(&format!("/api/w/{wid}")).await["entries"].as_array().unwrap().iter().all(|e| e["kind"] != "outside"));

    let asks = refused(me.try_post(&url, json!({"url": card, "allow": true})).await, 422).await;
    assert_eq!(asks, "This agent asks for a key. Choose how to sign in and paste it.");
    let add = json!({"url": card, "allow": true, "method": "bearer", "key": "secret-fixture-key"});
    let agent = me.post(&url, add).await;
    let shown = format!("{agent}{}", me.get(&format!("/api/w/{wid}")).await);
    for hidden in ["secret-fixture-key", "rain-lock", "keychain:"] {
        assert!(!shown.contains(hidden), "{hidden}");
    }
    let stored = case.open(&wid, crate::case::OWNER, |ctx| ctx.all("outside"));
    assert!(!stored[0].text("key").is_empty() && !stored[0].view().to_string().contains("secret-fixture-key"));

    let download = me.get(&format!("/api/w/{wid}/export")).await.to_string();
    for hidden in ["secret-fixture-key", "keychain:", "\"key\":", "keyField"] {
        assert!(download.contains("Echo") && !download.contains(hidden), "{hidden}: {download}");
    }

    // Each read of its description has one row when it leaves and one for how it ended.
    let reads = me.get("/api/actions?kind=web%20read").await["entries"].as_array().unwrap().clone();
    let ended = |how: &str| reads.iter().filter(|row| row["outcome"] == how).count();
    assert_eq!((ended("started"), ended("done"), reads.len()), (3, 3, 6), "{reads:?}");

    let endpoint = format!("{url}/{}", agent["id"].as_str().unwrap());
    assert_eq!(me.post(&endpoint, json!({"prompt": "Review"})).await["result"], "Fixture reply");
    let requests = seen.lock().unwrap().clone();
    let signed = |r: &String| r.to_lowercase().contains("authorization: bearer secret-fixture-key");
    assert!(signed(requests.last().unwrap()));
    assert!(requests.iter().filter(|r| r.starts_with("GET")).all(|r| !signed(r)));

    let rows = me.get("/api/actions?kind=setting").await["entries"].to_string();
    assert!(rows.contains("127.0.0.1") && rows.contains("allowed by you"), "{rows}");

    me.act(&wid, "outside.remove", json!({"id": agent["id"], "version": agent["version"]})).await;
    let before = seen.lock().unwrap().len();
    refused(me.try_post(&endpoint, json!({"prompt": "Again"})).await, 404).await;
    assert_eq!(seen.lock().unwrap().len(), before);
}

#[tokio::test]
async fn a_redirect_to_another_address_is_refused_and_gets_nothing() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let (elsewhere, reached) = server(json!({}), None);
    let (origin, _) = server(bearer(), Some(format!("{elsewhere}/a2a")));
    let url = format!("/api/w/{wid}/outside");
    let add = json!({"url": format!("{origin}/card.json"), "allow": true, "method": "bearer", "key": "k-1"});
    let agent = me.post(&url, add).await;
    let endpoint = format!("{url}/{}", agent["id"].as_str().unwrap());
    let message = refused(me.try_post(&endpoint, json!({"prompt": "Review"})).await, 422).await;
    assert_eq!(message, "Outside agent returned HTTP 307.");
    assert!(reached.lock().unwrap().is_empty());
}

#[tokio::test]
async fn on_device_only_asks_before_anything_goes_to_another_computer() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let config = Config { vault: Some(vault.path().into()), ..config(OWNER) };
    let me = case.serve_with(config, 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
    let wid = made["id"].as_str().unwrap();
    let card = json!({"url": "https://agent.example.com/card.json", "allow": true});
    for route in ["outside-look", "outside"] {
        let reply = me.try_post(&format!("/api/w/{wid}/{route}"), card.clone()).await;
        assert_eq!(reply.status(), 403, "{route}");
        let asked: Value = reply.json().await.unwrap();
        assert_eq!(asked["ask"], "https://agent.example.com/card.json", "{asked}");
    }
    // Nothing left this computer, so the record says nothing was read.
    let reads = me.get("/api/actions?kind=web%20read").await["entries"].clone();
    assert_eq!(reads, json!([]));
}

#[tokio::test]
async fn a_sign_in_that_is_not_built_is_not_offered() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let (origin, _) = server(json!({"key": {"type": "oauth2"}}), None);
    let ask = json!({"url": format!("{origin}/card.json"), "allow": true});
    let message = refused(me.try_post(&format!("/api/w/{wid}/outside-look"), ask).await, 422).await;
    assert_eq!(message, "This agent asks for a way to sign in that Mercury does not have.");
}

#[tokio::test]
async fn a_sign_in_the_agent_does_not_ask_for_is_refused() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let (origin, _) = server(bearer(), None);
    let url = format!("/api/w/{wid}/outside");
    let add = json!({"url": format!("{origin}/card.json"), "allow": true, "method": "apiKey", "key": "k-1"});
    let message = refused(me.try_post(&url, add).await, 422).await;
    assert_eq!(message, "This agent asks for a bearer token. Choose that under How it signs you in.");
}

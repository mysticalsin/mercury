//! Outside agents over a real loopback listener.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crew_core::outside::{Access, Card, Message, ask, load_card};
use crew_core::{Config, Result};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::case::{Case, OWNER, denied, rev};

/// Serves one reply per request. `"ID"` and `"BASE"` in a reply become the request id and the server's address.
async fn agent(replies: Vec<(u16, Value)>) -> (Config, String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let (requests, address, mut replies) = (seen.clone(), base.clone(), VecDeque::from(replies));
    tokio::spawn(async move {
        while let Some((status, body)) = replies.pop_front() {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = String::new();
            loop {
                let mut buffer = vec![0; 65_536];
                let size = stream.read(&mut buffer).await.unwrap();
                request += &String::from_utf8_lossy(&buffer[..size]);
                let Some((head, body)) = request.split_once("\r\n\r\n") else { continue };
                let length = head.to_lowercase().split_once("content-length: ").map(|(_, rest)| {
                    rest.lines().next().unwrap().trim().parse::<usize>().unwrap()
                });
                if body.len() >= length.unwrap_or(0) {
                    break;
                }
            }
            let sent: Value = request.split_once("\r\n\r\n").and_then(|(_, b)| serde_json::from_str(b).ok()).unwrap_or_default();
            let body = body.to_string().replace("\"ID\"", &sent["id"].to_string()).replace("BASE", &address);
            requests.lock().unwrap().push(request);
            let head = format!("HTTP/1.1 {status} X\r\nlocation: /next\r\nconnection: close\r\ncontent-length: {}", body.len());
            let _ = stream.write_all(format!("{head}\r\n\r\n{body}").as_bytes()).await;
        }
    });
    (Config { agent_origins: vec![base.clone()], ..Config::default() }, base, seen)
}

fn card(url: &str) -> Card {
    serde_json::from_value(json!({"url": url, "operator": "Desk"})).unwrap()
}

async fn load(status: u16, body: Value) -> Result<Value> {
    let (config, base, _) = agent(vec![(status, body)]).await;
    load_card(&config, &card(&format!("{base}/card.json"))).await
}

#[tokio::test]
async fn a_card_is_read_without_credentials_and_kept_to_one_origin() {
    let good = json!({"name": "Echo", "url": "BASE/a2a", "description": "Repeats text."});
    let (config, base, seen) = agent(vec![(200, good)]).await;
    let saved = load_card(&config, &card(&format!("{base}/card.json"))).await.unwrap();
    let expected = json!({
        "name": "Echo", "url": format!("{base}/card.json"), "operator": "Desk", "endpoint": format!("{base}/a2a"),
        "description": "Repeats text.",
    });
    assert_eq!(saved, expected);
    let request = seen.lock().unwrap()[0].to_lowercase();
    assert!(request.starts_with("get /card.json") && !request.contains("authorization") && !request.contains("cookie"));

    denied(403, load_card(&config, &card("https://example.invalid/card.json")).await);
    denied(403, load_card(&Config::default(), &card(&format!("{base}/card.json"))).await);
    let refused = [
        (json!({"name": "A", "url": "BASE/a", "security": [{"key": []}]}), "This agent asks for a key. Choose how to sign in and paste it."),
        (json!({"name": "A"}), "Missing agent endpoint."),
        (json!({"name": " ", "url": "BASE/a"}), "Missing agent name."),
        (json!({"name": "A", "url": "BASE/a", "preferredTransport": "GRPC"}), "Only JSON-RPC Agent Cards are supported."),
        (json!([]), "Expected an Agent Card or message response."),
        (json!({"name": "A".repeat(800_001)}), "Agent response is too large."),
    ];
    for (body, message) in refused {
        assert_eq!(denied(422, load(200, body).await), message);
    }
    assert_eq!(denied(403, load(200, json!({"name": "A", "url": "https://example.invalid/a"})).await), "This Agent Card origin is not enabled by the local operator.");
    assert_eq!(denied(422, load(302, json!({})).await), "Outside agent returned HTTP 302.");
}

#[tokio::test]
async fn a_message_needs_a_direct_text_reply_to_the_same_request() {
    let reply = |parts: Value| json!({"id": "ID", "result": {"kind": "message", "role": "agent", "parts": parts}});
    let answers = [
        (reply(json!([{"kind": "text", "text": "One"}, {"kind": "text", "text": "Two"}])), Ok("One\nTwo")),
        (reply(json!([{"kind": "file", "file": {}}])), Err("Unsupported reply format.")),
        (reply(json!([])), Err("Unsupported reply format.")),
        (reply(json!([{"kind": "text", "text": "  "}])), Err("The agent returned an empty message.")),
        (json!({"id": "other", "result": {}}), Err("The outside agent did not confirm this request.")),
        (json!({"id": "ID", "error": {"code": 1}}), Err("The outside agent did not confirm this request.")),
        (
            json!({"id": "ID", "result": {"kind": "task"}}),
            Err("Only direct text replies are supported. The agent may have received the message."),
        ),
    ];
    let message: Message = serde_json::from_value(json!({"prompt": "Hello"})).unwrap();
    for (body, expected) in answers {
        let (config, base, seen) = agent(vec![(200, body)]).await;
        let result = ask(&config, &format!("{base}/a2a"), &message, &Access::default(), || Ok(())).await.map_err(|e| e.message);
        assert_eq!(result.as_deref().map_err(String::as_str), expected);
        let request = seen.lock().unwrap()[0].clone();
        assert!(request.contains(r#""parts":[{"kind":"text","text":"Hello"}]"#), "{request}");
        assert!(!request.contains(OWNER));
    }
}

#[test]
fn disconnecting_removes_the_private_conversation() {
    let case = Case::new();
    let agent = case.seed(OWNER, "outside", json!({"name": "Echo"}), "private");
    let other = case.seed(OWNER, "outside", json!({"name": "Other"}), "private");
    for id in [&agent.id, &other.id] {
        case.seed(OWNER, "outsideTurn", json!({"agent": id, "prompt": "Hi", "text": "Hello"}), "private");
    }
    case.act("outside.remove", rev(&agent));
    let left = case.items("outsideTurn");
    assert_eq!((left.len(), left[0].text("agent")), (1, &*other.id));
}

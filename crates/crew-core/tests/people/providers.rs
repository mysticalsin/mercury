//! The model check talks to a real listener on this computer.

use std::sync::{Arc, Mutex};

use crew_core::model_status::{check, labels};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Answers every request with `status` and `body`, and keeps the request lines.
async fn provider(status: u16, body: Value) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let requests = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = vec![0; 4096];
            let size = stream.read(&mut buffer).await.unwrap();
            let request = String::from_utf8_lossy(&buffer[..size]).to_string();
            requests.lock().unwrap().push(request);
            let body = body.to_string();
            let head = format!("HTTP/1.1 {status} X\r\nlocation: /elsewhere\r\nconnection: close\r\ncontent-length: {}", body.len());
            stream.write_all(format!("{head}\r\n\r\n{body}").as_bytes()).await.unwrap();
        }
    });
    (base, seen)
}

#[tokio::test]
async fn no_unrequested_model_names_and_no_contacts_when_disabled() {
    let installed = json!({"models": [{"name": "example:latest"}, {"name": "test:2"}, {"name": "unlisted"}]});
    let (base, seen) = provider(200, installed).await;
    let disabled = check(&labels([]), &base).await;
    assert_eq!(disabled, json!({"status": "disabled", "enabled": false, "available": [], "missing": []}));
    assert!(seen.lock().unwrap().is_empty());
    let models = labels(["example", "test:2", " test:2 ", ""]);
    assert_eq!(models, ["Local tools", "Ollama · example", "Ollama · test:2"]);
    let ready = check(&models, &base).await;
    assert_eq!((&ready["available"], &ready["status"]), (&json!(["example", "test:2"]), &json!("ready")));
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(seen.lock().unwrap()[0].starts_with("GET /api/tags HTTP/1.1\r\n"));
    let partial = check(&[models, vec!["Ollama · absent".into()]].concat(), &base).await;
    assert_eq!((&partial["status"], &partial["missing"]), (&json!("partial"), &json!(["absent"])));
    assert!(!partial.to_string().contains("unlisted"));
    assert_eq!(check(&["Ollama · absent".into()], &base).await["status"], "missing");
}

#[tokio::test]
async fn unreachable_and_malformed_provider() {
    let wanted = ["Ollama · test".to_string()];
    for (status, body, expected) in [
        (200, json!({}), "invalid"),
        (200, json!({"models": [null]}), "invalid"),
        (200, json!({"models": [{"name": 5}]}), "invalid"),
        (200, json!({"models": []}), "missing"),
        (200, json!({"models": null}), "invalid"),
        (503, json!({}), "disconnected"),
        (302, json!({}), "disconnected"),
    ] {
        let (base, seen) = provider(status, body).await;
        let result = check(&wanted, &base).await;
        assert_eq!((&result["status"], &result["available"]), (&json!(expected), &json!([])));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
    let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    assert_eq!(check(&wanted, &format!("http://127.0.0.1:{port}")).await["status"], "disconnected");
}

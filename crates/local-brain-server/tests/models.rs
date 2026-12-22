//! Choosing a model, asking with it and what the person sees when it fails.

use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use local_brain_server::{AppState, build_router};
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

async fn mercury(root: &Path) -> String {
    let vault = WorkspaceVault::open_or_init(root, "Models").unwrap();
    serve(build_router(AppState::new(vault, "local-brain".into(), "http://127.0.0.1:1".into()), None)).await
}

/// An Ollama that records questions. An empty answer makes it fail.
#[derive(Clone, Default)]
struct Ollama {
    answer: Arc<Mutex<String>>,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Ollama {
    async fn start(&self) -> String {
        let me = self.clone();
        let chat = move |Json(body): Json<Value>| async move {
            me.asked.lock().unwrap().push(body);
            let answer = me.answer.lock().unwrap().clone();
            if answer.is_empty() {
                return (StatusCode::BAD_REQUEST, json!({ "error": "the model is broken" }).to_string());
            }
            let text = json!({ "message": { "role": "assistant", "content": answer }, "done": false });
            let done = json!({ "message": { "role": "assistant", "content": "" }, "done": true, "done_reason": "stop" });
            (StatusCode::OK, format!("{text}\n{done}\n"))
        };
        let tags = json!({ "models": [{ "name": "small:1b", "capabilities": ["completion"] }] });
        serve(
            Router::new()
                .route("/api/tags", get(move || async move { Json(tags) }))
                .route("/api/show", post(|| async { Json(json!({ "capabilities": ["completion"] })) }))
                .route("/api/chat", post(chat)),
        )
        .await
    }

    fn says(&self, answer: &str) {
        *self.answer.lock().unwrap() = answer.into();
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

async fn send(base: &str, path: &str, body: Value) -> (u16, Value) {
    let reply = reqwest::Client::new().post(format!("{base}{path}")).json(&body).send().await.unwrap();
    (reply.status().as_u16(), reply.json().await.unwrap())
}

async fn status(base: &str) -> Value {
    reqwest::get(format!("{base}/api/connect/status")).await.unwrap().json().await.unwrap()
}

async fn with_note(base: &str) {
    let note = json!({ "title": "Offsite plan", "body": "The offsite is in Lisbon in June." });
    assert!(send(base, "/api/notes", note).await.0 < 300);
}

#[tokio::test]
async fn the_chosen_model_answers_and_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let base = mercury(dir.path()).await;
    let ollama = Ollama::default();
    let url = ollama.start().await;
    with_note(&base).await;
    assert_eq!(status(&base).await["activeLlm"]["provider"], "rust-local");

    let choice = json!({ "provider": "ollama", "endpoint": url, "model": "small:1b" });
    assert_eq!(send(&base, "/api/connect/llm", choice).await, (200, json!({ "ok": true })));
    let now = status(&base).await;
    assert_eq!(now["activeLlm"], json!({ "provider": "ollama", "endpoint": url, "model": "small:1b", "hasApiKey": false }));
    assert_eq!(now["localLlms"][0], json!({ "id": "ollama", "name": "Ollama", "endpoint": url, "online": true, "models": ["small:1b"] }));

    ollama.says("It is in Lisbon [1].");
    let (_, asked) = send(&base, "/api/agent/ask", json!({ "prompt": "Offsite plan" })).await;
    assert_eq!((&asked["reply"]["text"], &asked["reply"]["planner"]), (&json!("It is in Lisbon [1]."), &json!("Ollama · small:1b")));
    let sent = ollama.asked.lock().unwrap()[0].clone();
    assert!(sent["model"] == "small:1b" && sent.to_string().contains("Lisbon in June"), "{sent}");
    let (_, view) = send(&base, "/api/genui", json!({ "prompt": "Everything" })).await;
    assert_eq!((&view["summary"], &view["planner"]), (&json!("It is in Lisbon [1]."), &json!("Ollama · small:1b")));

    assert_eq!(status(&mercury(dir.path()).await).await["activeLlm"]["model"], "small:1b", "a restart keeps the choice");
    send(&base, "/api/connect/llm", json!({ "provider": "rust-local" })).await;
    let before = ollama.asked();
    let (_, asked) = send(&base, "/api/agent/ask", json!({ "prompt": "Offsite plan" })).await;
    assert_eq!((&asked["reply"]["planner"], ollama.asked()), (&json!("rust-local"), before));
}

#[tokio::test]
async fn a_failing_model_is_reported_and_not_replaced_in_silence() {
    let dir = tempfile::tempdir().unwrap();
    let base = mercury(dir.path()).await;
    let ollama = Ollama::default();
    let choice = json!({ "provider": "ollama", "endpoint": ollama.start().await, "model": "small:1b" });
    with_note(&base).await;
    send(&base, "/api/connect/llm", choice).await;

    let (_, asked) = send(&base, "/api/agent/ask", json!({ "prompt": "Offsite plan" })).await;
    let reply = &asked["reply"];
    let text = reply["text"].as_str().unwrap();
    assert!(text.starts_with("Ollama returned an error: ") && text.contains("the model is broken"), "{text}");
    assert!(text.contains("No model was used") && text.contains("Offsite plan"), "{text}");
    assert_eq!(reply["planner"], "rust-local");
    let traces = reply["toolCalls"].as_array().unwrap();
    assert!(traces.iter().any(|trace| trace["tool"] == "model" && trace["ok"] == false), "{traces:?}");

    let (_, view) = send(&base, "/api/genui", json!({ "prompt": "Everything" })).await;
    let summary = view["summary"].as_str().unwrap();
    assert!(summary.contains("the model is broken") && summary.contains("made without a model"), "{summary}");
}

#[tokio::test]
async fn a_remote_model_is_refused_in_on_device_only_mode_and_its_key_is_sealed() {
    let dir = tempfile::tempdir().unwrap();
    let base = mercury(dir.path()).await;
    with_note(&base).await;
    let choice = json!({ "provider": "anthropic", "endpoint": "http://127.0.0.1:11434", "model": "m", "api_key": "sk-ant-secret-1" });
    assert_eq!(send(&base, "/api/connect/llm", choice).await.0, 200);
    let now = status(&base).await["activeLlm"].clone();
    assert_eq!(now, json!({ "provider": "anthropic", "endpoint": "https://api.anthropic.com", "model": "m", "hasApiKey": true }));
    let saved = std::fs::read_to_string(dir.path().join(".rain/providers.json")).unwrap();
    assert!(!saved.contains("sk-ant-secret-1"));

    let (_, asked) = send(&base, "/api/agent/ask", json!({ "prompt": "Offsite plan" })).await;
    let traces = asked["reply"]["toolCalls"].as_array().unwrap();
    assert!(traces.iter().any(|trace| trace["tool"] == "privacy_guard"), "{traces:?}");
    let (_, view) = send(&base, "/api/genui", json!({ "prompt": "Everything" })).await;
    assert!(view["summary"].as_str().unwrap().starts_with("On-device only is on."), "{view}");
}

/// The settings page asks for this on every visit, so it may not reach any other provider.
#[tokio::test]
async fn the_connection_status_asks_only_the_local_servers() {
    let dir = tempfile::tempdir().unwrap();
    let base = mercury(dir.path()).await;
    let asked = Arc::new(Mutex::new(0));
    let count = asked.clone();
    let other = serve(Router::new().fallback(move || async move {
        *count.lock().unwrap() += 1;
        Json(json!({ "data": [{ "id": "m" }] }))
    }))
    .await;
    let choice = json!({ "provider": "custom", "endpoint": other, "model": "m", "api_key": "key" });
    assert_eq!(send(&base, "/api/connect/llm", choice).await.0, 200);
    let now = status(&base).await;
    let ids: Vec<_> = now["localLlms"].as_array().unwrap().iter().map(|probe| probe["id"].clone()).collect();
    assert_eq!((ids, *asked.lock().unwrap()), (vec![json!("ollama"), json!("lmstudio")], 0));
}

#[tokio::test]
async fn unusable_choices_are_explained() {
    let dir = tempfile::tempdir().unwrap();
    let base = mercury(dir.path()).await;
    for (choice, part) in [
        (json!({ "provider": "ollama" }), "name of a model"),
        (json!({ "provider": "mystery", "model": "m" }), "does not know"),
        (json!({ "provider": "custom", "model": "m" }), "address of the server"),
        (json!({ "provider": "custom", "model": "m", "endpoint": "https://10.0.0.1/v1" }), "private"),
    ] {
        let (code, body) = send(&base, "/api/connect/llm", choice).await;
        assert!(code == 400 && body["error"].as_str().unwrap().contains(part), "{body}");
    }
    assert_eq!(status(&base).await["activeLlm"]["provider"], "rust-local");
}

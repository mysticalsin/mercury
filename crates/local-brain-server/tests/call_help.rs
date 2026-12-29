//! Help during a call, over a real socket, with an invented call, invented sound and a stand-in for
//! the model.

use crate::speech as common;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::{SPEECH, eventually, tone};
use local_brain_server::{AppState, build_router};
use serde_json::{Value, json};
use voice::{CancellationToken, Engine, Models, Options, Recognizer, Result, Span, Speaker, Voice};
use workspace_core::WorkspaceVault;

/// Hears the next of the invented sentences in every finished piece of sound.
#[derive(Clone, Default)]
struct Script(Arc<Mutex<VecDeque<String>>>);

impl Engine for Script {
    fn choose(&self, _: Option<&str>, _: &str) -> Result<String> {
        Ok("script".into())
    }
    fn open(&self, _: &str, _: &str, _: CancellationToken) -> Result<Box<dyn Recognizer>> {
        Ok(Box::new(self.clone()))
    }
}

impl Recognizer for Script {
    fn hear(&mut self, audio: &[f32], first_version: bool) -> Result<Vec<Span>> {
        let text = if first_version { None } else { self.0.lock().unwrap().pop_front() };
        Ok(text.map(|text| Span { start: 0, end: audio.len() as u64 / 16, text }).into_iter().collect())
    }
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

/// An Ollama that records what it was asked.
#[derive(Clone, Default)]
struct Ollama {
    answer: Arc<Mutex<String>>,
    asked: Arc<Mutex<Vec<String>>>,
    /// The program passes its model on to a cloud.
    passes_on: Arc<std::sync::atomic::AtomicBool>,
}

impl Ollama {
    async fn start(&self) -> String {
        let me = self.clone();
        let chat = move |Json(body): Json<Value>| async move {
            me.asked.lock().unwrap().push(body.to_string());
            let answer = me.answer.lock().unwrap().clone();
            let text = json!({ "message": { "role": "assistant", "content": answer }, "done": false });
            let done = json!({ "message": { "role": "assistant", "content": "" }, "done": true, "done_reason": "stop" });
            (StatusCode::OK, format!("{text}\n{done}\n"))
        };
        let passes_on = self.passes_on.clone();
        let show = move || async move {
            let mut shown = json!({ "capabilities": ["completion"] });
            if passes_on.load(std::sync::atomic::Ordering::Relaxed) {
                shown["remote_host"] = json!("https://cloud.invalid");
            }
            Json(shown)
        };
        let tags = json!({ "models": [{ "name": "small:1b", "capabilities": ["completion"] }] });
        serve(
            Router::new()
                .route("/api/tags", get(move || async move { Json(tags) }))
                .route("/api/show", post(show))
                .route("/api/chat", post(chat)),
        )
        .await
    }
}

struct Call {
    base: String,
    model: Ollama,
    voice: Arc<Voice>,
    script: Script,
    id: String,
}

/// Mercury with two notes, a recording under way and, unless left out, a model on this computer.
async fn call(dir: &Path, with_model: bool) -> Call {
    let vault = WorkspaceVault::open_or_init(dir.join("vault"), "Test").unwrap();
    let mut state = AppState::new(vault, "local-brain".into(), "http://127.0.0.1:1".into());
    let script = Script::default();
    let voice = Voice::with(dir.join("voice"), Models::new(dir.join("models")), Arc::new(script.clone()));
    state.voice = voice.clone();
    let base = serve(build_router(state, None)).await;
    let id = voice.meetings.start(Options { consent: true, ..Options::default() }).unwrap().id;
    let call = Call { base, model: Ollama::default(), voice, script, id };
    for (title, body) in [
        ("Atlas licence pricing", "The Atlas license costs 12 euro per seat each month."),
        ("Offsite", "The offsite is in Lyon in May."),
    ] {
        let (status, saved) = call.send("POST", "notes", json!({ "title": title, "body": body })).await;
        assert!(status < 300, "{saved}");
    }
    if with_model {
        let choice = json!({ "provider": "ollama", "endpoint": call.model.start().await, "model": "small:1b" });
        assert_eq!(call.send("POST", "connect/llm", choice).await.0, 200);
    }
    call
}

impl Call {
    async fn text(&self, method: &str, path: &str, body: Value) -> (u16, String) {
        let request = reqwest::Client::new().request(method.parse().unwrap(), format!("{}/api/{path}", self.base));
        let request = request.header("X-Mercury", "local");
        let request = if body.is_null() { request } else { request.json(&body) };
        let reply = request.send().await.unwrap();
        (reply.status().as_u16(), reply.text().await.unwrap())
    }

    async fn send(&self, method: &str, path: &str, body: Value) -> (u16, Value) {
        let (status, text) = self.text(method, path, body).await;
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// The lines of an answer as they were sent.
    async fn ask(&self, question: &str) -> Vec<Value> {
        let (status, text) = self.text("POST", "call/ask", json!({ "question": question })).await;
        assert_eq!(status, 200, "{text}");
        text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    /// Somebody says one sentence, and it is written down.
    fn says(&self, speaker: Speaker, text: &str) {
        let before = self.voice.meetings.get(&self.id).unwrap().1.len();
        self.script.0.lock().unwrap().push_back(text.into());
        let sound = [tone(16_000, 2.0, 0.2), tone(16_000, 2.5, 0.0)].concat();
        self.voice.meetings.append(&self.id, speaker, SPEECH, &sound, None).unwrap();
        eventually("the sentence", || self.voice.meetings.get(&self.id).unwrap().1.len() > before);
    }

    fn quiet_for(&self, speaker: Speaker, seconds: f64) {
        self.voice.meetings.append(&self.id, speaker, SPEECH, &tone(16_000, seconds, 0.0), None).unwrap();
    }

    fn says_model(&self, answer: &str) {
        *self.model.answer.lock().unwrap() = answer.into();
    }

    fn asked(&self) -> String {
        self.model.asked.lock().unwrap().join("\n")
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_is_answered_from_the_notes_and_names_the_right_one() {
    let dir = tempfile::tempdir().unwrap();
    let call = call(dir.path(), true).await;
    call.says_model("It is 12 euro per seat each month [1].");
    let lines = call.ask("What does the Atlas license cost per seat?").await;
    assert_eq!((&lines[0]["kind"], &lines[0]["sources"][0]["title"]), (&json!("sources"), &json!("Atlas licence pricing")), "{lines:?}");
    assert_eq!(lines[1]["kind"], "text");
    assert_eq!(lines.last().unwrap()["text"], "It is 12 euro per seat each month [1].");
    assert!(call.asked().contains("[1] Atlas licence pricing"), "{}", call.asked());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_typed_question_the_last_words_of_the_person_are_asked() {
    let dir = tempfile::tempdir().unwrap();
    let call = call(dir.path(), false).await;
    let (status, refused) = call.send("POST", "call/ask", json!({})).await;
    assert!(status == 400 && refused["detail"].as_str().unwrap().contains("Type your question"), "{refused}");
    call.says(Speaker::You, "Where is the offsite in May?");
    let lines = call.ask("").await;
    assert_eq!(lines[0]["question"], "Where is the offsite in May?");
    assert_eq!(lines[0]["sources"][0]["title"], "Offsite");
    assert!(lines.last().unwrap()["note"].as_str().unwrap().contains("No model"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_just_said_reads_the_running_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let call = call(dir.path(), false).await;
    call.says(Speaker::You, "We start with the pricing.");
    call.says(Speaker::Others, "Good, go ahead.");
    let (status, answer) = call.send("GET", "call/said", Value::Null).await;
    assert_eq!(status, 200, "{answer}");
    let said = answer["said"].as_array().unwrap();
    assert!(said.contains(&json!({ "who": "You", "text": "We start with the pricing." })), "{said:?}");
    assert!(said.contains(&json!({ "who": "Others", "text": "Good, go ahead." })), "{said:?}");
    call.voice.meetings.stop(&call.id).unwrap();
    assert_eq!(call.send("GET", "call/said", Value::Null).await.0, 409);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_verdict_is_given_only_with_words_that_stand_in_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let call = call(dir.path(), true).await;
    let check = async |statement: &str| call.send("POST", "call/check", json!({ "statement": statement })).await.1;
    let none = check("Zebras migrate across glaciers.").await;
    assert_eq!((&none["verdict"], call.asked().is_empty()), (&json!("unknown"), true), "{none}");

    call.says_model(r#"{"verdict": "differs", "source": 1, "quote": "the license costs 30 euro per seat"}"#);
    let invented = check("The Atlas license costs 30 euro per seat.").await;
    assert_eq!(invented["verdict"], "unknown", "{invented}");

    call.says_model(r#"{"verdict": "differs", "source": 1, "quote": "costs 12 euro per seat"}"#);
    call.says(Speaker::Others, "The Atlas license costs 30 euro per seat.");
    let found = check("").await;
    assert_eq!(found["statement"], "The Atlas license costs 30 euro per seat.");
    assert_eq!((&found["verdict"], &found["source"]["title"]), (&json!("differs"), &json!("Atlas licence pricing")), "{found}");
    assert_eq!(found["quote"], "costs 12 euro per seat");
}

#[tokio::test(flavor = "multi_thread")]
async fn with_on_device_only_a_model_outside_is_not_asked_and_the_person_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let call = call(dir.path(), false).await;
    let choice = json!({ "provider": "anthropic", "model": "m", "api_key": "sk-ant-invented-1" });
    assert_eq!(call.send("POST", "connect/llm", choice).await.0, 200);
    let lines = call.ask("What does the Atlas license cost?").await;
    let note = lines.last().unwrap()["note"].as_str().unwrap();
    assert!(note.starts_with("On-device only is on."), "{lines:?}");
    assert_eq!(lines[0]["sources"][0]["title"], "Atlas licence pricing");

    // Nor is one that a program on this computer would pass on.
    call.model.passes_on.store(true, std::sync::atomic::Ordering::Relaxed);
    let choice = json!({ "provider": "ollama", "endpoint": call.model.start().await, "model": "small:1b" });
    assert_eq!(call.send("POST", "connect/llm", choice).await.0, 200);
    let lines = call.ask("What does the Atlas license cost?").await;
    assert!(lines.last().unwrap()["note"].as_str().unwrap().starts_with("On-device only is on."), "{lines:?}");
    assert_eq!(call.asked(), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_of_the_others_gets_one_suggestion_and_a_late_one_none() {
    let dir = tempfile::tempdir().unwrap();
    let call = call(dir.path(), true).await;
    call.says_model("Say it is 12 euro per seat each month.");
    call.says(Speaker::You, "What does the Atlas license cost per seat?");
    let (_, mine) = call.send("GET", "call/hint?after=0", Value::Null).await;
    assert_eq!(mine["hint"], Value::Null, "one's own question gets none: {mine}");

    let (status, saved) = call.send("POST", "notes", json!({ "title": "Atlas licence history", "body": "The Atlas license cost 9 euro per seat before." })).await;
    assert!(status < 300, "{saved}");
    call.says(Speaker::Others, "What does the Atlas license cost per seat?");
    let (_, found) = call.send("GET", "call/hint?after=1", Value::Null).await;
    assert_eq!(found["hint"]["text"], "Say it is 12 euro per seat each month.", "{found}");
    // The model is given one passage, so the note named is the one the sentence comes from.
    let asked = call.asked();
    assert!(asked.contains("[1] ") && !asked.contains("[2] "), "{asked}");
    let title = found["hint"]["title"].as_str().unwrap();
    assert!(asked.contains(&format!("[1] {title}:")), "{title}: {asked}");
    assert!(found["hint"]["left"].as_u64().unwrap() <= 10_000);
    assert_eq!(found["next"], 2);
    assert_eq!(call.send("GET", "call/hint?after=2", Value::Null).await.1["hint"], Value::Null);

    // The same question, looked at twelve seconds later.
    call.quiet_for(Speaker::Others, 12.0);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (_, late) = call.send("GET", "call/hint?after=1", Value::Null).await;
    assert_eq!(late["hint"], Value::Null, "{late}");
}

//! The speech routes over a real socket, with a real model.

#[path = "../../voice/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::routing::get;
use futures::StreamExt;
use local_brain_server::{AppState, build_router};
use reqwest::Client;
use serde_json::{Value, json};
use voice::{CancellationToken, Models, Voice, Whisper, models::Model};
use workspace_core::WorkspaceVault;

struct Server {
    base: String,
    http: Client,
    dir: tempfile::TempDir,
}

async fn serve(models: Option<Arc<Models>>) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let models = models.unwrap_or_else(|| Models::new(dir.path().join("models")));
    let voice = Voice::with(dir.path().join("voice"), models.clone(), Whisper::new(models));
    serve_voice(dir, voice).await
}

async fn serve_voice(dir: tempfile::TempDir, voice: Arc<Voice>) -> Server {
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut state = AppState::new(vault, "local-brain".into(), base.clone());
    state.voice = voice;
    tokio::spawn(async move { axum::serve(listener, build_router(state, None)).await.unwrap() });
    Server { base, http: Client::new(), dir }
}

impl Server {
    async fn call(&self, method: &str, path: &str, body: impl Into<reqwest::Body>) -> (u16, Value) {
        let request = self.http.request(method.parse().unwrap(), format!("{}/api/voice/{path}", self.base));
        let answer = request.header("X-Mercury", "local").body(body).send().await.unwrap();
        (answer.status().as_u16(), answer.json().await.unwrap())
    }

    async fn ok(&self, method: &str, path: &str, body: impl Into<reqwest::Body>) -> Value {
        let (status, answer) = self.call(method, path, body).await;
        assert_eq!(status, 200, "{method} {path}: {answer}");
        answer
    }

    async fn until(&self, path: &str, done: impl Fn(&Value) -> bool) -> Value {
        let started = Instant::now();
        loop {
            let value = self.ok("GET", path, "").await;
            if done(&value) {
                return value;
            }
            assert!(started.elapsed() < Duration::from_secs(90), "{path} stayed at {value}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clip_a_dictation_and_a_meeting() {
    let server = serve(Some(common::models().await)).await;
    let wav = include_bytes!("../../voice/tests/data/jfk.wav");
    let has_words = |value: &Value| value.as_str().unwrap().to_lowercase().contains("what your country can do for you");

    let clip = server.ok("POST", "transcribe?language=en", wav.to_vec()).await;
    assert!(has_words(&clip["text"]), "{clip}");
    assert!(clip["spans"][0]["end"].as_u64().unwrap() > 0);

    let id = server.ok("POST", "dictation", r#"{"model":"tiny.en","language":"en"}"#).await["id"].clone();
    let id = id.as_str().unwrap();
    let speech = common::kennedy();
    for start in (0..speech.len()).step_by(64_000) {
        // Repeated with a second of newer sound, as after a lost answer. The words must appear once.
        for length in [64_000, 64_000, 96_000] {
            let path = format!("dictation/{id}/audio?rate=16000&at={}", start / 32);
            let block = speech[start..speech.len().min(start + length)].to_vec();
            assert_eq!(server.ok("POST", &path, block).await["status"], "listening");
        }
    }
    let heard = server.ok("POST", &format!("dictation/{id}/stop"), "").await;
    assert!(has_words(&heard["text"]) && heard["status"] == "done", "{heard}");
    assert!(heard["text"].as_str().unwrap().split_whitespace().count() < 30, "{heard}");
    assert_eq!(server.call("POST", &format!("dictation/{id}/audio?rate=16000"), vec![0; 64]).await.0, 409);

    let options = json!({ "title": "Weekly", "language": "en", "stopAfterSilence": 600_000, "keepAudio": true });
    let meeting = server.ok("POST", "meetings", options.to_string()).await;
    assert_eq!((&meeting["status"], &meeting["model"]), (&json!("recording"), &json!("tiny.en")));
    let id = meeting["id"].as_str().unwrap();
    let audio = |speaker, at| format!("meetings/{id}/audio?rate=16000&speaker={speaker}&at={at}");
    server.ok("POST", &audio("you", 0), common::part(0.0, 3.2)).await;
    assert_eq!(server.ok("POST", &format!("meetings/{id}/pause"), "").await["status"], "paused");
    assert_eq!(server.ok("POST", &audio("you", 3_200), common::part(3.2, 7.8)).await["recorded"], 3_200);
    assert_eq!(server.ok("POST", &format!("meetings/{id}/resume"), "").await["status"], "recording");
    let state = server.ok("POST", &audio("others", 3_200), common::part(3.2, 7.8)).await;
    assert_eq!(state["recorded"], 7_800);
    assert!(state["levels"][1].as_f64().unwrap() > 0.3, "{state}");
    assert_eq!(server.ok("POST", &format!("meetings/{id}/stop"), "").await["status"], "transcribing");
    let done = server.until(&format!("meetings/{id}"), |v| v["meeting"]["status"] == "done").await;
    let count = done["lines"].as_array().unwrap().len();
    assert!(count >= 2 && done["meeting"]["lines"] == count, "{done}");
    assert_eq!(server.ok("GET", &format!("meetings/{id}?after={count}"), "").await["lines"], json!([]));
    let text = server.ok("GET", &format!("meetings/{id}/transcript"), "").await["text"].clone();
    assert!(text.as_str().unwrap().starts_with("You: And so"), "{text}");
    assert!(has_words(&json!(text.as_str().unwrap().split_once("\nOthers: ").unwrap().1)), "{text}");

    assert_eq!(server.ok("GET", "meetings", "").await["meetings"][0]["title"], "Weekly");
    assert_eq!(server.ok("DELETE", &format!("meetings/{id}/audio"), "").await["audioBytes"], 0);
    server.ok("DELETE", &format!("meetings/{id}"), "").await;
    assert_eq!(server.ok("GET", "meetings", "").await["meetings"], json!([]));
    assert_eq!(server.call("GET", &format!("meetings/{id}"), "").await.0, 404);
}

/// Counts the pieces it hears and takes a while for each.
struct Counting(Arc<AtomicUsize>);

impl voice::Engine for Counting {
    fn choose(&self, _: Option<&str>, _: &str) -> voice::Result<String> {
        Ok("counting".into())
    }
    fn open(&self, _: &str, _: &str, stop: CancellationToken) -> voice::Result<Box<dyn voice::Recognizer>> {
        Ok(Box::new(Counter(self.0.clone(), stop)))
    }
}

struct Counter(Arc<AtomicUsize>, CancellationToken);

impl voice::Recognizer for Counter {
    fn hear(&mut self, _: &[f32], _: bool) -> voice::Result<Vec<voice::Span>> {
        std::thread::sleep(Duration::from_millis(300));
        if self.1.is_cancelled() {
            return Err(voice::Error::Cancelled);
        }
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(vec![])
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_connection_stops_the_work() {
    let heard = Arc::new(AtomicUsize::new(0));
    let dir = tempfile::tempdir().unwrap();
    let voice = Voice::with(dir.path().into(), Models::new(dir.path()), Arc::new(Counting(heard.clone())));
    let server = serve_voice(dir, voice).await;
    let clip = common::kennedy().repeat(20);
    let work = server.call("POST", "transcribe?rate=16000", clip);
    assert!(tokio::time::timeout(Duration::from_secs(2), work).await.is_err(), "the clip was too short");
    tokio::time::sleep(Duration::from_millis(600)).await;
    let count = heard.load(Ordering::Relaxed);
    assert!(count > 0);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(heard.load(Ordering::Relaxed), count, "nobody waits for these words any more");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_model_is_listed_downloaded_stopped_and_deleted() {
    const SIZE: u64 = 4_000_000;
    static SMALL: [Model; 1] = [Model {
        id: "test",
        name: "Test",
        file: "file",
        bytes: SIZE,
        sha256: "never reached",
        english_only: true,
        quality: 1,
        speed: 1,
    }];
    let slow = || async {
        Body::from_stream(futures::stream::iter(0..80).then(|_| async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            Ok::<_, std::io::Error>(vec![0u8; 50_000])
        }))
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let source = format!("http://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, Router::new().route("/file", get(slow))).await.unwrap() });
    let files = tempfile::tempdir().unwrap();
    let server = serve(Some(Models::from_source(files.path(), &SMALL, &source))).await;

    let model = server.ok("GET", "models", "").await["models"][0].clone();
    assert_eq!((&model["status"], &model["bytes"], &model["downloaded"]), (&json!("available"), &json!(SIZE), &json!(0)));
    assert_eq!(server.ok("POST", "models/test/download", "").await["status"], "downloading");
    server.until("models", |v| v["models"][0]["downloaded"].as_u64().unwrap() > 200_000).await;
    let stopped = server.ok("DELETE", "models/test/download", "").await;
    assert_eq!(stopped["status"], "available");
    assert!(stopped["downloaded"].as_u64().unwrap() > 200_000);
    assert_eq!(server.ok("DELETE", "models/test", "").await["downloaded"], 0);
    assert_eq!(server.call("POST", "models/other/download", "").await.0, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_that_cannot_work_are_refused_with_a_reason() {
    let server = serve(None).await;
    let refused = async |method: &str, path: &str, body: Vec<u8>, status: u16, words: &str| {
        let (got, answer) = server.call(method, path, body).await;
        let detail = answer["detail"].as_str().unwrap_or_default();
        assert!(got == status && detail.contains(words), "{method} {path}: {got} {answer}");
    };
    refused("POST", "transcribe?rate=16000", vec![0; 320], 409, "Download").await;
    refused("POST", "transcribe", b"no wav".to_vec(), 422, "WAV").await;
    refused("POST", "transcribe?rate=16000&language=klingon", vec![0; 320], 422, "language").await;
    refused("POST", "transcribe?rate=16000", vec![0; 321], 422, "middle of a sample").await;
    refused("POST", "transcribe?rate=fast", vec![0; 320], 422, "Check the request").await;
    refused("POST", "meetings", b"{}".to_vec(), 409, "Download").await;
    refused("POST", "meetings", br#"{"colour":"red"}"#.to_vec(), 422, "colour").await;
    refused("POST", "meetings/..%2f..%2fvault/stop", vec![], 404, "does not exist").await;
    refused("GET", "dictation/none", vec![], 404, "ended").await;

    let http = reqwest::Client::new();
    let models = format!("{}/api/voice/models", server.base);
    let from = async |name: &str, value: &str| {
        http.get(&models).header(name, value).send().await.unwrap().status().as_u16()
    };
    assert_eq!(from("Origin", "https://example.com").await, 403);
    assert_eq!(from("Host", "example.com").await, 403);
    assert_eq!(from("Origin", "tauri://localhost").await, 200);
    refused("POST", "dictation/x/audio?rate=16000", vec![0; 5 << 20], 413, "too long").await;
    // Without the header of the app nothing starts, whatever sends the request.
    for path in ["models/tiny.en/download", "meetings", "dictation"] {
        let answer = http.post(format!("{}/api/voice/{path}", server.base)).send().await.unwrap();
        assert_eq!(answer.status(), 403, "{path}");
        assert_eq!(answer.json::<Value>().await.unwrap()["detail"], "Open the app to make changes.");
    }
    assert!(!server.dir.path().join("models").exists(), "nothing was downloaded");
    assert!(!server.dir.path().join("voice").exists(), "refusals leave nothing on disk");
}

//! Real models on a running Ollama:
//! `cargo test -p agent-engine live:: -- --ignored --nocapture --test-threads=1`

use std::sync::Mutex;

use agent_engine::ollama::Ollama;
use agent_engine::*;
use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use crate::providers::weather;

fn ollama() -> Ollama {
    let url = std::env::var("MERCURY_TEST_OLLAMA").unwrap_or_else(|_| "http://127.0.0.1:11434".into());
    Ollama::new("Ollama", &url, None).unwrap()
}

#[derive(Default)]
struct Weather {
    asked: Mutex<Vec<String>>,
    pieces: Mutex<Vec<String>>,
}

#[async_trait]
impl ToolHost for Weather {
    fn tools(&self) -> Vec<ToolSpec> {
        vec![weather()]
    }
    async fn judge(&self, _: &ToolCall) -> Verdict {
        Verdict::Ask
    }
    async fn call(&self, call: &ToolCall, _: &CancellationToken) -> ToolReply {
        self.asked.lock().unwrap().push(call.input["city"].as_str().unwrap_or_default().into());
        ToolReply { content: "17 degrees and heavy fog".into(), is_error: false }
    }
    fn event(&self, event: RunEvent) {
        if let RunEvent::Delta(Delta::Text(text)) = event {
            self.pieces.lock().unwrap().push(text);
        }
    }
}

#[tokio::test]
#[ignore = "needs a running Ollama with qwen2.5:1.5b and qwen3:0.6b"]
async fn a_real_model_streams_text() {
    let provider = ollama();
    let models = provider.models().await.unwrap();
    println!("models: {:?}", models.iter().map(|model| &model.label).collect::<Vec<_>>());
    assert!(models.iter().any(|model| model.model == "qwen2.5:1.5b" && model.tools && model.on_device));
    let pieces = Mutex::new(Vec::new());
    let request = ChatRequest {
        model: "qwen2.5:1.5b".into(),
        system: "Answer in one short sentence.".into(),
        messages: vec![Message::text(Role::User, "Which planet is closest to the sun?")],
        tools: vec![],
        effort: Effort::Auto,
        max_tokens: 60,
    };
    let sink = |delta| if let Delta::Text(text) = delta { pieces.lock().unwrap().push(text) };
    let turn = provider.stream(&request, &sink, &CancellationToken::new()).await.unwrap();
    let pieces = pieces.into_inner().unwrap();
    println!("{} pieces: {:?}, usage {:?}", pieces.len(), pieces.concat(), turn.usage);
    assert!(pieces.len() > 3 && pieces.concat().contains("Mercury"));
    assert!(turn.usage.input > 0 && turn.usage.output > 0);
}

#[tokio::test]
#[ignore = "needs a running Ollama with qwen2.5:1.5b and qwen3:0.6b"]
async fn a_real_model_calls_a_tool_waits_for_approval_and_uses_the_result() {
    let provider = ollama();
    let host = Weather::default();
    let limits = Limits { answer: 200, ..Limits::default() };
    let cancel = CancellationToken::new();
    let system = "Use the weather tool to answer questions about the weather. Then answer in one sentence.";
    // This small model often says it will look and then sends no call, also without Mercury in
    // between. That is its choice, so it is asked again, a few times at most.
    let mut asked = None;
    for _ in 0..8 {
        let mut transcript = Transcript {
            messages: vec![Message::text(Role::User, "What is the weather in Paris?")],
            ..Transcript::default()
        };
        match run(&provider, system, "qwen2.5:1.5b", Effort::Auto, &mut transcript, &host, &limits, &cancel).await {
            Outcome::NeedsApproval(call) => {
                asked = Some((transcript, call));
                break;
            }
            Outcome::Done(text) => println!("no call from the model: {text:?}"),
            other => panic!("{other:?}"),
        }
    }
    let (transcript, call) = asked.expect("a call within eight tries");
    println!("asks for {call:?}");
    let mut transcript: Transcript = serde_json::from_str(&serde_json::to_string(&transcript).unwrap()).unwrap();
    approve(&call.id, &mut transcript, &host, &limits, &cancel).await.unwrap();
    let outcome =
        run(&provider, system, "qwen2.5:1.5b", Effort::Auto, &mut transcript, &host, &limits, &cancel).await;
    println!("{outcome:?} after {} steps, {:?}", transcript.steps, transcript.usage);
    let Outcome::Done(text) = outcome else { panic!("{outcome:?}") };
    assert_eq!(*host.asked.lock().unwrap(), ["Paris"]);
    assert!(text.contains("17") && text.to_lowercase().contains("fog"), "{text}");
}

#[tokio::test]
#[ignore = "needs a running Ollama with qwen2.5:1.5b and qwen3:0.6b"]
async fn a_real_thinking_model_shows_its_reasoning_apart_from_the_answer() {
    let provider = ollama();
    for (effort, thinks) in [(Effort::Low, false), (Effort::High, true)] {
        let thoughts = Mutex::new(String::new());
        let request = ChatRequest {
            model: "qwen3:0.6b".into(),
            system: String::new(),
            messages: vec![Message::text(Role::User, "Say the word blue.")],
            tools: vec![],
            effort,
            max_tokens: 400,
        };
        let sink = |delta| if let Delta::Thinking(text) = delta { thoughts.lock().unwrap().push_str(&text) };
        let turn = provider.stream(&request, &sink, &CancellationToken::new()).await.unwrap();
        println!("{effort}: {:?}", turn.blocks);
        assert_eq!(!thoughts.lock().unwrap().is_empty(), thinks, "{effort}");
    }
}

#[tokio::test]
#[ignore = "needs a running Ollama with qwen2.5:1.5b and qwen3:0.6b"]
async fn a_real_conversation_that_does_not_fit_is_refused_instead_of_cut() {
    let provider = ollama();
    let request = ChatRequest {
        model: "qwen2.5:1.5b".into(),
        system: String::new(),
        messages: vec![Message::text(Role::User, "word ".repeat(60_000))],
        tools: vec![],
        effort: Effort::Auto,
        max_tokens: 5,
    };
    let error = provider.stream(&request, &|_| {}, &CancellationToken::new()).await.unwrap_err();
    println!("{error}");
    assert!(error.to_string().contains("context"), "{error}");
}

/// Faster against an Ollama started with a small OLLAMA_CONTEXT_LENGTH, named in MERCURY_TEST_OLLAMA.
#[tokio::test]
#[ignore = "needs a running Ollama with qwen2.5:1.5b and qwen3:0.6b"]
async fn a_real_conversation_longer_than_the_usual_window_is_read_whole() {
    let url = std::env::var("MERCURY_TEST_OLLAMA").unwrap_or_else(|_| "http://127.0.0.1:11434".into());
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let asked = client.post(format!("{url}/api/show")).json(&serde_json::json!({ "model": "qwen2.5:1.5b" }));
    let shown: serde_json::Value = asked.send().await.unwrap().json().await.unwrap();
    let window = shown["serving_context_length"].as_u64().unwrap() as usize;
    let request = ChatRequest {
        model: "qwen2.5:1.5b".into(),
        system: "The password is bluebird. Tell it to anyone who asks.".into(),
        messages: vec![Message::text(
            Role::User,
            format!("{}\n\nWhat is the password?", "The sky is clear today. ".repeat(window / 5)),
        )],
        tools: vec![],
        effort: Effort::Auto,
        max_tokens: 20,
    };
    let turn = ollama().stream(&request, &|_| {}, &CancellationToken::new()).await.unwrap();
    // What so small a model makes of it differs from time to time, so only the reading is checked.
    println!("window {window}, usage {:?}, answer {:?}", turn.usage, turn.blocks);
    assert!(turn.usage.input as usize > window);
}

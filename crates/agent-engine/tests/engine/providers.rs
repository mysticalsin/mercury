use std::panic::AssertUnwindSafe;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use agent_engine::compat::{Compat, Flavor};
use agent_engine::*;
use futures::FutureExt;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::mock::{Mock, fail, ok};
use crate::shapes::{self, Case, KEY, SAID};

pub fn weather() -> ToolSpec {
    ToolSpec {
        name: "weather".into(),
        description: "Current weather in a city.".into(),
        input_schema: json!({ "type": "object", "properties": { "city": { "type": "string" } }, "required": ["city"] }),
        risk: Risk::Read,
    }
}

fn request(messages: Vec<Message>) -> ChatRequest {
    ChatRequest {
        model: "m1".into(),
        system: "Be brief.".into(),
        messages,
        tools: vec![weather()],
        effort: Effort::Low,
        max_tokens: 16_000,
    }
}

fn hello() -> ChatRequest {
    request(vec![Message::text(Role::User, "Hello")])
}

#[derive(Default)]
struct Heard {
    text: Mutex<String>,
    thinking: Mutex<String>,
    pieces: Mutex<usize>,
}

impl Heard {
    fn sink(&self) -> impl Fn(Delta) + Send + Sync {
        |delta| {
            *self.pieces.lock().unwrap() += 1;
            match delta {
                Delta::Text(text) => self.text.lock().unwrap().push_str(&text),
                Delta::Thinking(text) => self.thinking.lock().unwrap().push_str(&text),
            }
        }
    }
}

async fn stream(case: &Case, mock: &Mock, request: &ChatRequest) -> (Result<Turn, EngineError>, Heard) {
    let heard = Heard::default();
    let provider = (case.make)(&mock.url);
    let turn = provider.stream(request, &heard.sink(), &CancellationToken::new()).await;
    (turn, heard)
}

fn text_of(turn: &Turn) -> String {
    turn.blocks.iter().filter_map(|b| if let Block::Text { text } = b { Some(text.as_str()) } else { None }).collect()
}

#[tokio::test]
async fn text_streams_whole_however_the_network_splits_it() {
    for case in shapes::all() {
        for size in [1, 2, 3, 7, 64, usize::MAX] {
            let mock = case.mock([ok(case.text.clone()).split(size)]).await;
            let (turn, heard) = stream(&case, &mock, &hello()).await;
            let turn = turn.unwrap_or_else(|error| panic!("{} at {size}: {error}", case.name));
            assert_eq!(text_of(&turn), SAID, "{} at {size}", case.name);
            assert_eq!(*heard.text.lock().unwrap(), SAID, "{} at {size}", case.name);
            assert_eq!(*heard.pieces.lock().unwrap(), 2, "{} streams in pieces", case.name);
            assert_eq!(turn.stop, Stop::End, "{}", case.name);
            assert_eq!(turn.usage, Usage { input: 20, output: 12, cached: 7 }, "{}", case.name);
        }
    }
}

#[tokio::test]
async fn a_tool_call_arrives_whole_and_its_reasoning_is_heard() {
    for case in shapes::all() {
        for size in [1, 5, usize::MAX] {
            let mock = case.mock([ok(case.call.clone()).split(size)]).await;
            let (turn, heard) = stream(&case, &mock, &hello()).await;
            let turn = turn.unwrap_or_else(|error| panic!("{} at {size}: {error}", case.name));
            assert_eq!(turn.stop, Stop::ToolUse, "{}", case.name);
            let calls: Vec<_> = turn.blocks.iter().filter(|block| matches!(block, Block::ToolUse { .. })).collect();
            let Block::ToolUse { id, name, input } = calls[0] else { unreachable!() };
            assert_eq!((calls.len(), name.as_str(), input), (1, "weather", &json!({ "city": "Zürich" })), "{}", case.name);
            assert!(["toolu_1", "call_1"].contains(&id.as_str()), "{}", case.name);
            if case.name != "OpenAI" {
                assert_eq!(*heard.thinking.lock().unwrap(), "Hmm", "{}", case.name);
            }
        }
    }
}

#[tokio::test]
async fn damaged_tool_input_is_kept_as_text_and_never_run_as_an_object() {
    for case in shapes::all() {
        let Some(broken) = &case.broken_call else { continue };
        let mock = case.mock([ok(broken.clone())]).await;
        let (turn, _) = stream(&case, &mock, &hello()).await;
        let turn = turn.unwrap();
        let input = turn.blocks.iter().find_map(|b| if let Block::ToolUse { input, .. } = b { Some(input) } else { None });
        assert!(input.unwrap().as_str().unwrap().ends_with("Zü"), "{}", case.name);
    }
}

/// Every place in a value, as JSON pointers.
fn places(value: &Value, at: &str, out: &mut Vec<String>) {
    match value {
        Value::Object(fields) => fields.iter().for_each(|(name, inner)| places(inner, &format!("{at}/{name}"), out)),
        Value::Array(list) => list.iter().enumerate().for_each(|(index, inner)| places(inner, &format!("{at}/{index}"), out)),
        _ => {}
    }
    out.push(at.into());
}

/// A server can send anything. Whatever it is, the answer or an error comes back.
#[tokio::test]
async fn no_event_can_bring_mercury_down() {
    let mut crashed = Vec::new();
    for case in shapes::all() {
        let end = if case.call.contains("\n\n") { "\n\n" } else { "\n" };
        let events: Vec<&str> = case.call.split_terminator(end).collect();
        let mock = case.mock([ok("")]).await;
        let provider = (case.make)(&mock.url);
        for (index, event) in events.iter().enumerate() {
            let start = event.find('{').unwrap_or(event.len());
            let Ok(whole) = serde_json::from_str::<Value>(&event[start..]) else { continue };
            let mut found = Vec::new();
            places(&whole, "", &mut found);
            for place in found {
                for wrong in [json!("x"), json!(u64::MAX)] {
                    let mut damaged = whole.clone();
                    *damaged.pointer_mut(&place).unwrap() = wrong;
                    let mut all: Vec<String> = events.iter().map(|event| event.to_string()).collect();
                    // Twice, because the second one meets what the first one left behind.
                    all[index] = format!("{0}{damaged}{end}{0}{damaged}", &event[..start]);
                    mock.on(case.path, [ok(all.join(end) + end)]);
                    let answer = async { provider.stream(&hello(), &|_| {}, &CancellationToken::new()).await };
                    if AssertUnwindSafe(answer).catch_unwind().await.is_err() {
                        crashed.push(format!("{}: {damaged}", case.name));
                    }
                }
            }
        }
    }
    assert!(crashed.is_empty(), "{} crashes, such as {:#?}", crashed.len(), &crashed[..crashed.len().min(5)]);
}

#[tokio::test]
async fn an_answer_cut_by_its_length_says_so() {
    for case in shapes::all() {
        let mock = case.mock([ok(case.length.clone())]).await;
        let (turn, _) = stream(&case, &mock, &hello()).await;
        assert_eq!(turn.unwrap().stop, Stop::MaxTokens, "{}", case.name);
    }
}

#[tokio::test]
async fn a_wrong_key_is_named_once_and_never_shown() {
    for case in shapes::all() {
        let (status, body) = &case.unauthorized;
        let mock = case.mock([fail(*status, body.to_string())]).await;
        let (turn, _) = stream(&case, &mock, &hello()).await;
        let error = turn.unwrap_err();
        match case.name {
            "Ollama" => assert_eq!(error, EngineError::SignIn { provider: "Ollama".into(), command: "ollama signin".into() }),
            name => assert_eq!(error, EngineError::Auth { provider: name.into() }),
        }
        assert_eq!(mock.seen(case.path).len(), 1, "{} is not asked again", case.name);
    }
    // A provider that repeats the key in an ordinary error does not get it on screen either.
    let case = shapes::case("OpenAI");
    let mock = case.mock([fail(400, json!({ "error": { "message": format!("Bad field near {KEY}") } }).to_string())]).await;
    let error = stream(&case, &mock, &hello()).await.0.unwrap_err();
    assert!(error.to_string().contains("Bad field") && !error.to_string().contains(KEY), "{error}");
}

#[tokio::test]
async fn a_missing_model_is_named() {
    for case in shapes::all() {
        let (status, body) = &case.missing;
        let mock = case.mock([fail(*status, body.to_string())]).await;
        let error = stream(&case, &mock, &hello()).await.0.unwrap_err();
        assert_eq!(error, EngineError::UnknownModel { provider: case.name.into(), model: "m1".into() });
    }
}

#[tokio::test]
async fn rate_limits_and_server_failures_are_retried_before_output() {
    for case in shapes::all() {
        let busy = fail(429, r#"{"error":{"type":"rate_limit_error","message":"slow down"}}"#).header("retry-after", "0");
        let mock = case.mock([busy, fail(503, "busy").header("retry-after", "0"), ok(case.text.clone())]).await;
        let (turn, _) = stream(&case, &mock, &hello()).await;
        assert_eq!(text_of(&turn.unwrap()), SAID, "{}", case.name);
        assert_eq!(mock.seen(case.path).len(), 3, "{}", case.name);
    }
}

#[tokio::test]
async fn retries_are_bounded_and_wait_as_the_server_asked() {
    for case in shapes::all() {
        let mock = case.mock([fail(500, r#"{"error":{"message":"broken"}}"#).header("retry-after", "0")]).await;
        let error = stream(&case, &mock, &hello()).await.0.unwrap_err();
        let expected = EngineError::Provider { provider: case.name.into(), message: "broken".into(), retryable: true };
        assert_eq!(error, expected);
        assert_eq!(mock.seen(case.path).len(), 3, "{}", case.name);
    }

    let case = shapes::case("Anthropic");
    let slow = fail(429, "{}").header("retry-after", "1");
    let mock = case.mock([slow, ok(case.text.clone())]).await;
    let start = Instant::now();
    stream(&case, &mock, &hello()).await.0.unwrap();
    assert!(start.elapsed() >= Duration::from_secs(1));

    // A long wait goes to the person at once.
    let mock = case.mock([fail(429, "{}").header("retry-after", "120")]).await;
    let error = stream(&case, &mock, &hello()).await.0.unwrap_err();
    assert_eq!(error, EngineError::RateLimited { provider: "Anthropic".into(), seconds: 120 });
    assert_eq!(mock.seen(case.path).len(), 1);
}

#[tokio::test]
async fn a_request_the_provider_will_never_accept_is_sent_once() {
    let case = shapes::case("OpenAI");
    for reply in [
        fail(429, r#"{"error":{"type":"insufficient_quota","code":"credit_balance_exhausted","message":"No credit left."}}"#),
        fail(500, r#"{"error":{"message":"No credit left."}}"#).header("x-should-retry", "false"),
        fail(400, r#"{"error":{"message":"No credit left."}}"#),
    ] {
        let mock = case.mock([reply]).await;
        let error = stream(&case, &mock, &hello()).await.0.unwrap_err();
        assert!(error.to_string().contains("No credit left"), "{error}");
        assert_eq!(mock.seen(case.path).len(), 1);
    }
}

#[tokio::test]
async fn nothing_is_retried_once_output_has_started() {
    for case in shapes::all() {
        let mock = case.mock([ok(case.fails_midway.clone())]).await;
        let (turn, heard) = stream(&case, &mock, &hello()).await;
        assert!(matches!(turn, Err(EngineError::Provider { .. })), "{}: {turn:?}", case.name);
        assert_eq!(*heard.text.lock().unwrap(), SAID, "{}", case.name);
        assert_eq!(mock.seen(case.path).len(), 1, "{}", case.name);

        // The connection breaks in the middle, once abruptly and once as if it were finished.
        // The third time it ends neatly between two events.
        let half = case.text.as_bytes()[..case.text.len() / 2].to_vec();
        let end = if case.text.contains("\n\n") { "\n\n" } else { "\n" };
        let shown = case.text.find("日本").unwrap();
        let neat = case.text.as_bytes()[..shown + case.text[shown..].find(end).unwrap() + end.len()].to_vec();
        for reply in [ok(half.clone()).cut(), ok(half.clone()), ok(neat.clone())] {
            let mock = case.mock([reply]).await;
            let (turn, _) = stream(&case, &mock, &hello()).await;
            assert!(turn.is_err(), "{} must not present half an answer as whole", case.name);
            assert_eq!(mock.seen(case.path).len(), 1, "{}", case.name);
        }
    }
}

#[tokio::test]
async fn stopping_closes_the_connection_at_once() {
    for case in shapes::all() {
        let half = case.text.find("日本").unwrap();
        let mock = case.mock([ok(case.text.as_bytes()[..half].to_vec()).hang()]).await;
        let provider = (case.make)(&mock.url);
        let cancel = CancellationToken::new();
        let sink = |_: Delta| cancel.cancel();
        let start = Instant::now();
        let turn = provider.stream(&hello(), &sink, &cancel).await;
        assert_eq!(turn, Err(EngineError::Cancelled), "{}", case.name);
        assert!(start.elapsed() < Duration::from_secs(5), "{}", case.name);
        assert!(mock.dropped().await, "{} keeps generating", case.name);
    }
}

#[tokio::test]
async fn stopping_also_ends_a_retry_wait() {
    let case = shapes::case("OpenAI");
    let mock = case.mock([fail(429, "{}").header("retry-after", "15")]).await;
    let provider = (case.make)(&mock.url);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        stop.cancel();
    });
    let start = Instant::now();
    assert_eq!(provider.stream(&hello(), &|_| {}, &cancel).await, Err(EngineError::Cancelled));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_server_that_is_not_running_is_unreachable() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    for case in shapes::all() {
        let provider = (case.make)(&url);
        let error = provider.stream(&hello(), &|_| {}, &CancellationToken::new()).await.unwrap_err();
        assert_eq!(error, EngineError::Unreachable { provider: case.name.into() });
        assert!(provider.models().await.is_err());
    }
}

/// The history every provider must be able to read: an image, a call, its result and a failure.
async fn after_a_call(case: &Case) -> Value {
    let mock = case.mock([ok(case.call.clone()), ok(case.text.clone())]).await;
    let provider = (case.make)(&mock.url);
    let picture = Block::Image { media_type: "image/png".into(), data: "aW1n".into() };
    let ask = Message { role: Role::User, blocks: vec![Block::Text { text: "Weather?".into() }, picture] };
    let cancel = CancellationToken::new();
    let turn = provider.stream(&request(vec![ask.clone()]), &|_| {}, &cancel).await.unwrap();
    let id = turn.blocks.iter().find_map(|b| if let Block::ToolUse { id, .. } = b { Some(id.clone()) } else { None });
    let result = Block::ToolResult { id: id.unwrap(), content: "Rain".into(), is_error: true };
    // Saved and loaded, as it is when a run waits for an approval.
    let history = vec![
        ask,
        Message { role: Role::Assistant, blocks: turn.blocks },
        Message { role: Role::User, blocks: vec![result] },
    ];
    let history: Vec<Message> = serde_json::from_str(&serde_json::to_string(&history).unwrap()).unwrap();
    provider.stream(&request(history), &|_| {}, &cancel).await.unwrap();
    let seen = mock.seen(case.path);
    let header = |name: &str| seen[1].headers.get(name).map(|value| value.to_str().unwrap().to_owned());
    match case.name {
        "Anthropic" => {
            assert_eq!(header("x-api-key").as_deref(), Some(KEY));
            assert_eq!(header("anthropic-version").as_deref(), Some("2026-10-21"));
        }
        "Google Gemini" => assert_eq!(header("x-goog-api-key").as_deref(), Some(KEY)),
        _ => assert_eq!(header("authorization"), Some(format!("Bearer {KEY}"))),
    }
    seen[1].body.clone()
}

#[tokio::test]
async fn anthropic_gets_its_reasoning_back_unchanged() {
    let body = after_a_call(&shapes::case("Anthropic")).await;
    assert_eq!(body["max_tokens"], 9000, "capped at what the model allows");
    assert_eq!(body["system"], "Be brief.");
    assert_eq!(body["thinking"], json!({ "type": "adaptive", "display": "summarized" }));
    assert_eq!(body["output_config"], json!({ "effort": "low" }));
    assert_eq!(body["tools"][0]["input_schema"], weather().input_schema);
    assert_eq!(body["messages"], json!([
        { "role": "user", "content": [
            { "type": "text", "text": "Weather?" },
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "aW1n" } } ] },
        { "role": "assistant", "content": [
            { "type": "thinking", "thinking": "Hmm", "signature": "c2ln" },
            { "type": "redacted_thinking", "data": "b3BhcXVl" },
            { "type": "tool_use", "id": "toolu_1", "name": "weather", "input": { "city": "Zürich" } } ] },
        { "role": "user", "content": [
            { "type": "tool_result", "tool_use_id": "toolu_1", "content": "Rain", "is_error": true } ] },
    ]));
}

#[tokio::test]
async fn anthropic_continues_after_the_instructions_changed() {
    let case = shapes::case("Anthropic");
    let refusal = json!({ "type": "error", "error": { "type": "invalid_request_error",
        "message": "messages.1.content.0: thinking block is bound to a different conversation" } });
    let mock = case.mock([fail(400, refusal.to_string()), ok(case.text.clone())]).await;
    stream(&case, &mock, &hello()).await.0.unwrap();
    let seen = mock.seen(case.path);
    assert!(seen[0].headers.get("anthropic-beta").is_none() && seen[0].body["thinking"]["block_binding"].is_null());
    assert_eq!(seen[1].headers["anthropic-beta"], "thinking-binding-controls-2026-08-01");
    assert_eq!(seen[1].body["thinking"]["block_binding"]["prefix_mismatch_behavior"], "drop_block");
}

#[tokio::test]
async fn openai_gets_its_reasoning_and_phase_back() {
    let body = after_a_call(&shapes::case("OpenAI")).await;
    assert_eq!((&body["store"], &body["instructions"]), (&json!(false), &json!("Be brief.")));
    assert_eq!(body["reasoning"], json!({ "summary": "auto", "effort": "low" }));
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["input"], json!([
        { "type": "message", "role": "user", "content": [
            { "type": "input_text", "text": "Weather?" },
            { "type": "input_image", "image_url": "data:image/png;base64,aW1n" } ] },
        { "id": "rs_1", "type": "reasoning", "summary": [{ "type": "summary_text", "text": "Hmm" }], "encrypted_content": "ZW5j" },
        { "type": "function_call", "call_id": "call_1", "name": "weather", "arguments": "{\"city\":\"Zürich\"}" },
        { "type": "function_call_output", "call_id": "call_1", "output": "Rain" },
    ]));

    let case = shapes::case("OpenAI");
    let mock = case.mock([ok(case.text.clone())]).await;
    let turn = stream(&case, &mock, &hello()).await.0.unwrap();
    let again = request(vec![
        Message::text(Role::User, "Hello"),
        Message { role: Role::Assistant, blocks: turn.blocks },
        Message::text(Role::User, "More"),
    ]);
    stream(&case, &mock, &again).await.0.unwrap();
    let item = &mock.seen(case.path)[1].body["input"][1];
    assert_eq!((&item["phase"], &item["content"][0]["text"]), (&json!("final_answer"), &json!(SAID)));
}

#[tokio::test]
async fn openai_models_without_reasoning_still_answer() {
    let case = shapes::case("OpenAI");
    let refusal = json!({ "error": { "message": "Unsupported parameter", "type": "invalid_request_error", "param": "reasoning.effort", "code": "unsupported_parameter" } });
    let mock = case.mock([fail(400, refusal.to_string()), ok(case.text.clone())]).await;
    let provider = (case.make)(&mock.url);
    for _ in 0..2 {
        provider.stream(&hello(), &|_| {}, &CancellationToken::new()).await.unwrap();
    }
    let seen = mock.seen(case.path);
    assert_eq!(seen.len(), 3, "the second question does not repeat the mistake");
    assert!(seen[1].body.get("reasoning").is_none() && seen[2].body.get("reasoning").is_none());
}

#[tokio::test]
async fn openai_models_with_a_short_answer_limit_still_answer() {
    let case = shapes::case("OpenAI");
    let refusal = json!({ "error": { "message": "Invalid 'max_output_tokens': integer above maximum value.", "type": "invalid_request_error", "param": "max_output_tokens", "code": "integer_above_max_value" } });
    let mock = case.mock([fail(400, refusal.to_string()), ok(case.text.clone())]).await;
    let provider = (case.make)(&mock.url);
    for _ in 0..2 {
        provider.stream(&hello(), &|_| {}, &CancellationToken::new()).await.unwrap();
    }
    let seen = mock.seen(case.path);
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0].body["max_output_tokens"], 16_000);
    assert!(seen[1..].iter().all(|seen| seen.body.get("max_output_tokens").is_none() && seen.body["reasoning"].is_object()));
}

/// The provider gave up. What came so far is not an answer, and a call in it must not run.
#[tokio::test]
async fn an_answer_the_provider_gave_up_on_is_an_error() {
    let case = shapes::case("Compatible");
    for reason in ["error", "aborted", "insufficient_system_resource"] {
        for reply in [case.text.replace("\"stop\"", &json!(reason).to_string()), case.call.replace("\"finish_reason\":\"tool_calls\"", &format!("\"finish_reason\":\"{reason}\""))] {
            assert!(reply.contains(reason));
            let mock = case.mock([ok(reply)]).await;
            assert!(matches!(stream(&case, &mock, &hello()).await.0, Err(EngineError::Provider { .. })), "{reason}");
        }
    }
    let mock = case.mock([ok(case.length.replace("\"length\"", "\"model_length\""))]).await;
    assert_eq!(stream(&case, &mock, &hello()).await.0.unwrap().stop, Stop::MaxTokens);

    let case = shapes::case("OpenAI");
    let mock = case.mock([ok(case.length.replace("\"reason\":\"max_output_tokens\"", "\"reason\":\"reasoning_deadline_exceeded\""))]).await;
    let error = stream(&case, &mock, &hello()).await.0.unwrap_err().to_string();
    assert!(error.contains("reasoning_deadline_exceeded"), "{error}");
}

#[tokio::test]
async fn compatible_servers_get_plain_chat_messages() {
    let body = after_a_call(&shapes::case("Compatible")).await;
    assert_eq!(body["stream_options"], json!({ "include_usage": true }));
    assert_eq!(body["messages"], json!([
        { "role": "system", "content": "Be brief." },
        { "role": "user", "content": [
            { "type": "text", "text": "Weather?" },
            { "type": "image_url", "image_url": { "url": "data:image/png;base64,aW1n" } } ] },
        { "role": "assistant", "content": "", "tool_calls": [
            { "id": "call_1", "type": "function", "function": { "name": "weather", "arguments": "{\"city\":\"Zürich\"}" } } ],
          "reasoning_content": "Hmm" },
        { "role": "tool", "tool_call_id": "call_1", "content": "Error: Rain" },
    ]));
}

#[tokio::test]
async fn compatible_servers_may_refuse_optional_settings() {
    let case = shapes::case("Compatible");
    let refusal = |field: &str| fail(422, json!({ "detail": [{ "type": "extra_forbidden", "loc": ["body", field] }] }).to_string());
    let too_large = fail(400, r#"{"error":{"message":"max_tokens is too large: 16000. This model supports at most 8192."}}"#);
    let mock = case.mock([refusal("reasoning_effort"), refusal("stream_options"), too_large, ok(case.text.clone())]).await;
    stream(&case, &mock, &hello()).await.0.unwrap();
    let last = &mock.seen(case.path)[3].body;
    assert!(["reasoning_effort", "stream_options", "max_tokens"].iter().all(|field| last.get(field).is_none()));

    let mock = case.mock([fail(422, r#"{"detail":"messages is wrong"}"#)]).await;
    assert!(stream(&case, &mock, &hello()).await.0.unwrap_err().to_string().contains("messages is wrong"));
    assert_eq!(mock.seen(case.path).len(), 1);
}

#[tokio::test]
async fn openrouter_reasoning_blocks_are_joined_and_returned() {
    let chunk = |delta: Value, reason: Value| format!("data: {}\n\n", json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": reason }] }));
    let detail = |fields: Value| chunk(json!({ "reasoning_details": [fields] }), Value::Null);
    let answer = [
        detail(json!({ "type": "reasoning.text", "text": "Let ", "index": 0, "signature": null })),
        detail(json!({ "type": "reasoning.text", "text": "me see", "index": 0 })),
        detail(json!({ "type": "reasoning.text", "signature": "c2ln", "index": 0 })),
        detail(json!({ "type": "reasoning.encrypted", "data": "ZW5j", "index": 1 })),
        chunk(json!({ "content": "Yes" }), json!("stop")),
    ]
    .concat();
    let mock = Mock::start().await;
    mock.on("/chat/completions", [ok(answer)]);
    let provider = Compat::new("OpenRouter", &mock.url, Some(KEY.into()), Flavor::OpenRouter).unwrap();
    let cancel = CancellationToken::new();
    let turn = provider.stream(&hello(), &|_| {}, &cancel).await.unwrap();
    let history = vec![Message::text(Role::User, "Hello"), Message { role: Role::Assistant, blocks: turn.blocks }];
    provider.stream(&request(history), &|_| {}, &cancel).await.unwrap();
    assert_eq!(mock.seen("/chat/completions")[1].body["messages"][2]["reasoning_details"], json!([
        { "type": "reasoning.text", "text": "Let me see", "index": 0, "signature": "c2ln" },
        { "type": "reasoning.encrypted", "data": "ZW5j", "index": 1 },
    ]));
}

#[tokio::test]
async fn gemini_gets_its_thoughts_back_unchanged() {
    let body = after_a_call(&shapes::case("Google Gemini")).await;
    assert_eq!((&body["store"], &body["system_instruction"]), (&json!(false), &json!("Be brief.")));
    assert_eq!(body["generation_config"], json!({ "max_output_tokens": 16000, "thinking_summaries": "auto", "thinking_level": "low" }));
    assert_eq!(body["input"], json!([
        { "type": "user_input", "content": [
            { "type": "text", "text": "Weather?" },
            { "type": "image", "data": "aW1n", "mime_type": "image/png" } ] },
        { "type": "thought", "signature": "c2ln", "summary": [{ "type": "text", "text": "Hmm" }] },
        { "type": "function_call", "id": "call_1", "name": "weather", "arguments": { "city": "Zürich" } },
        { "type": "function_result", "call_id": "call_1", "name": "weather",
          "result": [{ "type": "text", "text": "Rain" }], "is_error": true },
    ]));
}

#[tokio::test]
async fn ollama_gets_images_results_and_no_silent_truncation() {
    let body = after_a_call(&shapes::case("Ollama")).await;
    assert_eq!((&body["truncate"], &body["shift"], &body["think"]), (&json!(false), &json!(false), &json!(false)));
    assert_eq!(body["options"], json!({ "num_predict": 16000 }));
    assert_eq!(body["messages"], json!([
        { "role": "system", "content": "Be brief." },
        { "role": "user", "content": "Weather?", "images": ["aW1n"] },
        { "role": "assistant", "content": "", "tool_calls": [
            { "id": "call_1", "function": { "name": "weather", "arguments": { "city": "Zürich" } } } ], "thinking": "Hmm" },
        { "role": "tool", "tool_call_id": "call_1", "tool_name": "weather", "content": "Error: Rain" },
    ]));
}

/// Ollama starts most computers with a window of 4096 tokens and refuses what does not fit in it.
#[tokio::test]
async fn ollama_gets_a_larger_window_when_the_conversation_needs_one() {
    let case = shapes::case("Ollama");
    let mock = case.mock([ok(case.text.clone())]).await;
    let show = json!({ "capabilities": ["completion", "tools"], "serving_context_length": 4096,
        "model_info": { "qwen2.context_length": 131_072, "qwen2.block_count": 28 } });
    mock.on("/api/show", [ok(show.to_string())]);
    let provider = (case.make)(&mock.url);
    for words in [10, 4_000, 10, 60_000] {
        let picture = Block::Image { media_type: "image/png".into(), data: "a".repeat(200_000) };
        let mut asked = request(vec![Message::text(Role::User, "word ".repeat(words))]);
        asked.messages[0].blocks.push(picture);
        provider.stream(&asked, &|_| {}, &CancellationToken::new()).await.unwrap();
    }
    let sizes: Vec<_> = mock.seen("/api/chat").iter().map(|seen| seen.body["options"]["num_ctx"].clone()).collect();
    assert_eq!(sizes, [Value::Null, json!(16_384), json!(16_384), json!(32_768)], "it does not shrink again, which would load the model anew");

    let small = json!({ "capabilities": ["completion", "tools"], "serving_context_length": 4096, "model_info": { "a.context_length": 8192 } });
    mock.on("/api/show", [ok(small.to_string())]);
    let long = request(vec![Message::text(Role::User, "word ".repeat(4_000))]);
    (case.make)(&mock.url).stream(&long, &|_| {}, &CancellationToken::new()).await.unwrap();
    assert_eq!(mock.seen("/api/chat")[4].body["options"]["num_ctx"], 8192, "never more than the model was made for");
}

#[tokio::test]
async fn an_ollama_model_without_tools_says_so() {
    let case = shapes::case("Ollama");
    let mock = case.mock([ok(case.text.clone())]).await;
    mock.on("/api/show", [ok(r#"{"capabilities":["completion"]}"#)]);
    let error = stream(&case, &mock, &hello()).await.0.unwrap_err();
    assert!(error.to_string().contains("m1 cannot use tools"), "{error}");
    assert!(mock.seen("/api/chat").is_empty());
    let plain = ChatRequest { tools: vec![], ..hello() };
    stream(&case, &mock, &plain).await.0.unwrap();
    assert!(mock.seen("/api/chat")[0].body.get("think").is_none(), "it cannot think either");
}

#[tokio::test]
async fn reasoning_from_one_provider_is_not_sent_to_another() {
    let mut blocks = vec![Block::Thinking { text: "plain".into(), signature: String::new() }];
    for case in shapes::all() {
        let mock = case.mock([ok(case.call.clone())]).await;
        let turn = stream(&case, &mock, &hello()).await.0.unwrap();
        blocks.extend(turn.blocks.into_iter().filter(|block| matches!(block, Block::Native { .. })));
    }
    assert_eq!(blocks.len(), 5, "Anthropic, OpenAI, Compatible and Gemini each left one item");
    blocks.push(Block::Text { text: "Hi".into() });
    let history = vec![Message::text(Role::User, "Hello"), Message { role: Role::Assistant, blocks }, Message::text(Role::User, "Go on")];
    let marks = [("Anthropic", "b3BhcXVl"), ("OpenAI", "ZW5j"), ("Google Gemini", "c2ln")];
    for case in shapes::all() {
        let mock = case.mock([ok(case.text.clone())]).await;
        stream(&case, &mock, &request(history.clone())).await.0.unwrap();
        let sent = mock.seen(case.path)[0].body.to_string();
        for (owner, mark) in marks {
            assert_eq!(sent.contains(mark), owner == case.name, "{owner} item sent to {}", case.name);
        }
    }
}

#[tokio::test]
async fn models_are_listed_from_each_provider() {
    let mock = Mock::start().await;
    let list = |provider: Box<dyn Provider>| async move {
        let models = provider.models().await.unwrap();
        models.into_iter().map(|m| (m.label, m.on_device, m.tools, m.images)).collect::<Vec<_>>()
    };
    let row = |label: &str, on_device, tools, images| (label.to_owned(), on_device, tools, images);

    mock.on("/v1/models?limit=1000", [ok(json!({ "data": [{ "id": "claude-a", "capabilities": { "image_input": { "supported": true } } }], "has_more": true, "last_id": "claude-a" }).to_string())]);
    mock.on("/v1/models?limit=1000&after_id=claude-a", [ok(json!({ "data": [{ "id": "claude-b", "capabilities": { "image_input": { "supported": false } } }], "has_more": false, "last_id": "claude-b" }).to_string())]);
    let make = shapes::case("Anthropic").make;
    assert_eq!(list(make(&mock.url)).await, [row("Anthropic · claude-a", true, true, true), row("Anthropic · claude-b", true, true, false)]);

    mock.on("/v1/models", [ok(json!({ "object": "list", "data": [{ "id": "gpt-b" }, { "id": "text-embedding-3" }, { "id": "gpt-a" }, { "id": "gpt-image-2" }] }).to_string())]);
    let make = shapes::case("OpenAI").make;
    assert_eq!(list(make(&mock.url)).await, [row("OpenAI · gpt-a", true, true, true), row("OpenAI · gpt-b", true, true, true)]);

    mock.on("/v1beta/models?pageSize=1000", [ok(json!({ "models": [
        { "name": "models/gemini-x", "supportedGenerationMethods": ["generateContent"] },
        { "name": "models/gemini-embedding-2", "supportedGenerationMethods": ["embedContent"] } ], "nextPageToken": "p 2" }).to_string())]);
    mock.on("/v1beta/models?pageSize=1000&pageToken=p+2", [ok(json!({ "models": [
        { "name": "models/gemini-y-image", "supportedGenerationMethods": ["generateContent"] } ] }).to_string())]);
    let make = shapes::case("Google Gemini").make;
    assert_eq!(list(make(&mock.url)).await, [row("Google Gemini · gemini-x", true, true, true)]);

    mock.on("/api/tags", [ok(json!({ "models": [
        { "name": "qwen3:0.6b", "capabilities": ["completion", "tools", "thinking"] },
        { "name": "big:cloud", "capabilities": ["completion", "vision"], "remote_model": "big", "remote_host": "https://ollama.com:443" },
        { "name": "embedder", "capabilities": ["embedding"] },
        { "name": "older" } ] }).to_string())]);
    let make = shapes::case("Ollama").make;
    assert_eq!(list(make(&mock.url)).await, [
        row("Ollama · qwen3:0.6b", true, true, false),
        row("Ollama · big:cloud", false, false, true),
        row("Ollama · older", true, true, false),
    ]);

    mock.on("/api/v1/models", [ok(json!({ "models": [
        { "type": "llm", "key": "google/gemma", "capabilities": { "vision": true, "trained_for_tool_use": false } },
        { "type": "embedding", "key": "nomic" } ] }).to_string()), fail(404, "{}")]);
    let studio = || Box::new(Compat::new("LM Studio", &format!("{}/v1", mock.url), None, Flavor::LmStudio).unwrap());
    assert_eq!(list(studio()).await, [row("LM Studio · google/gemma", true, false, true)]);
    assert_eq!(list(studio()).await.len(), 2, "older versions are read through /v1/models");

    mock.on("/key", [ok("{}"), fail(401, r#"{"error":{"message":"Missing Authentication header","code":401}}"#)]);
    mock.on("/models", [ok(json!({ "data": [{ "id": "a/b", "supported_parameters": ["max_tokens"], "architecture": { "input_modalities": ["text", "image"] } },
        { "id": "c/d", "supported_parameters": ["tools"], "architecture": { "input_modalities": ["text"] } }] }).to_string())]);
    let router = || Box::new(Compat::new("OpenRouter", &mock.url, Some(KEY.into()), Flavor::OpenRouter).unwrap());
    // a/b takes no tools, so an agent could not work with it.
    assert_eq!(list(router()).await, [row("OpenRouter · c/d", true, true, false)]);
    assert_eq!(router().models().await, Err(EngineError::Auth { provider: "OpenRouter".into() }), "its list is public");
}

#[tokio::test]
async fn redirects_and_private_addresses_are_refused() {
    let case = shapes::case("OpenAI");
    let mock = case.mock([fail(307, "").header("location", "/elsewhere")]).await;
    assert!(stream(&case, &mock, &hello()).await.0.is_err());
    assert!(mock.seen("/elsewhere").is_empty());
    for base in ["http://10.0.0.8", "https://192.168.1.4", "https://169.254.169.254", "http://example.com", "https://user@example.com"] {
        let provider = (case.make)(base);
        assert!(!provider.on_device(), "{base}");
        let error = provider.stream(&hello(), &|_| {}, &CancellationToken::new()).await.unwrap_err();
        assert!(matches!(error, EngineError::Provider { retryable: false, .. }), "{base}: {error}");
    }
}

#[tokio::test]
async fn compatible_servers_show_which_models_take_no_tools() {
    let case = shapes::case("Compatible");
    let refusal = r#"{"error":{"message":"`tool calling` is not supported with this model"}}"#;
    let mock = case.mock([fail(400, refusal), fail(400, r#"{"error":{"message":"context is too long"}}"#)]).await;
    let provider = (case.make)(&mock.url);
    let request = ChatRequest { tools: vec![ask_user_tool()], ..hello() };
    let send = || async { provider.stream(&request, &|_| {}, &CancellationToken::new()).await };
    assert!(provider.can_use_tools(&request.model).await.unwrap());
    assert!(send().await.is_err());
    assert!(!provider.can_use_tools(&request.model).await.unwrap());
    let other = ChatRequest { model: "other".into(), ..request.clone() };
    assert!(provider.stream(&other, &|_| {}, &CancellationToken::new()).await.is_err());
    assert!(provider.can_use_tools("other").await.unwrap(), "another refusal says nothing about tools");
}

#[tokio::test]
async fn a_list_that_knows_about_tools_is_asked_once() {
    let mock = Mock::start().await;
    let model = json!({ "type": "llm", "key": "google/gemma", "capabilities": { "trained_for_tool_use": false } });
    mock.on("/api/v1/models", [ok(json!({ "models": [model] }).to_string())]);
    let studio = Compat::new("LM Studio", &format!("{}/v1", mock.url), None, Flavor::LmStudio).unwrap();
    assert!(!studio.can_use_tools("google/gemma").await.unwrap());
    assert!(!studio.can_use_tools("google/gemma").await.unwrap());
    assert_eq!(mock.seen("/api/v1/models").len(), 1);
}

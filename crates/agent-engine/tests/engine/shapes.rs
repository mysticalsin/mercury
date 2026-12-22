//! Streams in the exact shape each provider documents, all saying the same thing.

use agent_engine::{Provider, anthropic, compat, gemini, ollama, openai};
use serde_json::{Value, json};

use crate::mock::{Mock, Reply, ok};

pub const KEY: &str = "sk-test-0123456789";
pub const SAID: &str = "Héllo 🌍 日本";

pub struct Case {
    pub name: &'static str,
    pub path: &'static str,
    pub make: fn(&str) -> Box<dyn Provider>,
    pub text: String,
    /// A reply that calls `weather` with `{"city":"Zürich"}`.
    pub call: String,
    /// The same call with arguments that are not valid JSON, where the protocol sends them as text.
    pub broken_call: Option<String>,
    pub length: String,
    /// Some output, then an error event.
    pub fails_midway: String,
    pub unauthorized: (u16, Value),
    pub missing: (u16, Value),
    /// Lookups made before the first answer.
    pub lookups: Vec<(&'static str, Value)>,
}

impl Case {
    pub async fn mock(&self, replies: impl IntoIterator<Item = Reply>) -> Mock {
        let mock = Mock::start().await;
        for (path, body) in &self.lookups {
            mock.on(path, [ok(body.to_string())]);
        }
        mock.on(self.path, replies);
        mock
    }
}

fn named(events: &[Value], field: &str) -> String {
    events.iter().map(|event| format!("event: {}\ndata: {event}\n\n", event[field].as_str().unwrap())).collect()
}

fn unnamed(events: &[Value], done: bool) -> String {
    let mut out: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
    if done {
        out.push_str("data: [DONE]\n\n");
    }
    out
}

fn lines(events: &[Value]) -> String {
    events.iter().map(|event| format!("{event}\n")).collect()
}

fn anthropic() -> Case {
    let start = json!({ "type": "message_start", "message": { "id": "msg_1", "type": "message", "role": "assistant",
        "content": [], "model": "claude-test", "stop_reason": null,
        "usage": { "input_tokens": 10, "cache_creation_input_tokens": 3, "cache_read_input_tokens": 7, "output_tokens": 1 } } });
    let thinking = [
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "thinking", "thinking": "", "signature": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "Hmm" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "c2ln" } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "redacted_thinking", "data": "b3BhcXVl" } }),
        json!({ "type": "content_block_stop", "index": 1 }),
    ];
    let text = |index: u32| {
        [
            json!({ "type": "content_block_start", "index": index, "content_block": { "type": "text", "text": "" } }),
            json!({ "type": "ping" }),
            json!({ "type": "content_block_delta", "index": index, "delta": { "type": "text_delta", "text": "Héllo 🌍" } }),
            json!({ "type": "content_block_delta", "index": index, "delta": { "type": "text_delta", "text": " 日本" } }),
            json!({ "type": "content_block_stop", "index": index }),
        ]
    };
    let end = |reason: &str| {
        [
            json!({ "type": "message_delta", "delta": { "stop_reason": reason, "stop_sequence": null }, "usage": { "output_tokens": 12 } }),
            json!({ "type": "message_stop" }),
        ]
    };
    let call = |pieces: &[&str]| {
        let mut out = vec![json!({ "type": "content_block_start", "index": 2,
            "content_block": { "type": "tool_use", "id": "toolu_1", "name": "weather", "input": {} } })];
        out.extend(pieces.iter().map(|piece| {
            json!({ "type": "content_block_delta", "index": 2, "delta": { "type": "input_json_delta", "partial_json": piece } })
        }));
        out.push(json!({ "type": "content_block_stop", "index": 2 }));
        out
    };
    let all = |parts: &[&[Value]]| named(&[std::slice::from_ref(&start), parts.concat().as_slice()].concat(), "type");
    Case {
        name: "Anthropic",
        path: "/v1/messages",
        make: |url| Box::new(anthropic::Anthropic::new("Anthropic", url, Some(KEY.into())).unwrap()),
        text: all(&[&text(0), &end("end_turn")]),
        call: all(&[&thinking, &call(&["", "{\"city\": \"Zü", "rich\"}"]), &end("tool_use")]),
        broken_call: Some(all(&[&call(&["{\"city\": \"Zü"]), &end("tool_use")])),
        length: all(&[&text(0), &end("max_tokens")]),
        fails_midway: all(&[
            &text(0),
            &[json!({ "type": "error", "error": { "type": "overloaded_error", "message": "Overloaded" } })],
        ]),
        unauthorized: (401, json!({ "type": "error", "error": { "type": "authentication_error", "message": "invalid x-api-key" } })),
        missing: (404, json!({ "type": "error", "error": { "type": "not_found_error", "message": "model: m1" } })),
        lookups: vec![(
            "/v1/models/m1",
            json!({ "id": "m1", "type": "model", "max_tokens": 9000, "capabilities": {
                "effort": { "supported": true, "low": { "supported": true }, "medium": { "supported": true }, "high": { "supported": true } },
                "image_input": { "supported": true },
                "thinking": { "supported": true, "types": { "adaptive": { "supported": true } } } } }),
        )],
    }
}

fn openai() -> Case {
    let usage = json!({ "input_tokens": 20, "input_tokens_details": { "cached_tokens": 7 }, "output_tokens": 12, "total_tokens": 32 });
    let response = |status: &str, extra: Value| {
        let mut response = json!({ "id": "resp_1", "object": "response", "status": status, "output": [], "usage": usage });
        for (field, value) in extra.as_object().unwrap() {
            response[field] = value.clone();
        }
        response
    };
    let created = json!({ "type": "response.created", "sequence_number": 0, "response": { "id": "resp_1", "status": "in_progress" } });
    let text = [
        json!({ "type": "response.output_item.added", "output_index": 0, "item": { "id": "msg_1", "type": "message", "role": "assistant", "content": [] } }),
        json!({ "type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": "Héllo 🌍" }),
        json!({ "type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": " 日本" }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": { "id": "msg_1", "type": "message", "role": "assistant",
            "status": "completed", "phase": "final_answer", "content": [{ "type": "output_text", "text": SAID, "annotations": [] }] } }),
    ];
    let call = |arguments: &str| {
        vec![
            json!({ "type": "response.output_item.done", "output_index": 0, "item": { "id": "rs_1", "type": "reasoning",
                "summary": [{ "type": "summary_text", "text": "Hmm" }], "encrypted_content": "ZW5j" } }),
            json!({ "type": "response.output_item.added", "output_index": 1, "item": { "id": "fc_1", "type": "function_call",
                "call_id": "call_1", "name": "weather", "arguments": "" } }),
            json!({ "type": "response.function_call_arguments.delta", "item_id": "fc_1", "output_index": 1, "delta": arguments }),
            json!({ "type": "response.output_item.done", "output_index": 1, "item": { "id": "fc_1", "type": "function_call",
                "status": "completed", "call_id": "call_1", "name": "weather", "arguments": arguments } }),
        ]
    };
    let done = [json!({ "type": "response.completed", "response": response("completed", json!({})) })];
    let all = |parts: &[&[Value]]| named(&[std::slice::from_ref(&created), parts.concat().as_slice()].concat(), "type");
    Case {
        name: "OpenAI",
        path: "/v1/responses",
        make: |url| Box::new(openai::OpenAi::new("OpenAI", &format!("{url}/v1"), Some(KEY.into())).unwrap()),
        text: all(&[&text, &done]),
        call: all(&[&call("{\"city\":\"Zürich\"}"), &done]),
        broken_call: Some(all(&[&call("{\"city\":\"Zü"), &done])),
        length: all(&[&text, &[json!({ "type": "response.incomplete",
            "response": response("incomplete", json!({ "incomplete_details": { "reason": "max_output_tokens" } })) })]]),
        fails_midway: all(&[&text, &[json!({ "type": "response.failed",
            "response": response("failed", json!({ "error": { "code": "server_error", "message": "The model broke" } })) })]]),
        unauthorized: (401, json!({ "error": { "message": format!("Incorrect API key provided: {KEY}."), "type": "invalid_request_error", "param": null, "code": "invalid_api_key" } })),
        missing: (404, json!({ "error": { "message": "The model `m1` does not exist", "type": "invalid_request_error", "param": null, "code": "model_not_found" } })),
        lookups: vec![],
    }
}

fn compat() -> Case {
    let chunk = |delta: Value, reason: Value| {
        json!({ "id": "c1", "object": "chat.completion.chunk", "created": 1, "model": "m1",
            "choices": [{ "index": 0, "delta": delta, "finish_reason": reason }] })
    };
    let usage = json!({ "id": "c1", "object": "chat.completion.chunk", "choices": [],
        "usage": { "prompt_tokens": 20, "completion_tokens": 12, "prompt_tokens_details": { "cached_tokens": 7 } } });
    let text = [
        chunk(json!({ "role": "assistant", "content": "" }), Value::Null),
        chunk(json!({ "content": "Héllo 🌍" }), Value::Null),
        chunk(json!({ "content": " 日本" }), Value::Null),
    ];
    let call = |pieces: &[&str]| {
        let mut out = vec![
            chunk(json!({ "role": "assistant", "reasoning_content": "Hmm" }), Value::Null),
            chunk(json!({ "tool_calls": [{ "index": 0, "id": "call_1", "type": "function", "function": { "name": "weather", "arguments": "" } }] }), Value::Null),
        ];
        out.extend(pieces.iter().map(|piece| {
            chunk(json!({ "tool_calls": [{ "index": 0, "function": { "arguments": piece } }] }), Value::Null)
        }));
        out.push(chunk(json!({}), json!("tool_calls")));
        out
    };
    let end = |reason: &str| [chunk(json!({}), json!(reason)), usage.clone()];
    let all = |parts: &[&[Value]]| format!(": PROCESSING\n\n{}", unnamed(&parts.concat(), true));
    Case {
        name: "Compatible",
        path: "/v1/chat/completions",
        make: |url| {
            let flavor = compat::Flavor::Plain;
            Box::new(compat::Compat::new("Compatible", &format!("{url}/v1/"), Some(KEY.into()), flavor).unwrap())
        },
        text: all(&[&text, &end("stop")]),
        call: all(&[&call(&["{\"city\": \"Zü", "rich\"}"]), std::slice::from_ref(&usage)]),
        broken_call: Some(all(&[&call(&["{\"city\": \"Zü"])])),
        length: all(&[&text, &end("length")]),
        fails_midway: all(&[&text, &[json!({ "id": "c1", "error": { "code": 502, "message": "Provider disconnected unexpectedly" },
            "choices": [{ "index": 0, "delta": { "content": "" }, "finish_reason": "error" }] })]]),
        unauthorized: (400, json!({ "code": "invalid-argument", "error": "Incorrect API key provided. You can obtain an API key from the console." })),
        missing: (404, json!({ "error": { "message": "The model `m1` does not exist", "code": "model_not_found" } })),
        lookups: vec![],
    }
}

fn gemini() -> Case {
    let created = json!({ "interaction": { "id": "v1_1", "status": "in_progress", "object": "interaction", "model": "m1" }, "event_type": "interaction.created" });
    let done = |status: &str| {
        [json!({ "interaction": { "id": "v1_1", "status": status, "usage": { "total_tokens": 32, "total_input_tokens": 20,
            "total_cached_tokens": 7, "total_output_tokens": 4, "total_thought_tokens": 8 } }, "event_type": "interaction.completed" })]
    };
    let thought = [
        json!({ "index": 0, "step": { "type": "thought" }, "event_type": "step.start" }),
        json!({ "index": 0, "delta": { "type": "thought_summary", "content": { "type": "text", "text": "Hmm" } }, "event_type": "step.delta" }),
        json!({ "index": 0, "delta": { "signature": "c2ln", "type": "thought_signature" }, "event_type": "step.delta" }),
        json!({ "index": 0, "event_type": "step.stop" }),
    ];
    let text = [
        json!({ "index": 1, "step": { "type": "model_output" }, "event_type": "step.start" }),
        json!({ "index": 1, "delta": { "text": "Héllo 🌍", "type": "text" }, "event_type": "step.delta" }),
        json!({ "index": 1, "delta": { "text": " 日本", "type": "text" }, "event_type": "step.delta" }),
        json!({ "index": 1, "event_type": "step.stop" }),
    ];
    let call = |pieces: &[&str]| {
        let mut out = vec![json!({ "index": 1, "step": { "type": "function_call", "id": "call_1", "name": "weather", "arguments": {} }, "event_type": "step.start" })];
        out.extend(pieces.iter().map(|piece| {
            json!({ "index": 1, "delta": { "type": "arguments_delta", "arguments": piece }, "event_type": "step.delta" })
        }));
        out.push(json!({ "index": 1, "event_type": "step.stop" }));
        out
    };
    let all = |parts: &[&[Value]]| {
        format!("{}event: done\ndata: [DONE]\n\n", named(&[std::slice::from_ref(&created), parts.concat().as_slice()].concat(), "event_type"))
    };
    Case {
        name: "Google Gemini",
        path: "/v1beta/interactions",
        make: |url| Box::new(gemini::Gemini::new("Google Gemini", &format!("{url}/v1beta"), Some(KEY.into())).unwrap()),
        text: all(&[&text, &done("completed")]),
        call: all(&[&thought, &call(&["{\"city\": \"Zü", "rich\"}"]), &done("requires_action")]),
        broken_call: Some(all(&[&call(&["{\"city\": \"Zü"]), &done("requires_action")])),
        length: all(&[&text, &done("incomplete")]),
        fails_midway: all(&[&text, &[json!({ "error": { "message": "Deadline expired before operation could complete.", "code": "gateway_timeout" }, "event_type": "error" })]]),
        unauthorized: (400, json!([{ "error": { "code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT",
            "details": [{ "@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "API_KEY_INVALID" }] } }])),
        missing: (404, json!({ "error": { "message": "Model not found: m1", "code": "model_not_found" } })),
        lookups: vec![],
    }
}

fn ollama() -> Case {
    let line = |message: Value| json!({ "model": "m1", "created_at": "2026-12-22T00:00:00Z", "message": message, "done": false });
    let done = |reason: &str| {
        [json!({ "model": "m1", "message": { "role": "assistant", "content": "" }, "done": true, "done_reason": reason,
            "total_duration": 1, "prompt_eval_count": 20, "prompt_eval_cached_count": 7, "eval_count": 12 })]
    };
    let text = [
        line(json!({ "role": "assistant", "content": "Héllo 🌍" })),
        line(json!({ "role": "assistant", "content": " 日本" })),
    ];
    let call = [
        line(json!({ "role": "assistant", "content": "", "thinking": "Hmm" })),
        line(json!({ "role": "assistant", "content": "", "tool_calls": [{ "id": "call_1", "function": { "index": 0, "name": "weather", "arguments": { "city": "Zürich" } } }] })),
    ];
    let all = |parts: &[&[Value]]| lines(&parts.concat());
    Case {
        name: "Ollama",
        path: "/api/chat",
        make: |url| Box::new(ollama::Ollama::new("Ollama", url, Some(KEY.into())).unwrap()),
        text: all(&[&text, &done("stop")]),
        call: all(&[&call, &done("stop")]),
        broken_call: None,
        length: all(&[&text, &done("length")]),
        fails_midway: all(&[&text, &[json!({ "error": "an error was encountered while running the model" })]]),
        unauthorized: (401, json!({ "error": "unauthorized" })),
        missing: (404, json!({ "error": "model 'm1' not found" })),
        lookups: vec![("/api/show", json!({ "capabilities": ["completion", "tools", "thinking", "vision"], "thinking": { "values": [false, true], "default": true } }))],
    }
}

pub fn all() -> Vec<Case> {
    vec![anthropic(), openai(), compat(), gemini(), ollama()]
}

pub fn case(name: &str) -> Case {
    all().into_iter().find(|case| case.name == name).unwrap()
}

/// What the installed programs ask for when they are pointed at the mock, each answered with `said`.
pub fn for_programs(mock: &Mock, said: &str) {
    let usage = json!({ "input_tokens": 5, "output_tokens": 3 });
    let claude = [
        json!({ "type": "message_start", "message": { "id": "msg_1", "type": "message", "role": "assistant", "content": [],
            "model": "claude-opus-5-6", "stop_reason": null, "usage": usage } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": said } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 3 } }),
        json!({ "type": "message_stop" }),
    ];
    let event_stream = |body: String| ok(body).header("content-type", "text/event-stream");
    mock.on("/v1/messages?beta=true", [event_stream(named(&claude, "type"))]);

    let item = json!({ "id": "msg_1", "type": "message", "role": "assistant", "status": "completed",
        "content": [{ "type": "output_text", "text": said, "annotations": [] }] });
    let response = |status: &str, output: Value| json!({ "id": "resp_1", "object": "response", "status": status, "model": "m", "output": output,
        "usage": { "input_tokens": 5, "input_tokens_details": { "cached_tokens": 0 }, "output_tokens": 3, "output_tokens_details": { "reasoning_tokens": 0 }, "total_tokens": 8 } });
    let codex = [
        json!({ "type": "response.created", "response": response("in_progress", json!([])) }),
        json!({ "type": "response.output_item.added", "output_index": 0, "item": { "id": "msg_1", "type": "message", "role": "assistant", "content": [] } }),
        json!({ "type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": said }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": item }),
        json!({ "type": "response.completed", "response": response("completed", json!([item])) }),
    ];
    mock.on("/v1/responses", [event_stream(named(&codex, "type"))]);

    let gemini = json!({ "candidates": [{ "content": { "role": "model", "parts": [{ "text": said }] }, "index": 0, "finishReason": "STOP" }],
        "usageMetadata": { "promptTokenCount": 5, "candidatesTokenCount": 3, "totalTokenCount": 8 }, "modelVersion": "m" });
    let path = "/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse";
    mock.on(path, [event_stream(unnamed(&[gemini], false))]);

    let chunk = |delta: Value, reason: Value| json!({ "id": "c1", "object": "chat.completion.chunk", "created": 1, "model": "m1",
        "choices": [{ "index": 0, "delta": delta, "finish_reason": reason }], "usage": { "prompt_tokens": 5, "completion_tokens": 3, "total_tokens": 8 } });
    let opencode = [chunk(json!({ "role": "assistant", "content": said }), Value::Null), chunk(json!({}), json!("stop"))];
    mock.on("/v1/chat/completions", [event_stream(unnamed(&opencode, true))]);
}

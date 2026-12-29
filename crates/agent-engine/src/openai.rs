//! OpenAI Responses API. The current models do not offer function calls on Chat Completions.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::decode::Format;
use crate::http::Http;
use crate::types::*;
use crate::wire::{input_text, parse_input, u};

const NATIVE: &str = "openai";
/// The model list has no capabilities, only names. These families do not hold a conversation.
const NOT_CHAT: [&str; 13] = [
    "embedding", "tts", "whisper", "dall-e", "image", "audio", "realtime", "transcribe", "moderation", "sora",
    "instruct", "babbage", "davinci",
];

pub struct OpenAi {
    http: Http,
    /// How much of the `reasoning` setting each model accepted: 2 all, 1 effort only, 0 nothing.
    reasoning: Mutex<HashMap<String, u8>>,
    /// Models that allow fewer tokens than asked for. They answer up to their own limit instead.
    short: Mutex<HashSet<String>>,
}

impl OpenAi {
    pub fn new(name: &str, base: &str, key: Option<String>) -> Result<Self, EngineError> {
        Ok(Self { http: Http::new(name, base, key, ("authorization", "Bearer "))?, reasoning: Mutex::default(), short: Mutex::default() })
    }
}

pub(crate) fn effort(effort: Effort) -> Option<&'static str> {
    match effort {
        Effort::Auto => None,
        Effort::Low => Some("low"),
        Effort::Medium => Some("medium"),
        Effort::High => Some("high"),
    }
}

fn body(request: &ChatRequest, reasoning: u8) -> Value {
    let mut body = json!({
        "model": request.model,
        "input": request.messages.iter().flat_map(items).collect::<Vec<_>>(),
        "max_output_tokens": request.max_tokens,
        "store": false,
        "stream": true,
    });
    if !request.system.is_empty() {
        body["instructions"] = json!(request.system);
    }
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.input_schema,
                    "strict": false,
                })
            })
            .collect();
    }
    let mut settings = json!({});
    if reasoning == 2 {
        settings["summary"] = json!("auto");
    }
    if let Some(level) = effort(request.effort).filter(|_| reasoning > 0) {
        settings["effort"] = json!(level);
    }
    if settings != json!({}) {
        body["reasoning"] = settings;
    }
    body
}

fn items(message: &Message) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut phase = Value::Null;
    let (role, kind) = match message.role {
        Role::User => ("user", "input_text"),
        Role::Assistant => ("assistant", "output_text"),
    };
    // Neighbouring text and images belong to one message item.
    let mut content: Vec<Value> = Vec::new();
    let flush = |content: &mut Vec<Value>, phase: &mut Value, out: &mut Vec<Value>| {
        if !content.is_empty() {
            let mut item = json!({ "type": "message", "role": role, "content": std::mem::take(content) });
            if !phase.is_null() {
                item["phase"] = phase.take();
            }
            out.push(item);
        }
    };
    for block in &message.blocks {
        match block {
            Block::Text { text } if !text.is_empty() => content.push(json!({ "type": kind, "text": text })),
            Block::Image { media_type, data } => content.push(json!({
                "type": "input_image", "image_url": format!("data:{media_type};base64,{data}"),
            })),
            Block::Text { .. } | Block::Thinking { .. } => {}
            Block::Native { provider, value } if provider == NATIVE => {
                flush(&mut content, &mut phase, &mut out);
                match value.get("phase") {
                    Some(seen) if value.get("type").is_none() => phase = seen.clone(),
                    _ => out.push(value.clone()),
                }
            }
            Block::Native { .. } => {}
            Block::ToolUse { id, name, input } => {
                flush(&mut content, &mut phase, &mut out);
                out.push(json!({
                    "type": "function_call", "call_id": id, "name": name, "arguments": input_text(input),
                }));
            }
            Block::ToolResult { id, content: result, .. } => {
                flush(&mut content, &mut phase, &mut out);
                out.push(json!({ "type": "function_call_output", "call_id": id, "output": result }));
            }
        }
    }
    flush(&mut content, &mut phase, &mut out);
    out
}

fn collect(item: &Value, blocks: &mut Vec<Block>, refused: &mut bool) {
    let native = |value: Value| Block::Native { provider: NATIVE.into(), value };
    match item["type"].as_str() {
        Some("message") => {
            if item["phase"].is_string() {
                blocks.push(native(json!({ "phase": item["phase"] })));
            }
            for part in item["content"].as_array().into_iter().flatten() {
                if let Some(text) = part["text"].as_str() {
                    blocks.push(Block::Text { text: text.into() });
                } else if let Some(text) = part["refusal"].as_str() {
                    *refused = true;
                    blocks.push(Block::Text { text: text.into() });
                }
            }
        }
        Some("function_call") => blocks.push(Block::ToolUse {
            id: item["call_id"].as_str().unwrap_or_default().into(),
            name: item["name"].as_str().unwrap_or_default().into(),
            input: parse_input(item["arguments"].as_str().unwrap_or_default()),
        }),
        _ => blocks.push(native(item.clone())),
    }
}

#[async_trait]
impl Provider for OpenAi {
    fn name(&self) -> &str {
        &self.http.provider
    }

    fn on_device(&self) -> bool {
        self.http.on_device()
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        let list = self.http.get("/models").await?;
        let mut ids: Vec<&str> = list["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|model| model["id"].as_str())
            .filter(|id| !NOT_CHAT.iter().any(|family| id.contains(family)))
            .collect();
        ids.sort_unstable();
        let info = |id: &str| ModelInfo {
            label: format!("{} · {id}", self.http.provider),
            provider: self.http.provider.clone(),
            model: id.into(),
            on_device: self.on_device(),
            tools: true,
            images: true,
        };
        Ok(ids.into_iter().map(info).collect())
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        let known = self.reasoning.lock().expect("reasoning").get(&request.model).copied();
        let mut reasoning = known.unwrap_or(2);
        let mut frames = loop {
            let mut body = body(request, reasoning);
            let short = self.short.lock().expect("short").contains(&request.model);
            if short {
                body.as_object_mut().expect("body").shift_remove("max_output_tokens");
            }
            match self.http.stream("/responses", &body, &[], Format::Events, cancel).await {
                Ok(frames) => break frames,
                // Older models refuse the reasoning setting, and some accounts may not see summaries.
                Err(failure)
                    if reasoning > 0
                        && failure.status == 400
                        && failure.body["error"]["param"]
                            .as_str()
                            .is_some_and(|param| param.starts_with("reasoning")) =>
                {
                    reasoning = if failure.body["error"]["param"] == "reasoning.summary" { reasoning - 1 } else { 0 };
                }
                Err(failure) if !short && failure.status == 400 && failure.body["error"]["param"] == "max_output_tokens" => {
                    self.short.lock().expect("short").insert(request.model.clone());
                }
                Err(failure) => return Err(failure.about(&request.model).into()),
            }
        };
        self.reasoning.lock().expect("reasoning").insert(request.model.clone(), reasoning);

        let mut blocks = Vec::new();
        let mut refused = false;
        while let Some(event) = frames.next().await? {
            let kind = event["type"].as_str().unwrap_or_default();
            match kind {
                "response.output_text.delta" | "response.refusal.delta" => {
                    sink(Delta::Text(event["delta"].as_str().unwrap_or_default().into()));
                }
                "response.reasoning_summary_text.delta" => {
                    sink(Delta::Thinking(event["delta"].as_str().unwrap_or_default().into()));
                }
                "response.output_item.done" => collect(&event["item"], &mut blocks, &mut refused),
                "response.completed" | "response.incomplete" => {
                    let response = &event["response"];
                    let seen = &response["usage"];
                    let usage = Usage {
                        input: u(&seen["input_tokens"]),
                        output: u(&seen["output_tokens"]),
                        cached: u(&seen["input_tokens_details"]["cached_tokens"]),
                    };
                    let why = response["incomplete_details"]["reason"].as_str();
                    let stop = match why {
                        Some("max_output_tokens") => Stop::MaxTokens,
                        Some("content_filter") => Stop::Refused,
                        Some(why) => return Err(self.http.fail(format!("the answer was interrupted: {why}"), true)),
                        _ if refused => Stop::Refused,
                        _ if blocks.iter().any(|block| matches!(block, Block::ToolUse { .. })) => Stop::ToolUse,
                        _ => Stop::End,
                    };
                    return Ok(Turn { blocks, stop, usage });
                }
                "response.failed" => {
                    return Err(self.http.explain(0, &event["response"]).about(&request.model).into());
                }
                "error" => return Err(self.http.explain(0, &event).about(&request.model).into()),
                _ => {}
            }
        }
        Err(frames.cut_short())
    }
}

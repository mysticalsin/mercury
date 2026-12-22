//! Google Gemini Interactions API, used statelessly: Mercury keeps the conversation.

use std::collections::BTreeMap;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::decode::Format;
use crate::http::Http;
use crate::types::*;
use crate::wire::{call_id, input_object, input_text, parse_input, u};

const NATIVE: &str = "gemini";
const NOT_CHAT: [&str; 9] =
    ["embedding", "image", "tts", "audio", "live", "computer-use", "robotics", "deep-research", "aqa"];

pub struct Gemini {
    http: Http,
}

impl Gemini {
    pub fn new(name: &str, base: &str, key: Option<String>) -> Result<Self, EngineError> {
        let http = Http::new(name, base, key, ("x-goog-api-key", ""))?.header("api-revision", "2026-05-20");
        Ok(Self { http })
    }
}

fn body(request: &ChatRequest) -> Value {
    let mut names = BTreeMap::new();
    let mut settings = json!({ "max_output_tokens": request.max_tokens, "thinking_summaries": "auto" });
    if let Some(level) = crate::openai::effort(request.effort) {
        settings["thinking_level"] = json!(level);
    }
    let mut body = json!({
        "model": request.model,
        "input": request.messages.iter().flat_map(|message| steps(message, &mut names)).collect::<Vec<_>>(),
        "generation_config": settings,
        "store": false,
        "stream": true,
    });
    if !request.system.is_empty() {
        body["system_instruction"] = json!(request.system);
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
                })
            })
            .collect();
    }
    body
}

/// `names` remembers which tool each call used, because a result must repeat the name.
fn steps(message: &Message, names: &mut BTreeMap<String, String>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let kind = if message.role == Role::User { "user_input" } else { "model_output" };
    let mut content: Vec<Value> = Vec::new();
    let flush = |content: &mut Vec<Value>, out: &mut Vec<Value>| {
        if !content.is_empty() {
            out.push(json!({ "type": kind, "content": std::mem::take(content) }));
        }
    };
    for block in &message.blocks {
        match block {
            Block::Text { text } if text.is_empty() => {}
            Block::Text { text } => content.push(json!({ "type": "text", "text": text })),
            Block::Image { media_type, data } => {
                content.push(json!({ "type": "image", "data": data, "mime_type": media_type }));
            }
            Block::Thinking { .. } => {}
            Block::Native { provider, value } => {
                if provider == NATIVE {
                    flush(&mut content, &mut out);
                    out.push(value.clone());
                }
            }
            Block::ToolUse { id, name, input } => {
                flush(&mut content, &mut out);
                names.insert(id.clone(), name.clone());
                out.push(json!({
                    "type": "function_call", "id": id, "name": name, "arguments": input_object(input),
                }));
            }
            Block::ToolResult { id, content: result, is_error } => {
                flush(&mut content, &mut out);
                out.push(json!({
                    "type": "function_result",
                    "call_id": id,
                    "name": names.get(id).cloned().unwrap_or_default(),
                    "result": [{ "type": "text", "text": result }],
                    "is_error": is_error,
                }));
            }
        }
    }
    flush(&mut content, &mut out);
    out
}

/// One step while its pieces arrive. `arguments` is the raw JSON text of a call.
struct Step {
    value: Value,
    text: String,
    arguments: String,
}

impl Step {
    fn finish(mut self) -> Option<Block> {
        match self.value["type"].as_str() {
            Some("model_output") => (!self.text.is_empty()).then_some(Block::Text { text: self.text }),
            Some("function_call") => {
                let whole = &self.value["arguments"];
                let raw = if self.arguments.is_empty() && whole.is_object() { input_text(whole) } else { self.arguments };
                Some(Block::ToolUse {
                    id: self.value["id"].as_str().filter(|id| !id.is_empty()).map_or_else(call_id, str::to_owned),
                    name: self.value["name"].as_str().unwrap_or_default().into(),
                    input: parse_input(&raw),
                })
            }
            _ => {
                if !self.text.is_empty() {
                    self.value["summary"] = json!([{ "type": "text", "text": self.text }]);
                }
                Some(Block::Native { provider: NATIVE.into(), value: self.value })
            }
        }
    }
}

#[async_trait]
impl Provider for Gemini {
    fn name(&self) -> &str {
        &self.http.provider
    }

    fn on_device(&self) -> bool {
        self.http.on_device()
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        let mut out = Vec::new();
        let mut path = "/models?pageSize=1000".to_owned();
        loop {
            let page = self.http.get(&path).await?;
            for model in page["models"].as_array().into_iter().flatten() {
                let Some(id) = model["name"].as_str().map(|name| name.trim_start_matches("models/")) else {
                    continue;
                };
                let answers = model["supportedGenerationMethods"]
                    .as_array()
                    .is_some_and(|methods| methods.iter().any(|method| method == "generateContent"));
                if !answers || !id.starts_with("gemini") || NOT_CHAT.iter().any(|family| id.contains(family)) {
                    continue;
                }
                out.push(ModelInfo {
                    label: format!("{} · {id}", self.http.provider),
                    provider: self.http.provider.clone(),
                    model: id.into(),
                    on_device: self.on_device(),
                    tools: true,
                    images: true,
                });
            }
            match page["nextPageToken"].as_str().filter(|token| !token.is_empty()) {
                Some(token) => {
                    let token: String = url::form_urlencoded::byte_serialize(token.as_bytes()).collect();
                    path = format!("/models?pageSize=1000&pageToken={token}");
                }
                None => return Ok(out),
            }
        }
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        let mut frames = self
            .http
            .stream("/interactions", &body(request), &[], Format::Events, cancel)
            .await
            .map_err(|failure| failure.about(&request.model))?;
        let mut open: BTreeMap<u64, Step> = BTreeMap::new();
        while let Some(event) = frames.next().await? {
            match event["event_type"].as_str().unwrap_or_default() {
                "step.start" if event["step"].is_object() => {
                    let step = Step { value: event["step"].clone(), text: String::new(), arguments: String::new() };
                    open.insert(u(&event["index"]), step);
                }
                "step.delta" => {
                    let Some(step) = open.get_mut(&u(&event["index"])) else { continue };
                    let delta = &event["delta"];
                    match delta["type"].as_str().unwrap_or_default() {
                        "text" => {
                            let piece = delta["text"].as_str().unwrap_or_default();
                            step.text.push_str(piece);
                            sink(Delta::Text(piece.into()));
                        }
                        "thought_summary" => {
                            let piece = delta["content"]["text"].as_str().unwrap_or_default();
                            step.text.push_str(piece);
                            sink(Delta::Thinking(piece.into()));
                        }
                        "thought_signature" => step.value["signature"] = delta["signature"].clone(),
                        "arguments_delta" => {
                            step.arguments.push_str(delta["arguments"].as_str().unwrap_or_default());
                        }
                        _ => {}
                    }
                }
                "error" => return Err(self.http.explain(0, &event).about(&request.model).into()),
                "interaction.completed" => {
                    let done = &event["interaction"];
                    let seen = &done["usage"];
                    let usage = Usage {
                        input: u(&seen["total_input_tokens"]),
                        output: u(&seen["total_output_tokens"]) + u(&seen["total_thought_tokens"]),
                        cached: u(&seen["total_cached_tokens"]),
                    };
                    let stop = match done["status"].as_str() {
                        Some("requires_action") => Stop::ToolUse,
                        Some("incomplete") => Stop::MaxTokens,
                        Some("completed") => Stop::End,
                        _ => return Err(self.http.explain(0, done).about(&request.model).into()),
                    };
                    let blocks = open.into_values().filter_map(Step::finish).collect();
                    return Ok(Turn { blocks, stop, usage });
                }
                _ => {}
            }
        }
        Err(frames.cut_short())
    }
}

//! Anthropic Messages API.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::decode::Format;
use crate::http::{Failure, Http};
use crate::types::*;
use crate::wire::{input_object, parse_input, u};

const NATIVE: &str = "anthropic";
const MISMATCH: &str = "is bound to a different conversation";
const BINDING_BETA: (&str, &str) = ("anthropic-beta", "thinking-binding-controls-2026-08-01");

pub struct Anthropic {
    http: Http,
    /// What each model accepts, asked once. Sending a setting a model does not know is an error.
    abilities: Mutex<HashMap<String, Abilities>>,
}

#[derive(Clone, Debug, Default)]
struct Abilities {
    adaptive: bool,
    efforts: Vec<&'static str>,
    max_tokens: Option<u64>,
}

fn abilities(model: &Value) -> Abilities {
    let can = &model["capabilities"];
    let yes = |value: &Value| value["supported"] == true;
    Abilities {
        adaptive: yes(&can["thinking"]["types"]["adaptive"]),
        efforts: ["low", "medium", "high"].into_iter().filter(|level| yes(&can["effort"][*level])).collect(),
        max_tokens: model["max_tokens"].as_u64(),
    }
}

impl Anthropic {
    pub fn new(name: &str, base: &str, key: Option<String>) -> Result<Self, EngineError> {
        let http = Http::new(name, base, key, ("x-api-key", ""))?.header("anthropic-version", "2026-10-21");
        Ok(Self { http, abilities: Mutex::default() })
    }

    async fn abilities(&self, model: &str) -> Result<Abilities, EngineError> {
        if let Some(known) = self.abilities.lock().expect("abilities").get(model) {
            return Ok(known.clone());
        }
        let path = format!("/v1/models/{}", urlencode(model));
        let found = self.http.get(&path).await.map_err(|error| match error {
            EngineError::UnknownModel { provider, .. } => {
                EngineError::UnknownModel { provider, model: model.into() }
            }
            error => error,
        })?;
        let found = abilities(&found);
        self.abilities.lock().expect("abilities").insert(model.into(), found.clone());
        Ok(found)
    }
}

fn urlencode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn body(request: &ChatRequest, able: &Abilities) -> Value {
    let max_tokens = able.max_tokens.map_or(request.max_tokens.into(), |most| most.min(request.max_tokens.into()));
    let mut body = json!({
        "model": request.model,
        "max_tokens": max_tokens,
        "stream": true,
        "cache_control": { "type": "ephemeral" },
        "messages": request.messages.iter().filter_map(message).collect::<Vec<_>>(),
    });
    if !request.system.is_empty() {
        body["system"] = json!(request.system);
    }
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": tool.input_schema,
                    "eager_input_streaming": true,
                })
            })
            .collect();
    }
    if able.adaptive {
        body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
    }
    let effort = match request.effort {
        Effort::Auto => "",
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
    };
    if able.efforts.contains(&effort) {
        body["output_config"] = json!({ "effort": effort });
    }
    body
}

fn message(message: &Message) -> Option<Value> {
    let content: Vec<Value> = message
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text { text } if text.is_empty() => None,
            Block::Text { text } => Some(json!({ "type": "text", "text": text })),
            Block::Image { media_type, data } => Some(json!({
                "type": "image",
                "source": { "type": "base64", "media_type": media_type, "data": data },
            })),
            // Reasoning without a signature came from another provider and would be refused.
            Block::Thinking { signature, .. } if signature.is_empty() => None,
            Block::Thinking { text, signature } => {
                Some(json!({ "type": "thinking", "thinking": text, "signature": signature }))
            }
            Block::Native { provider, value } => (provider == NATIVE).then(|| value.clone()),
            Block::ToolUse { id, name, input } => {
                Some(json!({ "type": "tool_use", "id": id, "name": name, "input": input_object(input) }))
            }
            Block::ToolResult { id, content, is_error } => Some(json!({
                "type": "tool_result", "tool_use_id": id, "content": content, "is_error": is_error,
            })),
        })
        .collect();
    let role = if message.role == Role::User { "user" } else { "assistant" };
    (!content.is_empty()).then(|| json!({ "role": role, "content": content }))
}

/// One content block while its pieces arrive.
enum Part {
    Text(String),
    Thinking { text: String, signature: String },
    Tool { id: String, name: String, input: String },
    Native(Value),
}

fn begin(block: &Value) -> Part {
    let text = |field: &str| block[field].as_str().unwrap_or_default().to_owned();
    match block["type"].as_str() {
        Some("text") => Part::Text(text("text")),
        Some("thinking") => Part::Thinking { text: text("thinking"), signature: text("signature") },
        Some("tool_use") => Part::Tool { id: text("id"), name: text("name"), input: String::new() },
        _ => Part::Native(block.clone()),
    }
}

fn finish(part: Part) -> Block {
    match part {
        Part::Text(text) => Block::Text { text },
        Part::Thinking { text, signature } => Block::Thinking { text, signature },
        Part::Tool { id, name, input } => Block::ToolUse { id, name, input: parse_input(&input) },
        Part::Native(value) => Block::Native { provider: NATIVE.into(), value },
    }
}

fn read_usage(usage: &mut Usage, seen: &Value) {
    if seen["input_tokens"].is_u64() {
        usage.cached = u(&seen["cache_read_input_tokens"]);
        usage.input = u(&seen["input_tokens"]) + usage.cached + u(&seen["cache_creation_input_tokens"]);
    }
    if seen["output_tokens"].is_u64() {
        usage.output = u(&seen["output_tokens"]);
    }
}

#[async_trait]
impl Provider for Anthropic {
    fn name(&self) -> &str {
        &self.http.provider
    }

    fn on_device(&self) -> bool {
        self.http.on_device()
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        let mut out = Vec::new();
        let mut path = "/v1/models?limit=1000".to_owned();
        loop {
            let page = self.http.get(&path).await?;
            for model in page["data"].as_array().into_iter().flatten() {
                let Some(id) = model["id"].as_str() else { continue };
                self.abilities.lock().expect("abilities").insert(id.into(), abilities(model));
                out.push(ModelInfo {
                    label: format!("{} · {id}", self.http.provider),
                    provider: self.http.provider.clone(),
                    model: id.into(),
                    on_device: self.on_device(),
                    tools: true,
                    images: model["capabilities"]["image_input"]["supported"] != false,
                });
            }
            match page["last_id"].as_str() {
                Some(last) if page["has_more"] == true => {
                    path = format!("/v1/models?limit=1000&after_id={}", urlencode(last));
                }
                _ => return Ok(out),
            }
        }
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        let able = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(EngineError::Cancelled),
            able = self.abilities(&request.model) => able?,
        };
        let mut body = body(request, &able);
        let opened = self.http.stream("/v1/messages", &body, &[], Format::Events, cancel).await;
        let mut frames = match opened {
            // The instructions or tools changed while this run was waiting. The documented recovery
            // is to let the API leave out the reasoning that no longer fits.
            Err(Failure { status: 400, body: reply, .. })
                if reply["error"]["message"].as_str().is_some_and(|text| text.contains(MISMATCH)) =>
            {
                body["thinking"]["type"] = json!("adaptive");
                body["thinking"]["block_binding"] = json!({ "prefix_mismatch_behavior": "drop_block" });
                self.http
                    .stream("/v1/messages", &body, &[BINDING_BETA], Format::Events, cancel)
                    .await
                    .map_err(|failure| failure.about(&request.model))?
            }
            opened => opened.map_err(|failure| failure.about(&request.model))?,
        };

        let mut parts: BTreeMap<u64, Part> = BTreeMap::new();
        let mut usage = Usage::default();
        let mut reason = String::new();
        while let Some(event) = frames.next().await? {
            match event["type"].as_str().unwrap_or_default() {
                "message_start" => read_usage(&mut usage, &event["message"]["usage"]),
                "content_block_start" => {
                    parts.insert(u(&event["index"]), begin(&event["content_block"]));
                }
                "content_block_delta" => {
                    let delta = &event["delta"];
                    let piece = |field: &str| delta[field].as_str().unwrap_or_default();
                    match (parts.get_mut(&u(&event["index"])), delta["type"].as_str().unwrap_or_default()) {
                        (Some(Part::Text(text)), "text_delta") => {
                            text.push_str(piece("text"));
                            sink(Delta::Text(piece("text").into()));
                        }
                        (Some(Part::Thinking { text, .. }), "thinking_delta") => {
                            text.push_str(piece("thinking"));
                            sink(Delta::Thinking(piece("thinking").into()));
                        }
                        (Some(Part::Thinking { signature, .. }), "signature_delta") => {
                            signature.push_str(piece("signature"));
                        }
                        (Some(Part::Tool { input, .. }), "input_json_delta") => {
                            input.push_str(piece("partial_json"));
                        }
                        _ => {}
                    }
                }
                "message_delta" => {
                    read_usage(&mut usage, &event["usage"]);
                    if let Some(seen) = event["delta"]["stop_reason"].as_str() {
                        reason = seen.into();
                    }
                }
                "error" => return Err(self.http.explain(0, &event).about(&request.model).into()),
                "message_stop" => {
                    let stop = match reason.as_str() {
                        "tool_use" => Stop::ToolUse,
                        "max_tokens" | "model_context_window_exceeded" => Stop::MaxTokens,
                        "refusal" => Stop::Refused,
                        "schema_enforcement_failed" => {
                            return Err(self.http.fail("the answer did not match the tool's fields", true));
                        }
                        _ => Stop::End,
                    };
                    return Ok(Turn { blocks: parts.into_values().map(finish).collect(), stop, usage });
                }
                _ => {}
            }
        }
        Err(frames.cut_short())
    }
}

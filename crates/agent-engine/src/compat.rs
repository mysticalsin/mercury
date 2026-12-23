//! Any server that speaks OpenAI Chat Completions: LM Studio, OpenRouter, xAI, Groq, DeepSeek,
//! Mistral or an address the person enters.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::decode::Format;
use crate::http::Http;
use crate::openai::effort;
use crate::types::*;
use crate::wire::{call_id, input_text, parse_input, u};

/// Settings that some servers refuse. A request refused because of one is sent again without it.
const OPTIONAL: [&str; 3] = ["reasoning_effort", "stream_options", "max_tokens"];
const NOT_CHAT: [&str; 7] = ["embed", "whisper", "tts", "image", "imagine", "moderation", "guard"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    Plain,
    /// Its own list knows what each model can do.
    LmStudio,
    /// Its public list answers even with a wrong key, so the key is checked first.
    OpenRouter,
}

pub struct Compat {
    http: Http,
    flavor: Flavor,
    /// Optional settings each model's server refused before.
    refused: Mutex<HashMap<String, HashSet<&'static str>>>,
    /// Whether each model takes tools, as its server's list says or as it showed by refusing them.
    tools: Mutex<HashMap<String, bool>>,
}

impl Compat {
    pub fn new(name: &str, base: &str, key: Option<String>, flavor: Flavor) -> Result<Self, EngineError> {
        let base = if flavor == Flavor::LmStudio { base.trim_end_matches('/').trim_end_matches("/v1") } else { base };
        let http = Http::new(name, base, key, ("authorization", "Bearer "))?;
        Ok(Self { http, flavor, refused: Mutex::default(), tools: Mutex::default() })
    }

    fn path(&self, path: &str) -> String {
        if self.flavor == Flavor::LmStudio { format!("/v1{path}") } else { path.into() }
    }

    fn info(&self, id: &str, tools: bool, images: bool) -> ModelInfo {
        ModelInfo {
            label: format!("{} · {id}", self.http.provider),
            provider: self.http.provider.clone(),
            model: id.into(),
            on_device: self.on_device(),
            tools,
            images,
        }
    }

    fn body(&self, request: &ChatRequest) -> Value {
        let mut messages = Vec::new();
        if !request.system.is_empty() {
            messages.push(json!({ "role": "system", "content": request.system }));
        }
        for message in &request.messages {
            self.write(message, &mut messages);
        }
        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "max_tokens": request.max_tokens,
            "stream": true,
            "stream_options": { "include_usage": true },
        });
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|tool| {
                    json!({ "type": "function", "function": {
                        "name": tool.name, "description": tool.description, "parameters": tool.input_schema,
                    }})
                })
                .collect();
        }
        if let Some(level) = effort(request.effort) {
            body["reasoning_effort"] = json!(level);
        }
        body
    }

    fn write(&self, message: &Message, out: &mut Vec<Value>) {
        let mut content = Vec::new();
        let mut text = String::new();
        let mut calls = Vec::new();
        let mut reasoning = json!({});
        for block in &message.blocks {
            match block {
                Block::Text { text: piece } => {
                    text.push_str(piece);
                    content.push(json!({ "type": "text", "text": piece }));
                }
                Block::Image { media_type, data } => content.push(json!({
                    "type": "image_url", "image_url": { "url": format!("data:{media_type};base64,{data}") },
                })),
                Block::ToolUse { id, name, input } => calls.push(json!({
                    "id": id, "type": "function", "function": { "name": name, "arguments": input_text(input) },
                })),
                Block::ToolResult { id, content, is_error } => {
                    let content = if *is_error { format!("Error: {content}") } else { content.clone() };
                    out.push(json!({ "role": "tool", "tool_call_id": id, "content": content }));
                }
                Block::Native { provider, value } if *provider == self.http.provider => reasoning = value.clone(),
                Block::Native { .. } | Block::Thinking { .. } => {}
            }
        }
        let mut item = match message.role {
            Role::User if content.is_empty() => return,
            Role::User if message.blocks.iter().any(|block| matches!(block, Block::Image { .. })) => {
                json!({ "role": "user", "content": content })
            }
            Role::User => json!({ "role": "user", "content": text }),
            Role::Assistant => json!({ "role": "assistant", "content": text }),
        };
        if !calls.is_empty() {
            item["tool_calls"] = json!(calls);
        }
        for (field, value) in reasoning.as_object().into_iter().flatten() {
            item[field] = value.clone();
        }
        out.push(item);
    }
}

#[derive(Default)]
struct Call {
    index: Option<u64>,
    id: String,
    name: String,
    input: String,
}

fn add_calls(calls: &mut Vec<Call>, pieces: &Value) {
    for piece in pieces.as_array().into_iter().flatten() {
        let index = piece["index"].as_u64();
        let id = piece["id"].as_str().unwrap_or_default();
        let name = piece["function"]["name"].as_str().unwrap_or_default();
        let known = match index {
            Some(_) => calls.iter().rposition(|call| call.index == index),
            None if id.is_empty() => calls.len().checked_sub(1),
            None => calls.iter().position(|call| call.id == id),
        };
        // Some servers give every call the same index. A name under another id starts a new call.
        let known = known.filter(|at| {
            let call: &Call = &calls[*at];
            id.is_empty() || name.is_empty() || call.id.is_empty() || call.id == id
        });
        let at = known.unwrap_or_else(|| {
            calls.push(Call { index, ..Call::default() });
            calls.len() - 1
        });
        let call = &mut calls[at];
        if call.id.is_empty() {
            call.id = id.into();
        }
        if call.name.is_empty() {
            call.name = name.into();
        }
        match &piece["function"]["arguments"] {
            Value::String(text) => call.input.push_str(text),
            Value::Null => {}
            whole => call.input.push_str(&whole.to_string()),
        }
    }
}

/// OpenRouter sends its reasoning blocks in pieces and wants the whole blocks back.
fn add_details(details: &mut Vec<Value>, pieces: &Value) {
    for piece in pieces.as_array().into_iter().flatten() {
        let same = |last: &&mut Value| {
            last.is_object() && last["index"] == piece["index"] && last["type"] == piece["type"]
        };
        let Some(last) = details.last_mut().filter(same) else {
            details.push(piece.clone());
            continue;
        };
        for (field, value) in piece.as_object().into_iter().flatten() {
            match (&mut last[field], value) {
                (Value::String(old), Value::String(new)) if ["text", "summary", "data"].contains(&field.as_str()) => {
                    old.push_str(new);
                }
                (old, new) if !new.is_null() => *old = new.clone(),
                _ => {}
            }
        }
    }
}

#[async_trait]
impl Provider for Compat {
    fn name(&self) -> &str {
        &self.http.provider
    }

    fn on_device(&self) -> bool {
        self.http.on_device()
    }

    /// Only the lists of LM Studio and OpenRouter say. Elsewhere the server refuses what it cannot read.
    async fn can_see(&self, model: &str) -> Result<bool, EngineError> {
        if self.flavor == Flavor::Plain {
            return Ok(true);
        }
        let listed = self.models().await?;
        Ok(listed.iter().find(|info| info.model == model).is_none_or(|info| info.images))
    }

    async fn can_use_tools(&self, model: &str) -> Result<bool, EngineError> {
        let known = |tools: &HashMap<String, bool>| tools.get(model).copied();
        if let Some(can) = known(&self.tools.lock().expect("tools")) {
            return Ok(can);
        }
        // Only these two lists say it. Without an answer the request itself shows what is wrong.
        if self.flavor != Flavor::Plain
            && let Ok(models) = self.models().await
        {
            let mut tools = self.tools.lock().expect("tools");
            for info in models {
                tools.entry(info.model).or_insert(info.tools);
            }
            return Ok(known(&tools).unwrap_or(true));
        }
        Ok(true)
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        if self.flavor == Flavor::OpenRouter {
            self.http.get("/key").await?;
        }
        if self.flavor == Flavor::LmStudio {
            // Versions before the native list answer 404 here and are read through /v1/models below.
            if let Ok(list) = self.http.get("/api/v1/models").await
                && let Some(models) = list["models"].as_array()
            {
                let chat = models.iter().filter(|model| model["type"] == "llm");
                return Ok(chat
                    .filter_map(|model| {
                        let can = &model["capabilities"];
                        let id = model["key"].as_str()?;
                        Some(self.info(id, can["trained_for_tool_use"] == true, can["vision"] == true))
                    })
                    .collect());
            }
        }
        let list = self.http.get(&self.path("/models")).await?;
        // A few servers answer with the bare array.
        let models = list["data"].as_array().or_else(|| list.as_array());
        let Some(models) = models else {
            return Err(self.http.fail("the reply has no model list. Check the address", false));
        };
        let info = |model: &Value| {
            let id = model["id"].as_str()?;
            if NOT_CHAT.iter().any(|family| id.to_lowercase().contains(family)) {
                return None;
            }
            let has = |list: &Value, wanted: &str| {
                list.as_array().is_none_or(|list| list.iter().any(|entry| entry == wanted))
            };
            Some(self.info(
                id,
                has(&model["supported_parameters"], "tools"),
                has(&model["architecture"]["input_modalities"], "image"),
            ))
        };
        let mut out: Vec<ModelInfo> = models.iter().filter_map(info).collect();
        // Agents work through tools. OpenRouter lists many models that take none.
        if self.flavor == Flavor::OpenRouter {
            out.retain(|model| model.tools);
        }
        out.sort_by(|a, b| a.model.cmp(&b.model));
        Ok(out)
    }

    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<Turn, EngineError> {
        let mut body = self.body(request);
        for field in self.refused.lock().expect("refused").get(&request.model).into_iter().flatten() {
            body.as_object_mut().expect("body").shift_remove(*field);
        }
        let path = self.path("/chat/completions");
        let mut frames = loop {
            match self.http.stream(&path, &body, &[], Format::Events, cancel).await {
                Ok(frames) => break frames,
                Err(failure) if matches!(failure.status, 400 | 404 | 422) => {
                    let reason = failure.body.to_string();
                    let unwanted = OPTIONAL
                        .into_iter()
                        .find(|field| body.get(field).is_some() && reason.contains(field));
                    let Some(field) = unwanted else {
                        let lower = reason.to_lowercase();
                        let mut sent = request.messages.iter().flat_map(|message| &message.blocks);
                        let first = !sent.any(|block| matches!(block, Block::ToolUse { .. }));
                        let about_tools = lower.contains("tool") || lower.contains("function call");
                        if first && about_tools && !request.tools.is_empty() {
                            self.tools.lock().expect("tools").insert(request.model.clone(), false);
                        }
                        return Err(failure.about(&request.model).into());
                    };
                    body.as_object_mut().expect("body").shift_remove(field);
                    let mut refused = self.refused.lock().expect("refused");
                    refused.entry(request.model.clone()).or_default().insert(field);
                }
                Err(failure) => return Err(failure.about(&request.model).into()),
            }
        };

        let mut text = String::new();
        let mut thinking = String::new();
        let mut replay = String::new();
        let mut details = Vec::new();
        let mut calls = Vec::new();
        let mut usage = Usage::default();
        let mut reason = None;
        while let Some(chunk) = frames.next().await? {
            if chunk["error"].is_object() || chunk["error"].is_string() {
                let status = chunk["error"]["code"].as_u64().unwrap_or(0) as u16;
                return Err(self.http.explain(status, &chunk).about(&request.model).into());
            }
            if chunk["usage"].is_object() {
                let seen = &chunk["usage"];
                usage = Usage {
                    input: u(&seen["prompt_tokens"]),
                    output: u(&seen["completion_tokens"]),
                    cached: u(&seen["prompt_tokens_details"]["cached_tokens"]),
                };
            }
            let choice = &chunk["choices"][0];
            let delta = &choice["delta"];
            if let Some(piece) = delta["reasoning_content"].as_str().filter(|piece| !piece.is_empty()) {
                replay.push_str(piece);
            }
            let thought = delta["reasoning_content"].as_str().or_else(|| delta["reasoning"].as_str());
            if let Some(piece) = thought.filter(|piece| !piece.is_empty()) {
                thinking.push_str(piece);
                sink(Delta::Thinking(piece.into()));
            }
            add_details(&mut details, &delta["reasoning_details"]);
            if let Some(piece) = delta["content"].as_str().filter(|piece| !piece.is_empty()) {
                text.push_str(piece);
                sink(Delta::Text(piece.into()));
            }
            add_calls(&mut calls, &delta["tool_calls"]);
            if let Some(seen) = choice["finish_reason"].as_str() {
                reason = Some(seen.to_owned());
            }
        }
        let Some(reason) = reason else { return Err(frames.cut_short()) };
        if matches!(reason.as_str(), "error" | "aborted" | "insufficient_system_resource") {
            return Err(self.http.fail(format!("the answer was interrupted: {reason}"), true));
        }

        let mut blocks = Vec::new();
        let native = if !details.is_empty() {
            Some(json!({ "reasoning_details": details }))
        } else {
            (!replay.is_empty()).then(|| json!({ "reasoning_content": replay }))
        };
        if let Some(value) = native {
            blocks.push(Block::Native { provider: self.http.provider.clone(), value });
        } else if !thinking.is_empty() {
            blocks.push(Block::Thinking { text: thinking, signature: String::new() });
        }
        if !text.is_empty() {
            blocks.push(Block::Text { text });
        }
        let called = !calls.is_empty();
        blocks.extend(calls.into_iter().map(|call| Block::ToolUse {
            id: if call.id.is_empty() { call_id() } else { call.id },
            name: call.name,
            input: parse_input(&call.input),
        }));
        let stop = match reason.as_str() {
            "length" | "model_length" => Stop::MaxTokens,
            "content_filter" => Stop::Refused,
            // Some servers say "stop" although they sent calls.
            _ if called => Stop::ToolUse,
            _ => Stop::End,
        };
        Ok(Turn { blocks, stop, usage })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(pieces: &[Value]) -> Vec<(String, String, String)> {
        let mut calls = Vec::new();
        for piece in pieces {
            add_calls(&mut calls, piece);
        }
        calls.into_iter().map(|call| (call.id, call.name, call.input)).collect()
    }

    fn call(id: &str, name: &str, input: &str) -> (String, String, String) {
        (id.into(), name.into(), input.into())
    }

    #[test]
    fn calls_that_share_an_index_stay_apart() {
        let whole = |id: &str, at: &str| json!([{ "index": 0, "id": id, "function": { "name": "look", "arguments": format!("{{\"at\":\"{at}\"}}") } }]);
        let both = [call("x", "look", "{\"at\":\"a\"}"), call("y", "look", "{\"at\":\"b\"}")];
        assert_eq!(joined(&[whole("x", "a"), whole("y", "b")]), both);
        let pieces = [
            json!([{ "index": 0, "id": "x", "function": { "name": "look", "arguments": "" } }]),
            json!([{ "index": 0, "function": { "arguments": "{\"at\":\"a\"}" } }]),
            json!([{ "index": 0, "id": "y", "function": { "name": "look", "arguments": "" } }]),
            json!([{ "index": 0, "function": { "arguments": "{\"at\":\"b\"}" } }]),
        ];
        assert_eq!(joined(&pieces), both);
    }

    #[test]
    fn reasoning_in_an_unknown_form_is_kept_as_it_came() {
        let mut details = Vec::new();
        for piece in [json!("odd"), json!({ "text": "a" }), json!({ "text": "b" })] {
            add_details(&mut details, &json!([piece]));
        }
        assert_eq!(details, [json!("odd"), json!({ "text": "ab" })]);
    }

    #[test]
    fn a_name_repeated_with_every_piece_is_one_name() {
        let piece = |id: &str, input: &str| json!([{ "index": 0, "id": id, "function": { "name": "look", "arguments": input } }]);
        assert_eq!(joined(&[piece("x", "{\"at\":"), piece("x", "\"a\"}")]), [call("x", "look", "{\"at\":\"a\"}")]);
        assert_eq!(joined(&[piece("x", "{\"at\":"), piece("", "\"a\"}")]), [call("x", "look", "{\"at\":\"a\"}")]);
    }
}

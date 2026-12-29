//! Ollama's own `/api/chat`, which streams one JSON document per line.

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::decode::Format;
use crate::http::Http;
use crate::types::*;
use crate::wire::{call_id, input_object, u};

/// Larger windows may not fit in the memory of a usual computer, so those stay the person's choice.
const LARGEST_WINDOW: u64 = 32_768;
/// Room for the answer when the size of the window is chosen.
const ANSWER: u64 = 2048;

pub struct Ollama {
    http: Http,
    known: Mutex<HashMap<String, Abilities>>,
    /// Context windows that were enlarged. Going back would load the model again.
    windows: Mutex<HashMap<String, u64>>,
}

#[derive(Clone, Debug, Default)]
struct Abilities {
    tools: bool,
    images: bool,
    /// Accepted values of `think`: true and false, or levels such as "low". Empty when it cannot think.
    think: Vec<Value>,
    /// Ollama passes this model on to its cloud.
    remote: bool,
    /// Tokens Ollama gives this model unless a request asks for more, and the most it was made for.
    window: u64,
    largest: u64,
}

fn abilities(model: &Value) -> Abilities {
    let can = |wanted: &str| {
        model["capabilities"].as_array().is_some_and(|list| list.iter().any(|entry| entry == wanted))
    };
    let filled = |field: &str| model[field].as_str().is_some_and(|text| !text.is_empty());
    Abilities {
        tools: can("tools"),
        images: can("vision"),
        think: match model["thinking"]["values"].as_array() {
            Some(values) => values.clone(),
            None if can("thinking") => vec![json!(false), json!(true)],
            None => Vec::new(),
        },
        remote: filled("remote_host") || filled("remote_model"),
        window: u(&model["serving_context_length"]),
        largest: model["model_info"]
            .as_object()
            .into_iter()
            .flatten()
            .find_map(|(field, value)| value.as_u64().filter(|_| field.ends_with(".context_length")))
            .unwrap_or(0),
    }
}

fn think(able: &Abilities, wanted: Effort) -> Option<Value> {
    let level = crate::openai::effort(wanted)?;
    let choices = [json!(level), json!(wanted != Effort::Low)];
    choices.into_iter().find(|choice| able.think.contains(choice))
}

impl Ollama {
    pub fn new(name: &str, base: &str, key: Option<String>) -> Result<Self, EngineError> {
        let http = Http::new(name, base, key, ("authorization", "Bearer "))?;
        Ok(Self { http, known: Mutex::default(), windows: Mutex::default() })
    }

    /// A refused key here always means a cloud model without an Ollama account.
    fn named(&self, error: EngineError, wanted: &str) -> EngineError {
        match error {
            EngineError::Auth { provider } => EngineError::SignIn { provider, command: "ollama signin".into() },
            EngineError::UnknownModel { provider, .. } => {
                EngineError::UnknownModel { provider, model: wanted.into() }
            }
            error => error,
        }
    }

    async fn abilities(&self, model: &str) -> Result<Abilities, EngineError> {
        let known = self.known.lock().expect("known").get(model).cloned();
        match known {
            Some(able) => Ok(able),
            None => self.look_up(model).await,
        }
    }

    async fn look_up(&self, model: &str) -> Result<Abilities, EngineError> {
        let shown = self.http.ask("/api/show", &json!({ "model": model })).await;
        let able = abilities(&shown.map_err(|error| self.named(error, model))?);
        self.known.lock().expect("known").insert(model.into(), able.clone());
        Ok(able)
    }

    /// The window to ask for, when the usual one is too small for these messages.
    fn window(&self, request: &ChatRequest, able: &Abilities, body: &Value) -> Option<u64> {
        let blocks = request.messages.iter().flat_map(|message| &message.blocks);
        let pictures: usize = blocks.map(|block| if let Block::Image { data, .. } = block { data.len() } else { 0 }).sum();
        // Three bytes for a token is on the safe side for text, code and Asian scripts alike.
        let needed = (body.to_string().len() - pictures) as u64 / 3 + ANSWER.min(request.max_tokens.into());
        let mut windows = self.windows.lock().expect("windows");
        let now = windows.get(&request.model).copied();
        let size = needed.next_power_of_two().min(LARGEST_WINDOW).min(able.largest);
        if able.window == 0 || needed <= now.unwrap_or(able.window) || size <= now.unwrap_or(able.window) {
            return now;
        }
        windows.insert(request.model.clone(), size);
        Some(size)
    }

    fn body(&self, request: &ChatRequest, able: &Abilities) -> Value {
        let mut names = HashMap::new();
        let mut messages = Vec::new();
        if !request.system.is_empty() {
            messages.push(json!({ "role": "system", "content": request.system }));
        }
        for message in &request.messages {
            write(message, &mut names, &mut messages);
        }
        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "stream": true,
            // Without this Ollama drops the start of a long conversation, instructions included,
            // and answers as if nothing happened.
            "truncate": false,
            "shift": false,
            "options": { "num_predict": request.max_tokens },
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
        if let Some(value) = think(able, request.effort) {
            body["think"] = value;
        }
        if let Some(size) = self.window(request, able, &body) {
            body["options"]["num_ctx"] = json!(size);
        }
        body
    }
}

fn write(message: &Message, names: &mut HashMap<String, String>, out: &mut Vec<Value>) {
    let mut text = String::new();
    let mut thinking = String::new();
    let mut images = Vec::new();
    let mut calls = Vec::new();
    for block in &message.blocks {
        match block {
            Block::Text { text: piece } => text.push_str(piece),
            Block::Image { data, .. } => images.push(json!(data)),
            Block::Thinking { text: piece, signature } if signature.is_empty() => thinking.push_str(piece),
            Block::Thinking { .. } | Block::Native { .. } => {}
            Block::ToolUse { id, name, input } => {
                names.insert(id.clone(), name.clone());
                calls.push(json!({ "id": id, "function": { "name": name, "arguments": input_object(input) } }));
            }
            Block::ToolResult { id, content, is_error } => out.push(json!({
                "role": "tool",
                "tool_call_id": id,
                "tool_name": names.get(id).cloned().unwrap_or_default(),
                "content": if *is_error { format!("Error: {content}") } else { content.clone() },
            })),
        }
    }
    let role = if message.role == Role::User { "user" } else { "assistant" };
    if text.is_empty() && images.is_empty() && calls.is_empty() {
        return;
    }
    let mut item = json!({ "role": role, "content": text });
    if !images.is_empty() {
        item["images"] = json!(images);
    }
    if !calls.is_empty() {
        item["tool_calls"] = json!(calls);
        if !thinking.is_empty() {
            item["thinking"] = json!(thinking);
        }
    }
    out.push(item);
}

#[async_trait]
impl Provider for Ollama {
    fn name(&self) -> &str {
        &self.http.provider
    }

    fn on_device(&self) -> bool {
        self.http.on_device()
    }

    async fn model_on_device(&self, model: &str) -> Result<bool, EngineError> {
        // Asked every time, because a name on this computer can become a cloud model meanwhile.
        Ok(self.on_device() && !self.look_up(model).await?.remote)
    }

    async fn can_see(&self, model: &str) -> Result<bool, EngineError> {
        Ok(self.abilities(model).await?.images)
    }

    async fn can_use_tools(&self, model: &str) -> Result<bool, EngineError> {
        Ok(self.abilities(model).await?.tools)
    }

    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        let list = self.http.get("/api/tags").await?;
        let Some(models) = list["models"].as_array() else {
            return Err(self.http.fail("the reply has no model list. Check the address", false));
        };
        let info = |model: &Value| {
            let id = model["name"].as_str().filter(|name| !name.trim().is_empty())?;
            let able = abilities(model);
            // Versions that do not list capabilities are asked again when the model is used.
            let listed = model["capabilities"].as_array();
            if listed.is_some_and(|list| !list.is_empty() && !list.iter().any(|entry| entry == "completion")) {
                return None;
            }
            Some(ModelInfo {
                label: format!("{} · {id}", self.http.provider),
                provider: self.http.provider.clone(),
                model: id.into(),
                on_device: self.on_device() && !able.remote,
                tools: able.tools || listed.is_none(),
                images: able.images,
            })
        };
        Ok(models.iter().filter_map(info).collect())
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
        if !request.tools.is_empty() && !able.tools {
            let message = format!("{} cannot use tools. Choose a model that can", request.model);
            return Err(self.http.fail(message, false));
        }
        let mut frames = self
            .http
            .stream("/api/chat", &self.body(request, &able), &[], Format::Lines, cancel)
            .await
            .map_err(|failure| self.named(failure.into(), &request.model))?;

        let mut text = String::new();
        let mut thinking = String::new();
        let mut calls = Vec::new();
        while let Some(line) = frames.next().await? {
            if line["error"].is_string() {
                return Err(self.named(self.http.explain(0, &line).into(), &request.model));
            }
            let message = &line["message"];
            if let Some(piece) = message["thinking"].as_str().filter(|piece| !piece.is_empty()) {
                thinking.push_str(piece);
                sink(Delta::Thinking(piece.into()));
            }
            if let Some(piece) = message["content"].as_str().filter(|piece| !piece.is_empty()) {
                text.push_str(piece);
                sink(Delta::Text(piece.into()));
            }
            for call in message["tool_calls"].as_array().into_iter().flatten() {
                let arguments = &call["function"]["arguments"];
                calls.push(Block::ToolUse {
                    id: call["id"].as_str().filter(|id| !id.is_empty()).map_or_else(call_id, str::to_owned),
                    name: call["function"]["name"].as_str().unwrap_or_default().into(),
                    input: if arguments.is_null() { json!({}) } else { arguments.clone() },
                });
            }
            if line["done"] == true {
                let stop = match line["done_reason"].as_str() {
                    Some("length") => Stop::MaxTokens,
                    _ if !calls.is_empty() => Stop::ToolUse,
                    _ => Stop::End,
                };
                let mut blocks = Vec::new();
                if !thinking.is_empty() {
                    blocks.push(Block::Thinking { text: thinking, signature: String::new() });
                }
                if !text.is_empty() {
                    blocks.push(Block::Text { text });
                }
                blocks.extend(calls);
                let usage = Usage {
                    input: u(&line["prompt_eval_count"]),
                    output: u(&line["eval_count"]),
                    cached: u(&line["prompt_eval_cached_count"]),
                };
                return Ok(Turn { blocks, stop, usage });
            }
        }
        Err(frames.cut_short())
    }
}

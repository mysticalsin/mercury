//! Universal Plug-and-Play LLM Adapter for Rain Local Brain.
//! Auto-detects local Ollama (`http://127.0.0.1:11434`) & LM Studio (`http://127.0.0.1:1234`),
//! supports optional BYO Anthropic Claude / Gemini / OpenAI-compatible endpoints, and
//! falls back instantaneously to pure local Rust GenUI synthesis with zero cloud dependencies.

use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmProviderProbe {
    pub id: String,
    pub name: String,
    pub endpoint: String,
    pub online: bool,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LlmConfig {
    pub provider: Option<String>, // auto | rust-local | ollama | lmstudio | anthropic | custom
    pub endpoint: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
}

pub async fn probe_local_llms() -> Vec<LlmProviderProbe> {
    let client = Client::builder()
        .timeout(Duration::from_millis(650))
        .build()
        .unwrap_or_else(|_| Client::new());

    let mut out = Vec::new();

    // 1. Ollama
    let mut ollama_models = Vec::new();
    let ollama_online = match client.get("http://127.0.0.1:11434/api/tags").send().await {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(v) = resp.json::<Value>().await
                && let Some(arr) = v.get("models").and_then(|m| m.as_array()) {
                    for m in arr.iter().take(12) {
                        if let Some(name) = m.get("name").and_then(|s| s.as_str()) {
                            ollama_models.push(name.to_string());
                        }
                    }
                }
            true
        }
        _ => false,
    };
    out.push(LlmProviderProbe {
        id: "ollama".into(),
        name: "Ollama (Local Models)".into(),
        endpoint: "http://127.0.0.1:11434".into(),
        online: ollama_online,
        models: ollama_models,
    });

    // 2. LM Studio
    let mut lms_models = Vec::new();
    let lms_online = match client.get("http://127.0.0.1:1234/v1/models").send().await {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(v) = resp.json::<Value>().await
                && let Some(arr) = v.get("data").and_then(|m| m.as_array()) {
                    for m in arr.iter().take(12) {
                        if let Some(id) = m.get("id").and_then(|s| s.as_str()) {
                            lms_models.push(id.to_string());
                        }
                    }
                }
            true
        }
        _ => false,
    };
    out.push(LlmProviderProbe {
        id: "lmstudio".into(),
        name: "LM Studio (Local OpenAI-Compatible)".into(),
        endpoint: "http://127.0.0.1:1234/v1".into(),
        online: lms_online,
        models: lms_models,
    });

    out
}

/// Optional short narrative synthesis via user-configured local/BYO LLM.
/// Returns `(planner_label, Option<summary>)` and NEVER fails the GenUI request.
pub async fn maybe_synthesize_summary(
    prompt: &str,
    context_brief: &str,
    cfg: &LlmConfig,
) -> (String, Option<String>) {
    let provider = cfg.provider.as_deref().unwrap_or("rust-local");
    if provider == "rust-local" || provider.is_empty() {
        return ("rust-local".into(), None);
    }

    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| Client::new());

    match provider {
        "ollama" => {
            let base = cfg
                .endpoint
                .as_deref()
                .unwrap_or("http://127.0.0.1:11434")
                .trim_end_matches('/');
            let model = cfg.model.as_deref().unwrap_or("llama3.2");
            let body = json!({
                "model": model,
                "stream": false,
                "prompt": format!(
                    "You are Rain Local Brain. Summarize in 2 crisp executive sentences grounded ONLY in this local vault snapshot.\nRequest: {prompt}\nVault: {context_brief}"
                )
            });
            if let Ok(r) = client.post(format!("{base}/api/generate")).json(&body).send().await
                && r.status().is_success()
                    && let Ok(v) = r.json::<Value>().await
                        && let Some(text) = v.get("response").and_then(|s| s.as_str()) {
                            let clean = text.trim();
                            if !clean.is_empty() {
                                return (format!("ollama:{model}"), Some(clean.to_string()));
                            }
                        }
            ("rust-local".into(), None)
        }
        "anthropic" => {
            let Some(key) = cfg.api_key.as_deref().filter(|s| !s.trim().is_empty()) else {
                return ("rust-local".into(), None);
            };
            let model = cfg.model.as_deref().unwrap_or("claude-3-7-sonnet-latest");
            let body = json!({
                "model": model,
                "max_tokens": 220,
                "messages": [{
                    "role": "user",
                    "content": format!("Summarize in 2 crisp executive sentences grounded ONLY in this local vault snapshot.\nRequest: {prompt}\nVault: {context_brief}")
                }]
            });
            if let Ok(r) = client
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .json(&body)
                .send()
                .await
                && r.status().is_success()
                    && let Ok(v) = r.json::<Value>().await
                        && let Some(text) = v["content"][0]["text"].as_str() {
                            return (format!("anthropic:{model}"), Some(text.trim().to_string()));
                        }
            ("rust-local".into(), None)
        }
        "lmstudio" | "custom" => {
            let base = cfg
                .endpoint
                .as_deref()
                .unwrap_or("http://127.0.0.1:1234/v1")
                .trim_end_matches('/');
            let model = cfg.model.as_deref().unwrap_or("local-model");
            let mut req = client.post(format!("{base}/chat/completions")).json(&json!({
                "model": model,
                "max_tokens": 220,
                "messages": [
                    { "role": "system", "content": "You are Rain Local Brain. Reply in 2 crisp executive sentences grounded only in the provided local vault snapshot." },
                    { "role": "user", "content": format!("Request: {prompt}\nVault: {context_brief}") }
                ]
            }));
            if let Some(key) = cfg.api_key.as_deref().filter(|s| !s.trim().is_empty()) {
                req = req.bearer_auth(key);
            }
            if let Ok(r) = req.send().await
                && r.status().is_success()
                    && let Ok(v) = r.json::<Value>().await
                        && let Some(text) = v["choices"][0]["message"]["content"].as_str() {
                            return (format!("{provider}:{model}"), Some(text.trim().to_string()));
                        }
            ("rust-local".into(), None)
        }
        _ => ("rust-local".into(), None),
    }
}

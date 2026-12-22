//! Checks the Ollama models this computer has enabled, without downloading any.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{Value, json};

pub const OLLAMA: &str = "http://127.0.0.1:11434";
/// Answers from saved sources without a model.
pub const LOCAL: &str = "Local tools";
const PREFIX: &str = "Ollama · ";

/// The model labels offered to agents: `Local tools`, then each named Ollama model once.
pub fn labels<'a>(ollama: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut labels = vec![LOCAL.to_string()];
    for name in ollama.into_iter().map(str::trim).filter(|name| !name.is_empty()) {
        let label = format!("{PREFIX}{name}");
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    labels
}

/// Installed model names, or `None` when the reply is not a model list.
fn names(reply: &Value) -> Option<HashSet<String>> {
    let name = |row: &Value| row["name"].as_str().filter(|n| !n.trim().is_empty()).map(String::from);
    reply["models"].as_array()?.iter().map(name).collect()
}

async fn installed(base: &str) -> Result<HashSet<String>, &'static str> {
    let reachable = guard::net::validate_outbound_url_ssrf(base, true).await;
    let base = reachable.map_err(|_| "disconnected")?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|_| "disconnected")?;
    let reply = client.get(format!("{base}/api/tags")).send().await.map_err(|_| "disconnected")?;
    if !reply.status().is_success() {
        return Err("disconnected");
    }
    let body = reply.bytes().await.map_err(|_| "disconnected")?;
    serde_json::from_slice(&body).ok().and_then(|reply| names(&reply)).ok_or("invalid")
}

/// `status` is disabled, ready, partial, missing, disconnected or invalid.
pub async fn check(models: &[String], base: &str) -> Value {
    let wanted: Vec<_> = models.iter().filter_map(|label| label.strip_prefix(PREFIX)).collect();
    if wanted.is_empty() {
        return json!({"status": "disabled", "enabled": false, "available": [], "missing": []});
    }
    let (names, failed) = match installed(base).await {
        Ok(names) => (names, None),
        Err(status) => (HashSet::new(), Some(status)),
    };
    // Ollama accepts the unsuffixed shorthand for :latest.
    let has = |name: &&str| names.contains(*name) || names.contains(&format!("{name}:latest"));
    let (available, missing): (Vec<_>, Vec<_>) = wanted.into_iter().partition(has);
    let status = failed.unwrap_or(match (available.is_empty(), missing.is_empty()) {
        (_, true) => "ready",
        (false, false) => "partial",
        (true, false) => "missing",
    });
    json!({"status": status, "enabled": true, "available": available, "missing": missing})
}

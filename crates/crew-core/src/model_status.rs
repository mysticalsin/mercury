//! Checks the Ollama models this computer has enabled, without downloading any.

use std::collections::HashSet;
use std::time::Duration;

use agent_engine::registry::{Kind, ProviderView};
use agent_engine::{ModelInfo, Window};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::{self, valid};
use crate::fields::{Text, parse};
use crate::module::{Action, Module};
use crate::settings::{self, Group};
use crate::{Ctx, agents};

pub const OLLAMA: &str = "http://127.0.0.1:11434";
/// Answers from saved sources without a model.
pub const LOCAL: &str = "Local tools";
const PREFIX: &str = "Ollama · ";

/// What the person should know about a model before choosing it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub provider: String,
    /// No request leaves this Mac.
    pub on_device: bool,
    /// Who pays: `mac` (nobody), `plan`, `key` or `server` (another computer, without a key).
    pub payer: &'static str,
    /// Whether the thinking depth reaches the model.
    pub effort: bool,
    pub images: bool,
    /// What the program behind a plan last said about its limits.
    pub windows: Vec<Window>,
}

impl Offer {
    pub fn new(model: &ModelInfo, provider: &ProviderView) -> Self {
        let plan = provider.kind.program().is_some();
        let payer = match () {
            () if model.on_device => "mac",
            () if plan => "plan",
            () if provider.has_key => "key",
            () => "server",
        };
        let effort = matches!(
            provider.kind,
            Kind::Anthropic | Kind::OpenAi | Kind::Gemini | Kind::OpenRouter | Kind::ClaudeCode | Kind::Codex
        );
        Self {
            provider: provider.name.clone(),
            on_device: model.on_device,
            payer,
            effort,
            images: model.images,
            windows: provider.health.windows.clone(),
        }
    }
}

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

fn one(key: &str, value: &str) -> Map<String, Value> {
    Map::from_iter([(key.to_string(), Value::from(value))])
}

fn available(ctx: &Ctx, model: &str) -> bool {
    model != LOCAL && ctx.config.models().iter().any(|known| known == model)
}

/// What a new agent thinks with when it names no model.
pub(crate) fn for_new_agents(ctx: &Ctx) -> error::Result<String> {
    let shared = ctx.options.get("model").and_then(Value::as_str).unwrap_or(LOCAL);
    if shared == LOCAL {
        // A member who cannot set the workspace's default keeps their own answer.
        let member = settings::member(ctx)?;
        if let Some(own) = member["ownModel"].as_str().filter(|own| available(ctx, own)) {
            return Ok(own.into());
        }
    }
    Ok(shared.into())
}

/// The person chose `model`: agents hired from now on think with it, and nothing asks again.
pub(crate) fn settle(ctx: &Ctx, model: &str) -> error::Result<()> {
    if !available(ctx, model) {
        return Ok(());
    }
    let mut kept = one("modelOffer", "yes");
    if !ctx.admin {
        kept.insert("ownModel".into(), model.into());
    } else if ctx.options.get("model").and_then(Value::as_str).is_none_or(|held| held == LOCAL) {
        // Only this key: setup may have changed the website in the same transaction, which a write of
        // every option as it was read would put back.
        let set = "UPDATE workspaces SET options=json_set(coalesce(nullif(options,''),'{}'),'$.model',?1) WHERE id=?2";
        ctx.db.execute(set, [model, &ctx.wid])?;
        ctx.touch()?;
    }
    // One write: a second one would start again from what was held before the first.
    settings::update(ctx, Group::Member, kept, None)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Offered {
    model: Text<1, 240>,
    yes: bool,
}

/// The answer to the one offer made when a first model is connected. A yes gives it to the person's
/// agents that are still on Local tools. An agent with a model of its own is left alone.
fn answer(ctx: &Ctx, p: Offered) -> error::Result<Value> {
    valid(available(ctx, &p.model), "Select a configured model.")?;
    if !p.yes {
        settings::update(ctx, Group::Member, one("modelOffer", "no"), None)?;
        return Ok(json!({"agents": []}));
    }
    let mut given = vec![];
    for agent in ctx.all("agent")? {
        if agent.owner == ctx.actor && !agent.has("archived") && agent.text("model") == LOCAL {
            agents::change(ctx, &agent.id, agent.version, one("model", &p.model))?;
            given.push(agent.id);
        }
    }
    settle(ctx, &p.model)?;
    Ok(json!({"agents": given}))
}

pub static MODULE: Module = Module {
    name: "models",
    actions: &[Action { name: "models.offer", run: |ctx, data| answer(ctx, parse(data)?) }],
    ..Module::NONE
};

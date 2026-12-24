//! Agents hosted elsewhere, reached with text-only A2A messages.
//! No credentials, earlier messages or tools leave this computer.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::entry::truthy;
use crate::error::{Error, Result, require, valid};
use crate::fields::{Edit, Text, parse};
use crate::module::{Action, Module};
use crate::store::{Config, Ctx, uid};
use crate::web::{canonical, validate_address};

const LIMIT: usize = 800_000;
const UNREADABLE: &str = "Couldn’t read the outside agent’s response. Check the address.";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub url: Text<1, 2048>,
    #[serde(default)]
    pub operator: Text<0, 100>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub prompt: Text<1, 6000>,
}

/// The origin of an address the operator allowed.
fn check(config: &Config, url: &str) -> Result<String> {
    valid(url.len() <= 2048, "Missing agent endpoint.")?;
    let origin = validate_address(url)?;
    let enabled = config.agent_origins.contains(&origin);
    require(enabled, 403, "This Agent Card origin is not enabled by the local operator.")?;
    canonical(url, &origin, "Use the canonical server origin.")?;
    Ok(origin)
}

/// `leaving` runs once every check has passed, right before the request goes. An error stops it.
async fn request(
    config: &Config,
    url: &str,
    message: Option<Value>,
    leaving: impl FnOnce() -> Result<()>,
) -> Result<Value> {
    let origin = check(config, url)?;
    let unreadable = || Error::new(422, UNREADABLE);
    // An outside agent is a server the person added, and both calls are theirs.
    let (root, refuse) = (config.root(), |why: guard::policy::Refused| Error::new(403, why.message));
    guard::policy::Policy::current(root.as_deref()).custom_server().map_err(refuse)?;
    guard::policy::outbound(root.as_deref(), url, true).map_err(refuse)?;
    guard::net::validate_outbound_url_ssrf(url, origin.starts_with("http://"))
        .await
        .map_err(|_| Error::new(422, "This address points to a private network."))?;
    // Checked again when the name is looked up, so its answer cannot change to a private address.
    let client = guard::net::client_builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| unreadable())?;
    leaving()?;
    let call = match &message {
        Some(body) => client.post(url).json(body),
        None => client.get(url),
    };
    let mut reply = call.header("Accept", "application/json").send().await.map_err(|_| unreadable())?;
    let status = reply.status().as_u16();
    valid(status == 200, &format!("Outside agent returned HTTP {status}."))?;
    let mut data = vec![];
    while let Some(chunk) = reply.chunk().await.map_err(|_| unreadable())? {
        data.extend_from_slice(&chunk);
        valid(data.len() <= LIMIT, "Agent response is too large.")?;
    }
    let reply: Value = serde_json::from_slice(&data).map_err(|_| unreadable())?;
    valid(reply.is_object(), "Expected an Agent Card or message response.")?;
    Ok(reply)
}

/// Read a public Agent Card. The result is the data of an `outside` entry.
pub async fn load_card(config: &Config, p: &Card) -> Result<Value> {
    let card = request(config, &p.url, None, || Ok(())).await?;
    let locked = truthy(&card["security"]) || truthy(&card["authentication"]);
    valid(!locked, "This agent requires sign-in. Credential storage is unavailable.")?;
    let endpoint = card["url"].as_str().ok_or_else(|| Error::new(422, "Missing agent endpoint."))?;
    let same = check(config, endpoint)? == check(config, &p.url)?;
    valid(same, "The agent must use the same origin as its card.")?;
    let name = card["name"].as_str().filter(|n| !n.trim().is_empty() && n.trim().chars().count() <= 100);
    let name = name.ok_or_else(|| Error::new(422, "Missing agent name."))?;
    let transport = card.get("preferredTransport").is_none_or(|t| t == "JSONRPC");
    valid(transport, "Only JSON-RPC Agent Cards are supported.")?;
    let description: String = card["description"].as_str().unwrap_or("").chars().take(1800).collect();
    Ok(json!({
        "name": name, "url": p.url, "operator": p.operator, "endpoint": endpoint, "description": description,
    }))
}

/// Send one message and return the direct text reply.
pub async fn ask(
    config: &Config,
    endpoint: &str,
    p: &Message,
    leaving: impl FnOnce() -> Result<()>,
) -> Result<String> {
    let id = uid();
    let message = json!({"role": "user", "messageId": uid(), "parts": [{"kind": "text", "text": p.prompt}]});
    let body = json!({"jsonrpc": "2.0", "method": "message/send", "id": id, "params": {"message": message}});
    let reply = request(config, endpoint, Some(body), leaving).await?;
    let confirmed = reply["id"] == id && !truthy(&reply["error"]);
    valid(confirmed, "The outside agent did not confirm this request.")?;
    let result = &reply["result"];
    valid(
        result["kind"] == "message" && result["role"] == "agent",
        "Only direct text replies are supported. The agent may have received the message.",
    )?;
    let part = |part: &Value| part["text"].as_str().filter(|_| part["kind"] == "text").map(String::from);
    let parts: Option<Vec<_>> = result["parts"].as_array().and_then(|parts| parts.iter().map(part).collect());
    let parts = parts.filter(|parts| !parts.is_empty());
    let text = parts.ok_or_else(|| Error::new(422, "Unsupported reply format."))?.join("\n");
    valid(!text.trim().is_empty(), "The agent returned an empty message.")?;
    Ok(text.chars().take(50_000).collect())
}

fn disconnect(ctx: &Ctx, p: Edit) -> Result<Value> {
    let agent = ctx.own_at(&p.id, "outside", p.version.0)?;
    for turn in ctx.all("outsideTurn")? {
        if turn.text("agent") == agent.id {
            ctx.delete(&turn)?;
        }
    }
    crate::room_guests::removed(ctx, &agent.id)?;
    ctx.delete(&agent)?;
    Ok(Value::Null)
}

pub static MODULE: Module = Module {
    name: "outside",
    actions: &[Action { name: "outside.remove", run: |ctx, data| disconnect(ctx, parse(data)?) }],
    ..Module::NONE
};

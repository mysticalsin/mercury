// STUB: replaced at merge
use serde_json::{Value, json};

use crate::{Ctx, Entry, Result, valid};

fn active(ctx: &Ctx, id: &str) -> Result<(Value, Entry)> {
    let spec = resolve(ctx, id)?;
    let switch = ctx.all("activation")?.into_iter().find(|a| a.text("key") == id && a.has("enabled"));
    valid(switch.is_some(), "Turn on this skill in Marketplace first.")?;
    Ok((spec, switch.expect("checked")))
}

pub fn resolve(ctx: &Ctx, id: &str) -> Result<Value> {
    Ok(ctx.get(id, "skill")?.view())
}

pub fn slug(name: &str) -> String {
    let words = name.to_lowercase();
    let parts: Vec<_> = words.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|p| !p.is_empty()).collect();
    parts.join("-")
}

pub fn directed(text: &str, agent: &Entry) -> String {
    let name = regex::escape(agent.text("name"));
    let mention = regex::Regex::new(&format!(r"(?i)^@{name}[:,\s]*")).expect("escaped name");
    mention.replace(text, "").trim().to_string()
}

pub fn select(ctx: &Ctx, agent: &Entry, prompt: &str, skill: &str, _model: &str) -> Result<(String, Value)> {
    let prompt = directed(prompt, agent);
    let mut chosen = skill.to_string();
    if chosen.is_empty() && prompt.starts_with('/') {
        let command = prompt.split_whitespace().next().unwrap_or("/")[1..].to_lowercase();
        for id in agent.strings("skills") {
            if slug(resolve(ctx, &id)?["name"].as_str().unwrap_or("")) == command {
                chosen = id;
            }
        }
    }
    if chosen.is_empty() {
        return Ok((chosen, json!({})));
    }
    valid(agent.contains("skills", &chosen), "Turn on this skill for the agent before using it.")?;
    let (spec, switch) = active(ctx, &chosen)?;
    let pinned = json!({"name": spec["name"], "version": spec["version"], "activation": switch.id,
        "activationVersion": switch.version});
    Ok((chosen, pinned))
}

pub fn validate(ctx: &Ctx, job: &Entry) -> Result<()> {
    if !job.has("skill") {
        return Ok(());
    }
    let (spec, switch) = active(ctx, job.text("skill"))?;
    let pinned = job.get("skillRevision");
    valid(
        pinned["activation"] == switch.id.as_str()
            && pinned["activationVersion"] == switch.version
            && pinned["version"] == spec["version"],
        "This skill changed. Review the instructions before trying again.",
    )
}

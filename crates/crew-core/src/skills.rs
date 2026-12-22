//! Workspace skill switches, assignment and revision checks.

use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::catalog;
use crate::entry::Entry;
use crate::error::{Result, allow, stale, valid};
use crate::fields::{Line, parse};
use crate::module::{Action, Module};
use crate::store::Ctx;

/// The switch that turns a skill on for this workspace, if anyone has used it.
pub fn activation(ctx: &Ctx, key: &str) -> Result<Option<Entry>> {
    Ok(ctx.all("activation")?.into_iter().find(|item| item.text("key") == key))
}

/// Name, instructions, scope and version of a built-in or saved skill.
pub fn resolve(ctx: &Ctx, id: &str) -> Result<Value> {
    match catalog::skill(id) {
        Some(text) => Ok(json!({"name": id, "instructions": text, "scope": "workspace", "version": 1})),
        None => Ok(ctx.get(id, "skill")?.view()),
    }
}

/// The skill and its switch, refused unless the switch is on.
pub fn check_active(ctx: &Ctx, key: &str) -> Result<(Value, Entry)> {
    let spec = resolve(ctx, key)?;
    match activation(ctx, key)? {
        Some(switch) if switch.has("enabled") => Ok((spec, switch)),
        _ => Err(crate::Error::new(422, "Turn on this skill in Marketplace first.")),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Toggle {
    key: Line,
    enabled: bool,
    previous: bool,
}

/// Returns the switch, or nothing when a skill that was never used stays off.
pub fn toggle(ctx: &Ctx, key: &str, enabled: bool, previous: bool) -> Result<Option<Entry>> {
    let spec = resolve(ctx, key)?;
    let scope = spec["scope"].as_str().unwrap_or("private");
    allow(if scope == "workspace" { ctx.admin } else { spec["owner"] == ctx.actor })?;
    let current = activation(ctx, key)?;
    if previous != current.as_ref().is_some_and(|c| c.has("enabled")) {
        return stale();
    }
    if enabled == previous {
        return Ok(current);
    }
    if enabled {
        let count: i64 = ctx.db.query_row(
            "SELECT count(*) FROM entries WHERE workspace=? AND kind='activation' AND json_extract(data,'$.enabled')=1",
            params![ctx.wid],
            |r| r.get(0),
        )?;
        valid(count < 25, "Up to 25 skills can be on. Turn another skill off first.")?;
    }
    match current {
        Some(mut current) => {
            current.set("enabled", enabled);
            ctx.save(&mut current)?;
            Ok(Some(current))
        }
        None => ctx.create("activation", json!({"key": key, "enabled": enabled}), scope).map(Some),
    }
}

/// The slash command for a skill name.
pub fn slug(name: &str) -> String {
    let words = name.to_lowercase();
    let words = words.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|part| !part.is_empty());
    words.collect::<Vec<_>>().join("-")
}

/// The prompt without a leading `@Name` addressed to this agent.
pub fn directed(text: &str, agent: &Entry) -> String {
    let address = format!(r"^@{}[:,\s]*", regex::escape(agent.text("name")));
    match RegexBuilder::new(&address).case_insensitive(true).build() {
        Ok(address) => address.replace(text, "").trim().into(),
        Err(_) => text.trim().into(),
    }
}

static REVENUE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^how did revenue do(?: in (.+?))?[?.!]?$").expect("question"));

/// Route an explicit choice, a slash command or one documented read-only question to a skill.
/// Returns the skill key and the pinned revision, both empty when none applies.
pub fn select(ctx: &Ctx, agent: &Entry, prompt: &str, skill: &str, model: &str) -> Result<(String, Value)> {
    let prompt = directed(prompt, agent);
    let assigned = agent.strings("skills");
    let mut selected = skill.to_string();
    if let Some(command) = prompt.strip_prefix('/').filter(|_| selected.is_empty()) {
        let command = command.split_whitespace().next().unwrap_or("").to_lowercase();
        let mut matches = vec![];
        for key in &assigned {
            if slug(resolve(ctx, key)?["name"].as_str().unwrap_or("")) == command {
                matches.push(key);
            }
        }
        valid(matches.len() <= 1, "Choose one of the matching skills from the + menu.")?;
        selected = matches.first().map(|key| key.to_string()).unwrap_or_default();
    }
    let report = "Revenue report";
    if selected.is_empty() && model == "Local tools" && agent.contains("skills", report) && REVENUE.is_match(&prompt) {
        selected = report.into();
    }
    if selected.is_empty() {
        return Ok((selected, json!({})));
    }
    valid(assigned.contains(&selected), "Turn on this skill for the agent before using it.")?;
    let (spec, switch) = check_active(ctx, &selected)?;
    let pinned = json!({
        "name": spec["name"], "version": spec["version"],
        "activation": switch.id, "activationVersion": switch.version,
    });
    Ok((selected, pinned))
}

/// Refuses a job whose skill was edited or switched since the person submitted it.
pub fn validate(ctx: &Ctx, job: &Entry) -> Result<()> {
    if !job.has("skill") {
        return Ok(());
    }
    let (spec, switch) = check_active(ctx, job.text("skill"))?;
    let pinned = job.get("skillRevision");
    let same = pinned["activation"] == switch.id
        && pinned["activationVersion"] == switch.version
        && pinned["version"] == spec["version"];
    valid(same, "This skill changed. Review the instructions before trying again.")
}

pub static MODULE: Module = Module {
    name: "skills",
    actions: &[Action {
        name: "skill.set",
        run: |ctx, data| {
            let p: Toggle = parse(data)?;
            Ok(toggle(ctx, &p.key, p.enabled, p.previous)?.map_or(Value::Null, |switch| switch.view()))
        },
    }],
    ..Module::EMPTY
};

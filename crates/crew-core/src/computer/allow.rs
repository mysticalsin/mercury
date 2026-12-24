//! What the person allowed ahead of time: an exact command for the rest of one chat, or a project
//! script every time. Both hold only while the fingerprint of the call stays the same.

use std::path::Path;

use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::fields::parse;
use crate::jobs::Target;
use crate::module::Exact;
use crate::{Ctx, Entry, Result, require, valid};

/// Only a person's own agent on "Just do it", working in its own chat on the person's word. Rooms,
/// schedules, handed-over work and every other mode ask each time.
pub fn may_grant(ctx: &Ctx, job: &Entry) -> bool {
    let other = ["room", "schedule", "delegatedBy", "handoff", "parentJob", "planJob", "pageTarget", "outsideWords"];
    let other = other.iter().any(|key| job.has(key));
    !other && job.scope == "private" && job.text("permission") == "Just do it" && ctx.config.at_desk(&ctx.actor)
}

pub fn covers(ctx: &Ctx, job: &Entry, exact: &Exact) -> Result<bool> {
    // Only commands can be allowed ahead of time, so nothing is while they are off.
    if !ctx.config.commands || !may_grant(ctx, job) {
        return Ok(false);
    }
    let found = ctx.all("allowance")?.into_iter().any(|item| {
        item.owner == ctx.actor
            && item.text("agent") == job.text("agent")
            && item.text("pin") == exact.pin
            && match item.text("lasts") {
                "always" => exact.always.is_some(),
                "chat" => exact.chat && item.text("thread") == job.text("thread"),
                _ => false,
            }
    });
    Ok(found)
}

/// Refused unless the person may choose `lasts`, `chat` or `always`, for this call.
pub fn may(ctx: &Ctx, job: &Entry, exact: &Exact, lasts: &str) -> Result<()> {
    require(ctx.config.commands, 403, super::NO_COMMANDS)?;
    let offered = may_grant(ctx, job) && if lasts == "always" { exact.always.is_some() } else { exact.chat };
    require(offered, 403, "This can only be allowed once. Choose Allow once or No.")
}

/// Keeps what the person chose.
pub fn grant(ctx: &Ctx, job: &Entry, exact: &Exact, lasts: &str) -> Result<()> {
    may(ctx, job, exact, lasts)?;
    let (folder, script) = exact.always.clone().filter(|_| lasts == "always").unwrap_or_default();
    // The line of the card that says which command it is.
    let label = exact.card.lines().find_map(|line| line.strip_prefix("Command: ")).unwrap_or_default();
    let fields = json!({
        "lasts": lasts, "agent": job.text("agent"), "thread": job.text("thread"), "pin": exact.pin,
        "label": label, "folder": folder, "script": if script.is_empty() { &exact.script } else { &script },
    });
    ctx.create("allowance", fields, "private")?;
    let pin = json!(exact.pin);
    let act = Act {
        kind: "setting",
        agent: job.text("agentName"),
        model: job.text("model"),
        destination: "This Mac",
        arguments: Some(&pin),
        decision: lasts,
        outcome: "A command may run without asking",
        ..Act::default()
    };
    actions::add(ctx, &act)
}

/// The agent's own change to a script ends what was allowed for a chat with it.
pub(super) fn changed(ctx: &Ctx, file: &Path) -> Result<()> {
    let file = file.to_string_lossy().to_lowercase();
    for item in ctx.all("allowance")? {
        if item.owner == ctx.actor && item.text("lasts") == "chat" && item.text("script").to_lowercase() == file {
            ctx.delete(&item)?;
        }
    }
    Ok(())
}

/// The chat has now read words from elsewhere, which may ask for anything. What was allowed for the
/// chat ends, except for `running`, the very call whose words these are.
pub fn outside(ctx: &Ctx, job: &Entry, running: Option<&str>) -> Result<()> {
    for item in ctx.all("allowance")? {
        if item.owner == ctx.actor
            && item.text("lasts") == "chat"
            && item.text("thread") == job.text("thread")
            && Some(item.text("pin")) != running
        {
            ctx.delete(&item)?;
        }
    }
    Ok(())
}

pub(super) fn remove(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Target = parse(data)?;
    let item = ctx.own(&p.id, "allowance")?;
    // A script's rule, or a standing yes for a connected app.
    valid(item.text("lasts") == "always" || item.has("app"), "Choose an entry from Always allowed.")?;
    ctx.delete(&item)?;
    let pin = json!(item.text("pin"));
    let act = Act {
        kind: "setting",
        destination: "This Mac",
        arguments: Some(&pin),
        outcome: "A saved rule was removed",
        ..Act::default()
    };
    actions::add(ctx, &act)?;
    Ok(Value::Null)
}

//! What the person allowed ahead of time: an exact command for the rest of one chat, or a project
//! script every time. Both hold only while the fingerprint of the call stays the same.

use serde_json::{Value, json};

use crate::fields::parse;
use crate::jobs::Target;
use crate::module::Exact;
use crate::{Ctx, Entry, Result, require, valid};

/// Only a person's own agent on "Just do it", working in its own chat on the person's word. Rooms,
/// schedules, handed-over work and every other mode ask each time.
pub fn may_grant(ctx: &Ctx, job: &Entry) -> bool {
    let other = ["room", "schedule", "delegatedBy", "parentJob", "pageTarget"].iter().any(|key| job.has(key));
    !other && job.scope == "private" && job.text("permission") == "Just do it" && ctx.actor == ctx.config.user
}

pub fn covers(ctx: &Ctx, job: &Entry, exact: &Exact) -> Result<bool> {
    if !may_grant(ctx, job) {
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

/// Keeps what the person chose. `lasts` is `chat` or `always`.
pub fn grant(ctx: &Ctx, job: &Entry, exact: &Exact, lasts: &str) -> Result<String> {
    let offered = may_grant(ctx, job) && if lasts == "always" { exact.always.is_some() } else { exact.chat };
    require(offered, 403, "This can only be allowed once. Choose Allow once or No.")?;
    let (folder, script) = exact.always.clone().filter(|_| lasts == "always").unwrap_or_default();
    // The line of the card that says which command it is.
    let label = exact.card.lines().find_map(|line| line.strip_prefix("Command: ")).unwrap_or_default();
    let fields = json!({
        "lasts": lasts, "agent": job.text("agent"), "thread": job.text("thread"), "pin": exact.pin,
        "label": label, "folder": folder, "script": script,
    });
    Ok(ctx.create("allowance", fields, "private")?.id)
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
    valid(item.text("lasts") == "always", "Choose an entry from Always allowed.")?;
    ctx.delete(&item)?;
    Ok(Value::Null)
}

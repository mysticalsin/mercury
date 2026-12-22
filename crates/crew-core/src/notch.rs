//! Local activity cards. A dismissal is separate from a decision on the run.

use std::collections::HashMap;

use rusqlite::params;
use serde_json::{Value, json};

use crate::jobs::Edit;
use crate::{Action, Ctx, Entry, Module, Result, allow, attention, input, now, settings, valid};

const REMINDER_DELAY: i64 = 120_000;

pub static MODULE: Module = Module {
    name: "notch",
    actions: &[
        Action { name: "notch.dismiss", run: dismiss },
        Action { name: "notch.restore", run: restore },
        Action { name: "notch.remind", run: remind },
    ],
    ..Module::NONE
};

/// Cards this member dismissed or was reminded of, for the version that still waits.
pub fn visible(ctx: &Ctx, entries: &[Entry]) -> Result<Value> {
    let waiting: HashMap<&str, i64> = entries
        .iter()
        .filter(|e| e.kind == "job" && e.text("status") == "waiting")
        .map(|e| (e.id.as_str(), e.version))
        .collect();
    let mut dismissed = Vec::new();
    let mut reminded = Vec::new();
    let mut cards = ctx
        .db
        .prepare_cached("SELECT job,version,state FROM notch_cards WHERE workspace=? AND actor=? ORDER BY rowid")?;
    let mut rows = cards.query([&ctx.wid, &ctx.actor])?;
    while let Some(row) = rows.next()? {
        let (job, version, state): (String, i64, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
        if waiting.get(job.as_str()) == Some(&version) {
            if state == "dismissed" { &mut dismissed } else { &mut reminded }.push(job);
        }
    }
    Ok(json!({"dismissed": dismissed, "reminded": reminded}))
}

fn pending(ctx: &Ctx, p: &Edit, kinds: &[&str]) -> Result<Entry> {
    let job = ctx.at(&p.id, "job", p.version)?;
    allow(attention::label(ctx, &job)?.is_some())?;
    valid(kinds.contains(&job.text("wait")), "That card has changed. Open Needs you to check.")?;
    Ok(job)
}

fn mark(ctx: &Ctx, p: &Edit, state: &str) -> Result<bool> {
    let changed = ctx.db.execute(
        "INSERT OR IGNORE INTO notch_cards(workspace,actor,job,version,state) VALUES(?,?,?,?,?)",
        params![ctx.wid, ctx.actor, p.id, p.version, state],
    )?;
    if changed > 0 {
        ctx.touch()?;
    }
    Ok(changed > 0)
}

fn dismiss(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = input(data)?;
    pending(ctx, &p, &["approval", "room", "draft"])?;
    mark(ctx, &p, "dismissed")?;
    Ok(Value::Null)
}

fn restore(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = input(data)?;
    pending(ctx, &p, &["approval", "room", "draft"])?;
    let changed = ctx.db.execute(
        "DELETE FROM notch_cards WHERE workspace=? AND actor=? AND job=? AND version=? AND state='dismissed'",
        params![ctx.wid, ctx.actor, p.id, p.version],
    )?;
    if changed > 0 {
        ctx.touch()?;
    }
    Ok(Value::Null)
}

/// Only one window can claim a banner. The interface still checks permission before delivery.
fn remind(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = input(data)?;
    let job = pending(ctx, &p, &["question"])?;
    let prefs = settings::personal(ctx)?;
    let on = |key: &str| prefs.get(key).and_then(Value::as_bool).unwrap_or(false);
    let chosen = ctx.prefs.get("notifyAgents").and_then(|levels| levels.get(job.text("agent")));
    let level = chosen.or(prefs.get("notify")).and_then(Value::as_str).unwrap_or("Needs you");
    let stamp = now();
    let paused = prefs.get("pause").and_then(Value::as_i64).unwrap_or(0) > stamp;
    let allowed = on("notch") && on("banners") && !on("discreet") && level != "Nothing" && !paused;
    let due = job.updated + REMINDER_DELAY;
    let claimed = allowed && stamp >= due && mark(ctx, &p, "reminded")?;
    Ok(json!({"claimed": claimed, "remaining": (due - stamp).max(0)}))
}

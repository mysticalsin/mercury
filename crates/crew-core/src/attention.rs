//! Per-member Needs you order. Positions last a day. Relative source preference lasts until reset.

use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{Action, Config, Ctx, Entry, Module, Result, inbox, inbox_marks, input, module, now, stale, valid};

pub const DAY: i64 = 86_400_000;

pub static MODULE: Module = Module {
    name: "attention",
    actions: &[Action { name: "attention.move", run: reorder }, Action { name: "attention.reset", run: reset }],
    tick: Some(expire),
    ..Module::NONE
};

/// What `entry` asks of the current member, when it waits for them.
pub fn label(ctx: &Ctx, entry: &Entry) -> Result<Option<String>> {
    for needs in module::all().filter_map(|m| m.needs) {
        if let Some(label) = needs(ctx, entry)? {
            return Ok(Some(label));
        }
    }
    Ok(None)
}

/// Every visible entry plus the cards modules compute.
fn entries(ctx: &Ctx) -> Result<Vec<Entry>> {
    let mut entries = ctx.everything()?;
    entries.extend(notices(ctx, &entries)?);
    Ok(entries)
}

/// Computed cards to add to a snapshot before [`summary`].
pub fn notices(ctx: &Ctx, entries: &[Entry]) -> Result<Vec<Entry>> {
    let mut found = Vec::new();
    for notices in module::all().filter_map(|m| m.notices) {
        found.extend(notices(ctx, entries)?);
    }
    Ok(found)
}

fn source(item: &Entry) -> &str {
    ["agent", "lead"].into_iter().map(|key| item.text(key)).find(|v| !v.is_empty()).unwrap_or(&item.kind)
}

#[derive(Default)]
struct Policy {
    version: i64,
    positions: Vec<String>,
    weights: Map<String, Value>,
    expires: i64,
}

fn state(ctx: &Ctx) -> Result<Policy> {
    let row = ctx
        .db
        .prepare_cached("SELECT version,positions,weights,expires FROM attention_order WHERE workspace=? AND actor=?")?
        .query_row([&ctx.wid, &ctx.actor], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
        })
        .optional()?;
    let Some((version, positions, weights, expires)) = row else { return Ok(Policy::default()) };
    Ok(Policy {
        version,
        positions: serde_json::from_str(&positions)?,
        weights: serde_json::from_str(&weights)?,
        expires,
    })
}

fn weight(policy: &Policy, item: &Entry) -> i64 {
    policy.weights.get(source(item)).and_then(Value::as_i64).unwrap_or(0)
}

/// Decisions waiting for the current member with their labels, most important first.
fn order<'e>(ctx: &Ctx, entries: &'e [Entry], policy: &Policy, stamp: i64) -> Result<Vec<(&'e Entry, String)>> {
    let positions = if policy.expires > stamp { policy.positions.as_slice() } else { &[] };
    let rank: HashMap<&str, usize> = positions.iter().enumerate().map(|(n, key)| (key.as_str(), n)).collect();
    let mut pending = Vec::new();
    for item in entries {
        if let Some(label) = label(ctx, item)? {
            pending.push((item, label));
        }
    }
    let marks = inbox_marks::read(ctx)?;
    pending.retain(|(item, _)| !marks.hides(item, stamp));
    pending.sort_by_key(|(item, _)| {
        let direct = item.kind != "todo" && !item.has("schedule") && item.created >= stamp - DAY;
        let place = rank.get(item.id.as_str()).copied().unwrap_or(rank.len());
        (!marks.pinned(&item.id), place, !direct, -weight(policy, item), -item.updated)
    });
    Ok(pending)
}

/// What waits for this person, most important first, each with its label.
pub(crate) fn waiting(ctx: &Ctx) -> Result<Vec<(Entry, String)>> {
    let entries = entries(ctx)?;
    let pending = order(ctx, &entries, &state(ctx)?, now())?;
    Ok(pending.into_iter().map(|(item, label)| (item.clone(), label)).collect())
}

/// The `inbox` part of a workspace snapshot. `entries` includes [`notices`].
pub fn summary(ctx: &Ctx, entries: &[Entry]) -> Result<Value> {
    let (policy, stamp) = (state(ctx)?, now());
    let ids: Vec<&str> = order(ctx, entries, &policy, stamp)?.iter().map(|(item, _)| item.id.as_str()).collect();
    let mut summary = json!({
        "ids": ids, "version": policy.version,
        "expires": if policy.expires > stamp { policy.expires } else { 0 },
        "learned": !policy.weights.is_empty(),
        "marks": inbox_marks::read(ctx)?.view(entries, stamp),
    });
    // Since when the list from connected apps stands, while the person has one looked at.
    let apps = inbox::looked(ctx)?;
    if !apps.is_null() {
        summary["apps"] = apps;
    }
    Ok(summary)
}

fn save(ctx: &Ctx, policy: &Policy) -> Result<()> {
    ctx.db.execute(
        "INSERT INTO attention_order VALUES(?,?,?,?,?,?) \
         ON CONFLICT(workspace,actor) DO UPDATE SET version=excluded.version,\
         positions=excluded.positions,weights=excluded.weights,expires=excluded.expires",
        params![
            ctx.wid,
            ctx.actor,
            policy.version + 1,
            serde_json::to_string(&policy.positions)?,
            serde_json::to_string(&policy.weights)?,
            policy.expires
        ],
    )?;
    ctx.touch()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    version: i64,
    id: String,
    position: usize,
    previous: Vec<String>,
}

fn reorder(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Move = input(data)?;
    let (mut policy, stamp) = (state(ctx)?, now());
    let entries = entries(ctx)?;
    let ranked = order(ctx, &entries, &policy, stamp)?;
    let mut ids: Vec<String> = ranked.iter().map(|(item, _)| item.id.clone()).collect();
    if p.version != policy.version || p.previous != ids {
        return stale();
    }
    let index = ids.iter().position(|id| *id == p.id);
    valid(index.is_some() && p.position < ids.len(), "Choose a current decision and position.")?;
    let index = index.unwrap_or(0);
    if index == p.position {
        return Ok(Value::Null);
    }
    let id = ids.remove(index);
    ids.insert(p.position, id);
    let key = source(ranked[index].0);
    let score = weight(&policy, ranked[index].0) + if p.position < index { 1 } else { -1 };
    policy.weights.shift_remove(key);
    if score != 0 {
        policy.weights.insert(key.into(), score.clamp(-3, 3).into());
    }
    let extra = policy.weights.len().saturating_sub(100);
    policy.weights = std::mem::take(&mut policy.weights).into_iter().skip(extra).collect();
    policy.positions = ids;
    policy.expires = stamp + DAY;
    save(ctx, &policy)?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reset {
    version: i64,
}

fn reset(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Reset = input(data)?;
    let version = state(ctx)?.version;
    if p.version != version {
        return stale();
    }
    save(ctx, &Policy { version, ..Policy::default() })?;
    Ok(Value::Null)
}

fn expire(db: &Connection, _: &Arc<Config>, stamp: i64) -> Result<()> {
    let due = db
        .prepare_cached(
            "UPDATE attention_order SET positions='[]', expires=0, version=version+1 \
             WHERE expires>0 AND expires<=? RETURNING workspace",
        )?
        .query_map([stamp], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for workspace in due {
        db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [workspace])?;
    }
    Ok(())
}

/// Summarize the current member's queue without copying other chat bodies.
pub fn brief(ctx: &Ctx, job: &mut Entry) -> Result<String> {
    let entries = entries(ctx)?;
    let pending = order(ctx, &entries, &state(ctx)?, now())?;
    job.set("inboxReport", true);
    if pending.is_empty() {
        return Ok("Nothing needs you yet.".into());
    }
    let lines: Vec<String> =
        pending.iter().take(20).enumerate().map(|(n, (_, label))| format!("{}. {label}", n + 1)).collect();
    Ok(format!("{} waiting on you\n\n{}", pending.len(), lines.join("\n")))
}

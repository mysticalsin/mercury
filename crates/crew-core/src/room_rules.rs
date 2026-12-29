//! The rules of a room: a rule said in chat, its history, restoring an older version, and the weekly
//! review that proposes new ones from what the week refused.
//!
//! Only the room's owner changes rules. Anyone else in the room can propose one.

use std::sync::Arc;

use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::entry::clip;
use crate::fields::{Line, Text, parse};
use crate::jobs::{self, Scope, finish, step, validate_job, waiting};
use crate::module::{Command, Hook, Module, Next, Phase};
use crate::store::Store;
use crate::{Action, Ctx, Entry, Result, agents, allow, model_run, now, require, schedules, stale, valid};

const WEEK: i64 = 7 * 24 * 60 * 60 * 1000;
const MOST: usize = 10_000;

static ADD: Phase = Phase { name: "apply", run: apply, done: |_, _, _| Ok(Next::Rest) };

pub static MODULE: Module = Module {
    name: "room-rules",
    actions: &[
        Action { name: "room.rule", run: |c, v| Ok(say(c, parse(v)?)?.view()) },
        Action { name: "room.rule-decide", run: |c, v| Ok(decide(c, parse(v)?)?.view()) },
        Action { name: "room.rule-history", run: |c, v| history(c, parse(v)?) },
        Action { name: "room.rules-restore", run: |c, v| Ok(restore(c, parse(v)?)?.view()) },
        Action { name: "room.review", run: |c, v| set_up(c, parse(v)?) },
    ],
    commands: &[Command { name: "review-week", run: review_week }],
    hooks: &[Hook { on: |job| job.has("weekReview"), reply: Some(card), apply: Some(&ADD), ..Hook::NONE }],
    ..Module::NONE
};

/// Saves new rules with their history. A run under way has the old ones, so it stops. Schedules
/// stay on, and a plan goes on: the tasks it starts from now have the new rules.
fn set_rules(ctx: &Ctx, room: &mut Entry, rules: String, approved_job: &str) -> Result<()> {
    valid(rules.chars().count() <= MOST, "The room's rules are full. Shorten them first.")?;
    if room.text("rules") != rules {
        let run = |item: &Entry| item.kind == "job" && !item.has("plan") && !item.has("planJob");
        agents::stop_where(ctx, &room.id, "The room's rules changed.", true, approved_job, run)?;
        room.set("rules", rules);
        ctx.save_with_history(room)?;
    }
    Ok(())
}

fn added(rules: &str, rule: &str) -> String {
    let rule = rule.split_whitespace().collect::<Vec<_>>().join(" ");
    if rules.trim().is_empty() { rule } else { format!("{}\n{rule}", rules.trim_end()) }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Say {
    id: Line,
    version: i64,
    text: Text<1, 1000>,
}

/// The owner's rule is added. Anyone else's waits for the owner.
fn say(ctx: &Ctx, p: Say) -> Result<Entry> {
    let mut room = ctx.at(&p.id, "room", p.version)?;
    valid(!p.text.trim().is_empty(), "Write the rule first.")?;
    if room.owner == ctx.actor {
        let rules = added(room.text("rules"), &p.text);
        set_rules(ctx, &mut room, rules, "")?;
        return Ok(room);
    }
    let waiting = ctx.all("ruleProposal")?;
    let waiting = waiting.iter().filter(|r| r.text("room") == room.id && r.text("state") == "pending").count();
    valid(waiting < 20, "Too many rules are waiting for the owner.")?;
    let data = json!({"room": room.id, "text": p.text.trim(), "state": "pending"});
    ctx.create("ruleProposal", data, "room")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decide {
    id: Line,
    version: i64,
    accept: bool,
}

fn decide(ctx: &Ctx, p: Decide) -> Result<Entry> {
    let mut proposal = ctx.at(&p.id, "ruleProposal", p.version)?;
    let mut room = ctx.own(proposal.text("room"), "room")?;
    valid(proposal.text("state") == "pending", "This decision is closed.")?;
    proposal.set("state", if p.accept { "accepted" } else { "declined" }).set("decided", now());
    ctx.save(&mut proposal)?;
    if p.accept {
        let rules = added(room.text("rules"), proposal.text("text"));
        set_rules(ctx, &mut room, rules, "")?;
    }
    Ok(room)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Of {
    id: Line,
}

/// Every text the rules have had, newest first, with who wrote it and when.
fn versions(ctx: &Ctx, room: &Entry) -> Result<Vec<Value>> {
    // A kept row holds a state, with the time and person of the change that replaced it.
    let mut statement = ctx.db.prepare_cached(
        "SELECT version, saved, actor, COALESCE(json_extract(data,'$.rules'),'') FROM revisions \
         WHERE entry=? ORDER BY version",
    )?;
    let rows = statement
        .query_map(params![room.id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut states: Vec<(i64, String)> = rows.iter().map(|row| (row.0, row.3.clone())).collect();
    states.push((room.version, room.text("rules").to_string()));
    let mut found = Vec::new();
    for (i, (version, rules)) in states.iter().enumerate() {
        let before = i.checked_sub(1);
        if before.is_some_and(|b| states[b].1 == *rules) || (before.is_none() && rules.is_empty()) {
            continue;
        }
        let (at, by) = before.map_or((room.created, room.owner.as_str()), |b| (rows[b].1, rows[b].2.as_str()));
        found.push(json!({"version": version, "rules": rules, "by": by, "at": at}));
    }
    found.reverse();
    Ok(found)
}

fn history(ctx: &Ctx, p: Of) -> Result<Value> {
    let room = ctx.get(&p.id, "room")?;
    Ok(json!({"versions": versions(ctx, &room)?}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    id: Line,
    version: i64,
    from: i64,
}

fn restore(ctx: &Ctx, p: Restore) -> Result<Entry> {
    let mut room = ctx.own(&p.id, "room")?;
    if room.version != p.version {
        return stale();
    }
    let found = versions(ctx, &room)?.into_iter().find(|v| v["version"] == p.from);
    let rules = found.as_ref().and_then(|v| v["rules"].as_str());
    valid(rules.is_some(), "Choose a version of this room's rules.")?;
    let rules = rules.unwrap_or_default().to_string();
    set_rules(ctx, &mut room, rules, "")?;
    Ok(room)
}

// ---- The weekly review ----

fn standing(kind: &str) -> (&'static str, &'static str, u8) {
    match kind {
        "money" => ("Weekly money check", "/way money", 4),
        _ => ("Weekly room review", "/review-week", 0),
    }
}

pub fn has_standing(ctx: &Ctx, room: &Entry, kind: &str) -> Result<bool> {
    let prompt = standing(kind).1;
    Ok(ctx.all("schedule")?.into_iter().any(|s| s.text("room") == room.id && s.text("prompt") == prompt))
}

/// Adds a weekly schedule of the room, switched off. It does nothing until the person switches it on.
pub fn offer_standing(ctx: &Ctx, room: &Entry, zone: &str, kind: &str) -> Result<Entry> {
    let (name, prompt, day) = standing(kind);
    valid(!has_standing(ctx, room, kind)?, "This room already has that schedule. Find it under Schedules.")?;
    let data = json!({"agent": room.text("lead"), "room": room.id, "zone": zone, "name": name,
        "prompt": prompt, "frequency": "Weekdays", "days": [day], "at": "09:00", "enabled": false,
        "leadJob": true});
    let mut item = schedules::create(ctx, data)?;
    item.set("suggested", true);
    ctx.save(&mut item)?;
    Ok(item)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetUp {
    id: Line,
    zone: Line,
    #[serde(default)]
    kind: Line,
}

fn set_up(ctx: &Ctx, p: SetUp) -> Result<Value> {
    let room = ctx.own(&p.id, "room")?;
    Ok(offer_standing(ctx, &room, &p.zone, &p.kind)?.view())
}

/// What the week said no to in this room: declined requests and the reasons given.
fn refusals(ctx: &Ctx, room: &Entry) -> Result<Vec<String>> {
    let since = now() - WEEK;
    let mut found = Vec::new();
    for job in ctx.all("job")? {
        if job.text("room") != room.id {
            continue;
        }
        let refused = job.items("decisions").iter().any(|d| d["yes"] == false && d["at"].as_i64() >= Some(since));
        if refused {
            let why = job.text("feedback");
            let why = if why.is_empty() { "no reason given" } else { why };
            found.push(format!("Refused from {}: {} (reason: {why})", job.text("agentName"), clip(job.text("prompt"), 200)));
        }
    }
    for note in ctx.all("knowledge")? {
        let feedback = note.text("slot") == "Room feedback" && note.text("state") == "approved";
        if note.text("room") == room.id && feedback && note.created >= since {
            found.push(format!("Feedback: {}", clip(note.text("text"), 500)));
        }
    }
    Ok(found)
}

fn review_week(ctx: &Ctx, job: &mut Entry, _: &Entry, _: &str) -> Result<Next> {
    let scope: Scope = validate_job(ctx, job)?;
    let room = scope.room.clone().filter(|room| room.text("lead") == scope.agent.id && room.owner == ctx.actor);
    require(room.is_some(), 422, "The room's owner runs the weekly review with the room lead.")?;
    let Some(room) = room else { return Ok(Next::Rest) };
    let week = refusals(ctx, &room)?;
    if week.is_empty() {
        finish(ctx, job, "completed", "Nothing was refused and no feedback was given this week. No rules to propose.")?;
        return Ok(Next::Rest);
    }
    valid(job.text("model") != jobs::LOCAL, "The weekly review needs a connected model.")?;
    job.set("weekReview", true);
    step(job, &format!("Read {} refusals and notes from the week", week.len()), "Review");
    let skill = "Propose at most five short rules for this room that would have avoided these refusals. \
        One rule per line, no numbering, no other text. If no rule would help, answer NONE.";
    model_run::request(ctx, job, &scope, &week.join("\n"), skill)
}

/// The proposed rules on one card.
fn card(ctx: &Ctx, job: &mut Entry, reply: &str) -> Result<()> {
    let lines = reply.lines().map(|line| line.trim().trim_start_matches(['-', '*', '•']).trim());
    let lines: Vec<&str> = lines.filter(|line| !line.is_empty() && *line != "NONE").take(5).collect();
    if lines.is_empty() {
        return finish(ctx, job, "completed", "No new rules to propose this week.");
    }
    job.set("proposal", json!({"tool": "rules", "name": "Room rules", "text": lines.join("\n")}));
    waiting(ctx, job, "approval", "Add these rules to the room?")
}

fn apply(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let mut room = ctx.own(job.text("room"), "room")?;
    allow(room.owner == ctx.actor)?;
    let text = job.get("proposal")["text"].as_str().unwrap_or("").to_string();
    let mut rules = room.text("rules").to_string();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        rules = added(&rules, line);
    }
    set_rules(ctx, &mut room, rules, &job.id)?;
    step(job, "Added to the room's rules", "Review");
    finish(ctx, job, "completed", "The rules are in the room.")?;
    Ok(Next::Rest)
}

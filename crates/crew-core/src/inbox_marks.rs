//! What a person did with an entry of Needs you besides deciding it: put it off, set it aside,
//! pinned it or handed it to an agent. Also the entries that are only worked out: failed runs,
//! schedules that stopped by themselves and runs that are stuck.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Days};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::entry::clip;
use crate::fields::{Id, Text, parse};
use crate::jobs::{Send, Submit, submit};
use crate::module::{Action, Module};
use crate::{Config, Ctx, Entry, Result, agents, attention, computer, model_run, now, others, require, todos, valid};

pub static MODULE: Module = Module {
    name: "inbox_marks",
    actions: &[Action { name: "attention.set", run: set }, Action { name: "attention.hand", run: hand }],
    tick: Some(tick),
    needs: Some(needs),
    notices: Some(notices),
    ..Module::NONE
};

/// A failed run is listed this long.
const RECENT: i64 = 3 * attention::DAY;
/// A run that shows nothing new for this long is stuck.
pub const STUCK: i64 = 30 * 60_000;

/// The current member's marks, by entry id.
pub(crate) struct Marks(HashMap<String, Entry>);

impl Marks {
    /// Whether the entry is set aside. A mark holds only for the version it was made on.
    pub(crate) fn hides(&self, item: &Entry, stamp: i64) -> bool {
        self.0.get(&item.id).is_some_and(|mark| {
            mark.int("at") == item.version
                && match mark.text("state") {
                    "done" | "dismissed" => true,
                    "later" => mark.int("until") > stamp,
                    _ => false,
                }
        })
    }

    pub(crate) fn pinned(&self, id: &str) -> bool {
        self.0.get(id).is_some_and(|mark| mark.has("pinned"))
    }

    /// What the window needs to show the pins and to bring an entry back.
    pub(crate) fn view(&self, entries: &[Entry], stamp: i64) -> Value {
        let hidden: Vec<Value> = entries
            .iter()
            .filter(|item| self.hides(item, stamp))
            .map(|item| {
                let mark = &self.0[&item.id];
                json!({"id": item.id, "state": mark.text("state"), "until": mark.int("until")})
            })
            .collect();
        let pinned: Vec<&String> = self.0.keys().filter(|id| self.pinned(id)).collect();
        json!({"hidden": hidden, "pinned": pinned})
    }
}

pub(crate) fn read(ctx: &Ctx) -> Result<Marks> {
    let marks = ctx.all("needsMark")?.into_iter().filter(|mark| mark.owner == ctx.actor);
    Ok(Marks(marks.map(|mark| (mark.text("item").to_string(), mark)).collect()))
}

/// The entry `id` as Needs you lists it, hidden or not.
fn find(ctx: &Ctx, id: &str) -> Result<Entry> {
    let mut entries = ctx.everything()?;
    let notices = attention::notices(ctx, &entries)?;
    entries.extend(notices);
    let found = entries.into_iter().find(|item| item.id == id);
    let waits = match &found {
        Some(item) => attention::label(ctx, item)?.is_some(),
        None => false,
    };
    require(waits, 404, "This entry is no longer waiting.")?;
    found.ok_or_else(|| crate::Error::new(404, "This entry is no longer waiting."))
}

fn mark(ctx: &Ctx, item: &Entry, change: impl FnOnce(&mut Entry)) -> Result<()> {
    match read(ctx)?.0.remove(&item.id) {
        Some(mut mark) => {
            change(&mut mark);
            ctx.save(&mut mark)
        }
        None => {
            let data = json!({"item": item.id, "at": item.version, "state": "", "until": 0, "pinned": false});
            let mut mark = ctx.create("needsMark", data, "private")?;
            change(&mut mark);
            ctx.save(&mut mark)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Choice {
    Done,
    Dismiss,
    Tomorrow,
    Week,
    Restore,
    Pin,
    Unpin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    id: Id,
    choice: Choice,
    #[serde(default)]
    zone: Text<0, 120>,
}

fn morning(ctx: &Ctx, zone: &str, days: u64) -> Result<i64> {
    let zone = todos::clock(ctx, if zone.is_empty() { "UTC" } else { zone })?;
    let today = DateTime::from_timestamp_millis(now()).map(|at| at.with_timezone(&zone).date_naive());
    let day = today.and_then(|day| day.checked_add_days(Days::new(days)));
    Ok(day.map_or(0, |day| todos::stamp(day, 9, zone)))
}

fn set(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Set = parse(data)?;
    let item = find(ctx, &p.id)?;
    // A request is only closed by deciding it on its card.
    let closable = matches!(item.kind.as_str(), "notice" | "roomTask" | "noteCheck");
    valid(closable || !matches!(p.choice, Choice::Done | Choice::Dismiss), "Decide this on its own card.")?;
    let until = match p.choice {
        Choice::Tomorrow => morning(ctx, &p.zone, 1)?,
        Choice::Week => morning(ctx, &p.zone, 7)?,
        _ => 0,
    };
    let version = item.version;
    mark(ctx, &item, |mark| {
        let state = match p.choice {
            Choice::Done => "done",
            Choice::Dismiss => "dismissed",
            Choice::Tomorrow | Choice::Week => "later",
            Choice::Restore => "",
            Choice::Pin | Choice::Unpin => {
                mark.set("pinned", p.choice == Choice::Pin);
                return;
            }
        };
        mark.set("state", state).set("until", until).set("at", version);
    })?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hand {
    id: Id,
    agent: Id,
    note: Text<1, 8000>,
}

/// Sends the entry and the person's note to an agent's own chat.
fn hand(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Hand = parse(data)?;
    let item = find(ctx, &p.id)?;
    valid(matches!(item.kind.as_str(), "notice" | "roomTask" | "noteCheck"), "Decide this on its own card.")?;
    let agent = agents::available(ctx, &p.agent)?;
    let about = match item.kind.as_str() {
        "noteCheck" => format!("A note may be out of date: {}", item.text("field")),
        "roomTask" => item.text("title").to_string(),
        _ => format!("{}\n{}", item.text("title"), item.text("detail")),
    };
    // Titles and requests may come from others, so they are screened like any material.
    let about = model_run::screened(&clip(&about, 2000), &mut 0);
    let send = Send {
        thread: agents::main(ctx, &agent)?.id,
        prompt: format!("{}\n\nAbout this entry from Needs you:\n{about}", &*p.note),
        ..Send::default()
    };
    let mut job = submit(ctx, send, Submit::default())?;
    // Of these words the person typed the note alone.
    job.set("typed", &*p.note);
    computer::outside(ctx, &job, None)?;
    job.set("readOutside", true);
    // A task from a colleague is in their words.
    if item.owner != ctx.actor {
        others::hold(&mut job);
    }
    ctx.save(&mut job)?;
    let version = item.version;
    mark(ctx, &item, |mark| {
        mark.set("state", "done").set("at", version);
    })?;
    Ok(job.view())
}

fn notice(ctx: &Ctx, id: String, version: i64, at: i64, data: Value) -> Entry {
    Entry {
        id,
        workspace: ctx.wid.clone(),
        kind: "notice".into(),
        owner: ctx.actor.clone(),
        scope: "private".into(),
        created: at,
        updated: at,
        version,
        data: data.as_object().cloned().unwrap_or_else(Map::new),
    }
}

/// The time of the last step a run showed.
fn moved(job: &Entry) -> i64 {
    job.items("steps").last().and_then(|step| step["at"].as_i64()).unwrap_or(job.updated)
}

fn notices(ctx: &Ctx, entries: &[Entry]) -> Result<Vec<Entry>> {
    let stamp = now();
    let mine = |item: &&Entry| item.owner == ctx.actor;
    let jobs = || entries.iter().filter(mine).filter(|item| item.kind == "job" && !item.has("parentJob"));
    // Only the latest run of each schedule says how the schedule is doing.
    let mut latest: HashMap<&str, &Entry> = HashMap::new();
    for job in jobs().filter(|job| job.has("schedule")) {
        let known = latest.entry(job.text("schedule")).or_insert(job);
        if job.created >= known.created {
            *known = job;
        }
    }
    let mut found = Vec::new();
    for item in entries.iter().filter(mine).filter(|item| item.kind == "schedule") {
        // Only what Mercury switched off. A paused schedule may still carry why a time was skipped.
        if !item.has("enabled") && item.has("stopped") {
            let data = json!({"about": "stopped", "schedule": item.id, "agent": item.text("agent"),
                "title": format!("{} stopped", item.text("name")), "detail": item.text("reason")});
            found.push(notice(ctx, format!("stopped:{}", item.id), item.version, item.updated, data));
        }
        let Some(job) = latest.get(item.id.as_str()) else { continue };
        if job.text("status") == "failed" && job.int("ended") > stamp - RECENT {
            let data = json!({"about": "failed", "job": job.id, "schedule": item.id, "agent": job.text("agent"),
                "title": format!("{} failed", item.text("name")), "detail": job.text("prompt")});
            found.push(notice(ctx, format!("failed:{}", job.id), 1, job.int("ended"), data));
        }
    }
    let stuck = |job: &&Entry| {
        job.text("status") == "running"
            && !["coordinate", "every"].contains(&job.text("phase"))
            && !job.has("sendAt")
            && moved(job) < stamp - STUCK
    };
    for job in jobs().filter(stuck) {
        let data = json!({"about": "stuck", "job": job.id, "agent": job.text("agent"),
            "title": format!("{}’s work is stuck", job.text("agentName")), "detail": job.text("prompt")});
        found.push(notice(ctx, format!("stuck:{}", job.id), 1, moved(job), data));
    }
    Ok(found)
}

fn needs(ctx: &Ctx, item: &Entry) -> Result<Option<String>> {
    let mine = item.kind == "notice" && item.owner == ctx.actor;
    Ok(mine.then(|| item.text("title").to_string()))
}

/// Brings back what was put off, and redraws when a run has just become stuck.
fn tick(db: &Connection, _: &Arc<Config>, at: i64) -> Result<()> {
    let mut due = db
        .prepare_cached(
            "UPDATE entries SET version=version+1, updated=?1, data=json_set(data,'$.state','','$.until',0) \
             WHERE kind='needsMark' AND json_extract(data,'$.state')='later' AND json_extract(data,'$.until')<=?1 \
             RETURNING workspace",
        )?
        .query_map(params![at], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut stuck = db.prepare_cached(
        "SELECT DISTINCT workspace FROM entries WHERE kind='job' AND json_extract(data,'$.status')='running' \
         AND json_extract(data,'$.steps[#-1].at') BETWEEN ?1 AND ?2",
    )?;
    let crossed = stuck.query_map(params![at - STUCK - 3000, at - STUCK], |r| r.get::<_, String>(0))?;
    due.extend(crossed.collect::<rusqlite::Result<Vec<_>>>()?);
    for workspace in due {
        db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [workspace])?;
    }
    Ok(())
}

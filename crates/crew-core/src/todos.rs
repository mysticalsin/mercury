//! Private commitments. A to-do is not a request for permission.
//!
//! People write their own cards. A promise also points at an exact, reviewed Brain record, without
//! ever copying the note into a chat.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone};
use chrono_tz::Tz;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::fields::{Edit, Id, List, Text, Version, parse};
use crate::finance_csv::iso_date;
use crate::jobs::{self, Send, Submit, step, submit};
use crate::module::{Action, Hook, Module};
use crate::{Config, Ctx, Entry, Result, agents, now, settings, stale, valid};

pub static MODULE: Module = Module {
    name: "todos",
    actions: &[
        Action { name: "todo.create", run: create },
        Action { name: "todo.edit", run: change },
        Action { name: "todo.decide", run: decide },
        Action { name: "todo.clear", run: clear },
        Action { name: "todo.delegate", run: assign },
    ],
    tick: Some(wake),
    hooks: &[Hook {
        on: |job| job.has("todo"),
        check: Some(|ctx, job| assigned(ctx, job).map(drop)),
        failed: Some(failed),
        retry: Some(retry),
        material: Some(material),
        ..Hook::NONE
    }],
    present: Some(|ctx, items| present(ctx, items)),
    needs: Some(needs),
    ..Module::NONE
};

const ENDED: [&str; 3] = ["done", "not-promise", "dismissed"];

fn utc() -> Text<1, 120> {
    Text::new("UTC")
}

pub(crate) fn clock(ctx: &Ctx, fallback: &str) -> Result<Tz> {
    let prefs = settings::personal(ctx)?;
    let mut key = prefs.get("zone").and_then(Value::as_str).unwrap_or("Automatic");
    if key == "Automatic" {
        key = fallback;
    }
    valid(key != "Automatic", "Choose a time zone.")?;
    settings::check_zone(key)?;
    key.parse().map_err(|_| crate::Error::new(422, "Choose a time zone."))
}

/// Milliseconds at `hour` of a local day. A time that happens twice is the first one, and a time
/// that a clock change skips is counted with the offset before the change.
pub fn stamp(day: NaiveDate, hour: u32, zone: Tz) -> i64 {
    let Some(local) = day.and_hms_opt(hour, 0, 0) else { return 0 };
    if let Some(found) = zone.from_local_datetime(&local).earliest() {
        return found.timestamp_millis();
    }
    let before = zone.from_local_datetime(&(local - chrono::Duration::hours(24))).earliest();
    let offset = before.map_or(0, |at| {
        i64::from(chrono::Offset::fix(at.offset()).local_minus_utc())
    });
    (local.and_utc().timestamp() - offset) * 1000
}

/// The fields a person types, as stored.
fn details(ctx: &Ctx, title: &str, text: &str, due: &str, zone: &str, promise: bool) -> Result<Value> {
    let zone = clock(ctx, zone)?;
    let mut release = 0;
    if due.is_empty() {
        valid(!promise, "A promise needs a due date.")?;
    } else {
        let parsed = NaiveDate::parse_from_str(due, "%Y-%m-%d")
            .map_err(|_| crate::Error::new(422, "Enter the date as YYYY-MM-DD."))?;
        let exact = iso_date(due).filter(|d| *d == parsed && (1970..=9998).contains(&d.year()));
        let day = exact.ok_or_else(|| crate::Error::new(422, "Choose a valid calendar date."))?;
        // A promise becomes overdue after the whole due date. Ordinary tasks appear two calendar
        // days ahead. Instants are stored so they survive restarts.
        let first = if promise { day.checked_add_days(Days::new(1)) } else { day.checked_sub_days(Days::new(2)) };
        release = first.map_or(0, |first| stamp(first, 0, zone));
    }
    let future = release > now();
    Ok(json!({
        "title": title, "text": text, "due": due, "zone": zone.name(),
        "state": if future { "upcoming" } else { "open" }, "wake": if future { release } else { 0 },
    }))
}

/// A personal note from an enabled source that `agent` may read.
fn note_allowed(ctx: &Ctx, note: &Entry, agent: &str) -> Result<bool> {
    let fits = note.owner == ctx.actor
        && note.kind == "knowledge"
        && note.scope == "private"
        && note.text("state") == "approved"
        && (!note.has("agent") || note.text("agent") == agent)
        && note.has("text");
    if !fits {
        return Ok(false);
    }
    Ok(ctx.load(note.text("source"))?.is_some_and(|source| {
        source.scope == "private"
            && source.owner == ctx.actor
            && source.kind == "source"
            && source.has("enabled")
            && !source.has("folder")
    }))
}

/// Whether the note behind a promise is still the one the person reviewed.
pub fn current(ctx: &Ctx, item: &Entry) -> Result<bool> {
    if !item.has("note") {
        return Ok(true);
    }
    let note = ctx.load(item.text("note"))?;
    let lead = ctx.load(item.text("agent"))?;
    let (Some(note), Some(lead)) = (note, lead) else { return Ok(false) };
    Ok(lead.contains("tools", "Brain")
        && note_allowed(ctx, &note, item.text("agent"))?
        && note.version == item.int("noteVersion"))
}

/// Waiting for the member now.
pub fn ready(ctx: &Ctx, item: &Entry) -> Result<bool> {
    Ok(item.owner == ctx.actor && item.text("state") == "open" && current(ctx, item)?)
}

const SOURCE_CHANGED: &str = "This Brain note changed. Check the source before using this promise.";

/// The card the member saw, still backed by its note.
pub(crate) fn live(ctx: &Ctx, id: &str, version: i64) -> Result<Entry> {
    let item = ctx.own_at(id, "todo", version)?;
    valid(current(ctx, &item)?, SOURCE_CHANGED)?;
    Ok(item)
}

/// Whether another card already follows this note.
fn tracked(ctx: &Ctx, note: &str, except: &str) -> Result<bool> {
    for item in ctx.all("todo")? {
        if item.id != except && item.text("note") == note && !ENDED.contains(&item.text("state")) && current(ctx, &item)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Todo,
    Mine,
    Theirs,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    title: Text<1, 160>,
    #[serde(default)]
    text: Text<0, 4000>,
    #[serde(default)]
    due: Text<0, 10>,
    #[serde(default = "utc")]
    zone: Text<1, 120>,
    #[serde(default, rename = "type")]
    kind: Kind,
    #[serde(default)]
    note: Option<Edit>,
}

fn create(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Add = parse(data)?;
    let lead = agents::lead(ctx)?;
    let thread = agents::main(ctx, &lead)?;
    let promise = !matches!(p.kind, Kind::Todo);
    valid(promise == p.note.is_some(), "Link a promise to an approved personal Brain note.")?;
    let mut note = (String::new(), 0);
    if let Some(wanted) = &p.note {
        let found = ctx.own_at(&wanted.id, "knowledge", wanted.version.0)?;
        let allowed = lead.contains("tools", "Brain") && note_allowed(ctx, &found, &lead.id)?;
        valid(allowed, "Choose an enabled personal note available to Mercury.")?;
        valid(!tracked(ctx, &found.id, "")?, "This note already has a tracked promise.")?;
        note = (found.id, found.version);
    }
    let kind = match p.kind {
        Kind::Todo => "todo",
        Kind::Mine => "mine",
        Kind::Theirs => "theirs",
    };
    let mut fields = details(ctx, &p.title, &p.text, &p.due, &p.zone, promise)?;
    let extra = json!({
        "thread": thread.id, "agent": lead.id, "type": kind, "note": note.0, "noteVersion": note.1, "work": "",
        "decided": 0,
    });
    if let (Some(fields), Value::Object(extra)) = (fields.as_object_mut(), extra) {
        fields.extend(extra);
    }
    Ok(ctx.create("todo", fields, "private")?.view())
}

/// Refused while the run a card was delegated to still works.
fn idle(ctx: &Ctx, item: &Entry) -> Result<()> {
    let work = ctx.load(item.text("work"))?;
    valid(!work.is_some_and(|job| jobs::is_active(&job)), "Wait for Mercury to finish or stop the run first.")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    id: Id,
    version: Version,
    title: Text<1, 160>,
    #[serde(default)]
    text: Text<0, 4000>,
    #[serde(default)]
    due: Text<0, 10>,
    #[serde(default = "utc")]
    zone: Text<1, 120>,
}

fn change(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Change = parse(data)?;
    let mut item = live(ctx, &p.id, p.version.0)?;
    idle(ctx, &item)?;
    let editable = matches!(item.text("state"), "open" | "upcoming" | "snoozed");
    valid(editable, "Restore this item before editing it.")?;
    let promise = item.text("type") != "todo";
    item.update(details(ctx, &p.title, &p.text, &p.due, &p.zone, promise)?);
    ctx.save_with_history(&mut item)?;
    Ok(item.view())
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Choice {
    Done,
    Dismiss,
    Tomorrow,
    Week,
    Restore,
    NotPromise,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    id: Id,
    version: Version,
    choice: Choice,
    #[serde(default = "utc")]
    zone: Text<1, 120>,
}

fn decide(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Decision = parse(data)?;
    // Even a card for a withdrawn note can be dismissed.
    let mut item = if p.choice == Choice::Dismiss {
        ctx.own_at(&p.id, "todo", p.version.0)?
    } else {
        live(ctx, &p.id, p.version.0)?
    };
    idle(ctx, &item)?;
    item.set("wake", 0);
    if p.choice == Choice::Restore {
        valid(!matches!(item.text("state"), "open" | "upcoming"), "This item is already active.")?;
        if item.has("note") {
            valid(!tracked(ctx, item.text("note"), &item.id)?, "This note already has a tracked promise.")?;
        }
        item.set("state", "open").set("decided", 0);
    } else {
        let handled = !matches!(item.text("state"), "open" | "upcoming" | "snoozed" | "delegated");
        valid(!handled, "This item is already handled.")?;
        match p.choice {
            Choice::Tomorrow | Choice::Week => {
                let zone = clock(ctx, &p.zone)?;
                let today = DateTime::from_timestamp_millis(now())
                    .map(|at| at.with_timezone(&zone).date_naive())
                    .ok_or_else(|| crate::Error::new(422, "Check this computer’s clock."))?;
                let days = if p.choice == Choice::Tomorrow { 1 } else { 7 };
                let target = today.checked_add_days(Days::new(days)).unwrap_or(today);
                item.set("state", "snoozed").set("wake", stamp(target, 9, zone)).set("zone", zone.name());
            }
            Choice::Dismiss => {
                item.set("state", "dismissed");
            }
            Choice::NotPromise => {
                valid(item.text("type") != "todo", "Choose a promise.")?;
                item.set("state", "not-promise");
            }
            _ => {
                valid(item.text("type") != "theirs", "Use Follow up for a promise made to you.")?;
                item.set("state", "done");
            }
        }
        item.set("decided", now());
    }
    ctx.save_with_history(&mut item)?;
    Ok(item.view())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clear {
    items: List<Edit, 1, 1000>,
}

fn clear(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Clear = parse(data)?;
    // Confirmation is bound to the exact reviewed set, including its revisions.
    let mut tasks = vec![];
    for item in ctx.all("todo")? {
        if item.text("type") == "todo" && ready(ctx, &item)? {
            tasks.push(item);
        }
    }
    let seen: HashMap<&str, i64> = p.items.0.iter().map(|x| (&*x.id, x.version.0)).collect();
    let listed: HashMap<&str, i64> = tasks.iter().map(|t| (t.id.as_str(), t.version)).collect();
    if tasks.len() != p.items.0.len() || listed != seen {
        return stale();
    }
    let count = tasks.len();
    for mut item in tasks {
        idle(ctx, &item)?;
        item.set("state", "dismissed").set("decided", now());
        ctx.save_with_history(&mut item)?;
    }
    Ok(json!({"count": count}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    id: Id,
    version: Version,
    instructions: Text<1, 8000>,
}

fn delegate(ctx: &Ctx, id: &str, version: i64, instructions: &str, retry: &str) -> Result<Entry> {
    let mut item = live(ctx, id, version)?;
    valid(ready(ctx, &item)? && item.text("type") == "todo", "Delegate an active to-do.")?;
    idle(ctx, &item)?;
    let lead = agents::available(ctx, item.text("agent"))?;
    valid(lead.contains("tools", "Delegation"), "Delegation is off for Mercury.")?;
    let send = Send { thread: item.text("thread").into(), prompt: instructions.into(), ..Send::default() };
    let mut job = submit(ctx, send, Submit { retry: retry.into(), ..Submit::default() })?;
    item.set("state", "delegated").set("work", job.id.as_str()).set("decided", now());
    ctx.save(&mut item)?;
    job.set("todo", item.id.as_str()).set("todoVersion", item.version);
    step(&mut job, "Delegated with the to-do and your instructions", "Needs you");
    ctx.save(&mut job)?;
    Ok(job)
}

fn assign(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Assignment = parse(data)?;
    Ok(delegate(ctx, &p.id, p.version.0, &p.instructions, "")?.view())
}

/// The card a delegated run works on, unchanged since it was handed over.
pub fn assigned(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    let item = ctx.own_at(job.text("todo"), "todo", job.int("todoVersion"))?;
    let same = item.text("state") == "delegated"
        && item.text("work") == job.id
        && item.text("thread") == job.text("thread")
        && item.text("agent") == job.text("agent");
    valid(same, "This to-do has changed.")?;
    Ok(item)
}

fn material(ctx: &Ctx, job: &mut Entry) -> Result<String> {
    let item = assigned(ctx, job)?;
    step(job, "Read the delegated to-do", "Needs you");
    Ok(format!("{}\n{}", item.text("title"), item.text("text")))
}

/// A run that ended without completing puts its card back.
fn failed(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    let Some(mut item) = ctx.load(job.text("todo"))? else { return Ok(()) };
    if item.owner == ctx.actor && item.text("state") == "delegated" && item.text("work") == job.id {
        item.set("state", "open").set("decided", 0);
        ctx.save(&mut item)?;
    }
    Ok(())
}

fn retry(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    let item = ctx.own(job.text("todo"), "todo")?;
    let same = item.version == job.int("todoVersion") + 1 && item.text("work") == job.id;
    valid(same, "This to-do changed. Delegate the latest version from its card.")?;
    delegate(ctx, &item.id, item.version, job.text("prompt"), &job.id)
}

fn wake(db: &Connection, _: &Arc<Config>, at: i64) -> Result<()> {
    let due = db
        .prepare_cached(
            "UPDATE entries SET version=version+1, updated=?1, \
             data=json_set(data,'$.state','open','$.wake',0,'$.decided',0) \
             WHERE kind='todo' AND json_extract(data,'$.state') IN ('upcoming','snoozed') \
             AND json_extract(data,'$.wake') <= ?1 RETURNING workspace",
        )?
        .query_map(params![at], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    for workspace in due {
        db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [workspace])?;
    }
    Ok(())
}

/// Each card says whether its note can still be used.
fn present(ctx: &Ctx, items: &mut [Value]) -> Result<()> {
    for item in items.iter_mut().filter(|item| item["kind"] == "todo") {
        let available = match ctx.load(item["id"].as_str().unwrap_or(""))? {
            Some(card) => current(ctx, &card)?,
            None => false,
        };
        item["available"] = available.into();
    }
    Ok(())
}

fn needs(ctx: &Ctx, item: &Entry) -> Result<Option<String>> {
    if item.kind != "todo" || !ready(ctx, item)? {
        return Ok(None);
    }
    let label = if item.text("type") == "todo" { "To-do" } else { "A promise is past due" };
    Ok(Some(format!("{label} · {}", item.text("title"))))
}

//! Today and the week, made by rules from what is there: what waits for the person, their tasks,
//! meetings, promises and dates, each line with its source. Nothing is sent from here, and a model
//! words none of it. What Mercury learns from what is opened or set aside stays in this database,
//! one person at a time, until they stop it or clear it.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Days, Local, NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::brief;
use workspace_core::embed::sha256_hex;
use workspace_core::search::fold;
use workspace_core::without_day;

use crate::fields::{Line, parse};
use crate::records::Claim;
use crate::retrieval::millis;
use crate::tasks::{self, Task};
use crate::{Action, Ctx, Entry, Module, Result, agent_tools, attention, now, readers, records, staying, todos, valid};

const DAY: i64 = 86_400_000;
/// How far ahead a date that nobody works on is shown.
const AHEAD: u64 = 14;
const LISTED: usize = 20;

pub static MODULE: Module = Module {
    name: "today",
    migrations: &[(
        "today_page",
        "CREATE TABLE today_off (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, person TEXT NOT \
         NULL REFERENCES accounts ON DELETE CASCADE, PRIMARY KEY (workspace, person)); \
         CREATE TABLE today_habits (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, person TEXT \
         NOT NULL REFERENCES accounts ON DELETE CASCADE, about TEXT NOT NULL, weight INTEGER NOT NULL, PRIMARY KEY \
         (workspace, person, about)); \
         CREATE TABLE today_aside (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, person TEXT NOT \
         NULL REFERENCES accounts ON DELETE CASCADE, key TEXT NOT NULL, day TEXT NOT NULL, PRIMARY KEY (workspace, \
         person, key)); \
         CREATE TABLE today_asks (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, person TEXT NOT \
         NULL REFERENCES accounts ON DELETE CASCADE, key TEXT NOT NULL, day TEXT NOT NULL, PRIMARY KEY (workspace, \
         person, key));",
    ), (
        "today_received",
        "CREATE TABLE today_received (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, person TEXT \
         NOT NULL REFERENCES accounts ON DELETE CASCADE, key TEXT NOT NULL, source TEXT NOT NULL, words TEXT NOT \
         NULL, at INTEGER NOT NULL, PRIMARY KEY (workspace, person, key));",
    )],
    actions: &[
        Action { name: "today.read", run: |c, v| read(c, parse(v)?) },
        Action { name: "today.week", run: |c, v| week(c, parse(v)?) },
        Action { name: "today.opened", run: |c, v| opened(c, parse(v)?) },
        Action { name: "today.aside", run: |c, v| aside(c, parse(v)?) },
        Action { name: "today.ask", run: |c, v| ask(c, parse(v)?) },
        Action { name: "today.received", run: |c, v| receive(c, parse(v)?) },
        Action { name: "today.learning", run: |c, v| learning(c, parse(v)?) },
        Action { name: "today.clear", run: |c, _| clear(c) },
    ],
    ..Module::NONE
};

/// One line of a page. `store` and `source` say what opens when it is pressed.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Row {
    pub(crate) key: String,
    pub(crate) text: String,
    pub(crate) store: String,
    pub(crate) source: String,
    pub(crate) source_title: String,
    /// A day, `YYYY-MM-DD`, or empty.
    pub(crate) date: String,
    /// The one next step: `decide`, `finish`, `ask`, `add` or `open`.
    #[serde(skip_serializing_if = "str::is_empty")]
    step: &'static str,
    /// The words of a message to somebody else. The person sends it, or nobody does.
    #[serde(skip_serializing_if = "String::is_empty")]
    draft: String,
    /// The day to ask somebody again.
    #[serde(skip_serializing_if = "String::is_empty")]
    ask_on: String,
}

fn row(store: &str, source: &str, title: &str, text: &str, date: &str) -> Row {
    Row {
        key: format!("{store}:{source}"),
        text: text.into(),
        store: store.into(),
        source: source.into(),
        source_title: title.into(),
        date: date.into(),
        ..Row::default()
    }
}

fn of_task(task: &Task) -> Row {
    Row { key: task.key.clone(), ..row(task.store, &task.source, &task.source_title, &task.title, &task.due) }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Zone {
    #[serde(default)]
    zone: Option<Line>,
}

fn day_of(ctx: &Ctx, at: i64, zone: &Zone) -> Result<NaiveDate> {
    let tz = todos::clock(ctx, zone.zone.as_deref().unwrap_or("UTC"))?;
    Ok(DateTime::from_timestamp_millis(at).unwrap_or_default().with_timezone(&tz).date_naive())
}

fn parsed(day: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

/// A promise, made by the person or to them.
pub(crate) struct Promise {
    pub(crate) line: Row,
    pub(crate) by_me: bool,
}

/// The words of a line, without its list mark and its box.
fn said(line: &str) -> &str {
    let line = line.trim_start_matches(['-', '*', '+', ' ']);
    ["[ ]", "[x]", "[X]"].iter().find_map(|mark| line.strip_prefix(mark)).unwrap_or(line).trim_start()
}

/// What the person said has arrived: the key of the line, where it stands and in which words.
fn received(ctx: &Ctx) -> Result<Vec<(String, String, String)>> {
    let mut statement = ctx
        .db
        .prepare_cached("SELECT key,source,words FROM today_received WHERE workspace=? AND person=? ORDER BY at DESC")?;
    let rows = statement.query_map(params![ctx.wid, ctx.actor], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Received {
    key: Line,
    /// False takes it back.
    received: bool,
}

fn receive(ctx: &Ctx, p: Received) -> Result<Value> {
    if p.received {
        records::fresh(ctx)?;
        let claims = records::visible(ctx)?;
        let today = day_of(ctx, now(), &Zone { zone: None })?;
        let open = promises(ctx, &claims, today)?;
        let found = open.iter().find(|promise| !promise.by_me && promise.line.key == *p.key && promise.line.store != "todo");
        let line = &found.ok_or_else(|| crate::Error::new(409, "This line has changed. Look again."))?.line;
        ctx.db.execute(
            "INSERT OR REPLACE INTO today_received VALUES(?,?,?,?,?,?)",
            params![ctx.wid, ctx.actor, line.key, line.source, line.text, now()],
        )?;
    } else {
        ctx.db.execute("DELETE FROM today_received WHERE workspace=? AND person=? AND key=?", params![ctx.wid, ctx.actor, &*p.key])?;
    }
    ctx.touch()?;
    Ok(Value::Null)
}

/// The key of a claim's line. It is kept with what the person chooses for the line, so it holds none
/// of its words.
fn claim_key(claim: &Claim) -> String {
    format!("claim:{}:{}", claim.source, &sha256_hex(fold(said(&claim.text)).as_bytes())[..24])
}

/// Promises from to-dos and from what the sources say, each once. A note that has a to-do of its
/// promise is spoken for by the to-do, also once that is handled.
pub(crate) fn promises(ctx: &Ctx, claims: &[Claim], today: NaiveDate) -> Result<Vec<Promise>> {
    let asks: HashMap<String, String> = ctx
        .db
        .prepare_cached("SELECT key,day FROM today_asks WHERE workspace=? AND person=?")?
        .query_map(params![ctx.wid, ctx.actor], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    let mut tracked = HashSet::new();
    for item in ctx.all("todo")? {
        let kind = item.text("type");
        if item.owner != ctx.actor || kind == "todo" {
            continue;
        }
        tracked.insert(item.text("note").to_string());
        if !["open", "upcoming", "snoozed"].contains(&item.text("state")) {
            continue;
        }
        let mut line = row("todo", &item.id, "Promise", item.text("title"), item.text("due"));
        line.source_title = if kind == "mine" { "Your promise" } else { "Promise to you" }.into();
        out.push(Promise { line, by_me: kind == "mine" });
    }
    let mut seen = HashSet::new();
    // A ticked box says that the thing on its line is done.
    let ticked: HashSet<(&str, i64)> =
        claims.iter().filter(|c| c.kind == "task" && c.value == "done").map(|c| (c.source.as_str(), c.start)).collect();
    for claim in claims.iter().filter(|c| c.state == "kept" && c.kind == "promise" && c.value != "done") {
        // In what somebody else wrote, "I" and "we" are not the reader.
        let theirs_to_say = ["me", "us"].contains(&claim.speaker.as_str()) && claim.owner != ctx.actor;
        let spoken_for = ticked.contains(&(claim.source.as_str(), claim.start))
            || claim.store == "knowledge" && tracked.contains(&claim.source);
        if claim.speaker.is_empty() || theirs_to_say || spoken_for || !seen.insert((&claim.source, claim.start)) {
            continue;
        }
        let by_me = tasks::mine(ctx, &claim.speaker);
        let text = said(&claim.text);
        let mut line = row(&claim.store, &claim.source, &claim.title, text, &claim.date);
        // The key is kept with what the person chooses for the line, so it holds none of its words.
        line.key = claim_key(claim);
        if !by_me {
            line.source_title = format!("{} · {}", claim.speaker, claim.title);
        }
        out.push(Promise { line, by_me });
    }
    let arrived: HashSet<String> = received(ctx)?.into_iter().map(|(key, _, _)| key).collect();
    out.retain(|p| p.by_me || !arrived.contains(&p.line.key));
    for promise in out.iter_mut().filter(|p| !p.by_me) {
        let line = &mut promise.line;
        // The day after it is due, or a week after it was said.
        let said = claims.iter().find(|c| c.source == line.source).map(|c| c.stated_on);
        let usual = match (parsed(&line.date), said) {
            (Some(due), _) => due.checked_add_days(Days::new(1)),
            (None, Some(at)) => DateTime::from_timestamp_millis(at).and_then(|at| at.date_naive().checked_add_days(Days::new(7))),
            _ => today.checked_add_days(Days::new(7)),
        };
        line.ask_on = asks.get(&line.key).cloned().unwrap_or_else(|| usual.unwrap_or(today).to_string());
        let name = line.source_title.split_once(" · ").map(|(name, _)| format!(" {name}")).unwrap_or_default();
        line.draft = format!("Hello{name},\n\nThis is still open on my side: \"{}\"\nCan you tell me where it stands?\n\nThank you", line.text);
    }
    Ok(out)
}

fn words(text: &str) -> HashSet<String> {
    fold(text).split(|c: char| !c.is_alphabetic()).filter(|w| w.chars().count() >= 4).map(String::from).collect()
}

/// Dates that are near, that no open task, to-do or promise is about.
pub(crate) fn unattended(claims: &[Claim], open: &[&Task], today: NaiveDate) -> Vec<Row> {
    let until = today.checked_add_days(Days::new(AHEAD)).unwrap_or(today);
    let handled: HashSet<(&str, i64)> = claims
        .iter()
        .filter(|c| c.kind == "task" || c.kind == "promise" && !c.speaker.is_empty())
        .map(|c| (c.source.as_str(), c.start))
        .collect();
    let titles: Vec<HashSet<String>> = open.iter().map(|t| words(&t.title)).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for claim in claims.iter().filter(|c| c.state == "kept" && c.kind == "date") {
        let Some(day) = parsed(&claim.value).filter(|d| *d >= today && *d <= until) else { continue };
        if handled.contains(&(claim.source.as_str(), claim.start)) || !seen.insert((&claim.source, claim.start)) {
            continue;
        }
        let said = words(&claim.text);
        let name = claim.record.as_ref().map(|r| words(&r.2)).unwrap_or_default();
        let covered = open.iter().zip(&titles).any(|(task, title)| {
            // The same day alone says nothing: it takes a word of the line too.
            parsed(&task.due) == Some(day) && !title.is_disjoint(&said) || title.intersection(&said).count() >= 2 || !name.is_empty() && name.is_subset(title)
        });
        if !covered {
            let text = claim.text.trim_start_matches(['-', '*', '#', ' ']);
            let mut line = row(&claim.store, &claim.source, &claim.title, text, &claim.value);
            line.key = format!("date:{}:{}", claim.source, claim.value);
            out.push(line);
        }
    }
    out.sort_by(|a, b| a.date.cmp(&b.date));
    out
}

/// Notes, meetings and records of the Brain, each by when it was made or changed.
fn written(ctx: &Ctx, since: i64, made: bool) -> Result<Vec<(i64, Row)>> {
    let mut out = Vec::new();
    if let Some(vault) = ctx.config.notes_of(&ctx.actor).filter(|v| v.present().is_ok()) {
        for note in vault.load_notes().into_iter().filter(|n| !n.locked) {
            let at = millis(if made { &note.created } else { &note.updated });
            out.push((at, row("note", &note.id, "Note", &note.title, "")));
        }
        for meeting in vault.load_meetings() {
            let at = millis(if made { &meeting.created } else { &meeting.updated });
            out.push((at, row("meeting", &meeting.id, "Meeting", &meeting.title, &meeting.date)));
        }
    }
    for item in ctx.all("knowledge")? {
        let used = item.text("state") == "approved" && ctx.load(item.text("source"))?.is_some_and(|s| s.has("enabled"));
        if used {
            let at = if made { item.created } else { item.updated };
            out.push((at, row("knowledge", &item.id, "Brain", item.text("title"), "")));
        }
    }
    out.retain(|(at, _)| *at >= since);
    out.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    Ok(out)
}

fn learns(ctx: &Ctx) -> Result<bool> {
    let off = ctx
        .db
        .prepare_cached("SELECT 1 FROM today_off WHERE workspace=? AND person=?")?
        .query_row(params![ctx.wid, ctx.actor], |_| Ok(()))
        .optional()?;
    Ok(off.is_none())
}

fn weights(ctx: &Ctx) -> Result<HashMap<String, i64>> {
    let mut statement = ctx.db.prepare_cached("SELECT about,weight FROM today_habits WHERE workspace=? AND person=?")?;
    let rows = statement.query_map(params![ctx.wid, ctx.actor], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Where a line comes from, which is what Mercury learns about.
fn about(line: &Row) -> String {
    format!("{}:{}", line.store, line.source)
}

fn read(ctx: &Ctx, zone: Zone) -> Result<Value> {
    let tz = todos::clock(ctx, zone.zone.as_deref().unwrap_or("UTC"))?;
    page(ctx, &|at| DateTime::from_timestamp_millis(at).unwrap_or_default().with_timezone(&tz).naive_local())
}

/// The page of the day that `local` says it is, where the person is.
fn page(ctx: &Ctx, local: &dyn Fn(i64) -> NaiveDateTime) -> Result<Value> {
    let today = local(now()).date();
    let day = today.to_string();
    records::fresh(ctx)?;
    let claims = records::visible(ctx)?;
    let all = tasks::all(ctx)?;
    let open: Vec<&Task> = all.iter().filter(|t| !t.done).collect();
    let promises = promises(ctx, &claims, today)?;
    let mut dates = unattended(&claims, &open, today);
    drop_event_days(ctx, &mut dates);

    let mut own: Vec<&Task> = open.iter().copied().filter(|t| t.owner.is_empty()).collect();
    own.retain(|t| t.due.is_empty() || t.due.as_str() <= day.as_str());
    own.sort_by_key(|t| (t.due.is_empty(), t.due.clone(), fold(&t.title)));
    let theirs: Vec<Row> = promises.iter().filter(|p| !p.by_me).map(|p| p.line.clone()).collect();
    // What the person gave to others and is due. One that is also a promise is listed as the promise.
    let mut arrived = received(ctx)?;
    // Only a line that still stands and may still be seen: not one of a note that is locked or gone.
    let standing: HashSet<String> = claims.iter().filter(|c| c.state == "kept" && c.kind == "promise").map(claim_key).collect();
    arrived.retain(|(key, _, _)| standing.contains(key));
    let mut promised: HashSet<(&str, String)> = theirs.iter().map(|t| (t.source.as_str(), without_day(&t.text))).collect();
    promised.extend(arrived.iter().map(|(_, source, words)| (source.as_str(), without_day(words))));
    let mut given: Vec<&Task> = open.iter().copied().filter(|t| !t.owner.is_empty() && t.from != "todo").collect();
    given.retain(|t| !t.due.is_empty() && t.due.as_str() <= day.as_str());
    given.retain(|t| t.written.as_ref().is_none_or(|(source, words)| !promised.contains(&(source.as_str(), without_day(words)))));
    given.sort_by_key(|t| (t.due.clone(), fold(&t.title)));
    // The person's own promises that are due. A to-do or a task of one is listed as that.
    let filed = filed(&all);
    let due = |p: &&Promise| p.by_me && parsed(&p.line.date).is_some_and(|d| d <= today);
    let apart = |p: &&Promise| p.line.store != "todo" && !filed.contains(&(p.line.source.as_str(), without_day(&p.line.text)));
    let by_you: Vec<Row> = promises.iter().filter(due).filter(apart).map(|p| p.line.clone()).collect();

    // At most three first things, the most pressing kind first. Among equals, what the person
    // opens more often comes first, and then the older date.
    let mut first: Vec<(u8, Row)> = Vec::new();
    for (item, label) in attention::waiting(ctx)? {
        let mut line = row("needs", &item.id, "Needs you", &label, "");
        if item.kind == "todo" {
            line.key = format!("todo:{}", item.id);
            line.step = if item.text("type") == "theirs" { "ask" } else { "finish" };
            if let Some(promise) = theirs.iter().find(|t| t.key == line.key) {
                line.draft = promise.draft.clone();
            }
            (line.store, line.date) = ("todo".into(), item.text("due").into());
            first.push((if item.text("type") == "todo" { 2 } else { 1 }, line));
        } else {
            line.step = "decide";
            first.push((0, line));
        }
    }
    for task in own.iter().filter(|t| !t.due.is_empty()) {
        first.push((if task.due.as_str() < day.as_str() { 1 } else { 3 }, Row { step: "finish", ..of_task(task) }));
    }
    for line in &by_you {
        first.push((if line.date.as_str() < day.as_str() { 1 } else { 3 }, Row { step: "open", ..line.clone() }));
    }
    for line in theirs.iter().filter(|t| t.ask_on.as_str() <= day.as_str()) {
        first.push((4, Row { step: "ask", ..line.clone() }));
    }
    first.extend(dates.iter().map(|line| (5, Row { step: "add", ..line.clone() })));
    let put_aside: HashSet<String> = ctx
        .db
        .prepare_cached("SELECT key FROM today_aside WHERE workspace=? AND person=? AND day=?")?
        .query_map(params![ctx.wid, ctx.actor, day], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let weights = weights(ctx)?;
    let mut seen = HashSet::new();
    first.retain(|(_, line)| !put_aside.contains(&line.key) && seen.insert(line.key.clone()));
    first.sort_by_key(|(rank, line)| (*rank, -weights.get(&about(line)).copied().unwrap_or(0), line.date.clone()));

    let meetings = meetings_of(ctx, today, local);
    let changed: Vec<Row> = written(ctx, now() - DAY, false)?.into_iter().take(8).map(|(_, line)| line).collect();
    let tasks: Vec<&&Task> = own.iter().take(LISTED).collect();
    Ok(json!({
        "date": day,
        "first": first.into_iter().take(3).map(|(_, line)| line).collect::<Vec<_>>(),
        "meetings": meetings,
        "tasks": tasks,
        "moreTasks": own.len().saturating_sub(LISTED),
        "given": given,
        "byYou": by_you,
        "theirs": theirs,
        "received": arrived.iter().take(8).map(|(key, _, words)| json!({"key": key, "text": words})).collect::<Vec<_>>(),
        "unattended": dates,
        "changed": changed,
        "learning": {"on": learns(ctx)?, "remembered": weights.len()},
    }))
}

/// The notes and meeting actions that a task or a box already stands for, by where and in which words.
fn filed(all: &[Task]) -> HashSet<(&str, String)> {
    all.iter().filter_map(|t| t.written.as_ref().map(|(source, words)| (source.as_str(), without_day(words)))).collect()
}

/// The day of an event of a calendar is a meeting, and not a date that nobody is on.
fn drop_event_days(ctx: &Ctx, dates: &mut Vec<Row>) {
    let said = |line: &Row| line.text.starts_with("Starts:") || line.text.starts_with("Ends:");
    let Some(vault) = ctx.config.notes_of(&ctx.actor).filter(|_| dates.iter().any(said)) else { return };
    let notes = vault.load_notes().into_iter();
    let copies: HashSet<String> = notes
        .filter(|n| n.source_app.is_some() && matches!(n.category.as_str(), "calendar" | "event"))
        .map(|n| n.id)
        .collect();
    dates.retain(|line| !said(line) || !copies.contains(&line.source));
}

/// The meetings of the day: those with a note, then what the calendars have for it.
fn meetings_of(ctx: &Ctx, today: NaiveDate, local: &dyn Fn(i64) -> NaiveDateTime) -> Vec<Row> {
    let Some(vault) = ctx.config.notes_of(&ctx.actor).filter(|v| v.present().is_ok()) else { return Vec::new() };
    let day = today.to_string();
    let mut written = vault.load_meetings();
    written.retain(|m| m.date == day);
    let mut out: Vec<Row> = written.iter().map(|m| row("meeting", &m.id, "Meeting", &m.title, &m.date)).collect();
    // What comes up is listed from an hour before the moment given, so this asks from 01:00.
    let midnight = now() - local(now()).time().signed_duration_since(NaiveTime::MIN).num_milliseconds();
    for event in brief::upcoming(&vault, ctx.config.at_desk(&ctx.actor), midnight + 3_600_000).events {
        let at = local(event.start);
        let on = match event.all_day {
            true => DateTime::from_timestamp_millis(event.start).map(|at| at.with_timezone(&Local).date_naive()),
            false => Some(at.date()),
        };
        if on != Some(today) || written.iter().any(|m| fold(&m.title) == fold(&event.title)) {
            continue;
        }
        let text = match event.all_day {
            true => event.title,
            false => format!("{} · {}", at.format("%H:%M"), event.title),
        };
        // An event of the Mac's calendar has nothing of Mercury's to open.
        let (store, source) = event.note.map_or(("calendar", String::new()), |id| ("note", id));
        let mut line = row(store, &source, &event.from, &text, "");
        line.key = format!("event:{}:{text}", event.start);
        out.push(line);
    }
    out
}

/// The page as `/today` says it in a chat. A model may read a chat later, so nothing of a note that
/// is closed to agents goes in, and the run is noted as a reader of the notes that do.
pub(crate) fn spoken(ctx: &Ctx, job: &mut Entry, local: &dyn Fn(i64) -> NaiveDateTime) -> Result<Vec<String>> {
    let page = page(ctx, local)?;
    let closed = ctx.config.run_vault(&job.owner).map_or_else(|| Some(HashSet::new()), |vault| vault.closed_ids());
    let may = |line: &&Value| line["store"] != "note" || closed.as_ref().is_some_and(|c| !c.contains(line["source"].as_str().unwrap_or("")));
    let mut out = Vec::new();
    let mut notes = Vec::new();
    for (heading, list) in [
        ("Most pressing", "first"),
        ("Meetings today", "meetings"),
        ("Tasks", "tasks"),
        ("Given to others", "given"),
        ("Promised by you", "byYou"),
        ("Promised to you", "theirs"),
        ("Dates nobody is on", "unattended"),
    ] {
        let lines: Vec<&Value> = page[list].as_array().into_iter().flatten().filter(may).collect();
        if lines.is_empty() {
            continue;
        }
        out.push(heading.to_string());
        for line in lines {
            if line["store"] == "note" {
                notes.extend(line["source"].as_str().map(String::from));
            }
            let text = line["text"].as_str().or(line["title"].as_str()).unwrap_or("");
            let mut said = format!("• {}", crate::entry::clip(text, 160));
            if let Some(owner) = line["owner"].as_str().filter(|o| !o.is_empty()) {
                said += &format!(" · {owner}");
            }
            if let Some(day) = line["date"].as_str().or(line["due"].as_str()).filter(|d| !d.is_empty()) {
                said += &format!(" · {day}");
            }
            out.push(said);
        }
        out.push(String::new());
    }
    notes.sort();
    notes.dedup();
    readers::seen(ctx, job, "note", &notes)?;
    agent_tools::note_read(job, notes);
    Ok(out)
}

/// The words of a line without the sign of its list.
fn plain(text: &str) -> &str {
    text.trim_start_matches(['-', '*', ' '])
}

fn week(ctx: &Ctx, zone: Zone) -> Result<Value> {
    let today = day_of(ctx, now(), &zone)?;
    let from = today.checked_sub_days(Days::new(6)).unwrap_or(today);
    let since = now() - 7 * DAY;
    records::fresh(ctx)?;
    let claims = records::visible(ctx)?;
    let all = tasks::all(ctx)?;
    let day = today.to_string();
    let mut seen = HashSet::new();
    let decided: Vec<Row> = claims
        .iter()
        .filter(|c| c.state == "kept" && c.kind == "decision" && c.stated_on >= since && seen.insert((&c.source, c.start)))
        .map(|c| row(&c.store, &c.source, &c.title, plain(&c.text), &c.date))
        .collect();
    let (by_you, to_you): (Vec<Promise>, Vec<Promise>) = promises(ctx, &claims, today)?.into_iter().partition(|p| p.by_me);
    let lines = |list: Vec<Promise>| list.into_iter().map(|p| p.line).collect::<Vec<_>>();
    let (by_you, to_you) = (lines(by_you), lines(to_you));
    let overdue = |date: &str| !date.is_empty() && date < day.as_str();
    let arrived = received(ctx)?;
    let gone: HashSet<(&str, String)> = arrived.iter().map(|(_, source, words)| (source.as_str(), without_day(words))).collect();
    let has_arrived = |t: &Task| t.written.as_ref().is_some_and(|(source, words)| gone.contains(&(source.as_str(), without_day(words))));
    let mut late: Vec<Row> = all.iter().filter(|t| !t.done && overdue(&t.due) && !has_arrived(t)).map(of_task).collect();
    // A promise that is also a task is listed as the task, which says whether it is done and when.
    let filed = filed(&all);
    let apart = |p: &&Row| p.store != "todo" && !filed.contains(&(p.source.as_str(), without_day(&p.text)));
    late.extend(by_you.iter().chain(&to_you).filter(|p| overdue(&p.date)).filter(apart).cloned());
    late.sort_by(|a, b| a.date.cmp(&b.date));
    let new: Vec<Row> = written(ctx, since, true)?.into_iter().take(LISTED).map(|(_, line)| line).collect();
    // Open until the person chooses, so an older pair stays on the page.
    let said = |c: &Claim| -> Result<Row> {
        Ok(row(&c.store, &c.source, &c.title, plain(&c.text), &day_of(ctx, c.stated_on, &zone)?.to_string()))
    };
    let pairs = staying::disagreements(ctx, &claims)?.into_iter();
    let disagreeing: Vec<[Row; 2]> = pairs.map(|(a, b)| Ok([said(a)?, said(b)?])).collect::<Result<_>>()?;
    Ok(json!({"from": from.to_string(), "to": day, "decided": decided, "byYou": by_you, "toYou": to_you,
        "late": late, "disagreeing": disagreeing, "new": new}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct About {
    about: Line,
}

/// One step up or down, within a narrow band so that no habit ever hides anything.
fn learn(ctx: &Ctx, about: &str, step: i64) -> Result<()> {
    valid(about.chars().count() <= 200, "Check the line.")?;
    if learns(ctx)? {
        ctx.db.execute(
            "INSERT INTO today_habits VALUES(?1,?2,?3,?4) ON CONFLICT (workspace,person,about) \
             DO UPDATE SET weight=max(-3, min(3, weight+?4))",
            params![ctx.wid, ctx.actor, about, step],
        )?;
    }
    Ok(())
}

fn opened(ctx: &Ctx, p: About) -> Result<Value> {
    learn(ctx, &p.about, 1)?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Aside {
    key: Line,
    about: Line,
    #[serde(default)]
    zone: Option<Line>,
}

/// Off the first things until tomorrow. The task or date itself stays as it is.
fn aside(ctx: &Ctx, p: Aside) -> Result<Value> {
    valid(p.key.chars().count() <= 300, "Check the line.")?;
    let day = day_of(ctx, now(), &Zone { zone: p.zone })?.to_string();
    ctx.db.execute("INSERT OR REPLACE INTO today_aside VALUES(?,?,?,?)", params![ctx.wid, ctx.actor, &*p.key, day])?;
    learn(ctx, &p.about, -1)?;
    ctx.touch()?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    key: Line,
    day: Line,
}

fn ask(ctx: &Ctx, p: Ask) -> Result<Value> {
    valid(p.key.chars().count() <= 300 && parsed(&p.day).is_some(), "Choose a day.")?;
    ctx.db.execute("INSERT OR REPLACE INTO today_asks VALUES(?,?,?,?)", params![ctx.wid, ctx.actor, &*p.key, &*p.day])?;
    ctx.touch()?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Learning {
    on: bool,
}

fn learning(ctx: &Ctx, p: Learning) -> Result<Value> {
    let sql = if p.on {
        "DELETE FROM today_off WHERE workspace=? AND person=?"
    } else {
        "INSERT OR IGNORE INTO today_off VALUES(?,?)"
    };
    ctx.db.execute(sql, params![ctx.wid, ctx.actor])?;
    ctx.touch()?;
    Ok(Value::Null)
}

fn clear(ctx: &Ctx) -> Result<Value> {
    for sql in ["DELETE FROM today_habits WHERE workspace=? AND person=?", "DELETE FROM today_aside WHERE workspace=? AND person=?"] {
        ctx.db.execute(sql, params![ctx.wid, ctx.actor])?;
    }
    ctx.touch()?;
    Ok(Value::Null)
}

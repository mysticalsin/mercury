//! Today and the week, made by rules from what is there: what waits for the person, their tasks,
//! meetings, promises and dates, each line with its source. Nothing is sent from here, and a model
//! words none of it. What Mercury learns from what is opened or set aside stays in this database,
//! one person at a time, until they stop it or clear it.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Days, NaiveDate};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::embed::sha256_hex;
use workspace_core::search::fold;
use workspace_core::without_day;

use crate::fields::{Line, parse};
use crate::records::Claim;
use crate::retrieval::millis;
use crate::tasks::{self, Task};
use crate::{Action, Ctx, Module, Result, attention, now, records, staying, todos, valid};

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
    )],
    actions: &[
        Action { name: "today.read", run: |c, v| read(c, parse(v)?) },
        Action { name: "today.week", run: |c, v| week(c, parse(v)?) },
        Action { name: "today.opened", run: |c, v| opened(c, parse(v)?) },
        Action { name: "today.aside", run: |c, v| aside(c, parse(v)?) },
        Action { name: "today.ask", run: |c, v| ask(c, parse(v)?) },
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
    /// The one next step: `decide`, `finish`, `ask` or `add`.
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
        line.key = format!("claim:{}:{}", claim.source, &sha256_hex(fold(text).as_bytes())[..24]);
        if !by_me {
            line.source_title = format!("{} · {}", claim.speaker, claim.title);
        }
        out.push(Promise { line, by_me });
    }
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
        .filter(|c| c.kind == "promise" || c.kind == "task")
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
            parsed(&task.due) == Some(day) || title.intersection(&said).count() >= 2 || !name.is_empty() && name.is_subset(title)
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
    let today = day_of(ctx, now(), &zone)?;
    let day = today.to_string();
    records::fresh(ctx)?;
    let claims = records::visible(ctx)?;
    let all = tasks::all(ctx)?;
    let open: Vec<&Task> = all.iter().filter(|t| !t.done).collect();
    let promises = promises(ctx, &claims, today)?;
    let dates = unattended(&claims, &open, today);

    let mut own: Vec<&Task> = open.iter().copied().filter(|t| t.owner.is_empty()).collect();
    own.retain(|t| t.due.is_empty() || t.due.as_str() <= day.as_str());
    own.sort_by_key(|t| (t.due.is_empty(), t.due.clone(), fold(&t.title)));
    let theirs: Vec<Row> = promises.iter().filter(|p| !p.by_me).map(|p| p.line.clone()).collect();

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

    let meetings = ctx.config.notes_of(&ctx.actor).filter(|v| v.present().is_ok()).map(|v| v.load_meetings()).unwrap_or_default();
    let meetings: Vec<Row> = meetings.iter().filter(|m| m.date == day).map(|m| row("meeting", &m.id, "Meeting", &m.title, &m.date)).collect();
    let changed: Vec<Row> = written(ctx, now() - DAY, false)?.into_iter().take(8).map(|(_, line)| line).collect();
    let tasks: Vec<&&Task> = own.iter().take(LISTED).collect();
    Ok(json!({
        "date": day,
        "first": first.into_iter().take(3).map(|(_, line)| line).collect::<Vec<_>>(),
        "meetings": meetings,
        "tasks": tasks,
        "moreTasks": own.len().saturating_sub(LISTED),
        "theirs": theirs,
        "unattended": dates,
        "changed": changed,
        "learning": {"on": learns(ctx)?, "remembered": weights.len()},
    }))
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
    let mut late: Vec<Row> = all.iter().filter(|t| !t.done && overdue(&t.due)).map(of_task).collect();
    // A promise that is also a task is listed as the task, which says whether it is done and when.
    let filed: HashSet<(&str, String)> = all
        .iter()
        .filter_map(|t| t.written.as_ref().map(|(source, words)| (source.as_str(), without_day(words))))
        .collect();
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

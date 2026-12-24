//! Repeating and one-time work. Times follow the clock of the zone a person chose.

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

use chrono::{DateTime, Datelike, Days, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use regex::Regex;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::fields::{Edit, Id, Line, Text, Version, Whole, parse};
use crate::jobs::{Send, Submit, submit};
use crate::settings::check_zone;
use crate::watch::Source;
use crate::{
    Action, Config, Ctx, Entry, Module, Result, agents, company_limits, now, schedule_log, schedule_review, stale, valid,
    watch, workflows,
};

const HOUR: i64 = 3_600_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Frequency {
    Once,
    Hourly,
    #[default]
    Daily,
    Weekdays,
    Monthly,
}

/// What happens to a time that passed while Mercury was closed.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
enum Away {
    #[default]
    Wait,
    Skip,
}

fn utc() -> Line {
    Line::new("UTC")
}

fn seven() -> Line {
    Line::new("07:00")
}

fn one() -> i64 {
    1
}

fn first() -> Whole<1, 31> {
    Whole(1)
}

fn evening() -> Whole<0, 23> {
    Whole(20)
}

fn workdays() -> Vec<i64> {
    vec![0, 1, 2, 3, 4]
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Save {
    #[serde(default)]
    id: Line,
    #[serde(default)]
    version: i64,
    name: Text<1, 120>,
    prompt: Text<1, 12000>,
    agent: Line,
    /// Empty means the agent's model.
    #[serde(default)]
    model: Line,
    #[serde(default)]
    room: Line,
    #[serde(default = "utc")]
    zone: Line,
    #[serde(default)]
    frequency: Frequency,
    #[serde(default = "seven")]
    at: Line,
    #[serde(default)]
    on_date: Line,
    #[serde(default = "one")]
    interval: i64,
    #[serde(default = "evening")]
    end_hour: Whole<0, 23>,
    /// Monday is 0.
    #[serde(default = "workdays")]
    days: Vec<i64>,
    #[serde(default = "first")]
    month_day: Whole<1, 31>,
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    away: Away,
    #[serde(default = "yes")]
    notify: bool,
    #[serde(default)]
    skip_weekends: bool,
    #[serde(default)]
    room_version: Option<i64>,
    #[serde(default)]
    lead_job: bool,
    #[serde(default)]
    ask: bool,
    /// Before a run, compare `sources` with the last run and skip when nothing is new.
    #[serde(default)]
    look: bool,
    #[serde(default)]
    sources: Vec<Source>,
    /// With `look`, the first time of each day runs whatever the look finds.
    #[serde(default)]
    full_daily: bool,
    /// Runs on their own per day. 0 is no limit.
    #[serde(default)]
    per_day: i64,
    /// The task was written by a model or came from a file, so its words are not the person's own
    /// typing. A save from the form leaves this out, which clears it.
    #[serde(default)]
    written: bool,
}

/// The instant a clock in `zone` shows `local`. A time that daylight saving skips moves forward,
/// and one that happens twice is the first of the two.
fn instant(zone: Tz, local: NaiveDateTime) -> i64 {
    match zone.from_local_datetime(&local).earliest() {
        Some(at) => at.timestamp_millis(),
        None => {
            let before = local - Duration::hours(3);
            let offset = zone.from_local_datetime(&before).earliest().map_or(Duration::zero(), |at| at.naive_local() - at.naive_utc());
            (local - offset).and_utc().timestamp_millis()
        }
    }
}

fn last_day(day: NaiveDate) -> u32 {
    let next = day.with_day(1).and_then(|first| first.checked_add_months(chrono::Months::new(1)));
    next.and_then(|next| next.pred_opt()).map_or(28, |last| last.day())
}

/// The first time strictly after `after`, or 0 when there is none.
pub fn upcoming(spec: &Map<String, Value>, after: i64) -> i64 {
    let text = |key: &str| spec.get(key).and_then(Value::as_str).unwrap_or("");
    let int = |key: &str| spec.get(key).and_then(Value::as_i64).unwrap_or(0);
    let (Ok(zone), Ok(start), Some(from)) = (
        text("zone").parse::<Tz>(),
        NaiveTime::parse_from_str(text("at"), "%H:%M"),
        DateTime::from_timestamp_millis(after),
    ) else {
        return 0;
    };
    let frequency = text("frequency");
    if frequency == "Once" {
        let day = NaiveDate::parse_from_str(text("onDate"), "%Y-%m-%d");
        return day.map(|day| instant(zone, day.and_time(start))).ok().filter(|at| *at > after).unwrap_or(0);
    }
    let today = from.with_timezone(&zone).date_naive();
    let hour = i64::from(chrono::Timelike::hour(&start));
    let hours: Vec<i64> = if frequency == "Hourly" {
        (hour..=int("endHour").min(23)).step_by(usize::try_from(int("interval")).unwrap_or(1).max(1)).collect()
    } else {
        vec![hour]
    };
    let days: Vec<i64> = spec.get("days").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_i64).collect();
    let weekends = !spec.get("skipWeekends").and_then(Value::as_bool).unwrap_or(false);
    for offset in 0..if frequency == "Monthly" { 740 } else { 8 } {
        let Some(day) = today.checked_add_days(Days::new(offset)) else { break };
        let weekday = i64::from(day.weekday().num_days_from_monday());
        let fits = (weekends || weekday < 5)
            && (frequency != "Weekdays" || days.contains(&weekday))
            && (frequency != "Monthly" || i64::from(day.day()) == int("monthDay").min(last_day(day).into()));
        if !fits {
            continue;
        }
        for hour in &hours {
            let time = chrono::Timelike::with_hour(&start, *hour as u32).unwrap_or(start);
            let at = instant(zone, day.and_time(time));
            if at > after {
                return at;
            }
        }
    }
    0
}

/// Times near the next run. The interface picks the ones on its own day.
fn timeline(item: &Map<String, Value>) -> Vec<i64> {
    let next = item.get("next").and_then(Value::as_i64).unwrap_or(0);
    if next == 0 || item.get("enabled") != Some(&Value::Bool(true)) {
        return vec![];
    }
    let mut times = vec![next];
    if item.get("frequency").and_then(Value::as_str) != Some("Once") {
        // A day can have 25 hours. The rest is room for a person in another zone.
        let end = next + 26 * HOUR;
        while times.len() < 30 {
            let at = upcoming(item, times[times.len() - 1]);
            if at == 0 || at >= end {
                break;
            }
            times.push(at);
        }
    }
    times
}

fn check_times(p: &Save) -> Result<()> {
    static CLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([01]\d|2[0-3]):[0-5]\d$").expect("clock"));
    valid(CLOCK.is_match(&p.at), "Choose a time, for example 07:00.")?;
    valid([1, 2, 3, 4, 6, 12].contains(&p.interval), "Choose how many hours are between runs.")?;
    valid(&*p.zone != "Automatic", "Choose a time zone.")?;
    check_zone(&p.zone)?;
    match p.frequency {
        Frequency::Once => {
            let day = NaiveDate::parse_from_str(&p.on_date, "%Y-%m-%d").ok();
            valid(day.is_some(), "Choose a date.")?;
            let weekday = day.is_some_and(|day| day.weekday().num_days_from_monday() < 5);
            valid(!p.skip_weekends || weekday, "Choose a weekday or allow weekends.")
        }
        Frequency::Hourly => {
            let start = p.at[..2].parse::<i64>().unwrap_or(0);
            valid(p.end_hour.0 >= start, "End the interval after the start hour.")
        }
        Frequency::Weekdays => {
            valid(!p.days.is_empty() && p.days.iter().all(|day| (0..=6).contains(day)), "Choose weekdays.")?;
            valid(!p.skip_weekends || p.days.iter().any(|day| *day < 5), "Choose at least one weekday.")
        }
        Frequency::Daily | Frequency::Monthly => Ok(()),
    }
}

fn save(ctx: &Ctx, p: Save) -> Result<Entry> {
    let agent = agents::available(ctx, &p.agent)?;
    let room = if p.room.is_empty() { None } else { Some(ctx.get(&p.room, "room")?) };
    if let Some(room) = &room {
        if p.room_version.is_some_and(|version| version != room.version) {
            return stale();
        }
        valid(room.contains("agents", &agent.id), "Choose a room agent.")?;
    }
    let leads = room.as_ref().is_some_and(|room| room.text("lead") == agent.id);
    valid(!p.lead_job || leads, "The room lead changed. Review the current lead before setting up this job.")?;
    check_times(&p)?;
    valid((0..=24).contains(&p.per_day), "Choose up to 24 runs a day.")?;
    let known = p.model.is_empty() || ctx.config.models().iter().any(|model| *model == *p.model);
    valid(known, "Choose a model that is available.")?;
    let look = p.look && p.frequency != Frequency::Once;
    if look {
        watch::check(ctx, &p.sources, room.is_some())?;
    }
    let days: BTreeSet<i64> = p.days.iter().copied().collect();
    let mut data = json!({
        "name": p.name, "prompt": p.prompt, "agent": p.agent, "model": p.model, "room": p.room, "zone": p.zone,
        "frequency": p.frequency, "at": p.at, "onDate": p.on_date, "interval": p.interval, "endHour": p.end_hour.0,
        "days": days, "monthDay": p.month_day.0, "enabled": p.enabled, "away": p.away,
        "notify": p.notify && room.is_none(), "skipWeekends": p.skip_weekends, "leadJob": p.lead_job, "ask": p.ask,
        "look": look, "sources": p.sources, "fullDaily": p.full_daily, "perDay": p.per_day, "stopped": false,
        "written": p.written,
    });
    let next = data.as_object().map_or(0, |spec| upcoming(spec, now()));
    valid(next != 0 || !p.enabled, "Choose a future date.")?;
    data["next"] = next.into();
    data["thread"] = agents::main(ctx, room.as_ref().unwrap_or(&agent))?.id.into();
    if p.id.is_empty() {
        for (key, value) in [("last", json!("")), ("reason", json!("")), ("skipped", json!(0))] {
            data[key] = value;
        }
        return ctx.create("schedule", data, if room.is_some() { "room" } else { "private" });
    }
    let mut item = ctx.own_at(&p.id, "schedule", p.version)?;
    let same = item.text("agent") == &*p.agent && item.text("room") == &*p.room;
    valid(same, "Create a new schedule to change its audience.")?;
    // A changed text or notification must not drop a time that is already due.
    const TIMES: [&str; 9] =
        ["at", "onDate", "zone", "frequency", "days", "interval", "endHour", "monthDay", "skipWeekends"];
    if item.has("enabled") && p.enabled && TIMES.iter().all(|key| *item.get(key) == data[*key]) {
        data["next"] = item.get("next").clone();
    }
    // Other words or other sources have not been looked at yet.
    if item.text("prompt") != &*p.prompt || *item.get("sources") != data["sources"] {
        data["seen"] = "".into();
    }
    item.update(data).set("reason", "");
    ctx.save_with_history(&mut item)?;
    Ok(item)
}

/// A new schedule from another feature, checked like one a person saved.
pub fn create(ctx: &Ctx, data: Value) -> Result<Entry> {
    save(ctx, parse(data)?)
}

/// A working time offered with a hire, added paused. `time` is `{name, at, days, monthDay, prompt}`
/// and `ask` is the sentence for an agent with a model.
pub(crate) fn suggest(ctx: &Ctx, agent: &Entry, time: &Value, zone: &str) -> Result<()> {
    let modelled = agent.text("model") != crate::jobs::LOCAL;
    let prompt = if modelled && time["ask"].is_string() { &time["ask"] } else { &time["prompt"] };
    let mut spec = json!({"agent": agent.id, "zone": zone, "name": time["name"], "at": time["at"],
        "days": time["days"], "frequency": "Weekdays", "prompt": prompt, "enabled": false});
    if time["monthDay"].is_i64() {
        spec["frequency"] = "Monthly".into();
        spec["monthDay"] = time["monthDay"].clone();
        spec["days"] = json!([0]);
    }
    let mut item = create(ctx, spec)?;
    item.set("suggested", true);
    ctx.save(&mut item)
}

/// The offered times of an agent that are still paused.
pub(crate) fn suggested(ctx: &Ctx, agent: &str) -> Result<Vec<Entry>> {
    let mut found = ctx.all("schedule")?;
    found.retain(|item| item.text("agent") == agent && item.has("suggested") && !item.has("enabled"));
    Ok(found)
}

/// The person's yes to the offered times.
pub(crate) fn start_suggested(ctx: &Ctx, agent: &str, zone: &str) -> Result<()> {
    valid(zone != "Automatic", "Choose a time zone.")?;
    check_zone(zone)?;
    for mut item in suggested(ctx, agent)? {
        item.set("zone", zone);
        check_target(ctx, &item)?;
        let next = upcoming(&item.data, now());
        valid(next != 0, "Choose a future date.")?;
        item.set("next", next).set("enabled", true).set("reason", "").set("stopped", false);
        ctx.save(&mut item)?;
    }
    Ok(())
}

/// Unfinished runs of a schedule.
pub(crate) fn active(ctx: &Ctx, item: &Entry) -> Result<Vec<Entry>> {
    let mut jobs = ctx.select(
        "workspace=? AND kind='job' AND json_extract(data,'$.schedule')=? \
         AND json_extract(data,'$.status') IN ('queued','running','waiting')",
        params![ctx.wid, item.id],
    )?;
    jobs.retain(|job| !job.has("parentJob"));
    Ok(jobs)
}

/// Whether the schedule may run now. `false` while the room owner has paused standing work.
pub(crate) fn check_target(ctx: &Ctx, item: &Entry) -> Result<bool> {
    agents::available(ctx, item.text("agent"))?;
    if !item.has("room") {
        return Ok(true);
    }
    let room = ctx.get(item.text("room"), "room")?;
    valid(room.contains("agents", item.text("agent")), "This agent is no longer in the room.")?;
    let leads = room.text("lead") == item.text("agent");
    valid(!item.has("leadJob") || leads, "The room lead changed. Review the lead before starting another job.")?;
    Ok(!workflows::paused(ctx, &room.id)?)
}

pub fn check_manual(ctx: &Ctx, item: &Entry) -> Result<()> {
    valid(check_target(ctx, item)?, "The room owner has paused standing work.")?;
    let busy = active(ctx, item)?.iter().any(|job| job.text("status") != "waiting");
    valid(!busy, "This schedule already has a run in progress.")
}

/// Ties a run to the time it stands for. The caller saves the schedule.
pub fn mark_job(
    ctx: &Ctx,
    item: &mut Entry,
    job: &mut Entry,
    stamp: i64,
    source: &str,
    replace: Option<&Entry>,
) -> Result<()> {
    job.set("scheduledFor", stamp).set("trigger", source);
    if let Some(older) = replace {
        job.set("previousAsk", older.id.as_str());
    }
    if (replace.is_some() || item.has("ask")) && job.text("permission") == "Just do it" {
        job.set("permission", "Ask me first");
    }
    if item.has("model") {
        job.set("model", item.text("model"));
    }
    ctx.save(job)?;
    item.set("last", job.id.as_str()).set("reason", "");
    Ok(())
}

fn start(ctx: &Ctx, item: &mut Entry, stamp: i64, source: &str, replace: Option<&Entry>) -> Result<()> {
    let mut job = submitted(ctx, item)?;
    mark_job(ctx, item, &mut job, stamp, source, replace)
}

/// A start asked for through the schedule's signed web address. It passes the same stop switch,
/// limits and pause as a time of the clock, and `message` is only material. The caller saves the
/// schedule. `false` when it may not run now.
pub(crate) fn from_outside(ctx: &Ctx, item: &mut Entry, stamp: i64, message: &str) -> Result<bool> {
    valid(item.has("enabled"), "This schedule is paused.")?;
    let Some(replace) = clear(ctx, item, stamp, false)? else { return Ok(false) };
    let mut job = submitted(ctx, item)?;
    crate::public_links::mark(&mut job, message);
    mark_job(ctx, item, &mut job, stamp, OUTSIDE, replace.as_ref())?;
    Ok(true)
}

/// How a run says that it was asked for from outside.
pub const OUTSIDE: &str = "From outside";

fn submitted(ctx: &Ctx, item: &Entry) -> Result<Entry> {
    let send = Send {
        thread: item.text("thread").into(),
        prompt: item.text("prompt").into(),
        delegate: item.text("agent").into(),
        ..Send::default()
    };
    submit(ctx, send, Submit { schedule: item.id.clone(), ..Submit::default() })
}

/// Runs only the latest time that is due. Earlier ones are recorded, never replayed as a burst.
fn automatic(ctx: &Ctx, item: &mut Entry, when: i64) -> Result<()> {
    let mut times = vec![item.int("next")];
    let mut following = upcoming(&item.data, times[0]);
    while following != 0 && following <= when {
        times.push(following);
        following = upcoming(&item.data, following);
    }
    let current = times[times.len() - 1];
    let missed = item.text("away") == "Skip" && when - current >= 60_000;
    let gone = if missed { &times[..] } else { &times[..times.len() - 1] };
    schedule_log::skipped(ctx, item, "Mercury was closed.", gone)?;
    item.set("next", following).set("enabled", following != 0);
    if missed {
        return Ok(());
    }
    let Some(replace) = clear(ctx, item, current, true)? else { return Ok(()) };
    if item.has("look") {
        item.set("looking", current);
        return Ok(());
    }
    start(ctx, item, current, "Scheduled", replace.as_ref())
}

/// Whether a time that is due may start. `Some` holds the unanswered run a new one takes over. A
/// time that may not start is logged. A question that a message from outside led to holds back further
/// messages, never the clock: a stranger can't stop a schedule that ran by itself.
fn clear(ctx: &Ctx, item: &mut Entry, stamp: i64, clock: bool) -> Result<Option<Option<Entry>>> {
    if company_limits::read(ctx.db, ctx.config)?.stopped {
        schedule_log::skipped(ctx, item, company_limits::STOPPED, &[stamp])?;
        return Ok(None);
    }
    if !check_target(ctx, item)? {
        schedule_log::skipped(ctx, item, "Standing work in this room was paused.", &[stamp])?;
        return Ok(None);
    }
    let limit = item.int("perDay");
    if limit > 0 && today(ctx, item, stamp)? >= limit {
        let reason = match limit {
            1 => "Its one run for today is used.".to_string(),
            _ => format!("Its {limit} runs for today are used."),
        };
        schedule_log::skipped(ctx, item, &reason, &[stamp])?;
        return Ok(None);
    }
    let mut pending = active(ctx, item)?;
    if clock {
        let asked_from_outside =
            |job: &Entry| job.text("trigger") == OUTSIDE && job.text("status") == "waiting" && job.text("wait") != "sleep";
        pending.retain(|job| !asked_from_outside(job));
    }
    let reason = match pending.as_slice() {
        [] => return Ok(Some(None)),
        [only] if schedule_review::eligible(only, item) => return Ok(Some(pending.pop())),
        [only] if only.text("wait") == "sleep" => "A run is sleeping.",
        _ if pending.iter().any(|job| job.text("status") == "waiting") => "A run is waiting for an answer.",
        _ => "A run is still in progress.",
    };
    schedule_log::skipped(ctx, item, reason, &[stamp])?;
    Ok(None)
}

/// The calendar day of `at` where the schedule's clock is.
fn day(item: &Entry, at: i64) -> Option<NaiveDate> {
    let zone = item.text("zone").parse::<Tz>().ok()?;
    Some(DateTime::from_timestamp_millis(at)?.with_timezone(&zone).date_naive())
}

/// Runs that started on their own on the day of `at`.
fn today(ctx: &Ctx, item: &Entry, at: i64) -> Result<i64> {
    let jobs = ctx.select(
        "workspace=? AND kind='job' AND json_extract(data,'$.schedule')=? AND json_extract(data,'$.trigger') IN ('Scheduled','From outside')",
        params![ctx.wid, item.id],
    )?;
    let wanted = day(item, at);
    Ok(jobs.iter().filter(|job| day(item, job.int("scheduledFor")) == wanted).count() as i64)
}

/// The look for something new came back. `found` is `None` when it could not tell.
pub(crate) fn looked(ctx: &Ctx, item: &mut Entry, stamp: i64, found: Option<String>) -> Result<()> {
    let last = ctx.load(item.text("last"))?;
    let unfinished = last.is_some_and(|job| matches!(job.text("status"), "failed" | "cancelled"));
    let due = item.has("fullDaily") && day(item, item.int("seenAt")) != day(item, stamp);
    if !due && !unfinished && found.as_deref() == Some(item.text("seen")) {
        let zone = item.text("zone").parse::<Tz>().unwrap_or(Tz::UTC);
        let since = DateTime::from_timestamp_millis(item.int("seenAt"))
            .map(|at| at.with_timezone(&zone).format("%-d %b, %H:%M").to_string())
            .unwrap_or_default();
        return schedule_log::skipped(ctx, item, &format!("Nothing new since {since}."), &[stamp]);
    }
    let Some(replace) = clear(ctx, item, stamp, true)? else { return Ok(()) };
    start(ctx, item, stamp, "Scheduled", replace.as_ref())?;
    item.set("seen", found.unwrap_or_default()).set("seenAt", stamp);
    Ok(())
}

fn run(ctx: &Ctx, p: Edit) -> Result<Entry> {
    let mut item = ctx.own_at(&p.id, "schedule", p.version.0)?;
    check_manual(ctx, &item)?;
    start(ctx, &mut item, now(), "Run now", None)?;
    ctx.save(&mut item)?;
    Ok(item)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pause {
    id: Id,
    version: Version,
    enabled: bool,
}

fn enable(ctx: &Ctx, p: Pause) -> Result<Entry> {
    let mut item = ctx.own_at(&p.id, "schedule", p.version.0)?;
    if p.enabled {
        check_target(ctx, &item)?;
        let next = upcoming(&item.data, now());
        valid(next != 0, "Choose a future date before resuming.")?;
        item.set("next", next).set("reason", "").set("stopped", false);
    }
    item.set("enabled", p.enabled);
    ctx.save(&mut item)?;
    Ok(item)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    id: Id,
    version: Version,
    #[serde(default)]
    notify: Option<bool>,
    #[serde(default)]
    shared: Option<bool>,
}

fn options(ctx: &Ctx, p: Options) -> Result<Entry> {
    let mut item = ctx.own_at(&p.id, "schedule", p.version.0)?;
    valid(!item.has("room"), "A room schedule always answers in its room.")?;
    valid(p.notify.is_some() || p.shared.is_some(), "Choose an option to change.")?;
    if let Some(notify) = p.notify {
        item.set("notify", notify);
    }
    if let Some(shared) = p.shared {
        item.scope = if shared { "workspace" } else { "private" }.into();
    }
    ctx.save_with_history(&mut item)?;
    Ok(item)
}

/// Sharing a personal schedule never shares its agent, chat, runs or skipped times.
fn present(ctx: &Ctx, items: &mut [Value]) -> Result<()> {
    const SHOWN: [&str; 23] = [
        "id", "workspace", "kind", "version", "created", "updated", "owner", "scope", "name", "prompt", "zone", "at",
        "frequency", "days", "monthDay", "onDate", "interval", "endHour", "enabled", "skipWeekends", "away", "next",
        "summary",
    ];
    for item in items.iter_mut().filter(|item| item["kind"] == "schedule") {
        let Some(fields) = item.as_object_mut() else { continue };
        let foreign = fields["owner"] != ctx.actor.as_str() && fields["scope"] == "workspace";
        if foreign {
            fields.retain(|key, _| SHOWN.contains(&key.as_str()));
            fields.insert("summary".into(), true.into());
            for key in ["agent", "room", "last"] {
                fields.insert(key.into(), "".into());
            }
        } else {
            let id = fields["id"].as_str().unwrap_or("").to_string();
            fields.insert("gaps".into(), schedule_log::recent(ctx, &id)?.into());
        }
        let times = timeline(fields);
        fields.insert("occurrences".into(), times.into());
    }
    Ok(())
}

fn remove(ctx: &Ctx, p: Edit) -> Result<()> {
    ctx.delete(&ctx.own_at(&p.id, "schedule", p.version.0)?)
}

/// Switches a schedule off and keeps why.
pub(crate) fn stop_with(db: &Connection, workspace: &str, id: &str, why: &str) -> Result<()> {
    db.execute(
        "UPDATE entries SET data=json_set(data,'$.enabled',json('false'),'$.reason',?,'$.stopped',json('true'),'$.looking',0), updated=?, \
         version=version+1 WHERE workspace=? AND id=? AND kind='schedule'",
        params![why, now(), workspace, id],
    )?;
    db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [workspace])?;
    Ok(())
}

/// Starts what is due in every workspace. One that cannot run is switched off with its reason, so
/// it never blocks the others.
fn due(db: &Connection, config: &Arc<Config>, when: i64) -> Result<()> {
    let rows = db
        .prepare_cached(
            "SELECT id,workspace,owner FROM entries WHERE kind='schedule' AND json_extract(data,'$.enabled')=1 \
             AND json_extract(data,'$.next')<=? ORDER BY json_extract(data,'$.next') LIMIT 50",
        )?
        .query_map([when], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, workspace, owner) in rows {
        db.execute_batch("SAVEPOINT due_schedule")?;
        let fire = || {
            let ctx = Ctx::new(db, &workspace, &owner, config)?;
            let mut item = ctx.own(&id, "schedule")?;
            automatic(&ctx, &mut item, when)?;
            ctx.save(&mut item)
        };
        if let Err(error) = fire() {
            db.execute_batch("ROLLBACK TO due_schedule")?;
            stop_with(db, &workspace, &id, &error.message)?;
        }
        db.execute_batch("RELEASE due_schedule")?;
    }
    Ok(())
}

/// The next 60 days as a calendar file. It holds no link back to Mercury.
pub fn calendar(ctx: &Ctx) -> Result<String> {
    const MOST: usize = 30_000;
    let clean = |text: &str| {
        text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "").replace(',', "\\,").replace(';', "\\;")
    };
    let stamp = |at: i64| {
        DateTime::<Utc>::from_timestamp_millis(at).map(|at| at.format("%Y%m%dT%H%M%SZ").to_string()).unwrap_or_default()
    };
    let (at, mut events) = (now(), vec![]);
    for item in ctx.all("schedule")?.into_iter().filter(|item| item.has("enabled")) {
        let mut when = item.int("next");
        while when != 0 && when < at + 60 * 24 * HOUR && events.len() < MOST {
            events.push([
                "BEGIN:VEVENT".to_string(),
                format!("UID:{}-{when}@local.invalid", item.id),
                format!("DTSTAMP:{}", stamp(at)),
                format!("DTSTART:{}", stamp(when)),
                format!("SUMMARY:{}", clean(item.text("name"))),
                "END:VEVENT".to_string(),
            ]);
            when = upcoming(&item.data, when);
        }
    }
    let head = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Mercury//Schedules//EN"].map(String::from);
    let mut out = String::new();
    for line in head.into_iter().chain(events.into_iter().flatten()).chain(["END:VCALENDAR".to_string()]) {
        // A line holds at most 75 bytes. A longer one continues after a space.
        let mut size = 0;
        for c in line.chars() {
            if size + c.len_utf8() > 75 {
                out += "\r\n ";
                size = 1;
            }
            out.push(c);
            size += c.len_utf8();
        }
        out += "\r\n";
    }
    Ok(out)
}

pub static MODULE: Module = Module {
    name: "schedules",
    actions: &[
        Action { name: "schedule.save", run: |c, v| Ok(save(c, parse(v)?)?.view()) },
        Action { name: "schedule.run", run: |c, v| Ok(run(c, parse(v)?)?.view()) },
        Action { name: "schedule.enable", run: |c, v| Ok(enable(c, parse(v)?)?.view()) },
        Action { name: "schedule.options", run: |c, v| Ok(options(c, parse(v)?)?.view()) },
        Action { name: "schedule.delete", run: |c, v| remove(c, parse(v)?).map(|()| Value::Null) },
    ],
    tick: Some(due),
    present: Some(|ctx, items| present(ctx, items)),
    ..Module::NONE
};

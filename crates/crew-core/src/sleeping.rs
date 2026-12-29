//! A run that waits for a time or an event. It keeps what it knew, holds no place in the queue and
//! goes on where it stopped. At most 31 days.

use std::collections::HashSet;
use std::sync::Arc;

use agent_engine::{Risk, ToolSpec};
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use chrono_tz::Tz;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::fields::{Edit, parse};
use crate::module::{Action, Module};
use crate::watch::{self, Source};
use crate::{Config, Ctx, Entry, Result, jobs, now, settings, todos, valid, web};

pub const LONGEST: i64 = 31 * 86_400_000;

pub static MODULE: Module = Module {
    name: "sleeping",
    actions: &[Action { name: "job.wake", run: wake_now }],
    tick: Some(tick),
    ..Module::NONE
};

/// Rooms and the cards of a shared job answer others, who must not be kept waiting for weeks.
pub(crate) fn may(job: &Entry) -> bool {
    !job.has("room") && !job.has("parentJob")
}

fn written(at: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(at)
        .map(|at| at.to_rfc3339_opts(SecondsFormat::Secs, true))
        .unwrap_or_default()
}

pub(crate) fn tool() -> ToolSpec {
    let about = format!(
        "Sleep and go on later with everything you know now, for at most 31 days. It is now {}. \
         Wake on a date, on the person's next message in this chat, or when a web page, a connected \
         folder or a file changes.",
        written(now())
    );
    let text = |about: &str| json!({"type": "string", "description": about});
    ToolSpec {
        name: agent_engine::SLEEP.into(),
        description: about,
        input_schema: json!({
            "type": "object",
            "properties": {
                "on": {"type": "string", "enum": ["date", "reply", "page", "folder", "file"]},
                "until": text("A date such as 2027-01-31 or a time such as 2027-01-31T09:00:00+01:00. Needed for date; otherwise the latest time to wake."),
                "target": text("The page address as the person wrote it, the folder's name or the file id to watch."),
            },
            "required": ["on"],
        }),
        risk: Risk::Read,
    }
}

fn zone(ctx: &Ctx) -> Result<Tz> {
    let prefs = settings::personal(ctx)?;
    Ok(prefs.get("zone").and_then(Value::as_str).and_then(|zone| zone.parse().ok()).unwrap_or(Tz::UTC))
}

/// When to wake and what to watch, or why that cannot be done.
fn plan(ctx: &Ctx, job: &Entry, input: &Value) -> Result<(Value, String)> {
    let field = |key: &str| input[key].as_str().map(str::trim).unwrap_or("");
    let (on, until, target) = (field("on"), field("until"), field("target"));
    let stamp = now();
    let named = DateTime::parse_from_rfc3339(until).map(|at| at.timestamp_millis()).ok();
    let zone = zone(ctx)?;
    let named = named.or_else(|| {
        NaiveDate::parse_from_str(until, "%Y-%m-%d").ok().map(|day| todos::stamp(day, 9, zone))
    });
    valid(until.is_empty() || named.is_some_and(|at| at > stamp), "until must be a later date or time.")?;
    // All the sleeps of one run count together.
    let last = match job.int("firstSlept") {
        0 => stamp + LONGEST,
        first => first + LONGEST,
    };
    let until = named.unwrap_or(last);
    valid(until <= last && last > stamp, "A run can sleep for at most 31 days.")?;
    let mut sleep = json!({"on": on, "until": until, "since": stamp, "target": target, "seen": "", "checked": 0});
    let title = match on {
        "date" => {
            valid(named.is_some(), "Name the date to wake on.")?;
            "Sleeps until a set time".to_string()
        }
        "reply" => "Sleeps until you write in this chat".to_string(),
        "page" => {
            web::checked_origin(ctx.config, target)?;
            // Reading an address sends it, so it must be one the person wrote, never one made up here.
            let written = jobs::typed(job).split_whitespace().any(|word| {
                word.trim_matches(|c: char| "\"'()<>[],;".contains(c)).trim_end_matches(['.', '!', '?', ':']) == target
            });
            valid(written, "Only a page whose address the person wrote in the request can be watched.")?;
            if let Err(refused) = guard::policy::outbound(ctx.config.root().as_deref(), target, false) {
                return Err(crate::Error::new(403, refused.message));
            }
            format!("Sleeps until this page changes: {target}")
        }
        "folder" => {
            let folder = ctx.all("folder")?.into_iter().find(|folder| folder.text("name") == target);
            let id = folder.map(|folder| folder.id).unwrap_or_default();
            sleep["target"] = id.clone().into();
            let seen = watch::stored(ctx, &Source::Folder { id }, job.text("agent"), None)?;
            valid(seen.is_some(), "That folder is not connected or cannot be read now.")?;
            sleep["seen"] = seen.into();
            format!("Sleeps until the folder {target} changes")
        }
        "file" => {
            let file = ctx.get(target, "artifact")?;
            sleep["seen"] = format!("{}:{}", file.id, file.version).into();
            format!("Sleeps until {} changes", file.text("name"))
        }
        _ => return Err(crate::Error::new(422, "Sleep on a date, reply, page, folder or file.")),
    };
    Ok((sleep, title))
}

/// Puts the run to sleep. A wish that cannot be met wakes at once and says why.
pub(crate) fn begin(ctx: &Ctx, job: &mut Entry, input: &Value) -> Result<()> {
    let planned = if may(job) {
        plan(ctx, job, input)
    } else {
        Err(crate::Error::new(422, "This run cannot sleep."))
    };
    let (sleep, title) = planned.unwrap_or_else(|why| {
        let failed = json!({"on": "date", "until": now(), "since": now(), "failed": why.message});
        (failed, "Could not sleep".to_string())
    });
    ctx.config.partial.lock().expect("partial").remove(&job.id);
    job.remove("partial");
    if job.int("firstSlept") == 0 && sleep.get("failed").is_none() {
        job.set("firstSlept", now());
    }
    job.set("sleep", sleep).set("status", "waiting").set("wait", "sleep").set("question", title.as_str());
    jobs::step(job, &title, "Sleep");
    ctx.save(job)
}

fn wake(ctx: &Ctx, job: &mut Entry, why: &str) -> Result<()> {
    let answer = match job.get("sleep")["failed"].as_str() {
        Some(failed) => format!("You did not sleep. {failed}"),
        None => format!("You slept. It is now {}. {why}", written(now())),
    };
    job.set("answer", answer).set("status", "queued").set("wait", "").set("question", "").set("phase", "plan");
    job.remove("sleep");
    jobs::step(job, "Woke up", "Sleep");
    ctx.save(job)
}

fn wake_now(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = parse(data)?;
    let mut job = ctx.own_at(&p.id, "job", p.version.0)?;
    valid(job.text("status") == "waiting" && job.text("wait") == "sleep", "This run is not sleeping.")?;
    wake(ctx, &mut job, "The person woke you early.")?;
    Ok(job.view())
}

/// The person's first message in the chat since the run went to sleep.
fn reply(ctx: &Ctx, job: &Entry) -> Result<Option<String>> {
    // What a model wrote is left out here, as `jobs::typed` leaves it out, so that however many such
    // runs the chat gathers, the person's own message is the one that is found.
    let found = ctx.select(
        "workspace=? AND kind='job' AND owner=? AND created>? AND json_extract(data,'$.thread')=? AND id<>? \
         AND COALESCE(json_extract(data,'$.schedule'),'')='' AND json_extract(data,'$.parentJob') IS NULL \
         AND (json_extract(data,'$.typed')<>'' OR json_extract(data,'$.typed') IS NULL \
         AND json_extract(data,'$.planJob') IS NULL AND json_extract(data,'$.boardRun') IS NULL \
         AND json_extract(data,'$.handedBy') IS NULL AND json_extract(data,'$.beside') IS NULL) \
         ORDER BY created LIMIT 1",
        params![ctx.wid, ctx.actor, job.get("sleep")["since"].as_i64(), job.text("thread"), job.id],
    )?;
    Ok(found.first().map(|other| jobs::typed(other).to_string()))
}

/// Why this sleeper should wake now.
fn reason(ctx: &Ctx, job: &Entry, at: i64) -> Result<Option<String>> {
    let sleep = job.get("sleep");
    let on = sleep["on"].as_str().unwrap_or("");
    let due = sleep["until"].as_i64().unwrap_or(0) <= at;
    if due && !matches!(on, "folder" | "file") {
        let why = match on {
            "date" => "The time has come.",
            "page" if sleep["seen"].as_str().unwrap_or("").is_empty() => {
                "Time is up. The page could never be read, so it is not known whether it changed."
            }
            "page" if sleep["unread"] == true => {
                "Time is up. The page could not be read at the last look, so it may have changed."
            }
            _ => "Time is up and nothing changed.",
        };
        return Ok(Some(why.into()));
    }
    let target = sleep["target"].as_str().unwrap_or("").to_string();
    let source = match on {
        "reply" => return Ok(reply(ctx, job)?.map(|said| format!("The person wrote: {said}"))),
        "folder" => Source::Folder { id: target },
        "file" => Source::File { id: target },
        _ => return Ok(None),
    };
    let Some(found) = watch::stored(ctx, &source, job.text("agent"), None)? else {
        // Removed or paused. Nobody could look, so it is not said that nothing changed.
        return Ok(due.then(|| format!("Time is up. The {on} could not be looked at, so it is not known whether it changed.")));
    };
    if sleep["seen"] != found.as_str() {
        return Ok(Some(format!("The {on} changed.")));
    }
    Ok(due.then(|| "Time is up and nothing changed.".into()))
}

/// What a look at a watched page found.
pub(crate) fn page(ctx: &Ctx, id: &str, found: Option<String>, stamp: i64) -> Result<()> {
    let mut job = ctx.own(id, "job")?;
    if job.text("status") != "waiting" || job.text("wait") != "sleep" {
        return Ok(());
    }
    let seen = job.get("sleep")["seen"].as_str().unwrap_or("").to_string();
    if let Some(found) = &found
        && !seen.is_empty()
        && *found != seen
    {
        return wake(ctx, &mut job, "The page changed.");
    }
    let mut sleep = job.get("sleep").clone();
    sleep["checked"] = stamp.into();
    sleep["unread"] = found.is_none().into();
    if seen.is_empty() {
        sleep["seen"] = found.unwrap_or_default().into();
    }
    job.set("sleep", sleep);
    ctx.save(&mut job)
}

fn tick(db: &Connection, config: &Arc<Config>, at: i64) -> Result<()> {
    let rows = db
        .prepare_cached(
            "SELECT e.id,e.workspace,e.owner FROM entries e JOIN members m \
             ON m.workspace=e.workspace AND m.address=e.owner WHERE e.kind='job' \
             AND json_extract(e.data,'$.status')='waiting' AND json_extract(e.data,'$.wait')='sleep'",
        )?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    for (id, workspace, owner) in rows {
        let ctx = Ctx::new(db, &workspace, &owner, config)?;
        let Some(mut job) = ctx.load(&id)? else { continue };
        if let Some(why) = reason(&ctx, &job, at)? {
            wake(&ctx, &mut job, &why)?;
        }
    }
    Ok(())
}

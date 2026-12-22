//! What this area needs from features that live in modules of their own.
//!
//! Each function does the real work on the shared records. When the owning module lands, its
//! function replaces the body here and callers stay as they are.

use std::collections::HashSet;

use rusqlite::params;
use serde_json::{Value, json};
use url::Url;

use crate::entry::Entry;
use crate::error::{Result, require, valid};
use crate::store::{Ctx, now, uid};
use crate::web;

/// `jobs::interrupt`. A finished job is left alone.
pub fn interrupt(ctx: &Ctx, job: &mut Entry, why: &str) -> Result<()> {
    if !["queued", "running", "waiting"].contains(&job.text("status")) {
        return Ok(());
    }
    job.update(json!({"status": "cancelled", "result": why, "ended": now(), "wait": "", "phase": "done"}));
    job.push("steps", json!({"at": now(), "text": "Cancelled", "tool": ""}));
    job.remove("claim");
    ctx.save(job)
}

/// `history::recent`. The last seven completed top-level turns of a conversation, oldest first.
pub fn recent(ctx: &Ctx, thread: &str) -> Result<Vec<Entry>> {
    let mut jobs = ctx.select(
        "workspace=? AND kind='job' AND json_extract(data,'$.thread')=? \
         AND json_extract(data,'$.status')='completed' AND json_extract(data,'$.parentJob') IS NULL \
         ORDER BY rowid DESC LIMIT 7",
        params![ctx.wid, thread],
    )?;
    jobs.reverse();
    Ok(jobs)
}

/// `updates::cancel_audits`. Drops the daily website check, for one owner or for everyone.
pub fn cancel_audits(ctx: &Ctx, owner: Option<&str>) -> Result<()> {
    for plan in ctx.all("auditPlan")? {
        if owner.is_none_or(|owner| owner == plan.owner) {
            ctx.delete(&plan)?;
        }
    }
    Ok(())
}

/// `sites::cancel`. The caller saves the record.
pub fn cancel_website(website: &mut Entry, reason: &str) {
    website.update(json!({
        "status": "cancelled", "todo": [], "cadence": "By hand", "due": 0, "nextRead": 0, "error": reason,
    }));
}

/// `site_policy::public_link`. Skips account actions and binary downloads.
fn public_link(address: &str) -> bool {
    const ACTIONS: &[&str] = &[
        "login", "logout", "signin", "signout", "sign-in", "sign-out", "unsubscribe", "account", "admin", "delete",
        "remove", "session", "oauth",
    ];
    const FILES: &[&str] = &[
        ".jpg", ".jpeg", ".gif", ".png", ".webp", ".svg", ".ico", ".pdf", ".css", ".js", ".zip", ".mp3", ".mp4",
        ".mov",
    ];
    let Ok(url) = Url::parse(address) else { return false };
    // An encoded separator could hide a different path from this check.
    let path = url.path().to_lowercase();
    let hidden = ["%3f", "%23", "%5c", "%3b", "%0a", "%0d", "%00", ";"].iter().any(|mark| path.contains(mark));
    address.len() <= 2048
        && !hidden
        && !path.split('/').any(|part| ACTIONS.contains(&part))
        && !FILES.iter().any(|end| path.ends_with(end))
}

/// `sites::add` for the whole workspace. Queues one reading pass of a company website.
pub fn add_website(ctx: &Ctx, address: &str) -> Result<String> {
    let origin = web::checked_origin(ctx.config, address)?;
    valid(public_link(address), "Choose a public HTML page without account actions.")?;
    require(ctx.admin, 403, "Only owners and admins can add a website for the workspace.")?;
    let url = if address.len() == origin.len() { format!("{origin}/") } else { address.to_string() };
    let mine: Vec<_> = ctx.all("website")?.into_iter().filter(|site| site.owner == ctx.actor).collect();
    let same = |site: &Entry| {
        site.text("url") == url && site.scope == "workspace" && !site.has("agent") && !site.has("room")
    };
    valid(!mine.iter().any(same), "You already have this website. Open it in Sources.")?;
    valid(mine.len() < 20, "Disconnect an existing website before adding another.")?;
    let (at, host) = (now(), origin.split("://").nth(1).unwrap_or(""));
    let data = json!({
        "room": "", "agent": "", "url": url, "title": host, "description": "", "area": "Business", "slot": "",
        "cadence": "By hand", "addresses": [url], "checked": 0, "excluded": [], "passes": 0, "status": "queued",
        "todo": [url], "report": [], "error": "", "capped": false, "started": at, "nextRead": at, "due": 0,
        "passId": uid(),
    });
    Ok(ctx.create("website", data, "workspace")?.id)
}

/// `imports::control` with `cancel`.
pub fn cancel_import(ctx: &Ctx, import: &mut Entry) -> Result<()> {
    ctx.db.execute("DELETE FROM import_chunks WHERE entry=?", [&import.id])?;
    import.set("status", "cancelled").set("error", "");
    ctx.save(import)
}

/// `folders::pause`, plus the schedule and trigger that would start it again.
pub fn pause_folder(ctx: &Ctx, folder: &mut Entry) -> Result<()> {
    let control = folder.int("control") + 1;
    folder.update(json!({
        "paused": true, "status": "Paused", "next": 0, "triggerDue": 0, "control": control, "schedule": "",
        "triggerChoice": {},
    }));
    ctx.save(folder)
}

/// `room_tasks::retire`. Closes open tasks that involve people who are leaving the room.
/// Call it while the departing member can still read the room.
pub fn retire_tasks(ctx: &Ctx, room: &Entry, leaving: &HashSet<String>) -> Result<()> {
    for mut task in ctx.all("roomTask")? {
        let open = ["open", "blocked"].contains(&task.text("state"));
        let involved = leaving.contains(task.text("assignee")) || leaving.contains(&task.owner);
        if task.text("room") != room.id || !open || !involved {
            continue;
        }
        let event = json!({
            "event": "Cancelled", "by": "", "at": now(), "note": "A participant left this room.",
            "assignee": task.get("assignee"), "count": task.get("nudges"),
        });
        task.set("state", "cancelled").set("next", 0).push("events", event);
        if let Some(extra) = task.items("events").len().checked_sub(100).filter(|extra| *extra > 0) {
            let kept = task.items("events")[extra..].to_vec();
            task.set("events", kept).set("trimmed", true);
        }
        ctx.save(&mut task)?;
    }
    Ok(())
}

/// `library::export` in the original format: file name and bytes.
pub fn original(ctx: &Ctx, artifact: &Entry) -> Result<(String, Vec<u8>)> {
    let name = artifact.text("name").to_string();
    if artifact.has("uploaded") {
        let read = "SELECT content FROM binaries WHERE entry=?";
        return Ok((name, ctx.db.query_row(read, [&artifact.id], |r| r.get(0))?));
    }
    let kind = if artifact.text("type") == "Pages" { "md" } else { "txt" };
    let name = if name.contains('.') { name } else { format!("{name}.{kind}") };
    Ok((name, artifact.text("text").as_bytes().to_vec()))
}

/// `schedule_log::exported`. Every skipped time, grouped by cause.
pub fn schedule_gaps(ctx: &Ctx, schedule: &str) -> Result<Value> {
    let mut groups = ctx.db.prepare_cached("SELECT * FROM schedule_gaps WHERE schedule=? ORDER BY id")?;
    let mut times = ctx.db.prepare_cached("SELECT instant FROM skipped_times WHERE gap=? ORDER BY instant")?;
    let groups = groups
        .query_map([schedule], |r| {
            Ok(json!({
                "id": r.get::<_, i64>("id")?, "schedule": r.get::<_, String>("schedule")?,
                "preceding": r.get::<_, String>("preceding")?, "reason": r.get::<_, String>("reason")?,
                "first": r.get::<_, i64>("first")?, "last": r.get::<_, i64>("last")?,
                "count": r.get::<_, i64>("count")?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = vec![];
    for mut group in groups {
        let id = group["id"].as_i64();
        let instants = times.query_map([id], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        group["times"] = instants.into();
        out.push(group);
    }
    Ok(out.into())
}

/// `attention::summary`. Runs that wait for this member, newest first unless they were reordered.
pub fn inbox(ctx: &Ctx, entries: &[Value]) -> Result<Value> {
    let saved = ctx
        .db
        .prepare_cached("SELECT version,positions,weights,expires FROM attention_order WHERE workspace=? AND actor=?")?
        .query_map(params![ctx.wid, ctx.actor], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
        })?
        .next()
        .transpose()?;
    let (version, positions, weights, expires) = saved.unwrap_or((0, "[]".into(), "{}".into(), 0));
    let expires = if expires > now() { expires } else { 0 };
    let positions: Vec<String> = if expires > 0 { serde_json::from_str(&positions)? } else { vec![] };
    let mine = |item: &&Value| {
        let decider = if item["wait"] == "room" { &item["roomApprover"] } else { &item["owner"] };
        item["kind"] == "job"
            && item["status"] == "waiting"
            && *decider == ctx.actor
            && !crate::entry::truthy(item.get("parentJob").unwrap_or(&Value::Null))
    };
    let mut waiting: Vec<_> = entries.iter().filter(mine).collect();
    let rank = |item: &Value| positions.iter().position(|id| item["id"] == *id).unwrap_or(positions.len());
    waiting.sort_by_key(|item| (rank(item), std::cmp::Reverse(item["updated"].as_i64())));
    let ids: Vec<_> = waiting.iter().map(|item| item["id"].clone()).collect();
    Ok(json!({"ids": ids, "version": version, "expires": expires, "learned": weights != "{}"}))
}

/// `notch::visible`. Cards this member already dismissed or was reminded of, at their current version.
pub fn notch(ctx: &Ctx, entries: &[Value]) -> Result<Value> {
    let mut states = json!({"dismissed": [], "reminded": []});
    let mut cards = ctx.db.prepare_cached("SELECT job,version,state FROM notch_cards WHERE workspace=? AND actor=?")?;
    let cards = cards.query_map(params![ctx.wid, ctx.actor], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
    })?;
    for card in cards {
        let (job, version, state) = card?;
        let current = |item: &Value| {
            item["kind"] == "job" && item["status"] == "waiting" && item["id"] == job && item["version"] == version
        };
        if entries.iter().any(current)
            && let Some(list) = states[&state].as_array_mut()
        {
            list.push(job.into());
        }
    }
    Ok(states)
}

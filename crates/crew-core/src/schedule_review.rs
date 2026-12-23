//! Unanswered scheduled approvals expire or give way to the same fresh request.
//!
//! Question answers, edited proposals and running work never get displaced. The
//! replacement is linked only once the newer run also reaches review. A failed or
//! different proposal leaves the older decision intact.

use std::sync::Arc;

use rusqlite::Connection;

use crate::jobs::finish;
use crate::{Config, Ctx, Entry, Module, Result, now, valid};

const WEEK: i64 = 7 * 24 * 60 * 60 * 1000;

/// Expires requests before schedules start new runs, so it is registered ahead of them.
pub static MODULE: Module = Module { name: "schedule_review", tick: Some(expire), ..Module::NONE };

pub fn check_deadline(job: &Entry) -> Result<()> {
    valid(!job.has("askUntil") || now() < job.int("askUntil"), "This request expired. Open a recent run instead.")
}

/// Whether a new run of schedule `item` may replace this unanswered one.
pub fn eligible(previous: &Entry, item: &Entry) -> bool {
    let trigger = previous.text("trigger");
    previous.text("wait") == "approval"
        && previous.text("status") == "waiting"
        && previous.text("schedule") == item.id
        && previous.owner == item.owner
        && !previous.has("edited")
        && (trigger.is_empty() || trigger == "Scheduled")
        && !previous.has("answer")
        && !previous.has("retryOf")
        && previous.text("prompt") == item.text("prompt")
        && previous.text("agent") == item.text("agent")
}

/// Called when a scheduled run reaches review.
pub fn requested(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    job.set("askUntil", now() + WEEK);
    // Close only identical, untouched requests for this schedule. Another
    // operator can edit or approve while a fresh occurrence is being prepared.
    if !job.has("previousAsk") {
        return Ok(());
    }
    const SAME: [&str; 11] = [
        "schedule",
        "room",
        "agent",
        "thread",
        "prompt",
        "proposal",
        "configVersion",
        "senderVersion",
        "citations",
        "skillRevision",
        "answer",
    ];
    let mut older = ctx.own(job.text("previousAsk"), "job")?;
    if older.text("status") != "waiting"
        || older.text("wait") != "approval"
        || older.has("edited")
        || SAME.iter().any(|key| older.get(key) != job.get(key))
    {
        return Ok(());
    }
    older.set("decision", "superseded").set("replacedBy", job.id.as_str());
    job.set("supersedes", older.id.as_str());
    finish(ctx, &mut older, "cancelled", "A more recent run asks for the same thing. Review that run instead.")
}

pub fn expire(db: &Connection, config: &Arc<Config>, when: i64) -> Result<()> {
    let rows = db
        .prepare_cached(
            "SELECT e.id,e.workspace,e.owner FROM entries e JOIN members m \
             ON m.workspace=e.workspace AND m.address=e.owner \
             WHERE kind='job' AND json_extract(data,'$.status')='waiting' \
             AND json_extract(data,'$.askUntil')<=? LIMIT 100",
        )?
        .query_map([when], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, workspace, owner) in rows {
        let ctx = Ctx::new(db, &workspace, &owner, config)?;
        if let Some(mut job) = ctx.load(&id)?
            && ctx.visible(&job)?
        {
            job.set("decision", "expired");
            let nothing = if job.has("acted") { "" } else { " Nothing was saved." };
            let why = match job.has("leadCard") {
                true => "This proposal expired after 30 days without an answer. Nothing was changed.".to_string(),
                false => format!("The scheduled request expired after 7 days.{nothing}"),
            };
            finish(&ctx, &mut job, "cancelled", &why)?;
        }
    }
    Ok(())
}

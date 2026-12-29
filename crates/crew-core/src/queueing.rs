//! Admission to the local run queue. A transaction reserves slots in submission order.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rusqlite::Connection;
use serde_json::Value;

use crate::company_limits::{self, Limits};
use crate::{Config, Ctx, Module, Result, jobs, local_tools, now, workspaces};

/// Running jobs per person across every workspace in the file.
pub const LIMIT: i64 = 3;

pub static MODULE: Module =
    Module { name: "queueing", present: Some(|ctx, items| describe(ctx, items)), ..Module::NONE };

struct Row {
    id: String,
    owner: String,
    workspace: String,
    tenant_id: String,
    /// The room, or the thread outside a room. It answers one request at a time.
    place: String,
    in_room: bool,
    phase: String,
    parent: String,
    host: String,
    ceiling: i64,
    tenant_cap: i64,
}

/// Avoids loading message bodies just to compute readiness. A shared room explicitly set to
/// Local counts against its host, including the cards of a coordinating job. Authority stays
/// with the requester and the room's normal decision checks.
fn entries(db: &Connection, status: &str) -> Result<Vec<Row>> {
    let mut statement = db.prepare_cached(
        "SELECT j.id, j.owner, j.workspace, w.tenant_id, COALESCE(json_extract(j.data,'$.thread'),''), \
         CASE WHEN json_extract(j.data,'$.beside') THEN '' ELSE COALESCE(json_extract(j.data,'$.room'),'') END, \
         COALESCE(json_extract(j.data,'$.phase'),''), \
         COALESCE(json_extract(j.data,'$.parentJob'),json_extract(j.data,'$.planJob'),''), \
         CASE WHEN json_extract(r.data,'$.location')='Local' AND json_extract(r.data,'$.shared') \
         THEN r.owner ELSE j.owner END, COALESCE(json_extract(w.options,'$.parallel'),3), \
         COALESCE(q.max_concurrent_jobs, 8) \
         FROM entries j JOIN members m ON m.workspace=j.workspace AND m.address=j.owner \
         JOIN workspaces w ON w.id=j.workspace \
         LEFT JOIN tenant_quotas q ON q.tenant_id=w.tenant_id \
         LEFT JOIN entries r ON r.id=json_extract(j.data,'$.room') AND r.workspace=j.workspace AND r.kind='room' \
         WHERE j.kind='job' AND json_extract(j.data,'$.status')=? ORDER BY j.created,j.rowid",
    )?;
    let rows = statement.query_map([status], |r| {
        let (thread, room): (String, String) = (r.get(4)?, r.get(5)?);
        Ok(Row {
            id: r.get(0)?,
            owner: r.get(1)?,
            workspace: r.get(2)?,
            tenant_id: r.get(3)?,
            in_room: !room.is_empty(),
            place: if room.is_empty() { thread } else { room },
            phase: r.get(6)?,
            parent: r.get(7)?,
            host: r.get(8)?,
            ceiling: r.get(9)?,
            tenant_cap: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Default)]
struct Slots {
    conversations: HashMap<String, String>,
    coordinators: HashSet<String>,
    people: HashMap<String, i64>,
    local: HashMap<(String, String), i64>,
    tenants: HashMap<String, i64>,
    all: i64,
}

impl Slots {
    fn new(db: &Connection) -> Result<Self> {
        let mut slots = Self::default();
        for row in entries(db, "running")? {
            slots.reserve(&row);
        }
        Ok(slots)
    }

    fn reserve(&mut self, row: &Row) {
        // A parent keeps its room while waiting for its cards. The child work
        // and review turns consume the slots, not the idle coordinator.
        let holder = if row.parent.is_empty() { &row.id } else { &row.parent };
        // A plan may wait days for a person, so only its tasks hold the room.
        if row.phase != "team" && row.phase != "every" {
            self.conversations.insert(row.place.clone(), holder.clone());
        }
        if matches!(row.phase.as_str(), "coordinate" | "team" | "every") {
            self.coordinators.insert(row.id.clone());
        } else {
            self.all += 1;
            *self.people.entry(row.host.clone()).or_default() += 1;
            *self.local.entry((row.host.clone(), row.workspace.clone())).or_default() += 1;
            *self.tenants.entry(row.tenant_id.clone()).or_default() += 1;
        }
    }

    /// Why a queued job may not start yet, or an empty string.
    fn reason(&self, row: &Row, company: &Limits) -> &'static str {
        if !row.parent.is_empty() && !self.coordinators.contains(&row.parent) {
            return "stopped";
        }
        if self.conversations.get(&row.place).is_some_and(|holder| *holder != row.parent) {
            return if row.in_room { "room" } else { "chat" };
        }
        let here = (row.host.clone(), row.workspace.clone());
        // Respect both per-person/workspace local ceilings and tenant-wide concurrent job quotas.
        let mine = if company.person_at_once > 0 { LIMIT.min(company.person_at_once) } else { LIMIT };
        if self.people.get(&row.host).is_some_and(|n| *n >= mine)
            || self.local.get(&here).copied().unwrap_or(0) >= row.ceiling
            || self.tenants.get(&row.tenant_id).copied().unwrap_or(0) >= row.tenant_cap
        {
            return "capacity";
        }
        if company.all_at_once > 0 && self.all >= company.all_at_once {
            return "server";
        }
        ""
    }
}

/// Advance queued jobs once, after processing all current completions.
pub fn start(db: &Connection, config: &Arc<Config>, candidates: &HashSet<String>) -> Result<()> {
    let mut slots = Slots::new(db)?;
    let company = company_limits::read(db, config)?;
    for row in entries(db, "queued")?.iter().filter(|row| candidates.contains(&row.id)) {
        let reason = slots.reason(row, &company);
        // With the agents stopped, nothing waits for its turn.
        if !reason.is_empty() && reason != "stopped" && !company.stopped {
            continue;
        }
        let ctx = Ctx::new(db, &row.workspace, &row.owner, config)?;
        let Some(mut job) = ctx.load(&row.id)? else { continue };
        if !ctx.visible(&job)? {
            continue;
        }
        if !workspaces::at_work(db, &row.workspace, &row.owner)? {
            jobs::finish(&ctx, &mut job, "failed", workspaces::GONE)?;
            continue;
        }
        if let Some(why) = company_limits::refusal(db, &company, &row.owner, !job.has("started"))? {
            jobs::finish(&ctx, &mut job, "failed", &why)?;
            continue;
        }
        if reason == "stopped" {
            jobs::finish(&ctx, &mut job, "failed", "The room stopped working on this card.")?;
            continue;
        }
        slots.reserve(row);
        if !job.has("started") {
            company_limits::started(db, config, &row.owner)?;
        }
        let started = if job.has("started") { job.int("started") } else { now() };
        job.set("status", "running").set("started", started);
        let label = match job.text("phase") {
            "browser" => "Resuming public reading",
            "every" => "Starting",
            _ if local_tools::is_call(&job) => "Preparing local read",
            "plan" => "Thinking",
            _ => "Checking before saving",
        };
        jobs::step(&mut job, label, "");
        ctx.save(&mut job)?;
    }
    Ok(())
}

/// Expose only a cause for the caller's delay, never another chat's metadata.
fn describe(ctx: &Ctx, items: &mut [Value]) -> Result<()> {
    let mine = |item: &Value| {
        item["kind"] == "job"
            && item["status"] == "queued"
            && item["owner"] == ctx.actor.as_str()
            && item["parentJob"].as_str().unwrap_or("").is_empty()
    };
    if !items.iter().any(mine) {
        return Ok(());
    }
    let slots = Slots::new(ctx.db)?;
    let company = company_limits::read(ctx.db, ctx.config)?;
    let reasons: HashMap<String, &str> = entries(ctx.db, "queued")?
        .into_iter()
        .map(|row| {
            let reason = slots.reason(&row, &company);
            let elsewhere = reason == "capacity" && row.host != ctx.actor;
            (row.id, if elsewhere { "room" } else { reason })
        })
        .collect();
    for item in items.iter_mut().filter(|item| mine(item)) {
        let reason = item["id"].as_str().and_then(|id| reasons.get(id)).copied().unwrap_or("");
        if !reason.is_empty() {
            item["queuedFor"] = reason.into();
        }
    }
    Ok(())
}

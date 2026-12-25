//! Bulk imports of memories pasted from another AI assistant.
//!
//! Pending lines live in `import_chunks` rather than workspace snapshots and advance
//! incrementally on worker ticks so large imports survive restarts and can be paused, resumed,
//! or cancelled at any point.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::catalog::AREAS;
use crate::extract::TEXT_LIMIT;
use crate::fields::{Id, Line, List, Text, parse};
use crate::library::{Audience, Share, check_audience};
use crate::{Action, Config, Ctx, Entry, Module, Result, brain, valid};

const CHUNK_SIZE: usize = 25;
const MAX_MEMORIES: usize = 2000;

pub static MODULE: Module = Module {
    name: "imports",
    actions: &[
        Action { name: "import.begin", run: |ctx, data| begin(ctx, parse(data)?) },
        Action { name: "import.control", run: |ctx, data| control(ctx, parse(data)?) },
    ],
    tick: Some(tick),
    ..Module::NONE
};

fn learnings() -> Line {
    Line::new("Learnings")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Begin {
    memories: List<Text<0, TEXT_LIMIT>, 1, MAX_MEMORIES>,
    #[serde(default = "learnings")]
    area: Line,
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Op {
    Pause,
    Resume,
    Cancel,
    Dismiss,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    id: Id,
    operation: Op,
}

fn begin(ctx: &Ctx, p: Begin) -> Result<Value> {
    let audience = Audience {
        scope: p.scope.name().into(),
        room: p.room.into_string(),
        agent: p.agent.into_string(),
    };
    check_audience(ctx, &audience)?;
    valid(AREAS.contains(&&*p.area), "Choose a Brain area.")?;
    let lines: Vec<String> = p
        .memories
        .0
        .into_iter()
        .map(|t| t.into_string().trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    valid(!lines.is_empty(), "Paste at least one memory.")?;

    let active: i64 = ctx.db.query_row(
        "SELECT count(*) FROM entries WHERE workspace=? AND owner=? AND kind='import' \
         AND json_extract(data,'$.status') IN ('queued','paused')",
        params![ctx.wid, ctx.actor],
        |r| r.get(0),
    )?;
    valid(active < 5, "Finish or cancel an existing import before starting another.")?;

    let mut entry = ctx.create(
        "import",
        json!({
            "status": "queued",
            "area": *p.area,
            "targetScope": audience.scope,
            "room": audience.room,
            "agent": audience.agent,
            "total": lines.len(),
            "processed": 0,
            "added": 0,
            "skipped": 0,
            "error": "",
        }),
        "private",
    )?;

    for (seq, chunk) in lines.chunks(CHUNK_SIZE).enumerate() {
        let encoded = serde_json::to_string(chunk).expect("json lines");
        ctx.db.execute(
            "INSERT INTO import_chunks(entry,seq,lines) VALUES(?,?,?)",
            params![entry.id, seq as i64, encoded],
        )?;
    }

    // Process the first chunk immediately so small imports complete in one round-trip.
    process_one_chunk(ctx, &mut entry)?;
    Ok(entry.view())
}

fn control(ctx: &Ctx, p: Control) -> Result<Value> {
    let mut entry = ctx.own(&p.id, "import")?;
    let status = entry.text("status").to_string();
    match p.operation {
        Op::Pause => {
            valid(status == "queued", "Only a queued import can be paused.")?;
            entry.set("status", "paused");
            ctx.save(&mut entry)?;
        }
        Op::Resume => {
            valid(matches!(status.as_str(), "paused" | "failed"), "Only a paused or failed import can resume.")?;
            entry.set("status", "queued").set("error", "");
            ctx.save(&mut entry)?;
            process_one_chunk(ctx, &mut entry)?;
        }
        Op::Cancel => {
            valid(matches!(status.as_str(), "queued" | "paused" | "failed"), "This import has already finished.")?;
            cancel_import(ctx, &mut entry)?;
        }
        Op::Dismiss => {
            valid(matches!(status.as_str(), "completed" | "cancelled"), "Cancel the import before dismissing it.")?;
            ctx.delete(&entry)?;
            return Ok(json!({}));
        }
    }
    Ok(entry.view())
}

/// Cancels an active import and removes its pending chunks.
pub fn cancel_import(ctx: &Ctx, import: &mut Entry) -> Result<()> {
    ctx.db.execute("DELETE FROM import_chunks WHERE entry=?", [&import.id])?;
    import.set("status", "cancelled").set("error", "");
    ctx.save(import)
}

fn process_one_chunk(ctx: &Ctx, entry: &mut Entry) -> Result<bool> {
    if entry.text("status") != "queued" {
        return Ok(false);
    }
    let next: Option<(i64, String)> = ctx
        .db
        .query_row(
            "SELECT seq,lines FROM import_chunks WHERE entry=? ORDER BY seq LIMIT 1",
            [&entry.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((seq, raw)) = next else {
        entry.set("status", "completed").set("error", "");
        ctx.save(entry)?;
        return Ok(false);
    };
    let lines: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    let audience = Audience {
        scope: entry.text("targetScope").into(),
        room: entry.text("room").into(),
        agent: entry.text("agent").into(),
    };
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    match brain::import(ctx, &audience, entry.text("area"), &refs) {
        Ok((made, skipped)) => {
            ctx.db.execute("DELETE FROM import_chunks WHERE entry=? AND seq=?", params![entry.id, seq])?;
            let processed = entry.get("processed").as_i64().unwrap_or(0) + lines.len() as i64;
            let added = entry.get("added").as_i64().unwrap_or(0) + made.len() as i64;
            let total_skipped = entry.get("skipped").as_i64().unwrap_or(0) + skipped as i64;
            entry.set("processed", processed).set("added", added).set("skipped", total_skipped);
            let remaining: i64 = ctx.db.query_row("SELECT count(*) FROM import_chunks WHERE entry=?", [&entry.id], |r| r.get(0))?;
            if remaining == 0 {
                entry.set("status", "completed").set("error", "");
            }
            ctx.save(entry)?;
            Ok(true)
        }
        Err(error) => {
            entry.set("status", "failed").set("error", error.message);
            ctx.save(entry)?;
            Ok(false)
        }
    }
}

fn tick(db: &Connection, config: &std::sync::Arc<Config>, _now: i64) -> Result<()> {
    // Cancel any orphaned queued imports whose owner is no longer a workspace member (prevents cross-tenant starvation).
    let orphan: Option<String> = db
        .query_row(
            "SELECT e.id FROM entries e \
             WHERE e.kind='import' AND json_extract(e.data,'$.status')='queued' \
               AND NOT EXISTS (SELECT 1 FROM members m WHERE m.workspace=e.workspace AND m.address=e.owner) \
             ORDER BY e.created, e.rowid LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(orphan_id) = orphan {
        db.execute("DELETE FROM import_chunks WHERE entry=?", [&orphan_id])?;
        db.execute(
            "UPDATE entries SET data=json_set(data,'$.status','cancelled'), version=version+1 WHERE id=?",
            [&orphan_id],
        )?;
    }

    let next: Option<(String, String, String)> = db
        .query_row(
            "SELECT e.id, e.workspace, e.owner FROM entries e \
             JOIN members m ON m.workspace=e.workspace AND m.address=e.owner \
             WHERE e.kind='import' AND json_extract(e.data,'$.status')='queued' \
             ORDER BY e.created, e.rowid LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((id, workspace, owner)) = next else {
        return Ok(());
    };
    let ctx = Ctx::new(db, &workspace, &owner, config)?;
    if let Some(mut entry) = ctx.load(&id)? {
        let _ = process_one_chunk(&ctx, &mut entry)?;
    }
    Ok(())
}

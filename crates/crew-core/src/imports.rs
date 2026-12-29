//! Resumable imports of text a person supplied. Everything waits for review.

use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::catalog::AREAS;
use crate::error::{Result, valid};
use crate::extract::TEXT_LIMIT;
use crate::fields::{Id, Line, List, parse};
use crate::brain::Known;
use crate::library::{Audience, Share, check_audience};
use crate::{Action, Config, Ctx, Entry, Module, brain};

/// Memories handled in one transaction.
const CHUNK: usize = 100;
/// Chunks handled on one tick, each in a transaction of its own.
pub(crate) const PER_TICK: usize = 5;

fn learnings() -> Line {
    Line::new("Learnings")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Paste {
    #[serde(default)]
    scope: Share,
    #[serde(default)]
    room: Line,
    #[serde(default)]
    agent: Line,
    #[serde(default = "learnings")]
    area: Line,
    memories: List<Line, 1, 50000>,
}

fn enqueue(ctx: &Ctx, p: Paste) -> Result<Entry> {
    let audience =
        Audience { scope: p.scope.name().into(), room: p.room.into_string(), agent: p.agent.into_string() };
    check_audience(ctx, &audience)?;
    valid(AREAS.contains(&&*p.area), "Choose a knowledge area.")?;
    let memories: Vec<&str> = p.memories.0.iter().map(|text| &**text).collect();
    let sized = memories.iter().all(|text| text.chars().count() <= TEXT_LIMIT);
    valid(
        memories.iter().any(|text| !text.is_empty()) && sized,
        "Use at least one memory and no more than 250,000 characters per memory.",
    )?;
    let destination =
        json!({"scope": audience.scope, "room": audience.room, "agent": audience.agent, "area": &*p.area});
    let data = json!({"destination": destination, "total": memories.len(), "processed": 0, "added": 0,
        "skipped": 0, "status": "queued", "error": ""});
    let item = ctx.create("import", data, "private")?;
    let mut insert = ctx.db.prepare_cached("INSERT INTO import_chunks VALUES(?,?,?)")?;
    for (seq, chunk) in memories.chunks(CHUNK).enumerate() {
        insert.execute(params![item.id, (seq * CHUNK) as i64, serde_json::to_string(chunk)?])?;
    }
    Ok(item)
}

fn destination(item: &Entry) -> (Audience, String) {
    let field = |key: &str| item.get("destination")[key].as_str().unwrap_or("").to_string();
    (Audience { scope: field("scope"), room: field("room"), agent: field("agent") }, field("area"))
}

/// Ends an import and forgets the lines it had not added.
pub fn cancel(ctx: &Ctx, import: &mut Entry) -> Result<()> {
    ctx.db.execute("DELETE FROM import_chunks WHERE entry=?", [&import.id])?;
    import.set("status", "cancelled").set("error", "");
    ctx.save(import)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Pause,
    Resume,
    Cancel,
    Dismiss,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    id: Id,
    operation: Operation,
}

fn control(ctx: &Ctx, p: Control) -> Result<Value> {
    let mut item = ctx.own(&p.id, "import")?;
    let status = item.text("status");
    if p.operation == Operation::Dismiss {
        valid(matches!(status, "completed" | "cancelled"), "Stop the import first.")?;
        ctx.delete(&item)?;
        return Ok(Value::Null);
    }
    valid(matches!(status, "queued" | "paused" | "failed"), "This import has ended.")?;
    if p.operation == Operation::Cancel {
        cancel(ctx, &mut item)?;
    } else {
        if p.operation == Operation::Pause {
            item.set("status", "paused");
        } else {
            check_audience(ctx, &destination(&item).0)?;
            item.set("status", "queued").set("error", "");
        }
        ctx.save(&mut item)?;
    }
    Ok(item.view())
}

/// Adds one chunk and drops it. Returns how many lines were added and skipped.
fn batch(ctx: &Ctx, known: &mut Known, item: &Entry, seq: i64, lines: &str) -> Result<(usize, usize, usize)> {
    let lines: Vec<String> = serde_json::from_str(lines)?;
    let (audience, area) = destination(item);
    let memories: Vec<&str> = lines.iter().map(String::as_str).collect();
    let (created, skipped) = brain::import(ctx, known, &audience, &area, &memories)?;
    ctx.db.execute("DELETE FROM import_chunks WHERE entry=? AND seq=?", params![item.id, seq])?;
    Ok((created.len(), skipped, lines.len()))
}

/// Moves the oldest queued import one chunk on. Returns whether there was one.
pub fn step(db: &Connection, config: &Arc<Config>) -> Result<bool> {
    advance(db, config, &mut Known::default())
}

/// [`step`] for a caller that keeps what it read for the next chunk.
pub fn advance(db: &Connection, config: &Arc<Config>, known: &mut Known) -> Result<bool> {
    let row = db
        .prepare_cached(
            "SELECT e.id,e.workspace,e.owner FROM entries e INNER JOIN members m ON m.workspace=e.workspace AND \
             m.address=e.owner WHERE e.kind='import' AND json_extract(e.data,'$.status')='queued' \
             ORDER BY e.updated,e.rowid LIMIT 1",
        )?
        .query_row([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
        .optional()?;
    let Some((id, workspace, owner)) = row else { return Ok(false) };
    let ctx = Ctx::new(db, &workspace, &owner, config)?;
    let mut item = ctx.own(&id, "import")?;
    let chunk = db
        .prepare_cached("SELECT seq,lines FROM import_chunks WHERE entry=? ORDER BY seq LIMIT 1")?
        .query_row([&id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .optional()?;
    let Some((seq, lines)) = chunk else {
        item.set("status", "completed");
        ctx.save(&mut item)?;
        return Ok(true);
    };
    db.execute_batch("SAVEPOINT import_batch")?;
    known.of_run(&id);
    match batch(&ctx, known, &item, seq, &lines) {
        Ok((added, skipped, lines)) => {
            let processed = item.int("processed") + lines as i64;
            let (added, skipped) = (item.int("added") + added as i64, item.int("skipped") + skipped as i64);
            item.set("added", added).set("skipped", skipped).set("processed", processed);
            if processed == item.int("total") {
                item.set("status", "completed");
            }
        }
        Err(error) => {
            db.execute_batch("ROLLBACK TO import_batch")?;
            if error.status == 500 {
                db.execute_batch("RELEASE import_batch")?;
                return Err(error);
            }
            item.set("status", "failed").set("error", error.message);
        }
    }
    db.execute_batch("RELEASE import_batch")?;
    ctx.save(&mut item)?;
    Ok(true)
}

pub static MODULE: Module = Module {
    name: "imports",
    actions: &[
        Action { name: "import.begin", run: |c, v| Ok(enqueue(c, parse(v)?)?.view()) },
        Action { name: "import.control", run: |c, v| control(c, parse(v)?) },
    ],
    ..Module::NONE
};

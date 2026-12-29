//! Which scheduled times were skipped, and why. A gap can span many restarts, and unrelated causes stay separate.

use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

use crate::{Ctx, Entry, Result, allow, require};

const COLUMNS: &str = "id,schedule,preceding,reason,first,last,count";

fn gap(row: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, i64>("id")?, "schedule": row.get::<_, String>("schedule")?,
        "preceding": row.get::<_, String>("preceding")?, "reason": row.get::<_, String>("reason")?,
        "first": row.get::<_, i64>("first")?, "last": row.get::<_, i64>("last")?,
        "count": row.get::<_, i64>("count")?,
    }))
}

fn gaps(ctx: &Ctx, schedule: &str, order: &str) -> Result<Vec<Value>> {
    let sql = format!("SELECT {COLUMNS} FROM schedule_gaps WHERE schedule=? ORDER BY {order}");
    Ok(ctx.db.prepare_cached(&sql)?.query_map([schedule], gap)?.collect::<rusqlite::Result<_>>()?)
}

/// Records skipped times. The caller saves the schedule.
pub fn skipped(ctx: &Ctx, item: &mut Entry, cause: &str, times: &[i64]) -> Result<()> {
    let (Some(first), Some(last)) = (times.first(), times.last()) else { return Ok(()) };
    let count = times.len() as i64;
    let recent = gaps(ctx, &item.id, "id DESC LIMIT 1")?.pop();
    // A job between two gaps breaks the group even when the same reason recurs.
    let same = recent.filter(|gap| gap["reason"] == cause && gap["preceding"] == item.text("last"));
    let id = match same.and_then(|gap| gap["id"].as_i64()) {
        Some(id) => {
            ctx.db.execute("UPDATE schedule_gaps SET last=?, count=count+? WHERE id=?", params![last, count, id])?;
            id
        }
        None => {
            ctx.db.execute(
                "INSERT INTO schedule_gaps(schedule,preceding,reason,first,last,count) VALUES(?,?,?,?,?,?)",
                params![item.id, item.text("last"), cause, first, last, count],
            )?;
            ctx.db.last_insert_rowid()
        }
    };
    let mut add = ctx.db.prepare_cached("INSERT INTO skipped_times VALUES(?,?)")?;
    for time in times {
        add.execute(params![id, time])?;
    }
    let total = item.int("skipped") + count;
    item.set("reason", cause).set("skipped", total);
    Ok(())
}

pub fn recent(ctx: &Ctx, schedule: &str) -> Result<Vec<Value>> {
    gaps(ctx, schedule, "id DESC LIMIT 30")
}

/// Up to 100 skipped times of one gap, latest first. `before` in the answer continues the list.
pub fn page(ctx: &Ctx, schedule: &str, id: i64, before: i64) -> Result<Value> {
    let item = ctx.get(schedule, "schedule")?;
    allow(item.owner == ctx.actor || item.scope == "room")?;
    let sql = format!("SELECT {COLUMNS} FROM schedule_gaps WHERE id=? AND schedule=?");
    let gap = ctx.db.prepare_cached(&sql)?.query_row(params![id, schedule], gap).optional()?;
    require(gap.is_some(), 404, "This group isn’t available.")?;
    let last = gap.and_then(|gap| gap["last"].as_i64()).unwrap_or(0);
    let before = if before == 0 { last.saturating_add(1) } else { before };
    let mut times = ctx
        .db
        .prepare_cached("SELECT instant FROM skipped_times WHERE gap=? AND instant<? ORDER BY instant DESC LIMIT 101")?
        .query_map(params![id, before], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = times.len() > 100;
    times.truncate(100);
    Ok(json!({"before": if more { times.last().copied().unwrap_or(0) } else { 0 }, "times": times}))
}

/// Every skipped time, grouped by cause.
pub fn exported(ctx: &Ctx, schedule: &str) -> Result<Value> {
    let mut groups = gaps(ctx, schedule, "id")?;
    let mut times = ctx.db.prepare_cached("SELECT instant FROM skipped_times WHERE gap=? ORDER BY instant")?;
    for group in &mut groups {
        let found = times.query_map([group["id"].as_i64()], |r| r.get::<_, i64>(0))?;
        group["times"] = found.collect::<rusqlite::Result<Vec<_>>>()?.into();
    }
    Ok(groups.into())
}

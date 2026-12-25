//! Disk usage of the requesting member's visible records, measured on demand.
//!
//! This counts payloads, not SQLite page overhead, logs or other people's records. Membership and
//! room scope apply even to work the requester originally authored.

use std::path::Path;

use rusqlite::params;
use serde_json::{Value, json};

use crate::entry::Entry;
use crate::error::Result;
use crate::headroom;
use crate::store::{Ctx, exists, now};

fn group(kind: &str) -> &'static str {
    match kind {
        "thread" | "job" => "chats",
        "artifact" | "draft" => "library",
        "source" | "knowledge" | "folder" | "import" | "site" => "brain",
        _ => "other",
    }
}

/// Bytes available to this account on the volume holding `folder`.
#[cfg(unix)]
pub fn free_space(folder: &Path) -> Option<u64> {
    let disk = rustix::fs::statvfs(folder).ok()?;
    Some(disk.f_bavail * disk.f_frsize)
}

#[cfg(not(unix))]
pub fn free_space(_: &Path) -> Option<u64> {
    None
}

/// `database` is any path on the volume to report free space for.
pub fn measure(ctx: &Ctx, database: &Path) -> Result<Value> {
    let mut sizes = json!({
        "chats": 0, "library": 0, "brain": 0, "other": 0, "uploads": 0, "revisions": 0, "imports": 0,
    });
    let mut count = 0;
    // Only the room id is needed from each payload to check visibility. SQLite counts an upload
    // without reading it into memory.
    let mut statement = ctx.db.prepare_cached(
        "SELECT e.id,e.scope,e.kind,json_extract(e.data,'$.room'),length(CAST(e.data AS BLOB)),\
         coalesce(length(b.content),0),\
         coalesce((SELECT sum(length(CAST(data AS BLOB))) FROM revisions WHERE entry=e.id),0),\
         coalesce((SELECT sum(length(CAST(lines AS BLOB))) FROM import_chunks WHERE entry=e.id),0) \
         FROM entries e LEFT JOIN binaries b ON b.entry=e.id WHERE e.workspace=? AND e.owner=?",
    )?;
    let mut rows = statement.query(params![ctx.wid, ctx.actor])?;
    while let Some(row) = rows.next()? {
        let mut entry = Entry {
            id: row.get(0)?,
            workspace: ctx.wid.clone(),
            kind: row.get(2)?,
            owner: ctx.actor.clone(),
            scope: row.get(1)?,
            created: 0,
            updated: 0,
            version: 0,
            data: Default::default(),
        };
        entry.set("room", row.get::<_, Option<String>>(3)?);
        if !ctx.visible(&entry)? {
            continue;
        }
        for (name, column) in [(group(&entry.kind), 4), ("uploads", 5), ("revisions", 6), ("imports", 7)] {
            let size = sizes[name].as_i64().unwrap_or(0) + row.get::<_, i64>(column)?;
            sizes[name] = size.into();
        }
        count += 1;
    }
    let total: i64 = sizes.as_object().into_iter().flat_map(|s| s.values()).filter_map(Value::as_i64).sum();
    // On a server only the owner is told how much room the disk has left.
    let owner = "SELECT 1 FROM server_settings s JOIN accounts a ON a.instance=s.value \
                 WHERE s.key='owner' AND a.address=?";
    let sees = ctx.config.desk_person().is_some() || exists(ctx.db, owner, [&ctx.actor])?;
    let free = database.parent().filter(|_| sees).and_then(|data| headroom::free(ctx.config, data));
    Ok(json!({
        "sizes": sizes, "count": count, "total": total, "free": free, "revision": ctx.revision, "measured": now(),
    }))
}

/// What this account's records take up, and what may still be copied before this Mac is nearly full.
pub fn room(ctx: &Ctx, database: &Path) -> Result<Value> {
    let measured = measure(ctx, database)?;
    let free = database.parent().and_then(|data| headroom::free(ctx.config, data));
    let left = free.map(|free| free.saturating_sub(ctx.config.keep_free));
    Ok(json!({"used": measured["total"], "left": left}))
}

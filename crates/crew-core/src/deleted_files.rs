//! A deleted page, draft or file, kept for 30 days: the record, its earlier versions and its bytes
//! in one row of its own, which no list, search, agent, team or public link reads.

use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::entry::Entry;
use crate::error::{Error, Result, require};
use crate::fields::Id;
use crate::store::{Config, Ctx};

pub const MIGRATION: (&str, &str) = (
    "deleted_files",
    "CREATE TABLE deleted_files (id TEXT PRIMARY KEY, workspace TEXT NOT NULL REFERENCES workspaces \
     ON DELETE CASCADE, owner TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, data TEXT NOT NULL, \
     content BLOB, deleted INTEGER NOT NULL);",
);
const KEPT: i64 = 30 * 86_400_000;

/// Moves a file that is about to be deleted here. Its public link ends now.
pub(crate) fn keep(ctx: &Ctx, item: &Entry) -> Result<()> {
    let versions = ctx
        .db
        .prepare_cached("SELECT version,saved,actor,data FROM revisions WHERE entry=?")?
        .query_map([&item.id], |r| {
            Ok(json!([r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?]))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let whole = json!({"id": item.id, "owner": item.owner, "scope": item.scope, "created": item.created,
        "version": item.version, "data": item.data});
    let data = serde_json::to_string(&json!({"item": whole, "versions": versions}))?;
    ctx.db
        .prepare_cached(
            "INSERT OR REPLACE INTO deleted_files SELECT ?1,?2,?3,?4,(SELECT content FROM binaries WHERE entry=?1),?5",
        )?
        .execute(params![item.id, ctx.wid, item.owner, data, crate::now()])?;
    ctx.db.execute("DELETE FROM public_pages WHERE workspace=? AND page=?", params![ctx.wid, item.id])?;
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gone {
    id: Id,
}

fn held(ctx: &Ctx, id: &str) -> Result<Value> {
    let data: Option<String> = ctx
        .db
        .query_row(
            "SELECT data FROM deleted_files WHERE id=? AND workspace=? AND owner=? AND deleted>?",
            params![id, ctx.wid, ctx.actor, crate::now() - KEPT],
            |r| r.get(0),
        )
        .optional()?;
    let gone = || Error::new(404, "This can no longer be restored.");
    Ok(serde_json::from_str(&data.ok_or_else(gone)?)?)
}

pub(crate) fn restore(ctx: &Ctx, p: Gone) -> Result<Entry> {
    let held = held(ctx, &p.id)?;
    let item = &held["item"];
    if item["scope"] == "room" {
        let room = ctx.load(item["data"]["room"].as_str().unwrap_or(""))?;
        let open = room.map_or(Ok(false), |room| ctx.visible(&room))?;
        require(open, 409, "The room it was in is gone, so it cannot be restored.")?;
    }
    crate::brain_keeping::insert(ctx, "artifact", item)?;
    for version in held["versions"].as_array().into_iter().flatten() {
        ctx.db.prepare_cached("INSERT OR IGNORE INTO revisions VALUES(?,?,?,?,?)")?.execute(params![
            &*p.id,
            version[0].as_i64(),
            version[1].as_i64(),
            version[2].as_str(),
            version[3].as_str()
        ])?;
    }
    ctx.db.execute(
        "INSERT OR IGNORE INTO binaries SELECT id,content FROM deleted_files WHERE id=? AND content IS NOT NULL",
        [&*p.id],
    )?;
    ctx.db.execute("DELETE FROM deleted_files WHERE id=?", [&*p.id])?;
    ctx.touch()?;
    ctx.get(&p.id, "artifact")
}

pub(crate) fn purge(ctx: &Ctx, p: Gone) -> Result<()> {
    held(ctx, &p.id)?;
    ctx.db.execute("DELETE FROM deleted_files WHERE id=?", [&*p.id])?;
    ctx.touch()
}

/// The person's own, by name only. The id is another one, so nothing takes it for the file.
pub(crate) fn present(ctx: &Ctx, items: &mut Vec<Value>) -> Result<()> {
    let mut statement = ctx.db.prepare_cached(
        "SELECT id,data,deleted FROM deleted_files WHERE workspace=? AND owner=? AND deleted>? ORDER BY deleted DESC",
    )?;
    let mut rows = statement.query(params![ctx.wid, ctx.actor, crate::now() - KEPT])?;
    while let Some(row) = rows.next()? {
        let (id, data, deleted): (String, String, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let data: Value = serde_json::from_str(&data)?;
        let file = &data["item"]["data"];
        items.push(json!({"kind": "deletedFile", "id": format!("deleted-{id}"), "file": id, "workspace": ctx.wid,
            "owner": ctx.actor, "scope": "private", "name": file["name"], "type": file["type"],
            "deleted": deleted, "until": deleted + KEPT}));
    }
    Ok(())
}

pub(crate) fn tick(db: &Connection, _: &Arc<Config>, at: i64) -> Result<()> {
    db.prepare_cached("DELETE FROM deleted_files WHERE deleted<=?")?.execute([at - KEPT])?;
    Ok(())
}

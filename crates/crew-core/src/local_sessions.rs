//! Lifetime of a trusted loopback server. Never an authentication mechanism.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{Result, stale, valid};
use crate::fields::{List, Text};
use crate::store::{Store, now};

/// This process as other windows see it.
#[derive(Clone, Debug, Serialize)]
pub struct Client {
    pub id: i64,
    pub port: u16,
    /// Changes after an explicit sign-out, so a tab from before it cannot resume.
    pub epoch: i64,
}

pub fn start(db: &Connection, actor: &str, port: u16) -> Result<Client> {
    let epoch = db.query_row(
        "SELECT coalesce(max(id),0) FROM local_sessions WHERE account=? AND port=? AND ended>0",
        params![actor, port],
        |r| r.get(0),
    )?;
    db.execute("INSERT INTO local_sessions(account,port,started) VALUES(?,?,?)", params![actor, port, now()])?;
    Ok(Client { id: db.last_insert_rowid(), port, epoch })
}

/// Records that this server answered, at most once every fifteen seconds.
#[derive(Debug, Default)]
pub struct Contact(Mutex<Option<Instant>>);

impl Contact {
    pub fn touch(&self, store: &Store, actor: &str, client: &Client) -> Result<()> {
        let mut last = self.0.lock().expect("contact");
        if last.is_some_and(|at| at.elapsed() < Duration::from_secs(15)) {
            return Ok(());
        }
        store.write_silent(|db| {
            if client.port != 0 && last.is_none() {
                // A successful request proves this port is bound. A failed attempt to launch
                // another copy must never evict the actual listener.
                db.execute(
                    "DELETE FROM local_sessions WHERE account=? AND port=? AND id<? AND ended=0",
                    params![actor, client.port, client.id],
                )?;
            }
            db.execute("UPDATE local_sessions SET active=? WHERE id=?", params![now(), client.id])?;
            Ok(())
        })?;
        *last = Some(Instant::now());
        Ok(())
    }
}

/// Normal shutdown. A signed-out process keeps its row as the boundary for old tabs.
pub fn stop(store: &Store, client: &Client) -> Result<()> {
    let removed = store.write(|db| {
        db.execute("DELETE FROM local_sessions WHERE id=? AND ended=0", [client.id])?;
        Ok(())
    });
    match removed {
        // This session is already over and has no database access.
        Err(error) if error.ended.is_some() => Ok(()),
        other => other,
    }
}

pub fn listing(db: &Connection, actor: &str, current: i64) -> Result<Vec<Value>> {
    let rows = db
        .prepare_cached(
            "SELECT id,port,started,active FROM local_sessions WHERE account=?1 AND ended=0 \
             AND (active>0 OR id=?2) ORDER BY (id=?2) DESC,active DESC,id DESC",
        )?
        .query_map(params![actor, current], |r| {
            let id: i64 = r.get(0)?;
            Ok(json!({
                "id": id, "port": r.get::<_, i64>(1)?, "started": r.get::<_, i64>(2)?,
                "active": r.get::<_, i64>(3)?, "here": id == current,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Here,
    Other,
    Elsewhere,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct End {
    current: i64,
    mode: Mode,
    #[serde(default)]
    targets: List<i64, 0, 1000>,
    #[serde(default)]
    confirm: Text<0, 320>,
}

pub fn end(db: &Connection, actor: &str, current: i64, request: &End) -> Result<Value> {
    valid(request.current > 0, "Check the required fields and try again.")?;
    if request.current != current {
        return stale();
    }
    let targets = &request.targets.0;
    let mut ids: HashSet<i64> = targets.iter().copied().collect();
    if request.mode == Mode::Here {
        valid(ids.is_empty(), "Sign out of this server separately.")?;
        ids.insert(current);
    } else {
        valid(&*request.confirm == actor, "Type your local account address to confirm.")?;
        let others = !ids.is_empty() && !ids.contains(&current) && ids.len() == targets.len();
        valid(others, "Choose other sessions.")?;
        let peers = listing(db, actor, current)?;
        let peers: HashSet<_> = peers.iter().filter(|p| p["here"] == false).filter_map(|p| p["id"].as_i64()).collect();
        valid(request.mode == Mode::Elsewhere || ids.len() == 1, "Choose one other session.")?;
        let reviewed = if request.mode == Mode::Elsewhere { ids == peers } else { ids.is_subset(&peers) };
        if !reviewed {
            return stale();
        }
    }
    for id in &ids {
        let port: Option<i64> = db
            .query_row(
                "UPDATE local_sessions SET ended=? WHERE account=? AND id=? AND ended=0 RETURNING port",
                params![now(), actor, id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(port) = port else { return stale() };
        db.execute(
            "DELETE FROM local_sessions WHERE account=? AND port=? AND ended>0 AND id<?",
            params![actor, port, id],
        )?;
    }
    Ok(json!({"here": ids.contains(&current), "ended": ids.len()}))
}

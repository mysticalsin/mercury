//! Monthly reporting lines. Historical reads respect both past and current access.

use std::collections::{HashSet, VecDeque};

use chrono::{Datelike, Utc};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::error::Result;
use crate::module::Module;
use crate::store::Ctx;

/// Months since year zero in UTC, so consecutive months differ by one.
pub fn month_index() -> i64 {
    let today = Utc::now();
    i64::from(today.year()) * 12 + i64::from(today.month()) - 1
}

/// Snapshot the chart of every workspace whose people or agents changed in this transaction.
fn record(db: &Connection) -> Result<()> {
    let changed = db
        .prepare_cached("SELECT workspace FROM chart_changes")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    if changed.is_empty() {
        return Ok(());
    }
    db.execute("DELETE FROM chart_changes", [])?;
    let month = month_index();
    for workspace in changed {
        let members = db
            .prepare_cached(
                "SELECT m.address,m.manager,m.role,a.name,json_extract(a.prefs,'$.title') FROM members m \
                 JOIN accounts a ON m.address=a.address WHERE m.workspace=? ORDER BY m.rowid",
            )?
            .query_map([&workspace], |r| {
                Ok(json!({
                    "address": r.get::<_, String>(0)?, "manager": r.get::<_, Option<String>>(1)?,
                    "role": r.get::<_, String>(2)?, "name": r.get::<_, String>(3)?,
                    "title": r.get::<_, Option<String>>(4)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if members.is_empty() {
            continue;
        }
        let agents = db
            .prepare_cached(
                "SELECT id,owner,scope,kind,json_extract(data,'$.name'),json_extract(data,'$.face'),\
                 json_extract(data,'$.title'),json_extract(data,'$.reports') FROM entries WHERE workspace=? \
                 AND kind IN ('agent','outside') AND COALESCE(json_extract(data,'$.archived'),0)=0 ORDER BY rowid",
            )?
            .query_map([&workspace], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?, "owner": r.get::<_, String>(1)?, "scope": r.get::<_, String>(2)?,
                    "kind": r.get::<_, String>(3)?, "name": r.get::<_, Option<String>>(4)?,
                    "face": r.get::<_, Option<String>>(5)?, "title": r.get::<_, Option<String>>(6)?,
                    "reports": r.get::<_, Option<String>>(7)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let chart = json!({"members": members, "agents": agents}).to_string();
        db.execute("INSERT OR REPLACE INTO organization VALUES(?,?,?)", params![workspace, month, chart])?;
        // Keep a carry-forward baseline if the team has not changed in a while.
        db.execute(
            "DELETE FROM organization WHERE workspace=?1 AND month < \
             (SELECT MAX(month) FROM organization WHERE workspace=?1 AND month<=?2)",
            params![workspace, month - 11],
        )?;
        db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [&workspace])?;
    }
    Ok(())
}

/// The past eleven months as this member may see them now.
pub fn history(ctx: &Ctx) -> Result<Value> {
    let current = month_index();
    let mut visible = HashSet::new();
    for kind in ["agent", "outside"] {
        visible.extend(ctx.all(kind)?.into_iter().map(|agent| agent.id));
    }
    let mut changes = ctx
        .db
        .prepare_cached("SELECT month,chart FROM organization WHERE workspace=? ORDER BY month")?
        .query_map([&ctx.wid], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<VecDeque<(i64, String)>>>()?;
    let mut past = vec![];
    let mut chart = Value::Null;
    for month in current - 11..current {
        while let Some((_, saved)) = changes.pop_front_if(|(at, _)| *at <= month) {
            chart = serde_json::from_str(&saved)?;
        }
        let list = |key: &str| chart[key].as_array().cloned().unwrap_or_default();
        if !list("members").iter().any(|m| m["address"] == ctx.actor) {
            continue;
        }
        let allowed = |agent: &Value| {
            agent["id"].as_str().is_some_and(|id| visible.contains(id))
                && (agent["scope"] == "workspace" || agent["owner"] == ctx.actor)
        };
        let agents: Vec<_> = list("agents").into_iter().filter(allowed).collect();
        past.push(json!({"month": month, "members": list("members"), "agents": agents}));
    }
    Ok(json!({"month": current, "past": past}))
}

pub static MODULE: Module = Module { name: "org", before_commit: Some(record), ..Module::EMPTY };

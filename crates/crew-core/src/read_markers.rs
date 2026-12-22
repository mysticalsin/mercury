//! Per-member read markers for replies in main conversations. They only move forward.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::{Result, valid};
use crate::fields::{Edit, List, parse};
use crate::module::{Action, Module};
use crate::settings::{self, Group};
use crate::store::Ctx;

const KEPT: usize = 1000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seen {
    replies: List<Edit, 1, 12>,
}

fn seen(ctx: &Ctx, p: Seen) -> Result<Value> {
    // A stale tab may mark its visible reply, never a newer version of it or another person's
    // thread. Markers merge inside the write transaction.
    let mut read = ctx.prefs.get("read").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut changed = false;
    for reply in p.replies.0 {
        let job = ctx.own(&reply.id, "job")?;
        let thread = ctx.own(job.text("thread"), "thread")?;
        let personal = thread.text("type") == "main" && !thread.has("room") && !job.has("parentJob");
        valid(personal, "Open a personal main conversation.")?;
        if job.version != reply.version.0 {
            continue;
        }
        valid(job.has("ended") || job.text("status") == "waiting", "There is no reply yet.")?;
        if read.get(&thread.id).and_then(Value::as_i64).unwrap_or(0) < job.updated {
            read.insert(thread.id, job.updated.into());
            changed = true;
        }
    }
    if changed {
        let mut marks: Vec<_> = read.into_iter().collect();
        marks.sort_by_key(|(_, at)| at.as_i64());
        let extra = marks.len().saturating_sub(KEPT);
        let read: Map<_, _> = marks.into_iter().skip(extra).collect();
        settings::update(ctx, Group::Member, Map::from_iter([("read".to_string(), read.into())]), None)?;
    }
    Ok(json!({"changed": changed}))
}

pub static MODULE: Module = Module {
    name: "read_markers",
    actions: &[Action { name: "dock.read", run: |ctx, data| seen(ctx, parse(data)?) }],
    ..Module::EMPTY
};

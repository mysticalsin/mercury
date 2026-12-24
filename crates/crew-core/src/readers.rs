//! Who was given a note or a Brain item, written down where the reading happens. And what a run
//! wrote from a note that agents may not read any more, which no agent or key is given again.

use std::collections::HashSet;
use std::rc::Rc;

use serde_json::Value;

use crate::{Ctx, Entry, Error, Result};

/// Writes down that the agent of `job` was given these, once for each run. `kind` is `note` or `item`.
pub(crate) fn seen(ctx: &Ctx, job: &Entry, kind: &str, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let Some(vault) = ctx.config.run_vault(&job.owner) else { return Ok(()) };
    let name = Some(job.text("agentName")).filter(|name| !name.is_empty()).unwrap_or("An agent");
    vault.record_reads(name, "agent", Some(&job.id), kind, ids).map_err(|e| Error::new(500, e))
}

/// The same for records of the Brain as a search returns them.
pub(crate) fn seen_items(ctx: &Ctx, job: &Entry, found: &[Value]) -> Result<()> {
    let ids: Vec<String> = found.iter().filter_map(|hit| hit["id"].as_str().map(String::from)).collect();
    seen(ctx, job, "item", &ids)
}

/// Whether the run `job` had read a note that agents may not read now.
pub(crate) fn from_closed(ctx: &Ctx, job: &str) -> Result<bool> {
    if job.is_empty() {
        return Ok(false);
    }
    let Some(job) = ctx.load(job)? else { return Ok(false) };
    let notes = job.strings("notes");
    if notes.is_empty() {
        return Ok(false);
    }
    // Worked out once for each person in a transaction: it reads their whole folder.
    let known = ctx.closed.borrow().get(&job.owner).cloned();
    let closed = known.unwrap_or_else(|| {
        let closed = Rc::new(ctx.config.run_vault(&job.owner).map_or_else(|| Some(HashSet::new()), |vault| vault.closed_ids()));
        ctx.closed.borrow_mut().insert(job.owner.clone(), closed.clone());
        closed
    });
    Ok(closed.as_ref().as_ref().is_none_or(|closed| notes.iter().any(|id| closed.contains(id))))
}

//! Who was given a note or a Brain item, written down where the reading happens. And what a run
//! wrote from a note that agents may not read now, which no agent or key is given while that is so.

use std::collections::HashSet;
use std::rc::Rc;

use serde_json::Value;

use crate::{Ctx, Entry, Error, Result, public_links};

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

/// Every page, record and file whose words `run` was given: what it read with a tool, what was
/// attached to it, its reference pages, and what the runs it takes over from were given.
pub(crate) fn given(run: &Entry) -> Vec<String> {
    let read = ["evidence", "fileVersions"].iter().filter_map(|key| run.get(key).as_object());
    let mut ids: Vec<String> = read.flat_map(|read| read.keys().cloned()).collect();
    let links = run.items("citations").iter().chain(run.data.get("pageTarget"));
    ids.extend(links.filter_map(|link| link["id"].as_str().map(String::from)));
    ids.extend(run.strings("attachments"));
    ids.extend(run.strings("readFrom"));
    ids
}

/// Notes on `job` that it was given these, so that a lock made later covers them in its words too.
pub(crate) fn was_given(job: &mut Entry, ids: Vec<String>) {
    for id in ids {
        if !job.contains("readFrom", &id) {
            job.push("readFrom", id);
        }
    }
}

/// Whether the words of `item`, a page or a record of the Brain, are kept from agents and keys. That
/// is so when a run that wrote them, or one behind anything that run was given, had read a note that
/// is locked or closed now. Unlocking or opening the note brings them back.
pub(crate) fn kept_back(ctx: &Ctx, item: &Entry) -> Result<bool> {
    behind(ctx, writers(ctx, item)?)
}

/// The same for the words of the run `job` itself, or of another entry an agent is handed.
pub(crate) fn run_kept_back(ctx: &Ctx, job: &str) -> Result<bool> {
    behind(ctx, vec![job.to_string()])
}

fn behind(ctx: &Ctx, mut runs: Vec<String>) -> Result<bool> {
    // Each run and each thing is looked at once, however often a long chat names it.
    let (mut seen, mut looked) = (HashSet::new(), HashSet::new());
    while let Some(id) = runs.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(run) = ctx.load(&id)? else { continue };
        if read_closed(ctx, &run) || ctx.locks.hidden(&run.owner, &run.data).is_some() {
            return Ok(true);
        }
        for id in given(&run) {
            if looked.insert(id.clone())
                && let Some(read) = ctx.load(&id)?
            {
                runs.extend(writers(ctx, &read)?);
            }
        }
    }
    Ok(false)
}

/// The runs whose words `item` holds. A record of the Brain holds its source's too.
fn writers(ctx: &Ctx, item: &Entry) -> Result<Vec<String>> {
    let mut runs = public_links::writers(item);
    if item.has("source") && let Some(source) = ctx.load(item.text("source"))? {
        runs.extend(public_links::writers(&source));
    }
    Ok(runs)
}

/// Whether `job` had read a note that is closed to agents now.
fn read_closed(ctx: &Ctx, job: &Entry) -> bool {
    let notes = job.strings("notes");
    if notes.is_empty() {
        return false;
    }
    // Worked out once for each person in a transaction: it reads their whole folder.
    let known = ctx.closed.borrow().get(&job.owner).cloned();
    let closed = known.unwrap_or_else(|| {
        let closed = Rc::new(ctx.config.run_vault(&job.owner).map_or_else(|| Some(HashSet::new()), |vault| vault.closed_ids()));
        ctx.closed.borrow_mut().insert(job.owner.clone(), closed.clone());
        closed
    });
    closed.as_ref().as_ref().is_none_or(|closed| notes.iter().any(|id| closed.contains(id)))
}

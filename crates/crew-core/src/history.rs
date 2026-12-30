//! A bounded conversation window that carries its input restrictions forward.
//!
//! Refers to immutable completed jobs and never copies their text into branch metadata.
//! History is optional, while a requested handoff must be usable.

use agent_engine::{Message, Role};
use rusqlite::params;
use serde_json::{Map, Value};

use crate::computer;
use crate::entry::clip;
use crate::jobs::proposed;
use crate::{Ctx, Entry, Result, agent_tools, brain, others, public_links, valid};

const MAX_TURNS: i64 = 7;
/// How the result of a run the person stopped says so, see `jobs::stop`.
const STOPPED: &str = "Stopped by you.";
const MAX_REFERENCES: usize = 200;

/// What `from` had read goes with any of its words that `job` is given, so that they are withheld,
/// weighed and refused the same way.
pub fn carry(ctx: &Ctx, job: &mut Entry, from: &Entry) -> Result<()> {
    carry_marks(ctx, job, from)?;
    let mut used = job.get("evidence").as_object().cloned().unwrap_or_default();
    used.extend(from.get("evidence").as_object().cloned().unwrap_or_default());
    if !used.is_empty() {
        job.set("evidence", used);
    }
    Ok(())
}

/// [`carry`] without the sources themselves, for a run that may not be allowed to read them.
pub(crate) fn carry_marks(ctx: &Ctx, job: &mut Entry, from: &Entry) -> Result<()> {
    agent_tools::note_read(job, from.strings("notes"));
    // A search leaves only its citations, which do not travel, so what they were is marked.
    if from.has("readPrivate") || used_private(ctx, from)? {
        job.set("readPrivate", true);
    }
    marks(job, from);
    crate::readers::was_given(job, crate::readers::given(from));
    for site in from.strings("sitesRead") {
        if !job.contains("sitesRead", &site) {
            job.push("sitesRead", site);
        }
    }
    Ok(())
}

/// Whether `job` used an item or a file that is not for everybody.
pub(crate) fn used_private(ctx: &Ctx, job: &Entry) -> Result<bool> {
    for id in references(job).keys() {
        if ctx.load(id)?.is_none_or(|used| used.scope == "private") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The marks for words from outside belong to everything a later run can read, so they go along. Words
/// a stranger may have written also keep it from changing anything without a yes.
pub(crate) fn marks(job: &mut Entry, from: &Entry) {
    if from.has("tainted") {
        crate::command_safety::mark_tainted(job, from.text("taintSource"));
    }
    if from.has("readOutside") {
        job.set("readOutside", true);
    }
    if from.has("outsideWords") {
        public_links::outside_words(job);
    }
}

/// Whether `agent` may be given words of `from`: it must be able to read everything they came from.
pub fn may_receive(ctx: &Ctx, from: &Entry, agent: &Entry, room: Option<&Entry>) -> Result<bool> {
    let used = from.get("evidence").as_object().cloned().unwrap_or_default();
    Ok(agent_tools::notes_open(ctx, from, agent, room) && allowed(ctx, &used, agent, room)?)
}

/// The immediate previous turn, even if it failed or is still running.
pub fn previous(ctx: &Ctx, job: &Entry) -> Result<Option<Entry>> {
    let found = ctx.select(
        "workspace=?1 AND kind='job' AND json_extract(data,'$.thread')=?2 \
         AND json_extract(data,'$.planJob') IS NULL AND json_extract(data,'$.boardRun') IS NULL \
         AND rowid<(SELECT rowid FROM entries WHERE id=?3 AND workspace=?1) ORDER BY rowid DESC LIMIT 1",
        params![ctx.wid, job.text("thread"), job.id],
    )?;
    Ok(found.into_iter().next())
}

/// Completed turns of a thread, oldest first. `before` is a job id or empty.
pub fn recent(ctx: &Ctx, thread: &str, before: &str, cutoff: Option<i64>) -> Result<Vec<Entry>> {
    // rowid orders two actions in the same millisecond. New branches pin exact
    // completed ids. The time cutoff is for earlier databases.
    let mut found = ctx.select(
        "workspace=?1 AND kind='job' AND json_extract(data,'$.thread')=?2 \
         AND json_extract(data,'$.status')='completed' AND json_extract(data,'$.parentJob') IS NULL \
         AND json_extract(data,'$.planJob') IS NULL AND json_extract(data,'$.boardRun') IS NULL \
         AND (?3='' OR rowid<(SELECT rowid FROM entries WHERE workspace=?1 AND id=?3)) \
         AND (?4 IS NULL OR json_extract(data,'$.ended')<=?4) ORDER BY rowid DESC LIMIT ?5",
        params![ctx.wid, thread, before, cutoff, MAX_TURNS],
    )?;
    found.reverse();
    Ok(found)
}

/// The turns of this chat before `job` that the model is told about, oldest first: the completed ones,
/// those the person stopped once they had begun, and those that failed. A retried turn is not repeated.
fn here(ctx: &Ctx, job: &Entry) -> Result<Vec<Entry>> {
    let mut found = ctx.select(
        "workspace=?1 AND kind='job' AND json_extract(data,'$.thread')=?2 \
         AND json_extract(data,'$.parentJob') IS NULL AND json_extract(data,'$.planJob') IS NULL AND json_extract(data,'$.boardRun') IS NULL \
         AND rowid<(SELECT rowid FROM entries WHERE workspace=?1 AND id=?3) \
         AND (json_extract(data,'$.status') IN ('completed','failed') OR (json_extract(data,'$.status')='cancelled' \
         AND json_extract(data,'$.started')>0 AND instr(json_extract(data,'$.result'),?4)>0)) \
         ORDER BY rowid DESC LIMIT ?5",
        params![ctx.wid, job.text("thread"), job.id, STOPPED, MAX_TURNS * 2],
    )?;
    let retried: Vec<String> = found.iter().chain([job]).map(|turn| turn.text("retryOf").to_string()).collect();
    found.retain(|turn| !retried.contains(&turn.id));
    found.reverse();
    Ok(found)
}

/// What the model reads as its own reply in an earlier turn. There always is one, because some
/// providers refuse two messages of the person in a row.
fn reply(turn: &Entry) -> String {
    match turn.text("status") {
        "failed" if turn.has("acted") => "[This reply failed, so the person did not get one. Changes it had already \
            made stay. Do not make them again unless the person asks for that.]"
            .into(),
        "failed" => "[This reply failed, so the person did not get one.]".into(),
        "cancelled" => {
            let kept = turn.text("result").rsplit_once(STOPPED).map_or("", |(kept, _)| kept.trim_end());
            if kept.is_empty() {
                "[The person stopped this reply before any of it was written.]".into()
            } else {
                format!("{}\n\n[The person stopped this reply here.]", clip(kept, 3000))
            }
        }
        _ => clip(turn.text("result"), 3000),
    }
}

/// Versioned dependencies of a finished turn, without exposing excerpts.
fn references(job: &Entry) -> Map<String, Value> {
    let mut refs = job.get("evidence").as_object().cloned().unwrap_or_default();
    refs.extend(job.get("fileVersions").as_object().cloned().unwrap_or_default());
    for link in job.items("citations").iter().chain(job.data.get("pageTarget")) {
        if let Some(id) = link["id"].as_str() {
            refs.insert(id.into(), link["version"].clone());
        }
    }
    refs
}

/// Whether `agent` may still read every referenced item at exactly the version that was used.
pub fn allowed(ctx: &Ctx, refs: &Map<String, Value>, agent: &Entry, room: Option<&Entry>) -> Result<bool> {
    for (key, version) in refs {
        let Some(item) = ctx.load(key)? else { return Ok(false) };
        if !ctx.visible(&item)? || version.as_i64() != Some(item.version) {
            return Ok(false);
        }
        let usable = match item.kind.as_str() {
            "knowledge" => agent.contains("tools", "Brain") && brain::permitted(ctx, &item, &agent.id, room)?,
            "artifact" => {
                agent.contains("tools", "Attachments")
                    && (!item.has("agent") || item.text("agent") == agent.id)
                    && (!item.has("room") || room.is_some_and(|r| r.id == item.text("room")))
                    && (room.is_none() || item.scope != "private")
                    && !crate::readers::kept_back(ctx, &item)?
            }
            _ => false,
        };
        if !usable {
            return Ok(false);
        }
    }
    Ok(true)
}

fn inherit(ctx: &Ctx, job: &mut Entry, prior: &Entry, agent: &Entry, room: Option<&Entry>) -> Result<bool> {
    // Suggestions may contain unreviewed or superseded text even if the
    // ultimate memory was accepted. Retrieve the approved entry via Brain.
    const PRIVATE: [&str; 7] = ["remember", "MCP", "email", "correct", "forget", "revise", "save"];
    const REPORTS: [&str; 5] = ["parentJob", "todo", "inboxReport", "roomRequest", "roomLink"];
    if PRIVATE.contains(&proposed(prior)) || REPORTS.iter().any(|key| prior.has(key)) {
        return Ok(false);
    }
    take_over(ctx, job, prior, agent, room)
}

/// Takes over what `prior` had read, when `agent` may still read all of it.
pub(crate) fn take_over(ctx: &Ctx, job: &mut Entry, prior: &Entry, agent: &Entry, room: Option<&Entry>) -> Result<bool> {
    if ctx.config.moved(prior) || !agent_tools::notes_open(ctx, prior, agent, room) {
        return Ok(false);
    }
    // A reference page or an attached file of it may be from a note that is locked or closed since.
    if crate::readers::run_kept_back(ctx, &prior.id)? {
        return Ok(false);
    }
    let refs = references(prior);
    let mut combined = job.get("evidence").as_object().cloned().unwrap_or_default();
    combined.extend(refs.clone());
    if combined.len() > MAX_REFERENCES || !allowed(ctx, &refs, agent, room)? {
        return Ok(false);
    }
    if !refs.is_empty() {
        job.set("evidence", combined);
    }
    agent_tools::note_read(job, prior.strings("notes"));
    if prior.has("readPrivate") {
        job.set("readPrivate", true);
    }
    marks(job, prior);
    crate::readers::was_given(job, crate::readers::given(prior));
    for site in prior.strings("sitesRead") {
        if !job.contains("sitesRead", &site) {
            job.push("sitesRead", site);
        }
    }
    Ok(true)
}

pub fn handoff(ctx: &Ctx, job: &mut Entry, prior: &Entry, agent: &Entry, room: Option<&Entry>) -> Result<()> {
    valid(
        prior.text("thread") == job.text("thread")
            && prior.text("status") == "completed"
            && !prior.has("pageTarget")
            && inherit(ctx, job, prior, agent, room)?,
        "The result or its sources are unavailable to this agent. Review their access.",
    )?;
    // Another run's result may carry words from elsewhere.
    computer::outside(ctx, job, None)
}

/// Earlier turns this agent may see, recorded in the job's `historyIds` and `evidence`.
pub fn turns(ctx: &Ctx, thread: &Entry, job: &mut Entry, agent: &Entry, room: Option<&Entry>) -> Result<Vec<Message>> {
    if ["parentJob", "planJob", "boardRun", "folderEvent", "delegatedBy", "handoff", "brainDraft"].iter().any(|key| job.has(key)) {
        // A delegate receives just this request and any explicitly chosen result. A Brain draft is
        // written from its numbered sources alone, or what was said in private could end up shared.
        return Ok(vec![]);
    }
    let mut candidates = Vec::new();
    if thread.has("parent") {
        let parent = thread.text("parent");
        if thread.data.contains_key("fork") {
            for key in thread.strings("fork") {
                if let Some(item) = ctx.load(&key)?
                    && ctx.visible(&item)?
                    && item.text("thread") == parent
                    && item.text("status") == "completed"
                {
                    candidates.push(item);
                }
            }
        } else {
            candidates = recent(ctx, parent, "", Some(thread.int("cutoff")))?;
            if thread.has("job") {
                candidates.retain(|item| item.id == thread.text("job"));
            }
        }
    }
    candidates.extend(here(ctx, job)?);
    let start = candidates.len().saturating_sub(MAX_TURNS as usize);
    let mut messages = Vec::new();
    let mut used = Vec::new();
    for item in &candidates[start..] {
        if item.text("agent") != agent.id && item.text("delegatedBy") != agent.id {
            continue;
        }
        // A run of a schedule reads nothing a stranger may have written, unless a message from outside
        // started it: one message must not hold back every run that comes after it.
        if job.has("schedule") && !job.has("outsideWords") && item.has("outsideWords") {
            continue;
        }
        match inherit(ctx, job, item, agent, room) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) if matches!(error.status, 403 | 404) => continue,
            Err(error) => return Err(error),
        }
        // What somebody else wrote is from outside too, and the model is told who wrote it.
        let mut asked = clip(item.text("prompt"), 3000);
        if item.owner != job.owner {
            others::hold(job);
            asked = format!("[Written by {}, not by the person asking now]\n{asked}", others::name(ctx, &item.owner));
        }
        used.push(Value::from(item.id.as_str()));
        messages.push(Message::text(Role::User, asked));
        if item.has("answer") && item.text("status") != "failed" {
            let asked = if item.data.contains_key("asked") { item.text("asked") } else { item.text("question") };
            messages.push(Message::text(Role::Assistant, clip(asked, 500)));
            messages.push(Message::text(Role::User, clip(item.text("answer"), 3000)));
        }
        messages.push(Message::text(Role::Assistant, reply(item)));
    }
    job.set("historyIds", used);
    Ok(messages)
}

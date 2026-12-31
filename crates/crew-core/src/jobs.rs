//! Durable job state machine. Only the worker commits approved side effects.

use regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::actions::{self, Act};
use crate::computer;
use crate::entry::clip;
use crate::extract::filename;
use crate::module::{self, Action, Module, hooks};
use crate::store::vault_id;
use crate::{Ctx, Entry, Error, Result, Store, agent_tools, agents, approval, brain, history, input, now, require, schedule_review};
use crate::model_run;
use crate::room_guests::addressed as guest_of;
use crate::{schedules, skills, team, valid, workspaces};

pub const ACTIVE: [&str; 3] = ["queued", "running", "waiting"];
pub const TERMINAL: [&str; 4] = ["completed", "failed", "cancelled", "denied"];
pub const LOCAL: &str = "Local tools";
pub const UNSUPPORTED: &str = "This version of Mercury cannot continue this run.";

pub static MODULE: Module = Module {
    name: "jobs",
    actions: &[
        Action { name: "job.send", run: |ctx, data| Ok(submit(ctx, input(data)?, Submit::default())?.view()) },
        Action { name: "job.stop", run: stop },
        Action { name: "job.retry", run: retry },
        Action { name: "job.respond", run: respond },
        Action { name: "job.redirect", run: redirect },
    ],
    // The claim is the worker's own token, and a suspended run holds the model's whole conversation.
    present: Some(|ctx, items| {
        let locks = agent_tools::Locks::new(ctx.config);
        for item in items.iter_mut().filter(|i| i["kind"] == "job") {
            if let Some(job) = item.as_object_mut() {
                job.shift_remove("claim");
                job.shift_remove("run");
                // The words of a reply that is still being written are its owner's alone.
                if job.get("owner").and_then(Value::as_str) != Some(ctx.actor.as_str()) {
                    job.shift_remove("partial");
                }
                let owner = job.get("owner").and_then(Value::as_str).unwrap_or("").to_string();
                locks.withhold(&owner, job);
            }
        }
        Ok(())
    }),
    needs: Some(needs),
    ..Module::NONE
};

pub fn is_active(job: &Entry) -> bool {
    ACTIVE.contains(&job.text("status"))
}

/// The tool named by the job's proposal, or an empty string.
pub fn proposed(job: &Entry) -> &str {
    job.get("proposal")["tool"].as_str().unwrap_or("")
}

pub fn step(job: &mut Entry, text: &str, tool: &str) {
    job.push("steps", json!({"at": now(), "text": text, "tool": tool}));
}

/// Save the job as waiting for a `question`, an `approval` or a feature's own kind of answer.
pub fn waiting(ctx: &Ctx, job: &mut Entry, kind: &str, title: &str) -> Result<()> {
    if kind == "approval" && job.has("schedule") {
        schedule_review::requested(ctx, job)?;
    }
    ctx.config.partial.lock().expect("partial").remove(&job.id);
    job.remove("partial");
    job.set("status", "waiting").set("wait", kind).set("question", title);
    step(job, if kind == "question" { "Waiting for an answer" } else { "Waiting for approval" }, "");
    ctx.save(job)
}

const CHANGED: &str = "Changes this run already made stay. A retry starts over and may repeat them.";

/// Runs that were under way in a restored backup must not go on by themselves, and nothing that was
/// allowed or running back then still counts.
pub(crate) fn stop_restored(store: &Store) -> Result<()> {
    const WHY: &str = "Stopped because the workspace was restored from a backup. Retry it if you still need it.";
    store.write(|db| {
        // A note may have been locked since the backup, and the backup does not know.
        let unchecked = "UPDATE entries SET data=json_set(data,'$.unchecked',json('true')) \
                         WHERE kind='job' AND json_array_length(data,'$.notes')>0";
        db.execute(unchecked, [])?;
        computer::forget_restored(db)?;
        crate::public_links::stop_restored(db)?;
        let sql = "SELECT e.id,e.owner,e.workspace FROM entries e \
                   JOIN members m ON m.workspace=e.workspace AND m.address=e.owner WHERE e.kind='job'";
        let rows = db
            .prepare(sql)?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, owner, workspace) in rows {
            let ctx = Ctx::new(db, &workspace, &owner, &store.config)?;
            if let Some(mut job) = ctx.load(&id)?.filter(is_active) {
                finish(&ctx, &mut job, "failed", WHY)?;
            }
        }
        Ok(())
    })
}

pub fn finish(ctx: &Ctx, job: &mut Entry, status: &str, text: &str) -> Result<()> {
    require(TERMINAL.contains(&status) && is_active(job), 500, "This run has already ended.")?;
    if status != "completed" {
        for failed in hooks(job).iter().filter_map(|h| h.failed) {
            failed(ctx, job)?;
        }
    }
    // A run can fail after it already changed something, and a retry starts from the beginning.
    let changed = status != "completed" && job.has("acted");
    let why = text;
    let text = if changed { format!("{text} {CHANGED}") } else { text.into() };
    // What the model had written stays, followed by why it stops there. A reply that a feature
    // reads itself is not for a person.
    let written = ctx.config.partial.lock().expect("partial").remove(&job.id);
    let written = written.map_or_else(|| job.text("partial").to_string(), |(said, _)| said);
    job.remove("partial");
    let mut shown = status != "completed" && !written.trim().is_empty() && hooks(job).iter().all(|h| h.reply.is_none());
    // They may quote a note that is locked or gone, so then they are dropped.
    if shown {
        let locked = job.get("locked") == true || agent_tools::Locks::new(ctx.config).hidden(&job.owner, &job.data).is_some();
        shown = !locked && !why.contains(agent_tools::GONE);
    }
    let text = if shown { format!("{}\n\n{text}", clip(written.trim_end(), 100_000)) } else { text };
    if status == "cancelled" && shown {
        job.set("stopped", true);
    }
    // The result becomes part of what the agent reads next. Unless the model wrote it here, on the
    // person's own words, it may carry words from elsewhere. What the model read along the way has
    // already ended what was allowed.
    let elsewhere = ["browser", "toolCall", "folderEvent", "handoff", "delegatedBy", "parentJob", "schedule",
        "planJob", "boardRun"];
    if !job.has("modelled") || elsewhere.iter().any(|key| job.has(key)) {
        computer::outside(ctx, job, None)?;
    }
    approval::left_undone(job, status);
    job.set("status", status).set("result", text).set("ended", now()).set("wait", "").set("phase", "done");
    if status == "failed" {
        let model = job.text("model").to_string();
        let mode = job.text("permission").to_string();
        let loc = job.text("location").to_string();
        job.set("failureDetail", format!("{model} · {mode} · {loc}"));
    }
    job.remove("claim");
    job.remove("run");
    let label = status[..1].to_uppercase() + &status[1..];
    step(job, &label, "");
    ctx.save(job)
}

pub fn interrupt(ctx: &Ctx, job: &mut Entry, why: &str) -> Result<()> {
    if is_active(job) { finish(ctx, job, "cancelled", why) } else { Ok(()) }
}

/// The decision a job asks of one person, as a line for the Needs you brief.
fn needs(ctx: &Ctx, job: &Entry) -> Result<Option<String>> {
    if job.kind != "job" || job.text("status") != "waiting" || job.has("parentJob") || job.text("wait") == "sleep" {
        return Ok(None);
    }
    let who = if job.text("wait") == "room" { job.text("roomApprover") } else { &job.owner };
    // One that a rule gives to somebody else is in their list, not in the owner's.
    if who != ctx.actor || crate::authority::given_away(ctx, job)? {
        return Ok(None);
    }
    let label = match job.text("wait") {
        "draft" => "Email draft",
        "room" => "Room access",
        "approval" => "Approval",
        "question" => "Question",
        "browser" => "Browser",
        _ => "Review",
    };
    Ok(Some(format!("{label} · {}", job.text("agentName"))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub id: String,
    pub version: i64,
}

fn stop(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = input(data)?;
    let mut job = ctx.own(&p.id, "job")?;
    // A stop seen during a phase change must still apply to the same job.
    // Terminal jobs are immutable. Retry always has another identity.
    crate::allow(p.version <= job.version)?;
    crate::mail_send::held(&job)?;
    let mut text = "Stopped by you.".to_string();
    if job.has("claim") {
        for hook in hooks(&job).iter().filter(|h| !h.stopped.is_empty()) {
            text = format!("{text} {}", hook.stopped);
        }
    }
    // A model that runs elsewhere may not have heard yet.
    let elsewhere = !["", LOCAL].contains(&job.text("model")) && !job.text("model").starts_with("Ollama");
    if job.has("claim") && elsewhere && is_active(&job) {
        job.set("maybeRunning", true);
    }
    interrupt(ctx, &mut job, &text)?;
    Ok(job.view())
}

/// A message for an agent.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Send {
    pub thread: String,
    pub prompt: String,
    #[serde(default)]
    pub delegate: String,
    #[serde(default)]
    pub attachments: Vec<String>,
    #[serde(default)]
    pub skill: String,
    #[serde(default)]
    pub handoff: String,
    #[serde(default, rename = "pageVersion")]
    pub page_version: Option<i64>,
}

/// Where a submission came from. All empty for a message typed by a person.
#[derive(Clone, Debug, Default)]
pub struct Submit {
    pub retry: String,
    pub schedule: String,
    pub child_of: String,
    /// Sent on the person's behalf in words they never wrote, so it never becomes a room's goal.
    pub aside: bool,
}

/// What the person typed themselves in the message this run came from, or nothing. Words that a model
/// or a program wrote are never taken as theirs: an address, a time or a wish to run something.
pub(crate) fn typed(job: &Entry) -> &str {
    const WRITTEN: [&str; 5] = ["parentJob", "planJob", "boardRun", "handedBy", "beside"];
    match job.data.get("typed") {
        Some(own) => own.as_str().unwrap_or(""),
        None if WRITTEN.iter().any(|key| job.has(key)) => "",
        None => job.text("prompt"),
    }
}

/// Everyone and everything a job may currently use.
#[derive(Clone, Debug)]
pub struct Scope {
    pub thread: Entry,
    pub room: Option<Entry>,
    pub agent: Entry,
    pub files: Vec<Entry>,
}

const LEVELS: [&str; 3] = ["Read only", "Ask me first", "Just do it"];

/// An unknown setting is the strictest one.
fn level(permission: &str) -> usize {
    LEVELS.iter().position(|level| *level == permission).unwrap_or(0)
}

/// The stricter of two settings.
pub(crate) fn narrower(one: &str, other: &str) -> &'static str {
    LEVELS[level(one).min(level(other))]
}

/// The strictest permission of everyone involved. A room may hold one of its agents lower still.
fn permission(original: &Entry, agent: &Entry, shared: bool, room: Option<&Entry>) -> &'static str {
    let own = |entry: &Entry| {
        let here = room.and_then(|room| room.get("access")[&entry.id].as_str()).map_or(2, level);
        level(entry.text("permission")).min(here)
    };
    let room = room.filter(|r| r.data.contains_key("permission")).map_or(2, |r| level(r.text("permission")));
    LEVELS[own(original).min(own(agent)).min(room).min(if shared { 1 } else { 2 })]
}

fn addressed(text: &str, agent: &Entry) -> bool {
    let name = regex::escape(agent.text("name"));
    Regex::new(&format!(r"(?i)^@{name}(?:[:,\s]|$)")).is_ok_and(|mention| mention.is_match(text))
}

fn participants(ctx: &Ctx, thread: &Entry, send: &Send) -> Result<(Option<Entry>, Entry, Entry)> {
    let room = if thread.has("room") { Some(ctx.get(thread.text("room"), "room")?) } else { None };
    let sender = agents::available(ctx, room.as_ref().map_or(thread.text("target"), |r| r.text("lead")))?;
    let mut target = send.delegate.clone();
    if send.prompt.starts_with('@') && target.is_empty() {
        let mut named = ctx.all("agent")?;
        named.retain(|a| {
            !a.has("archived")
                && room.as_ref().is_none_or(|r| r.contains("agents", &a.id))
                && addressed(&send.prompt, a)
        });
        // A guest of the room is not an agent here: the lead's run carries the message to it.
        let guest = named.is_empty() && room.as_ref().is_some_and(|r| guest_of(r, &send.prompt).is_some());
        if !guest {
            if named.is_empty() {
                let gone = ctx.all("agent")?.into_iter().find(|a| {
                    a.has("archived")
                        && room.as_ref().is_none_or(|r| r.contains("agents", &a.id))
                        && addressed(&send.prompt, a)
                });
                if let Some(gone) = gone {
                    let why = format!("{} is archived. Restore it in Marketplace, then send again.", gone.text("name"));
                    valid(false, &why)?;
                }
            }
            valid(named.len() == 1, "Choose a unique recipient with Delegate.")?;
            target = named.remove(0).id;
        }
    }
    let agent = if target.is_empty() { sender.clone() } else { agents::available(ctx, &target)? };
    if sender.id != agent.id {
        valid(sender.contains("tools", "Delegation"), "Delegation is off for this agent.")?;
    }
    if let Some(room) = &room {
        valid(room.contains("agents", &agent.id), "Mention an agent in this room.")?;
        valid(!room.has("shared") || agent.scope == "workspace", "Private agent.")?;
    }
    Ok((room, sender, agent))
}

/// The attached files, refused unless `agent` may still read every one of them.
pub fn attachments(ctx: &Ctx, job: &Entry, agent: &Entry) -> Result<Vec<Entry>> {
    let mut files = Vec::new();
    for key in job.strings("attachments") {
        let file = ctx.get(&key, "artifact")?;
        valid(agent.contains("tools", "Attachments"), "Attachments are off for this agent.")?;
        let same_room = file.text("room") == job.text("room");
        valid(!file.has("room") || same_room, "That file belongs to another room.")?;
        valid(!job.has("room") || file.scope == "workspace" || same_room, "Add a room copy to share this file.")?;
        valid(!file.has("agent") || file.text("agent") == agent.id, "Choose a file available to the recipient.")?;
        let limit = if file.text("type") == "Images" { 5 } else { 10 } * 1_000_000;
        valid(file.int("size") <= limit, "Chat files are limited to 10 MB or 5 MB for images.")?;
        // A lock on a note goes with what was written from it.
        let kept = crate::readers::kept_back(ctx, &file)?;
        valid(!kept, "A note behind that file is locked or closed, so agents cannot read it.")?;
        if let Some(seen) = job.data.get("fileVersions") {
            valid(
                seen[&key].as_i64() == Some(file.version),
                "An attachment changed. Review the latest file and retry.",
            )?;
        }
        files.push(file);
    }
    Ok(files)
}

fn versions(files: &[Entry]) -> Value {
    Value::Object(files.iter().map(|f| (f.id.clone(), f.version.into())).collect())
}

pub fn submit(ctx: &Ctx, mut send: Send, options: Submit) -> Result<Entry> {
    require(workspaces::at_work(ctx.db, &ctx.wid, &ctx.actor)?, 403, workspaces::GONE)?;
    send.prompt = send.prompt.trim().to_string();
    valid(!send.prompt.is_empty(), "Write a message first.")?;
    valid(send.prompt.chars().count() <= 32_000, "Use up to 32,000 characters in one message.")?;
    valid(send.attachments.len() <= 20, "Attach up to 20 files.")?;
    crate::tenancy::enforce_concurrent_job_quota(ctx.db, &ctx.wid)?;
    crate::tenancy::enforce_daily_token_quota(ctx.db, &ctx.wid)?;
    let mut thread = ctx.get(&send.thread, "thread")?;
    valid(!thread.has("closed"), "Reopen this chat before sending.")?;
    let (mut room, sender, agent) = participants(ctx, &thread, &send)?;
    let shared = room.as_ref().is_some_and(|r| r.has("shared"));
    // A schedule may name its own model, which then wins over the chat's.
    let planned = if options.schedule.is_empty() { None } else { ctx.load(&options.schedule)? };
    let own = planned.as_ref().map(|item| item.text("model")).filter(|model| !model.is_empty());
    let chosen = if thread.has("model") { thread.text("model") } else { agent.text("model") };
    let model = own.unwrap_or(chosen).to_string();
    let effort = if thread.has("effort") { thread.text("effort") } else { agent.text("effort") }.to_string();
    let (skill, pinned) = skills::select(ctx, &agent, &send.prompt, &send.skill, &model, room.is_some())?;
    let mut unique = send.attachments.clone();
    unique.sort();
    unique.dedup();
    valid(unique.len() == send.attachments.len(), "Remove duplicate files.")?;
    let mut prior = None;
    if !send.handoff.is_empty() {
        let job = ctx.get(&send.handoff, "job")?;
        valid(
            job.text("thread") == send.thread && job.text("status") == "completed",
            "Choose a completed result in this chat.",
        )?;
        valid(sender.contains("tools", "Delegation"), "Delegation is off for this agent.")?;
        prior = Some(job);
    }
    let delegated = agent.id != sender.id;
    // One with a seat hands its work back for a look: what it would change waits for a yes.
    let looked = shared || agent.owner != ctx.actor || !agent.text(agents::SEAT).is_empty();
    let ceiling = permission(&sender, &agent, looked, room.as_ref());
    let fields = json!({
        "thread": send.thread, "room": thread.text("room"), "agent": agent.id, "agentName": agent.text("name"),
        "prompt": send.prompt, "skill": skill, "skillRevision": pinned, "attachments": send.attachments,
        "delegatedBy": if delegated { &sender.id } else { "" },
        "model": model, "location": agent.text("location"), "effort": effort,
        "permission": ceiling, "configVersion": agent.version, "senderVersion": sender.version,
        "phase": "plan", "status": "queued", "ack": "On it", "steps": [], "citations": [], "wait": "", "question": "",
        "started": 0, "ended": 0, "answer": "", "result": "", "output": "", "proposal": null, "decision": "",
        "retryOf": options.retry, "handoff": send.handoff, "schedule": options.schedule,
    });
    let mut job = Entry {
        id: String::new(),
        workspace: ctx.wid.clone(),
        kind: "job".into(),
        owner: ctx.actor.clone(),
        scope: thread.scope.clone(),
        created: now(),
        updated: 0,
        version: 0,
        data: Map::new(),
    };
    job.update(fields);
    if agent.owner != ctx.actor {
        job.set("taught", team::taught(&agent));
    }
    // A task of a schedule that a model or a file wrote is not the person's typing either.
    let written = planned.as_ref().is_some_and(|item| item.has("written"));
    if options.aside || !options.child_of.is_empty() || written {
        job.set("typed", "");
    }
    // The run stays with the vault that was open when it was sent, and with its privacy setting.
    if let Some(vault) = ctx.config.run_vault(&ctx.actor) {
        job.set("vault", vault_id(vault.root()));
    }
    if thread.text("type") == "page" {
        let attach = module::all().find_map(|m| m.attach);
        let attach = attach.ok_or_else(|| Error::new(422, "Page chat isn’t available here."))?;
        attach(ctx, &mut job, &thread, &agent, send.page_version)?;
    } else {
        valid(send.page_version.is_none(), "Use the page chat for this request.")?;
    }
    if let Some(prior) = &prior {
        history::handoff(ctx, &mut job, prior, &agent, room.as_ref())?;
    }
    if !options.child_of.is_empty() {
        job.set("parentJob", options.child_of.as_str());
    }
    // Only what a person typed goes to a guest, never words an agent or a plan wrote.
    let typed = !options.aside && options.child_of.is_empty() && options.schedule.is_empty();
    if let Some((id, name)) = room.as_ref().and_then(|room| guest_of(room, &send.prompt)).filter(|_| typed) {
        let owner = room.as_ref().is_some_and(|room| room.owner == ctx.actor);
        require(owner, 403, "Only the room's owner can send to an outside agent.")?;
        valid(send.attachments.is_empty(), "An outside agent gets the message only, not files.")?;
        job.set("guest", id).set("agentName", name);
    }
    let files = attachments(ctx, &job, &agent)?;
    job.set("fileVersions", versions(&files));
    if let Some(room) = &mut room {
        let top = options.child_of.is_empty();
        if !room.has("goal") && top && !options.aside && thread.text("type") == "main" {
            room.set("goal", clip(&send.prompt, 4000));
            ctx.save_with_history(room)?;
        }
        if shared && room.owner != ctx.actor && room.text("location") == "Local" && top {
            job.set("status", "waiting").set("wait", "room").set("roomApprover", room.owner.as_str());
            job.set("question", "Allow this request to run on the room owner’s computer?");
            step(&mut job, "Waiting for the room owner to allow this run", "Room");
        }
    }
    if job.text("status") == "queued" {
        step(&mut job, "Queued", "");
    }
    if delegated {
        step(&mut job, &format!("{} → {}", sender.text("name"), agent.text("name")), "Delegate");
    }
    if thread.has("firstJob") && options.schedule.is_empty() && options.child_of.is_empty() {
        thread.remove("firstJob");
        ctx.save(&mut thread)?;
    }
    // Attached files are words from elsewhere, so what was allowed for this chat ends.
    if !send.attachments.is_empty() {
        computer::outside(ctx, &job, None)?;
    }
    ctx.create("job", Value::Object(job.data), &thread.scope)
}

fn retry(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Target = input(data)?;
    let mut job = ctx.own(&p.id, "job")?;
    valid(!job.has("parentJob"), "Retry the whole workflow from the lead’s receipt.")?;
    valid(!job.has("planJob"), "This was one task of a plan. Ask the lead again.")?;
    valid(!job.has("boardRun"), "This was the work on a card. Send the card back on the board.")?;
    valid(!job.has("opinionOn"), "This was a view on a decision. Ask again from its card.")?;
    valid(!job.has("unconfirmed"), "Check the destination. This attempt cannot be retried.")?;
    valid(matches!(job.text("status"), "denied" | "cancelled" | "failed"), "Only unsuccessful runs can be retried.")?;
    // A retry sends the same words and files again, and another vault has its own privacy setting.
    valid(!ctx.config.moved(&job), model_run::MOVED)?;
    if proposed(&job) == "email" {
        valid(!job.has("replacedBy"), "Open the replacement draft.")?;
        valid(job.text("decision") != "deferred", "Restore this draft before reviewing it.")?;
    }
    if let Some(again) = hooks(&job).iter().find_map(|h| h.retry) {
        return Ok(again(ctx, &job)?.view());
    }
    let mut schedule = None;
    if job.has("schedule") {
        let item = ctx.own(job.text("schedule"), "schedule")?;
        schedules::check_manual(ctx, &item)?;
        schedule = Some(item);
    }
    let send = Send {
        thread: job.text("thread").into(),
        prompt: job.text("prompt").into(),
        delegate: job.text("agent").into(),
        attachments: job.strings("attachments"),
        skill: job.text("skill").into(),
        handoff: job.text("handoff").into(),
        page_version: None,
    };
    // Words a model or somebody else wrote are never sent to an outside agent as the person's own.
    let aside = !job.has("schedule") && typed(&job) != job.text("prompt");
    let from = Submit { retry: p.id, schedule: job.text("schedule").into(), aside, ..Submit::default() };
    let mut attempt = submit(ctx, send, from)?;
    // The same words, so whose they are and what had been read stay with them.
    if let Some(own) = job.data.get("typed") {
        attempt.set("typed", own.clone());
    }
    history::marks(&mut attempt, &job);
    // What was allowed ahead of time has ended for these words, as it had the first time.
    if attempt.has("readOutside") {
        computer::outside(ctx, &attempt, None)?;
    }
    approval::carry(&job, &mut attempt);
    ctx.save(&mut attempt)?;
    if let Some(item) = &mut schedule {
        if job.has("folderEvent") {
            attempt.set("folderEvent", true);
        }
        schedules::mark_job(ctx, item, &mut attempt, now(), "Retry", None)?;
        ctx.save(item)?;
    }
    for carry in hooks(&job).iter().filter_map(|h| h.carry) {
        carry(ctx, &mut job, &mut attempt)?;
        ctx.save(&mut attempt)?;
    }
    Ok(attempt.view())
}

/// An answer to a waiting job.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Respond {
    pub id: String,
    pub version: i64,
    /// `answer`, `approve`, `just_do_it`, `chat`, `always`, `deny`, `edit`, `forget` or `delete-room`.
    pub choice: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub name: String,
}

fn respond(ctx: &Ctx, data: Value) -> Result<Value> {
    let mut p: Respond = input(data)?;
    p.text = p.text.trim().into();
    p.name = p.name.trim().into();
    let known = ["answer", "approve", "just_do_it", "chat", "always", "deny", "edit", "forget", "delete-room"].contains(&p.choice.as_str());
    valid(known && p.text.chars().count() <= 50_000 && p.name.chars().count() <= 180, "Check your answer.")?;
    let mut job = ctx.at(&p.id, "job", p.version)?;
    if job.text("wait") == "room" {
        let room = ctx.own(job.text("room"), "room")?;
        crate::allow(job.text("roomApprover") == ctx.actor && room.text("location") == "Local")?;
        let plain = matches!(p.choice.as_str(), "deny" | "approve") && p.text.is_empty() && p.name.is_empty();
        valid(plain, "Choose Run once or No.")?;
        job.set("roomDecision", p.choice.as_str()).set("roomDecidedAt", now());
        let kind = if p.choice == "deny" { "refusal" } else { "approval" };
        record(ctx, &job, kind, &p.choice)?;
        if p.choice == "deny" {
            finish(ctx, &mut job, "denied", "The room owner declined this run.")?;
            return Ok(job.view());
        }
        job.set("status", "queued").set("wait", "").set("question", "");
        step(&mut job, "Room owner allowed this run once", "Room");
        ctx.save(&mut job)?;
        return Ok(job.view());
    }
    crate::allow(job.owner == ctx.actor)?;
    valid(job.text("status") == "waiting", "This request is no longer waiting.")?;
    crate::mail_send::held(&job)?;
    schedule_review::check_deadline(&job)?;
    valid(job.text("wait") != "browser", "Use the browser controls or Stop.")?;
    if p.choice == "deny" {
        record(ctx, &job, "refusal", &p.choice)?;
        // Putting a question aside says no to nothing that was proposed.
        if matches!(job.text("wait"), "approval" | "draft") {
            decided(&mut job, false);
        }
        job.set("decision", "denied").set("feedback", p.text);
        if job.text("wait") == "approval" {
            approval::refused(&mut job, "You said no", "", "no");
        }
        let result = match job.text("wait") {
            "draft" => "Not sent.",
            _ if job.has("acted") => "Declined.",
            _ => "Declined. No changes were made.",
        };
        finish(ctx, &mut job, "denied", result)?;
        return Ok(job.view());
    }
    if job.text("wait") == "question" {
        valid(p.choice == "answer" && !p.text.is_empty(), "Answer the question before continuing.")?;
        let asked = job.text("question").to_string();
        job.remove("options");
        job.set("answer", p.text).set("answerAt", now()).set("asked", asked).set("phase", "plan");
        step(&mut job, "Answer received", "");
    } else {
        if p.choice != "edit" {
            crate::authority::own_yes(ctx, &mut job)?;
        }
        decide(ctx, &mut job, &p)?;
        if p.choice == "edit" {
            return Ok(job.view());
        }
    }
    job.set("wait", "").set("status", "queued");
    ctx.save(&mut job)?;
    Ok(job.view())
}

/// Keeps each yes and no on the run, the same way for both. A card and its decision are cleared once
/// the call has run, so this is what a room counts.
pub(crate) fn decided(job: &mut Entry, yes: bool) {
    let edited = job.has("edited");
    let mut kept = json!({"at": now(), "yes": yes, "edited": edited});
    // What rules can be proposed from: the kind of thing and its size.
    if job.has("ruled") {
        kept["ruled"] = job.get("ruled").clone();
    }
    job.push("decisions", kept);
}

/// Writes down who decided what. The arguments are those of the call that waits, or the proposal.
pub(crate) fn record(ctx: &Ctx, job: &Entry, kind: &str, choice: &str) -> Result<()> {
    let call = &job.get("run")["transcript"]["pending"][0]["input"];
    let asked = if call.is_null() { job.get("proposal") } else { call };
    let act = Act {
        kind,
        agent: job.text("agentName"),
        model: job.text("model"),
        destination: job.get("modelCall")["to"].as_str().unwrap_or(""),
        arguments: Some(asked),
        decision: choice,
        outcome: proposed(job),
        ..Act::default()
    };
    actions::add(ctx, &act)
}

/// Whether this card may switch its agent to Just do it: a plain local save that Just do it would
/// have made anyway, asked for by the person in their own private chat. Words from elsewhere, work
/// started by somebody or something else, and every card with rules of its own are refused.
fn can_just_do_it(ctx: &Ctx, job: &Entry, agent: &Entry) -> bool {
    let plain = hooks(job)
        .iter()
        .all(|h| h.choices.is_empty() && h.decide.is_none() && h.apply.is_none() && h.approved.is_none());
    let other = ["room", "schedule", "delegatedBy", "handoff", "parentJob", "planJob", "pageTarget", "folderEvent",
        "beside", "handedBy", "outsideWords", "readOutside", "toolCall", "modelCall", "run", "roomRequest",
        "noteRequest", "noteTarget", "folderTarget", "revises", "ruled", "written", "boardRun", "outsideMessage",
        "browser", "batchFrom"];
    job.text("wait") == "approval"
        && plain
        && !other.iter().any(|key| job.has(key))
        && job.scope == "private"
        && job.owner == ctx.actor
        && matches!(proposed(job), "page" | "draft" | "file" | "remember" | "brief")
        && job.text("permission") == "Ask me first"
        && agent.text("permission") == "Ask me first"
        && agent.owner == ctx.actor
        && agent.scope == "private"
        && !agent.has("archived")
        && agent.text(crate::agents::SEAT).is_empty()
}

/// Apply an approval or save an edited proposal. The worker performs the approved change later.
pub(crate) fn decide(ctx: &Ctx, job: &mut Entry, p: &Respond) -> Result<()> {
    let hooks = hooks(job);
    let special = hooks.iter().map(|h| h.choices).find(|c| !c.is_empty());
    if p.choice == "just_do_it" {
        valid(p.text.is_empty() && p.name.is_empty(), "Save edits before approving.")?;
        let agent = validate_job(ctx, job)?.agent;
        valid(
            can_just_do_it(ctx, job, &agent),
            "Just do it is only available for your own private agents on standard approvals.",
        )?;
        let changes = serde_json::Map::from_iter([("permission".to_string(), Value::from("Just do it"))]);
        let raised = crate::agents::change(ctx, &agent.id, agent.version, changes)?;
        // The change kept this card waiting. This run itself goes on no more freely than before.
        *job = ctx.get(&job.id, "job")?;
        job.set("configVersion", raised.version).set("senderVersion", raised.version);
        step(job, &format!("Switched {} to Just do it", raised.text("name")), "Permission");
        record(ctx, job, "approval", &p.choice)?;
        decided(job, true);
        job.set("decision", "approved").set("phase", "apply");
        step(job, "Approved by the requester", "");
        return Ok(());
    }
    valid(
        matches!(job.text("wait"), "approval" | "draft")
            && special.unwrap_or(&["approve", "edit"]).contains(&p.choice.as_str()),
        "Use the approval controls to decide.",
    )?;
    for review in hooks.iter().filter_map(|h| h.decide) {
        validate_job(ctx, job)?;
        review(ctx, job, p)?;
    }
    if job.text("wait") == "draft" {
        valid(p.choice == "approve", "Use the full draft editor to make changes.")?;
        validate_job(ctx, job)?;
    }
    if p.choice == "edit" {
        if job.has("modelCall") {
            crate::agent_run::edit(ctx, job, p)?;
            return ctx.save(job);
        }
        valid(!p.text.is_empty() && !p.name.is_empty(), "Review the title and contents.")?;
        let page = job.has("pageTarget");
        let tool = proposed(job).to_string();
        let name = if page { job.get("proposal")["name"].clone() } else { filename(&p.name)?.into() };
        if let Some(Value::Object(proposal)) = job.data.get_mut("proposal") {
            proposal.insert("name".into(), name.clone());
            proposal.insert("text".into(), p.text.as_str().into());
        }
        if !matches!(tool.as_str(), "remember" | "correct" | "revise" | "save" | "plan" | "rules" | "guest") {
            job.set("question", format!("Save {}?", name.as_str().unwrap_or("")));
        }
        job.set("edited", true);
        step(job, "Proposal edited. Awaiting a new decision.", "");
        return ctx.save(job);
    }
    valid(p.text.is_empty() && (p.name.is_empty() || job.has("confirmedDeletion")), "Save edits before approving.")?;
    record(ctx, job, "approval", &p.choice)?;
    decided(job, true);
    job.set("decision", "approved").set("phase", "apply");
    // Where a colleague decided under a rule, the step before this one already names them.
    let colleague = job.has("modelCall")
        && job.get("cleared")["call"] == job.get("modelCall")["id"]
        && job.get("cleared")["by"] != job.owner.as_str();
    if !colleague {
        step(job, "Approved by the requester", "");
    }
    for after in hooks.iter().filter_map(|h| h.approved) {
        after(ctx, job, p)?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Redirect {
    id: String,
    version: i64,
    text: String,
}

/// Replace a proposal with an explicit one-off instruction, never consent.
fn redirect(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Redirect = input(data)?;
    let mut job = ctx.own_at(&p.id, "job", p.version)?;
    valid(job.text("status") == "waiting" && job.text("wait") == "approval", "Choose a pending proposal.")?;
    valid(!job.has("toolCall"), "Decline this request before starting over.")?;
    schedule_review::check_deadline(&job)?;
    validate_job(ctx, &mut job)?;
    // Sending can fail, for instance when the room changed. The entire
    // transaction rolls back, leaving the original card available.
    let text = p.text.trim().to_string();
    valid(!text.is_empty(), "Write a message first.")?;
    // A plan card is answered with another plan, made from the request and what was added to it.
    let prompt = if job.has("planFirst") || job.has("planTasks") {
        format!("/plan-first {}\n{text}", job.text("prompt").trim_start_matches("/plan-first").trim())
    } else {
        text.clone()
    };
    let send =
        Send { thread: job.text("thread").into(), prompt, delegate: job.text("agent").into(), ..Send::default() };
    let mut follow = submit(ctx, send, Submit::default())?;
    follow.set("revises", job.id.as_str());
    // Another plan is made from the earlier request too, which a model may have written.
    if follow.text("prompt") != text && typed(&job) != job.text("prompt") {
        follow.set("typed", format!("{}\n{text}", typed(&job)));
    }
    if job.has("pageTarget") {
        follow.set("pageTarget", job.get("pageTarget").clone());
    }
    if follow.text("permission") == "Just do it" {
        follow.set("permission", "Ask me first");
    }
    ctx.save(&mut follow)?;
    record(ctx, &job, "refusal", "redirect")?;
    job.set("decision", "redirected").set("feedback", text).set("replacedBy", follow.id);
    step(&mut job, "Requester asked for a different action", "");
    finish(ctx, &mut job, "cancelled", "Replaced by your new request. This proposal was not saved.")?;
    Ok(job.view())
}

/// Recheck both visibility and configuration immediately before a side effect.
pub fn validate_job(ctx: &Ctx, job: &mut Entry) -> Result<Scope> {
    valid(!ctx.config.moved(job), model_run::MOVED)?;
    let agent = agents::available(ctx, job.text("agent"))?;
    valid(agent.version == job.int("configVersion"), "Agent settings changed. Please retry.")?;
    let sender = if job.has("delegatedBy") { agents::available(ctx, job.text("delegatedBy"))? } else { agent.clone() };
    valid(sender.version == job.int("senderVersion"), "Sender settings changed. Please retry.")?;
    let thread = ctx.get(job.text("thread"), "thread")?;
    let room = if job.has("room") { Some(ctx.get(job.text("room"), "room")?) } else { None };
    valid(!thread.has("closed"), "Chat closed.")?;
    if let Some(room) = &room {
        if job.has("roomApprover") {
            valid(
                job.text("roomDecision") == "approve" && room.owner == job.text("roomApprover"),
                "The room owner must approve this run.",
            )?;
        }
        valid(room.contains("agents", &agent.id) && room.contains("agents", &sender.id), "Room participants changed.")?;
    }
    if let Some(room) = &room {
        // The room may have become stricter or shared since the run was sent.
        let ceiling = permission(&sender, &agent, room.has("shared"), Some(room));
        if level(ceiling) < level(job.text("permission")) {
            job.set("permission", ceiling);
        }
    }
    for check in hooks(job).iter().filter_map(|h| h.check) {
        check(ctx, job)?;
    }
    skills::validate(ctx, job)?;
    let evidence = job.get("evidence").as_object().cloned().unwrap_or_default();
    valid(
        history::allowed(ctx, &evidence, &agent, room.as_ref())?,
        "An input from an earlier message changed or became unavailable. Start again with current inputs.",
    )?;
    for citation in job.items("citations") {
        let item = ctx.get(citation["id"].as_str().unwrap_or(""), "knowledge")?;
        valid(
            citation["version"].as_i64() == Some(item.version)
                && brain::permitted(ctx, &item, &agent.id, room.as_ref())?,
            "A source changed or was withdrawn. Review the latest source before retrying.",
        )?;
    }
    let files = attachments(ctx, job, &agent)?;
    Ok(Scope { thread, room, agent, files })
}

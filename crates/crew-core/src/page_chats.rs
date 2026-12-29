//! Owner-only page chats and reviewed revisions.
//!
//! The page and its discussion have separate audiences. A job pins one version of the page, even
//! for a question that only reads it. Sharing a page never shares the conversation behind it.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::entry::clip;
use crate::fields::{Edit, parse};
use crate::jobs::{LOCAL, finish, step, validate_job, waiting};
use crate::model_run::{self, screened};
use crate::module::{Action, Command, Hook, Module, Next, Phase};
use crate::page_edits::{self, TOOLS};
use crate::{Ctx, Entry, Result, Store, agents, history, require, runner, valid};

const LIMIT: usize = 50_000;

pub static MODULE: Module = Module {
    name: "page_chats",
    actions: &[Action { name: "page.chat", run: start }],
    commands: &[
        Command { name: "append", run: |ctx, job, agent, arg| plan(ctx, job, agent, "append", arg) },
        Command { name: "replace", run: |ctx, job, agent, arg| plan(ctx, job, agent, "replace", arg) },
        Command { name: "revise", run: |ctx, job, agent, arg| plan(ctx, job, agent, "revise", arg) },
        Command { name: "shorten", run: |ctx, job, agent, arg| plan(ctx, job, agent, "shorten", arg) },
        Command { name: "move-first", run: |ctx, job, agent, arg| plan(ctx, job, agent, "move-first", arg) },
        Command { name: "rewrite", run: |ctx, job, agent, arg| plan(ctx, job, agent, "rewrite", arg) },
    ],
    hooks: &[Hook {
        on: |job| job.has("pageTarget"),
        check: Some(|ctx, job| check(ctx, job).map(drop)),
        carry: Some(carry),
        decide: Some(decide),
        plan: Some(prepare),
        apply: Some(&Phase { name: "", run: apply, done: |_, _, _| Ok(Next::Rest) }),
        // A page is read and rewritten by one answer, never by a run with tools.
        reply: Some(reply),
        ..Hook::NONE
    }],
    literal: Some(literal),
    attach: Some(attach),
    ..Module::NONE
};

/// An editable personal or workspace page the member made.
fn owned(ctx: &Ctx, id: &str, version: Option<i64>) -> Result<Entry> {
    let page = match version {
        Some(version) => ctx.own_at(id, "artifact", version)?,
        None => ctx.own(id, "artifact")?,
    };
    let editable = page.text("type") == "Pages" && !page.has("uploaded") && !page.has("room");
    valid(editable, "Choose an editable personal or workspace page you made.")?;
    Ok(page)
}

/// A manual agent limit always wins. For an unavailable creator, only the owner opening their
/// own page may start over with their own lead.
fn assistant(ctx: &Ctx, page: &Entry) -> Result<Entry> {
    let preferred = if page.has("agent") { page.text("agent") } else { page.text("maker") };
    if !preferred.is_empty() {
        if let Some(agent) = ctx.load(preferred)?
            && ctx.visible(&agent)?
            && agent.kind == "agent"
            && !agent.has("archived")
        {
            return Ok(agent);
        }
        valid(preferred == page.text("maker"), "This page is limited to an unavailable agent.")?;
    }
    agents::lead(ctx)
}

/// The run that made the page, when it can still be shown in its chat.
fn origin(ctx: &Ctx, page: &Entry, agent: &Entry) -> Result<Option<Entry>> {
    if !page.has("job") || page.has("sharingChanged") || page.scope != "private" {
        return Ok(None);
    }
    let Some(job) = ctx.load(page.text("job"))? else { return Ok(None) };
    let same = ctx.visible(&job)?
        && job.scope == "private"
        && job.text("agent") == agent.id
        && job.owner == ctx.actor
        && job.text("status") == "completed"
        && job.text("output") == page.id;
    Ok(same.then_some(job))
}

fn start(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Edit = parse(data)?;
    let page = owned(ctx, &p.id, Some(p.version.0))?;
    let existing = ctx.all("thread")?.into_iter().find(|t| t.text("page") == page.id && t.owner == ctx.actor);
    if let Some(thread) = existing {
        return Ok(thread.view());
    }
    let agent = assistant(ctx, &page)?;
    let first = origin(ctx, &page, &agent)?;
    let data = json!({
        "page": page.id, "target": agent.id, "type": "page", "room": "", "name": clip(page.text("name"), 120),
        "model": "", "closed": false, "parent": first.as_ref().map_or("", |job| job.text("thread")),
        "cutoff": page.created, "fork": first.as_ref().map(|job| vec![job.id.clone()]).unwrap_or_default(),
    });
    Ok(ctx.create("thread", data, "private")?.view())
}

fn bind(job: &mut Entry, page: &Entry, agent: &Entry) -> Result<()> {
    let extras = ["schedule", "room", "delegatedBy", "planJob", "handoff", "skill", "attachments"];
    let direct = job.scope == "private" && agent.id == job.text("agent") && !extras.iter().any(|k| job.has(k));
    valid(direct, "Ask the page’s agent directly, without attachments, schedules or delegation.")?;
    let able = agent.contains("tools", "Artifacts") && agent.contains("tools", "Attachments");
    valid(able, "Enable Artifacts and Attachments for this agent to work with a page.")?;
    if page.has("agent") && page.text("agent") != agent.id {
        let takes_over = page.text("maker") == page.text("agent") && agent.has("lead") && agent.owner == job.owner;
        valid(takes_over, "This page is limited to another agent.")?;
    }
    job.set("pageTarget", json!({"id": page.id, "version": page.version, "scope": page.scope}));
    Ok(())
}

/// The page a job pinned, refused once it changed or was shared differently.
pub fn check(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    let pin = job.get("pageTarget");
    let page = owned(ctx, pin["id"].as_str().unwrap_or(""), pin["version"].as_i64())?;
    require(pin["scope"] == page.scope.as_str(), 403, "You don’t have permission for this action.")?;
    Ok(page)
}

fn attach(ctx: &Ctx, job: &mut Entry, thread: &Entry, agent: &Entry, version: Option<i64>) -> Result<()> {
    require(thread.owner == ctx.actor, 403, "You don’t have permission for this action.")?;
    let page = owned(ctx, thread.text("page"), version)?;
    bind(job, &page, agent)
}

/// A follow-up in an ordinary chat must name the immediate unchanged result.
fn last_page(ctx: &Ctx, job: &mut Entry, agent: &Entry) -> Result<Entry> {
    let hint = "Open the page in Artifacts and use Page chat to choose what to change.";
    let previous = history::previous(ctx, job)?;
    let Some(previous) = previous else { return Err(crate::Error::new(422, hint)) };
    let tool = previous.get("proposal")["tool"].as_str().unwrap_or("");
    let usable = ctx.visible(&previous)?
        && previous.owner == ctx.actor
        && previous.text("agent") == job.text("agent")
        && previous.text("status") == "completed"
        && previous.int("ended") <= job.created
        && !previous.has("schedule")
        && previous.has("output")
        && ["page", "brief", "revise"].contains(&tool);
    valid(usable, hint)?;
    let version = if previous.has("outputVersion") { previous.int("outputVersion") } else { 1 };
    let page = owned(ctx, previous.text("output"), Some(version))?;
    valid(page.scope == "private" && !page.has("sharingChanged"), hint)?;
    bind(job, &page, agent)?;
    Ok(page)
}

/// Phrases such as `put revenue first` edit a page only when they answer a page.
fn literal(ctx: &Ctx, job: &mut Entry, _: &Entry, arg: &str) -> Result<Option<(&'static str, String)>> {
    let Some(edit) = page_edits::literal(arg) else { return Ok(None) };
    let previous = history::previous(ctx, job)?;
    let tool = previous.as_ref().map_or("", |job| job.get("proposal")["tool"].as_str().unwrap_or(""));
    Ok(["page", "brief", "revise"].contains(&tool).then_some(edit))
}

/// Planning for a job that is already pinned to a page.
fn prepare(ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let scope = validate_job(ctx, job)?;
    let (mut tool, mut arg) = runner::parse(job.text("prompt"), &scope.agent);
    if tool == "chat"
        && !job.has("skill")
        && let Some((name, text)) = page_edits::literal(&arg)
    {
        (tool, arg) = (name.into(), text);
    }
    plan(ctx, job, &scope.agent, &tool, &arg)
}

fn plan(ctx: &Ctx, job: &mut Entry, agent: &Entry, tool: &str, arg: &str) -> Result<Next> {
    let page = if job.has("pageTarget") { check(ctx, job)? } else { last_page(ctx, job, agent)? };
    step(job, &format!("Read {} · version {}", page.text("name"), page.version), "Pages");
    if tool == "help" {
        finish(ctx, job, "completed", page_edits::HELP)?;
        return Ok(Next::Rest);
    }
    let text = page.text("text");
    valid(!text.trim().is_empty() || matches!(tool, "append" | "revise"), "Write something on this page first.")?;
    if matches!(tool, "summary" | "actions" | "chat") {
        if tool == "chat" && job.text("model") != LOCAL {
            return ask_model(ctx, job, text, "");
        }
        let reply = runner::extract(text, arg, 8, tool == "actions");
        step(job, "Extracted passages from this page", "Pages");
        let reply = if reply.is_empty() { "No explicit next steps found.".into() } else { reply };
        finish(ctx, job, "completed", &reply)?;
        return Ok(Next::Rest);
    }
    valid(TOOLS.contains(&tool), "Use /help to see the available page actions.")?;
    valid(job.text("permission") != "Read only", "Read only prevents editing this page.")?;
    valid(text.chars().count() <= LIMIT, "Use the page editor for documents over 50,000 characters.")?;
    if tool == "rewrite" {
        let connected = !arg.is_empty() && job.text("model") != LOCAL;
        valid(connected, "Choose a connected local model and give rewrite instructions.")?;
        valid(text.chars().count() <= 25_000, "Use /replace or the editor for longer documents.")?;
        // A model that sees a shortened copy would return a page with those passages gone.
        let whole = screened(text, &mut 0) == text;
        valid(whole, "This page has passages that can’t be sent to a model. Use /replace or the editor instead.")?;
        job.set("modelRevision", true);
        let how = "Return the entire revised document. Preserve unmentioned content. \
                   Return only the proposed page in plain text or Markdown. \
                   The user must review it before it is saved.";
        return ask_model(ctx, job, text, how);
    }
    let revised = page_edits::revise(text, tool, arg)?;
    step(job, &format!("Prepared the change with /{tool}"), "Pages");
    propose(ctx, job, &revised)?;
    Ok(Next::Rest)
}

fn ask_model(ctx: &Ctx, job: &mut Entry, material: &str, instructions: &str) -> Result<Next> {
    let mut scope = validate_job(ctx, job)?;
    scope.room = None;
    model_run::request(ctx, job, &scope, material, instructions)
}

/// Show a full replacement for review.
fn propose(ctx: &Ctx, job: &mut Entry, text: &str) -> Result<()> {
    let page = check(ctx, job)?;
    valid(!text.trim().is_empty() && text != page.text("text"), "There is no change to save.")?;
    valid(text.chars().count() <= LIMIT, "The replacement exceeds 50,000 characters.")?;
    job.remove("claim");
    job.set("proposal", json!({"tool": "revise", "name": page.text("name"), "text": text}));
    let question = match page.scope.as_str() {
        "workspace" => "Update this page for everyone?",
        _ if page.has(crate::team::FIELD) => "Update this page for your team too?",
        _ => "Update this page?",
    };
    waiting(ctx, job, "approval", question)
}

fn reply(ctx: &Ctx, job: &mut Entry, reply: &str) -> Result<()> {
    if job.has("modelRevision") {
        // Saving part of a page would lose the rest of it.
        valid(!job.has("cut"), "The rewrite stopped at the model’s length limit, so nothing changed. Use /replace or the editor, or raise the agent’s effort.")?;
        return propose(ctx, job, reply);
    }
    finish(ctx, job, "completed", reply)
}

fn decide(ctx: &Ctx, job: &mut Entry, answer: &crate::jobs::Respond) -> Result<()> {
    if answer.choice == "edit" {
        let page = check(ctx, job)?;
        let only_text = answer.name == page.text("name") && answer.text != page.text("text");
        valid(only_text, "Only change the page contents.")?;
    }
    Ok(())
}

/// A retry keeps the version the person looked at, so a changed page refuses it.
fn carry(ctx: &Ctx, old: &mut Entry, new: &mut Entry) -> Result<()> {
    check(ctx, old)?;
    new.set("pageTarget", old.get("pageTarget").clone());
    Ok(())
}

fn apply(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    valid(job.text("decision") == "approved", "Page edits require approval.")?;
    let mut page = check(ctx, job)?;
    let text = job.get("proposal")["text"].as_str().unwrap_or("").to_string();
    let changed = !text.trim().is_empty() && text != page.text("text") && text.chars().count() <= LIMIT;
    valid(changed, "Review the page again before saving.")?;
    let edit = json!({"agent": job.text("agent"), "job": job.id, "revision": page.version});
    page.set("size", text.len()).set("text", text).set("lastEdit", edit);
    ctx.save_with_history(&mut page)?;
    job.set("output", page.id.as_str()).set("outputVersion", page.version);
    step(job, &format!("Saved version {} and preserved the previous page", page.version), "Pages");
    finish(ctx, job, "completed", &format!("Updated {} in place.", page.text("name")))?;
    Ok(Next::Rest)
}

//! Corrections addressed to the lead: match one reviewed personal note or stop. A pending job stores
//! only a reference to that note, so a later chat, a retry or a plain "yes" cannot retarget or
//! approve a correction.

use std::sync::{Arc, LazyLock};

use regex::Regex;
use serde_json::{Value, json};

use crate::entry::clip;
use crate::jobs::{self, Respond, proposed};
use crate::{
    Command, Ctx, Entry, Error, Hook, Module, Next, Phase, Result, Store, brain, execute, history, require, valid,
};

const HINT: &str = "Choose one approved personal note with its exact title. \
                    Open Brain to edit shared, disabled, pending or ambiguous entries.";
const PROPOSAL: &str = "Personal note";

/// "forget Venue" and "That's wrong, it's the east hall." are corrections, nothing else is.
fn literal(_: &Ctx, _: &mut Entry, _: &Entry, text: &str) -> Result<Option<(&'static str, String)>> {
    static FORGET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?i:(?:please )?forget\s+([^\n]+))$").expect("forget"));
    static WRONG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?is:that['’]s wrong[,.!]?\s+it['’]s\s+(.+))$").expect("wrong"));
    if let Some(found) = FORGET.captures(text) {
        return Ok(Some(("forget", found[1].trim().into())));
    }
    Ok(WRONG.captures(text).map(|found| ("correct", format!("| {}", found[1].trim()))))
}

/// Only the reply immediately before this request, with one directly cited note.
fn previous(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    let prior = history::previous(ctx, job)?;
    let prior = prior.filter(|p| {
        p.text("status") == "completed"
            && p.owner == ctx.actor
            && p.text("agent") == job.text("agent")
            && p.int("ended") <= job.created
            && !["delegatedBy", "planJob", "handoff", "attachments", "schedule", "proposal"].iter().any(|key| p.has(key))
            && p.items("citations").len() == 1
    });
    let Some(prior) = prior.filter(|p| ctx.visible(p).unwrap_or(false)) else {
        return Err(Error::new(422, HINT));
    };
    let link = &prior.items("citations")[0];
    ctx.at(link["id"].as_str().unwrap_or(""), "knowledge", link["version"].as_i64().unwrap_or(0))
}

fn personal(ctx: &Ctx, job: &Entry, item: &Entry) -> Result<bool> {
    let own = item.owner == ctx.actor && item.scope == "private" && !item.has("room") && item.text("area") != "People";
    if !own || !brain::permitted(ctx, item, job.text("agent"), None)? {
        return Ok(false);
    }
    let source = ctx.get(item.text("source"), "source")?;
    Ok(source.owner == ctx.actor
        && source.scope == "private"
        && source.text("agent") == item.text("agent")
        && source.text("type") == "Memory")
}

/// The one personal note a request means, as ids and versions.
fn resolve(ctx: &Ctx, job: &Entry, title: &str) -> Result<Value> {
    let item = if title.is_empty() {
        let item = previous(ctx, job)?;
        valid(personal(ctx, job, &item)?, HINT)?;
        item
    } else {
        let wanted = title.to_lowercase();
        let mut matches = Vec::new();
        for item in ctx.all("knowledge")? {
            if item.text("title").to_lowercase() == wanted && personal(ctx, job, &item)? {
                matches.push(item);
            }
        }
        valid(matches.len() == 1, HINT)?;
        matches.remove(0)
    };
    let source = ctx.get(item.text("source"), "source")?;
    Ok(json!({"id": item.id, "version": item.version, "source": source.id, "sourceVersion": source.version}))
}

/// The targeted note, still the same revision and still personal.
fn target(ctx: &Ctx, job: &Entry) -> Result<Entry> {
    let pin = job.get("noteTarget");
    let number = |key: &str| pin[key].as_i64().unwrap_or(0);
    let id = |key: &str| pin[key].as_str().unwrap_or("");
    let item = ctx.own_at(id("id"), "knowledge", number("version"))?;
    valid(personal(ctx, job, &item)? && item.text("source") == id("source"), HINT)?;
    ctx.own_at(id("source"), "source", number("sourceVersion"))?;
    Ok(item)
}

fn plan(ctx: &Ctx, job: &mut Entry, agent: &Entry, tool: &str, arg: &str) -> Result<Next> {
    let outside = ["schedule", "room", "delegatedBy", "planJob", "handoff", "skill", "attachments"].iter().any(|k| job.has(k));
    let direct = agent.has("lead") && agent.owner == ctx.actor && job.scope == "private" && !outside;
    valid(direct, "Ask Mercury directly in your personal chat, without attachments or other tools.")?;
    valid(agent.contains("tools", "Memory") && agent.contains("tools", "Brain"), "Enable Memory and Brain for Mercury.")?;
    valid(job.text("permission") != "Read only", "Read only prevents changing a note.")?;
    let correct = tool == "correct";
    let (title, text) = if correct { arg.split_once('|').unwrap_or((arg, "")) } else { (arg, "") };
    let (title, text) = (title.trim(), text.trim());
    valid(!title.is_empty() || (correct && !text.is_empty()), HINT)?;
    if !job.has("noteTarget") {
        let found = resolve(ctx, job, title)?;
        job.set("noteTarget", found);
    }
    let item = target(ctx, job)?;
    jobs::step(job, "Checked access to one personal note", "Brain");
    let (text, question) = if correct {
        let text = if text.is_empty() { job.text("answer").to_string() } else { text.into() };
        if text.is_empty() {
            jobs::waiting(ctx, job, "question", "What should the whole note say?")?;
            return Ok(Next::Rest);
        }
        valid(text != item.text("text"), "The note already has this text.")?;
        (text, "Replace this personal note?")
    } else {
        let warning = "This deletes the note, its source and its version history. Earlier messages stay in chat.";
        (warning.to_string(), "Forget this personal note?")
    };
    job.set("proposal", json!({"tool": tool, "name": PROPOSAL, "text": text}));
    jobs::waiting(ctx, job, "approval", question)?;
    Ok(Next::Rest)
}

fn check(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    target(ctx, job).map(|_| ())
}

fn decide(ctx: &Ctx, job: &mut Entry, p: &Respond) -> Result<()> {
    let item = target(ctx, job)?;
    if p.choice == "edit" {
        let same = p.name == PROPOSAL && p.text != item.text("text");
        valid(same, "Only change the contents of this note.")?;
    }
    if p.choice == "forget" {
        job.set("confirmedForget", true);
    }
    Ok(())
}

fn apply(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    require(job.text("decision") == "approved", 403, "Decide on this change first.")?;
    let item = target(ctx, job)?;
    let done = if proposed(job) == "forget" {
        valid(job.has("confirmedForget"), "Confirm deletion separately.")?;
        execute(ctx, "brain.delete", json!({"id": item.id, "version": item.version}))?;
        jobs::step(job, "Deleted the personal note and its history", "Brain");
        "The note is gone from the Brain. Earlier chat messages remain.".to_string()
    } else {
        let text = job.get("proposal")["text"].as_str().unwrap_or("").to_string();
        valid(!text.trim().is_empty() && text != item.text("text"), "Enter the complete new note.")?;
        let heading = clip(item.text("text").lines().next().unwrap_or(""), 90);
        let title = if item.text("title") == heading { "" } else { item.text("title") };
        let change = json!({"id": item.id, "version": item.version, "area": item.text("area"), "title": title,
            "text": text, "slot": item.text("slot"), "description": item.text("description")});
        let changed = execute(ctx, "brain.edit", change)?;
        job.set("output", changed["id"].clone());
        jobs::step(job, "Saved a new note revision", "Brain");
        let waits = changed["state"] == "pending";
        let review = if waits { " Review the correction in the Brain before agents can use it." } else { "" };
        format!("I updated the note.{review}")
    };
    jobs::finish(ctx, job, "completed", &done)?;
    Ok(Next::Rest)
}

fn applied(_: &Ctx, _: &mut Entry, _: Result<Value>) -> Result<Next> {
    Ok(Next::Rest)
}

/// Even after a denial, "that" is never read as a different note.
fn carry(_: &Ctx, job: &mut Entry, attempt: &mut Entry) -> Result<()> {
    attempt.set("noteTarget", job.get("noteTarget").clone());
    Ok(())
}

pub static MODULE: Module = Module {
    name: "note_requests",
    commands: &[
        Command { name: "correct", run: |ctx, job, agent, arg| plan(ctx, job, agent, "correct", arg) },
        Command { name: "forget", run: |ctx, job, agent, arg| plan(ctx, job, agent, "forget", arg) },
    ],
    hooks: &[
        Hook {
            on: |job| job.has("noteTarget") && proposed(job) == "forget",
            choices: &["forget"],
            ..Hook::NONE
        },
        Hook {
            on: |job| job.has("noteTarget"),
            check: Some(check),
            decide: Some(decide),
            carry: Some(carry),
            apply: Some(&Phase { name: "", run: apply, done: applied }),
            ..Hook::NONE
        },
    ],
    literal: Some(literal),
    ..Module::NONE
};

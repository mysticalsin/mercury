//! Scoped room requests. A proposal is rebuilt before consent and again before it is applied.

use std::sync::{Arc, LazyLock};

use regex::Regex;
use serde_json::{Value, json};

use crate::fields::printable;
use crate::jobs::{self, LOCAL, Respond, Send, Submit, finish, step, submit, waiting};
use crate::module::{Hook, Phase};
use crate::room_changes::{change, removal};
use crate::{Command, Ctx, Entry, Module, Next, Result, Store, agents, require, rooms, stale, valid};

pub(crate) const NEW_HINT: &str = "Use /room Board prep | Mercury, Analyst | Brief for the lead.";

/// Only the display text and dependency versions are kept on the job. The executable plan is
/// rebuilt under the requester's current access at each step.
pub(crate) struct Review {
    pub pins: Value,
    pub question: String,
    pub proposal: Value,
    pub room: Option<rooms::Room>,
    pub brief: String,
}

/// Narrow sentences from the room guide with explicit names.
fn sentence(text: &str) -> Option<(&'static str, String)> {
    static SENTENCES: LazyLock<[Regex; 3]> = LazyLock::new(|| {
        [
            r"(?i)^(?:please )?open (?:the )?room (.{1,100}?)\.?$",
            r"(?i)^(?:please )?make ([^|]+?) the lead of (?:the )?([^|]+?) room(?: and add ([^|]+?))?\.?$",
            r"(?i)^(?:please )?get ([^|]+?) and ([^|]+?) on (?:the )?([^|]{1,100}?)\.?$",
        ]
        .map(|p| Regex::new(p).expect("sentence"))
    });
    let [opening, leading, creating] = &*SENTENCES;
    if let Some(found) = opening.captures(text) {
        return Some(("open-room", found[1].into()));
    }
    if let Some(found) = leading.captures(text) {
        let extra = found.get(3).map_or(String::new(), |m| format!(" | add {}", m.as_str()));
        return Some(("change-room", format!("{} | lead {}{extra}", &found[2], &found[1])));
    }
    let found = creating.captures(text)?;
    let mut letters = found[3].chars();
    let title: String = letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default();
    Some(("create-room", format!("{title} | Mercury, {}, {} | {text}", &found[1], &found[2])))
}

fn literal(_: &Ctx, job: &mut Entry, agent: &Entry, text: &str) -> Result<Option<(&'static str, String)>> {
    let eligible = job.text("model") == LOCAL && (agent.has("lead") || job.has("room"));
    Ok(if eligible { sentence(text) } else { None })
}

pub(crate) fn by_name(records: Vec<Entry>, name: &str, hint: &str) -> Result<Entry> {
    let wanted = name.trim().to_lowercase();
    let mut found: Vec<Entry> = records.into_iter().filter(|r| r.text("name").to_lowercase() == wanted).collect();
    valid(found.len() == 1, hint)?;
    Ok(found.remove(0))
}

pub(crate) fn find_room(ctx: &Ctx, job: &Entry, name: &str) -> Result<Entry> {
    if job.has("room") {
        let room = ctx.get(job.text("room"), "room")?;
        let name = name.to_lowercase();
        valid(name == "this" || name == room.text("name").to_lowercase(), "Only this room is available here.")?;
        return Ok(room);
    }
    by_name(ctx.all("room")?, name, "Choose one room you can open by its exact name.")
}

fn context(ctx: &Ctx, job: &Entry, agent: &Entry, tool: &str) -> Result<()> {
    let extras = ["schedule", "attachments", "handoff", "skill", "delegatedBy", "planJob", "todo"];
    let direct = !extras.iter().any(|key| job.has(key));
    valid(direct, "Use a direct, unscheduled request without attachments or delegation.")?;
    if job.has("room") {
        valid(matches!(tool, "open-room" | "change-room"), "Ask Mercury in your own chat.")?;
        let room = ctx.get(job.text("room"), "room")?;
        valid(agent.id == room.text("lead"), "Only the room lead can propose a change here.")?;
    } else {
        valid(agent.has("lead"), "Ask Mercury in a private conversation.")?;
    }
    if tool != "open-room" {
        valid(job.text("permission") != "Read only", "This agent is read only.")?;
    }
    Ok(())
}

pub(crate) fn candidates(ctx: &Ctx, shared: bool) -> Result<Vec<Entry>> {
    let mut found = ctx.all("agent")?;
    found.retain(|a| !a.has("archived") && (!shared || a.scope == "workspace"));
    Ok(found)
}

pub(crate) fn named_agent(agents: &[Entry], label: &str) -> Result<Entry> {
    by_name(agents.to_vec(), label, "Use the exact, unique name of an available agent.")
}

pub(crate) fn unique_name(ctx: &Ctx, label: &str, except: &str) -> Result<()> {
    let length = label.chars().count();
    valid(length > 0 && length <= 100 && printable(label), "Use a room name up to 100 characters on one line.")?;
    let taken = ctx.all("room")?.iter().any(|r| r.id != except && r.text("name").to_lowercase() == label.to_lowercase());
    valid(!taken, "Choose a different room name. A room with this name already exists.")
}

fn create(ctx: &Ctx, arg: &str) -> Result<Review> {
    let parts: Vec<&str> = arg.splitn(3, '|').map(str::trim).collect();
    valid(parts.len() == 3 && parts.iter().all(|p| !p.is_empty()), NEW_HINT)?;
    let [title, labels, brief] = [parts[0], parts[1], parts[2]];
    unique_name(ctx, title, "")?;
    valid(brief.chars().count() <= 4000 && !brief.starts_with('@'), "Give the lead a brief of up to 4,000 characters.")?;
    let agents = candidates(ctx, false)?;
    let names: Vec<&str> = labels.split(',').collect();
    valid(!names.is_empty() && names.len() <= 12, "Select up to 12 agents.")?;
    let chosen = names.iter().map(|n| named_agent(&agents, n)).collect::<Result<Vec<_>>>()?;
    let versions: serde_json::Map<String, Value> =
        chosen.iter().map(|a| (a.id.clone(), a.version.into())).collect();
    valid(versions.len() == chosen.len(), "Name each agent once.")?;
    let lead = &chosen[0];
    let names: Vec<&str> = chosen.iter().map(|a| a.text("name")).collect();
    let description = [
        "Private · Only you and these agents".to_string(),
        format!("Agents · {}", names.join(", ")),
        format!("Lead · {} · {}", lead.text("name"), lead.text("model")),
        "Location · Agent default".into(),
        "Access · Ask me first".into(),
        String::new(),
        "Post this brief as you and queue a turn for the lead".into(),
        brief.into(),
    ];
    let room = rooms::Room {
        name: crate::fields::Text::new(title),
        agents: crate::fields::List(chosen.iter().map(|a| crate::fields::Line::new(&a.id)).collect()),
        lead: crate::fields::Line::new(&lead.id),
        goal: crate::fields::Text::new(brief),
        ..rooms::Room::default()
    };
    Ok(Review {
        pins: json!({"operation": "create", "agents": versions}),
        question: format!("Create “{title}” and post the brief?"),
        proposal: json!({"tool": "create-room", "name": title, "text": description.join("\n")}),
        room: Some(room),
        brief: brief.into(),
    })
}

fn build(ctx: &Ctx, job: &Entry, tool: &str, arg: &str) -> Result<Review> {
    let agent = ctx.get(job.text("agent"), "agent")?;
    context(ctx, job, &agent, tool)?;
    match tool {
        "create-room" => create(ctx, arg),
        "delete-room" => removal(ctx, job, arg),
        "change-room" => change(ctx, job, arg),
        _ => Err(crate::Error::new(422, "Use a supported room operation.")),
    }
}

fn prepare(ctx: &Ctx, job: &mut Entry, tool: &str, arg: &str) -> Result<Next> {
    if tool == "open-room" {
        context(ctx, job, &ctx.get(job.text("agent"), "agent")?, tool)?;
        let room = find_room(ctx, job, arg)?;
        job.set("roomLink", room.id.as_str());
        step(job, "Checked current room membership", "Rooms");
        finish(ctx, job, "completed", room.text("name"))?;
        return Ok(Next::Rest);
    }
    let plan = build(ctx, job, tool, arg)?;
    job.set("roomRequest", plan.pins).set("roomArgument", arg).set("proposal", plan.proposal);
    step(job, "Prepared the room request for review", "Rooms");
    waiting(ctx, job, "approval", &plan.question)?;
    Ok(Next::Rest)
}

fn check(ctx: &Ctx, job: &Entry) -> Result<Review> {
    let tool = job.get("proposal")["tool"].as_str().unwrap_or("");
    let plan = build(ctx, job, tool, job.text("roomArgument"))?;
    if plan.pins != *job.get("roomRequest") || plan.proposal != *job.get("proposal") {
        return stale();
    }
    Ok(plan)
}

fn approve(ctx: &Ctx, job: &mut Entry, response: &Respond) -> Result<()> {
    let deleting = job.get("roomRequest")["operation"] == "delete";
    if deleting {
        let name = job.get("proposal")["name"].as_str().unwrap_or("");
        let typed = response.choice == "delete-room" && response.name == name && response.text.is_empty();
        valid(typed, "Type the exact room name to confirm deletion.")?;
    } else {
        let plain = response.choice == "approve" && response.text.is_empty() && response.name.is_empty();
        valid(plain, "Decline and start again to change the request.")?;
    }
    check(ctx, job)?;
    if deleting {
        job.set("confirmedDeletion", true);
    }
    Ok(())
}

fn apply(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    require(job.text("decision") == "approved", 403, "Approval required.")?;
    let plan = check(ctx, job)?;
    let operation = plan.pins["operation"].as_str().unwrap_or("");
    let name = plan.proposal["name"].as_str().unwrap_or("").to_string();
    if operation == "delete" {
        require(job.has("confirmedDeletion"), 403, "Type the exact room name to confirm deletion.")?;
        let id = plan.pins["id"].as_str().unwrap_or("");
        rooms::delete(ctx, id, plan.pins["version"].as_i64().unwrap_or(0), &name)?;
        step(job, "Removed the room and its contents", "Rooms");
        finish(ctx, job, "completed", &format!("Deleted {name}."))?;
        return Ok(Next::Rest);
    }
    let Some(data) = plan.room else { return stale() };
    let room = rooms::save(ctx, data, &job.id)?;
    job.set("roomLink", room.id.as_str()).set("roomVersion", room.version);
    let result = if operation == "create" {
        step(job, "Created the private room", "Rooms");
        let send = Send { thread: agents::main(ctx, &room)?.id, prompt: plan.brief, ..Send::default() };
        let mut first = submit(ctx, send, Submit::default())?;
        if !jobs::typed(job).contains(first.text("prompt")) {
            first.set("typed", "");
            ctx.save(&mut first)?;
        }
        job.set("briefJob", first.id);
        step(job, "Posted the reviewed brief as the requester", "Rooms");
        format!("Created {} and queued its first request.", room.text("name"))
    } else {
        step(job, "Applied the listed changes together", "Rooms");
        format!("Updated {}.", room.text("name"))
    };
    finish(ctx, job, "completed", &result)?;
    Ok(Next::Rest)
}

pub static MODULE: Module = Module {
    name: "room_requests",
    commands: &[
        Command { name: "create-room", run: |c, job, _, arg| prepare(c, job, "create-room", arg) },
        Command { name: "open-room", run: |c, job, _, arg| prepare(c, job, "open-room", arg) },
        Command { name: "change-room", run: |c, job, _, arg| prepare(c, job, "change-room", arg) },
        Command { name: "delete-room", run: |c, job, _, arg| prepare(c, job, "delete-room", arg) },
    ],
    hooks: &[Hook {
        on: |job| job.has("roomRequest"),
        choices: &["approve", "delete-room"],
        decide: Some(approve),
        apply: Some(&Phase { name: "", run: apply, done: |_, _, _| Ok(Next::Rest) }),
        ..Hook::NONE
    }],
    literal: Some(literal),
    ..Module::NONE
};

//! One request with several jobs that stand alone: each gets a thread of its own, they run side by
//! side, and the main chat keeps one line for each.
//!
//! A thread never gets more permission than the message it came from, and it uses that message's
//! model. Nothing here asks more than one run would: reading stays reading.

use agent_engine::Risk;
use serde_json::{Value, json};

use crate::entry::clip;
use crate::jobs::{self, Send, Submit, step, submit};
use crate::module::{Hook, Module, Tool, ToolContext, ToolOutput};
use crate::{Ctx, Entry, Error, Result, computer, history, now, valid};

const START: &str = "start_threads";
const MOST: usize = 5;

pub static MODULE: Module = Module {
    name: "beside",
    tools: Some(tools),
    hooks: &[
        Hook { on: |job| job.has("threads"), failed: Some(stop), ..Hook::NONE },
        Hook { on: |job| job.has("handedBy"), carry: Some(again), ..Hook::NONE },
    ],
    ..Module::NONE
};

/// Only the lead, on a message a person typed in a main chat.
fn may(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<bool> {
    let elsewhere = [
        "parentJob",
        "planJob",
        "schedule",
        "folderEvent",
        "handedBy",
        "delegatedBy",
        "pageTarget",
        "batchFind",
        "batch",
        "beside",
        "threads",
    ];
    if elsewhere.iter().any(|key| job.has(key)) || !agent.contains("tools", "Delegation") {
        return Ok(false);
    }
    let chat = ctx.get(job.text("thread"), "thread")?;
    let lead = match job.text("room") {
        "" => agent.has("lead") && agent.owner == ctx.actor,
        room => ctx.get(room, "room")?.text("lead") == agent.id,
    };
    Ok(lead && chat.text("type") == "main")
}

/// Who a thread can be given to: the room's members, or the person's own agents.
fn team(ctx: &Ctx, job: &Entry) -> Result<Vec<Entry>> {
    let mut agents = ctx.all("agent")?;
    agents.retain(|agent| !agent.has("archived"));
    match job.text("room") {
        "" => agents.retain(|agent| agent.owner == ctx.actor),
        room => {
            let room = ctx.get(room, "room")?;
            agents.retain(|agent| room.contains("agents", &agent.id));
        }
    }
    Ok(agents)
}

fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    if !may(ctx, agent, job)? {
        return Ok(vec![]);
    }
    let names: Vec<String> = team(ctx, job)?.iter().map(|a| a.text("name").into()).collect();
    let about = format!(
        "Only when one message asks for two or more separate jobs that do not need each other: start a thread for \
         each, side by side. Each thread sees only its own task, so say all it needs. Do not do those jobs yourself. \
         A thread can be yours or given to: {}.",
        names.join(", ")
    );
    let thread = json!({"type": "object", "required": ["title", "task"], "properties": {
        "title": {"type": "string", "description": "A few words"},
        "task": {"type": "string"},
        "member": {"type": "string", "description": "Who does it. Leave out to do it yourself."}}});
    let fields = json!({"type": "object", "required": ["threads"], "properties": {"threads": {"type": "array", "items": thread}}});
    let mut tool =
        Tool::new(START, "Start threads", Risk::Read, &about, fields, |ctx, input| Box::pin(start(ctx, input)));
    tool.outside = false;
    Ok(vec![tool])
}

async fn start(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    ctx.edit(move |ctx, job, scope| {
        let asked = input["threads"].as_array().cloned().unwrap_or_default();
        valid((2..=MOST).contains(&asked.len()), "Start between two and five threads.")?;
        valid(may(ctx, &scope.agent, job)?, "Threads cannot be started here.")?;
        let team = team(ctx, job)?;
        for (n, wanted) in asked.iter().enumerate() {
            let text = |key: &str| wanted[key].as_str().unwrap_or("").trim();
            let task = text("task").trim_start_matches(['@', '/']).trim();
            let title = clip(&text("title").replace(['\n', '\r'], " "), 80);
            valid(!task.is_empty() && !title.is_empty(), "Give each thread a title and a task.")?;
            let member = text("member").trim_start_matches('@').to_lowercase();
            let member = match member.as_str() {
                "" => scope.agent.clone(),
                name => team
                    .iter()
                    .find(|a| a.text("name").to_lowercase() == name)
                    .cloned()
                    .ok_or_else(|| Error::new(422, "Name a member from the list, or leave it out."))?,
            };
            // A title written after a note was read may quote it, and a thread's name cannot be hidden
            // when that note is locked.
            let title = match job.has("notes") {
                true => format!("Thread {} · {}", n + 1, member.text("name")),
                false => title,
            };
            let data = json!({
                "target": scope.thread.get("target"), "type": "side", "parent": scope.thread.id, "fork": [""],
                "cutoff": now(), "room": scope.thread.get("room"), "name": title, "job": "", "from": job.id,
                // The picked model stays for the whole chat.
                "model": job.text("model"), "effort": job.text("effort"), "closed": false,
            });
            let thread = ctx.create("thread", data, &scope.thread.scope)?;
            let send = Send {
                thread: thread.id.clone(),
                delegate: member.id.clone(),
                prompt: clip(task, 8000),
                ..Send::default()
            };
            let mut next = submit(ctx, send, Submit { aside: true, ..Submit::default() })?;
            let ceiling = jobs::narrower(job.text("permission"), next.text("permission"));
            next.set("permission", ceiling).set("handedBy", scope.agent.text("name")).set("beside", true);
            // The task was written from what this run had read, so that goes with it.
            let may = history::take_over(ctx, &mut next, job, &member, scope.room.as_ref())?;
            let name = member.text("name");
            valid(may, &format!("{name} may not read what this request used. Do that job yourself."))?;
            if job.has("readOutside") {
                next.set("readOutside", true);
                computer::outside(ctx, &next, None)?;
            }
            ctx.save(&mut next)?;
            job.push("threads", json!({"thread": thread.id, "job": next.id, "title": title}));
        }
        step(job, &format!("Started {} threads", asked.len()), "Delegate");
        ctx.save(job)?;
        let text = "They run in their own threads and answer there. Say in one short sentence that you started them.";
        Ok(ToolOutput { text: text.into(), ..ToolOutput::default() })
    })
    .await
}

/// Another try keeps what the first was held to: a task a model wrote stays one.
fn again(ctx: &Ctx, old: &mut Entry, new: &mut Entry) -> Result<()> {
    let agent = ctx.get(new.text("agent"), "agent")?;
    let room = if new.has("room") { Some(ctx.get(new.text("room"), "room")?) } else { None };
    let may = history::may_receive(ctx, old, &agent, room.as_ref())?;
    valid(may, "This agent may no longer read what the task was written from.")?;
    history::carry(ctx, new, old)?;
    let ceiling = jobs::narrower(old.text("permission"), new.text("permission"));
    new.set("permission", ceiling);
    for key in ["handedBy", "beside", "had", "request"] {
        if old.has(key) {
            new.set(key, old.get(key).clone());
        }
    }
    Ok(())
}

/// A request that stops takes its threads with it.
fn stop(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    for thread in job.items("threads") {
        if let Some(mut run) = ctx.load(thread["job"].as_str().unwrap_or(""))? {
            jobs::interrupt(ctx, &mut run, "The request it came from stopped.")?;
        }
    }
    Ok(())
}

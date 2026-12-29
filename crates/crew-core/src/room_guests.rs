//! Outside agents invited to a room. One sees only a message that starts with its name, so nothing
//! said before it joined, and nothing it was not addressed in, ever reaches it. Each message leaves
//! this computer, so it waits for the owner's yes on a card and is written into the record.

use std::path::Path;
use std::sync::Arc;

use regex::Regex;
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::jobs::{Respond, finish, step, validate_job, waiting};
use crate::module::{Hook, Module, Next, Phase};
use crate::store::Store;
use crate::{Ctx, Entry, Error, Result, model_run, now, outside, require, valid};

static SEND: Phase = Phase { name: "apply", run: send, done: answered };

pub static MODULE: Module = Module {
    name: "room-guests",
    hooks: &[Hook {
        on: |job| job.has("guest"),
        plan: Some(card),
        decide: Some(review),
        apply: Some(&SEND),
        ..Hook::NONE
    }],
    ..Module::NONE
};

/// The guests of a room being saved. Only the room's owner gets here.
pub fn invited(ctx: &Ctx, ids: &[String], room: Option<&Entry>, agents: &[String]) -> Result<Value> {
    let mut taken = Vec::new();
    for id in agents {
        taken.push(ctx.get(id, "agent")?.text("name").to_lowercase());
    }
    let before = room.map(|room| room.items("guests").to_vec()).unwrap_or_default();
    let mut found = Vec::new();
    for id in ids {
        let agent = ctx.own(id, "outside")?;
        let name = agent.text("name");
        let free = !taken.contains(&name.to_lowercase());
        valid(free, &format!("Someone in this room is already called {name}."))?;
        taken.push(name.to_lowercase());
        let since = before.iter().find(|g| g["id"] == id.as_str()).and_then(|g| g["since"].as_i64());
        let host = url::Url::parse(agent.text("endpoint")).ok().and_then(|url| url.host_str().map(str::to_owned));
        found.push(json!({"id": id, "name": name, "host": host, "since": since.unwrap_or_else(now)}));
    }
    Ok(found.into())
}

/// The guest a message starts with, if any.
pub fn addressed(room: &Entry, text: &str) -> Option<(String, String)> {
    room.items("guests").iter().find_map(|guest| {
        let name = guest["name"].as_str()?;
        let pattern = format!(r"(?i)^@{}(?:[:,\s]|$)", regex::escape(name));
        let mention = Regex::new(&pattern).is_ok_and(|mention| mention.is_match(text));
        mention.then(|| (guest["id"].as_str().unwrap_or("").to_string(), name.to_string()))
    })
}

/// Takes a disconnected agent out of the rooms it was in.
pub fn removed(ctx: &Ctx, id: &str) -> Result<()> {
    for mut room in ctx.all("room")? {
        let guests = room.items("guests");
        let kept: Vec<Value> = guests.iter().filter(|g| g["id"] != id).cloned().collect();
        if kept.len() != guests.len() {
            room.set("guests", kept);
            ctx.save(&mut room)?;
        }
    }
    Ok(())
}

/// The agent the message goes to, while it is still in the room and still the person's own.
fn guest(ctx: &Ctx, job: &mut Entry) -> Result<Entry> {
    let room = validate_job(ctx, job)?.room;
    let id = job.text("guest");
    let here = room.is_some_and(|r| r.owner == ctx.actor && r.items("guests").iter().any(|g| g["id"] == id));
    require(here, 409, "That outside agent is no longer in this room.")?;
    require(job.text("permission") != "Read only", 403, "Read only cannot send a message outside Mercury.")?;
    ctx.own(id, "outside")
}

fn message(text: &str) -> Result<()> {
    valid(!text.trim().is_empty() && text.chars().count() <= 6000, "An outside agent takes up to 6,000 characters.")
}

fn card(ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let agent = guest(ctx, job)?;
    let text = job.text("prompt").to_string();
    message(&text)?;
    let name = format!("Send to {}", agent.text("name"));
    job.set("proposal", json!({"tool": "guest", "name": name, "text": text}));
    let title = format!("Send this to {} at {}? It leaves this Mac.", agent.text("name"), agent.text("endpoint"));
    waiting(ctx, job, "approval", &title)?;
    Ok(Next::Rest)
}

fn review(ctx: &Ctx, job: &mut Entry, p: &Respond) -> Result<()> {
    guest(ctx, job)?;
    if p.choice == "edit" { message(&p.text) } else { Ok(()) }
}

fn send(store: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let agent = guest(ctx, job)?;
    let prompt = job.get("proposal")["text"].as_str().unwrap_or("").to_string();
    message(&prompt)?;
    // Its sign-in, for a server that asks for one.
    let access = outside::access(store.path().parent().unwrap_or_else(|| Path::new("")), &agent.view())?;
    let (store, actor, config) = (store.clone(), ctx.actor.clone(), ctx.config.clone());
    let (endpoint, name) = (agent.text("endpoint").to_string(), agent.text("name").to_string());
    step(job, &format!("Sending to {name}"), "Outside agent");
    ctx.save(job)?;
    Ok(Next::Spawn(Box::pin(async move {
        let words = json!(prompt);
        let act = Act { kind: "send", agent: &name, destination: &endpoint, ..Act::default() };
        let note = |act: Act| store.write(|db| actions::append(db, &actor, &act));
        let mut left = false;
        let question = outside::Message { prompt: crate::fields::Text::new(&prompt) };
        let result = outside::ask(&config, &endpoint, &question, &access, || {
            note(Act { arguments: Some(&words), decision: "approved by you", outcome: "started", ..act })?;
            left = true;
            Ok(())
        })
        .await;
        if left {
            let outcome = if result.is_ok() { "done" } else { "failed or unknown" };
            if let Err(error) = note(Act { outcome, ..act }) {
                tracing::warn!("how a message ended was not recorded: {error}");
            }
        }
        result.map(Value::String)
    })))
}

/// What came back is words from elsewhere: it is screened before anyone's model reads it.
fn answered(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    match result {
        Ok(reply) => {
            let reply = model_run::screened(reply.as_str().unwrap_or(""), &mut 0);
            let text = format!("{} answered from outside Mercury:\n\n{reply}", job.text("agentName"));
            finish(ctx, job, "completed", &text)?;
        }
        Err(error) => {
            // After a restart it may have arrived, so it is never sent again by itself.
            job.set("unconfirmed", true);
            finish(ctx, job, "failed", &Error::to_string(&error))?;
        }
    }
    Ok(Next::Rest)
}

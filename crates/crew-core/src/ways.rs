//! Ways of working a room can follow besides Department. Each is a plan with roles, and the steps a
//! person has to say yes to are tasks for that person. `/way` puts one on a card without a model.

use serde_json::{Value, json};

use crate::jobs::validate_job;
use crate::module::{Command, Module, Next};
use crate::{Ctx, Entry, Result, valid, work_plan};

pub static MODULE: Module =
    Module { name: "ways", commands: &[Command { name: "way", run: start }], ..Module::NONE };

struct Step {
    /// The person who owns the room. Otherwise an agent, taken in the order of the room.
    person: bool,
    what: &'static str,
    done: &'static str,
}

const fn agent(what: &'static str, done: &'static str) -> Step {
    Step { person: false, what, done }
}

const fn yes(what: &'static str, done: &'static str) -> Step {
    Step { person: true, what, done }
}

/// Each step comes after the one before it.
const WAYS: &[(&str, &[Step])] = &[
    ("content", &[
        agent("Write down the idea, who it is for and the one point it makes", "audience and point are each one sentence"),
        agent("Draft the piece", "a full draft exists and names its sources"),
        agent("Edit the draft for facts and tone", "every claim is checked or marked unchecked"),
        yes("Approve the final text before it goes anywhere", "you have read it and said yes"),
    ]),
    ("client", &[
        agent("Summarize what the client asked for and what is unclear", "scope, dates and open questions are listed"),
        yes("Confirm the scope", "you agree the scope is right"),
        agent("Plan the work and draft the first deliverable", "a draft and a list of next dates exist"),
        agent("Check the deliverable against the scope", "each scope line is covered or named as missing"),
        yes("Approve it before it is sent to the client", "you have said yes"),
    ]),
    ("money", &[
        agent("List what came in, what went out and what is overdue this week", "each figure names its source"),
        agent("Point out what changed and what needs a decision", "each point has its figure"),
        yes("Read the check and decide what to do", "each decision is noted"),
    ]),
];

/// The lines of one way for the agents of a room, in their order.
fn lines(steps: &[Step], names: &[String], owner: &str, about: &str) -> String {
    let mut next = 0;
    let line = |(i, step): (usize, &Step)| {
        let who = if step.person {
            owner.to_string()
        } else {
            next += 1;
            names[(next - 1) % names.len()].clone()
        };
        let what = if i == 0 && !about.is_empty() { format!("{}: {about}", step.what) } else { step.what.into() };
        let after = if i == 0 { String::new() } else { format!(" | after: {i}") };
        format!("{}. {who}: {what} | done when: {}{after}", i + 1, step.done)
    };
    steps.iter().enumerate().map(line).collect::<Vec<_>>().join("\n")
}

fn start(ctx: &Ctx, job: &mut Entry, _: &Entry, arg: &str) -> Result<Next> {
    let scope = validate_job(ctx, job)?;
    valid(job.text("permission") != "Read only", "Read only cannot start a plan.")?;
    let room = scope.room.filter(|room| room.text("lead") == scope.agent.id);
    valid(room.is_some(), "Ask the room lead for a way of working.")?;
    let Some(room) = room else { return Ok(Next::Rest) };
    let (name, about) = arg.trim().split_once(' ').unwrap_or((arg.trim(), ""));
    let way = WAYS.iter().find(|way| way.0 == name);
    valid(way.is_some(), "Write /way content, /way client or /way money, then what it is about.")?;
    let Some((_, steps)) = way else { return Ok(Next::Rest) };
    let mut names = Vec::new();
    for id in room.strings("agents") {
        names.push(ctx.get(&id, "agent")?.text("name").to_string());
    }
    let about = about.replace(['|', '\n'], " ");
    let owner = if room.owner == crate::workspaces::LOCAL { "You" } else { &room.owner };
    let text = lines(steps, &names, owner, about.trim());
    let plan: Value = json!(text);
    job.set("planTasks", plan);
    work_plan::card(ctx, job, "")?;
    Ok(Next::Rest)
}

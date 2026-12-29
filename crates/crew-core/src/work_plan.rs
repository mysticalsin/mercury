//! A larger job as a plan on a card: who does what, in what order, and how to tell it is done.
//!
//! The person edits the lines and starts it. Agent tasks run side by side up to the room's limit,
//! each result is checked against its own line, and one report ends it. Everything it needs is on
//! the run, so it goes on after a restart. Stop ends all of it.

use std::sync::Arc;

use regex::Regex;
use serde_json::{Value, json};

use crate::entry::clip;
use crate::jobs::{self, Respond, Send, Submit, finish, step, submit, validate_job, waiting};
use crate::module::{Command, Hook, Module, Next, Phase, Tool, ToolContext, ToolOutput};
use crate::store::Store;
use crate::{Ctx, Entry, Error, Result, board, history, model_run, now, room_tasks, valid};

pub const PROPOSE: &str = "propose_plan";
const MOST: usize = 8;
const LATE: i64 = 30 * 60 * 1000;
const FORMAT: &str = "1. Name: what to do | done when: how to tell | after: 2";

static START: Phase = Phase { name: "apply", run: begin, done: |_, _, _| Ok(Next::Rest) };

pub static MODULE: Module = Module {
    name: "work-plan",
    tools: Some(tools),
    commands: &[Command { name: "plan-first", run: plan_first }],
    phases: &[Phase { name: "team", run: advance, done: |_, _, _| Ok(Next::Rest) }],
    hooks: &[
        Hook {
            on: |job| job.has("planCheck"),
            // A check reads one result and answers once. It is never offered tools.
            reply: Some(|ctx, job, reply| finish(ctx, job, "completed", reply)),
            ..Hook::NONE
        },
        Hook {
            on: |job| job.has("planTasks"),
            decide: Some(review),
            apply: Some(&START),
            failed: Some(stop),
            ..Hook::NONE
        },
    ],
    ..Module::NONE
};

/// One line of the plan.
#[derive(Debug, PartialEq)]
struct Line {
    who: String,
    what: String,
    done: String,
    after: Vec<usize>,
}

fn parse(text: &str) -> Result<Vec<Line>> {
    let pattern = Regex::new(
        r"(?i)^\s*(\d+)\.\s*([^:|]+?)\s*:\s*([^|]+?)\s*\|\s*done when:\s*([^|]+?)\s*(?:\|\s*after:\s*([\d ,]+))?\s*$",
    )
    .map_err(|_| Error::new(500, "The plan could not be read."))?;
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    valid((1..=MOST).contains(&lines.len()), "A plan has one to eight tasks, one per line.")?;
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let number = i + 1;
        let form = format!("Write line {number} like this: {FORMAT}");
        let parts = pattern.captures(line).ok_or_else(|| Error::new(422, form.clone()))?;
        valid(parts[1].parse() == Ok(number), "Number the tasks 1, 2, 3 and so on.")?;
        let after = parts.get(5).map_or("", |m| m.as_str());
        let after: Vec<usize> = after.split([',', ' ']).filter_map(|n| n.parse().ok()).collect();
        let earlier = after.iter().all(|n| (1..number).contains(n));
        valid(earlier, &format!("Task {number} can only come after an earlier task."))?;
        found.push(Line { who: parts[2].into(), what: parts[3].into(), done: parts[4].into(), after });
    }
    Ok(found)
}

/// Who can be given a task here: agents by name, and in a room also its people.
fn team(ctx: &Ctx, job: &Entry) -> Result<(Vec<Entry>, Vec<String>)> {
    if job.has("room") {
        let room = ctx.get(job.text("room"), "room")?;
        let mut agents = Vec::new();
        for id in room.strings("agents") {
            agents.push(ctx.get(&id, "agent")?);
        }
        let mut people = room.strings("members");
        people.insert(0, room.owner.clone());
        return Ok((agents, people));
    }
    let own = ctx.get(job.text("agent"), "agent")?;
    let mut agents = vec![own.clone()];
    if own.contains("tools", "Delegation") {
        let others = ctx.all("agent")?.into_iter();
        agents.extend(others.filter(|a| a.id != own.id && a.owner == ctx.actor && !a.has("archived")));
    }
    Ok((agents, vec![ctx.actor.clone()]))
}

/// The agent or the person a line names.
fn who(agents: &[Entry], people: &[String], name: &str) -> Result<(String, String)> {
    let wanted = name.trim().trim_start_matches('@').to_lowercase();
    if let Some(agent) = agents.iter().find(|a| a.text("name").to_lowercase() == wanted) {
        return Ok((agent.id.clone(), String::new()));
    }
    let person = if wanted == "you" { people.first() } else { people.iter().find(|p| p.to_lowercase() == wanted) };
    let person = person.ok_or_else(|| Error::new(422, format!("Nobody here is called {name}.")))?;
    Ok((String::new(), person.clone()))
}

fn may_plan(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<bool> {
    let elsewhere = ["parentJob", "planJob", "boardRun", "schedule", "folderEvent", "handedBy", "delegatedBy", "pageTarget"];
    if elsewhere.iter().any(|key| job.has(key)) || job.text("permission") == "Read only" {
        return Ok(false);
    }
    if job.has("planFirst") {
        return Ok(true);
    }
    let lead = job.has("room") && ctx.get(job.text("room"), "room")?.text("lead") == agent.id;
    Ok(lead && agent.contains("tools", "Delegation"))
}

fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    if !may_plan(ctx, agent, job)? {
        return Ok(vec![]);
    }
    let (agents, people) = team(ctx, job)?;
    let people = people.iter().map(|p| if p == crate::workspaces::LOCAL { "You" } else { p.as_str() });
    let names: Vec<&str> = agents.iter().map(|a| a.text("name")).chain(people).collect();
    let about = format!(
        "Propose a plan for a larger job. The person edits and starts it, and nothing runs before that. \
         Give up to eight tasks in order. Who can do them: {}.",
        names.join(", ")
    );
    let task = json!({"type": "object", "required": ["who", "what", "done_when"], "properties": {
        "who": {"type": "string"}, "what": {"type": "string"},
        "done_when": {"type": "string", "description": "How one can tell it is done"},
        "after": {"type": "array", "items": {"type": "integer"}, "description": "Numbers of the tasks before it"}}});
    let fields = json!({"type": "object", "required": ["tasks"],
        "properties": {"tasks": {"type": "array", "items": task}}});
    let mut tool = Tool::new(PROPOSE, "Propose a plan", agent_engine::Risk::Read, &about, fields, |ctx, input| {
        Box::pin(draft(ctx, input))
    });
    tool.outside = false;
    Ok(vec![tool])
}

fn flat(value: &Value) -> String {
    let text = value.as_str().unwrap_or("").replace(['|', '\n', '\r'], " ");
    clip(text.trim(), 600)
}

async fn draft(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    ctx.edit(move |ctx, job, _| {
        let tasks = input["tasks"].as_array().cloned().unwrap_or_default();
        let lines: Vec<String> = tasks
            .iter()
            .enumerate()
            .map(|(i, task)| {
                let numbers = task["after"].as_array().into_iter().flatten().filter_map(Value::as_i64);
                let after: Vec<String> = numbers.map(|n| n.to_string()).collect();
                let after = if after.is_empty() { String::new() } else { format!(" | after: {}", after.join(", ")) };
                let (who, what, done) = (flat(&task["who"]), flat(&task["what"]), flat(&task["done_when"]));
                // The address of the person who is not signed in to anything is never a name.
                let who = if who.eq_ignore_ascii_case(crate::workspaces::LOCAL) { "You".into() } else { who };
                format!("{}. {who}: {what} | done when: {done}{after}", i + 1)
            })
            .collect();
        let text = lines.join("\n");
        let (agents, people) = team(ctx, job)?;
        for line in parse(&text)? {
            who(&agents, &people, &line.who)?;
        }
        job.set("planTasks", text);
        ctx.save(job)?;
        let text = "The plan is ready for the person to edit and start. Do not do the tasks yourself.";
        Ok(ToolOutput { text: text.into(), ..ToolOutput::default() })
    })
    .await
}

/// Puts the proposed lines on the card.
pub fn card(ctx: &Ctx, job: &mut Entry, reply: &str) -> Result<()> {
    let text = job.text("planTasks").to_string();
    if !reply.trim().is_empty() {
        step(job, &clip(reply.trim(), 2000), "Plan");
    }
    job.set("proposal", json!({"tool": "plan", "name": "Plan", "text": text}));
    waiting(ctx, job, "approval", "Start this plan?")
}

/// `Plan first` in a chat.
fn plan_first(ctx: &Ctx, job: &mut Entry, agent: &Entry, prompt: &str) -> Result<Next> {
    valid(!prompt.trim().is_empty(), "Say what you want planned after /plan-first.")?;
    valid(job.text("model") != jobs::LOCAL, "Plan first needs a connected model.")?;
    valid(job.text("permission") != "Read only", "Read only cannot start a plan.")?;
    job.set("planFirst", true);
    let scope = validate_job(ctx, job)?;
    let skill = format!(
        "The person asked {} for a plan first. Call {PROPOSE} once with the tasks. Do none of them now.",
        agent.text("name")
    );
    model_run::request(ctx, job, &scope, "", &skill)
}

/// Refuses lines that cannot be run, before they are saved or started.
fn review(ctx: &Ctx, job: &mut Entry, p: &Respond) -> Result<()> {
    let text = if p.choice == "edit" { p.text.clone() } else {
        job.get("proposal")["text"].as_str().unwrap_or("").to_string()
    };
    let (agents, people) = team(ctx, job)?;
    for line in parse(&text)? {
        who(&agents, &people, &line.who)?;
    }
    Ok(())
}

fn begin(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let text = job.get("proposal")["text"].as_str().unwrap_or("").to_string();
    let (agents, people) = team(ctx, job)?;
    let mut tasks = Vec::new();
    for line in parse(&text)? {
        let (agent, person) = who(&agents, &people, &line.who)?;
        // In a room every task is a card on its board, which takes the proof and has it checked.
        let card = match job.has("room") {
            true => board::plan_card(ctx, job, &line.what, &line.done, &agent, &person)?,
            false => String::new(),
        };
        tasks.push(json!({"name": line.who, "agent": agent, "person": person, "what": line.what,
            "done": line.done, "after": line.after, "job": "", "check": "", "task": "", "card": card, "late": false}));
    }
    let count = tasks.len();
    job.set("plan", tasks).set("phase", "team").set("planStarted", now());
    step(job, &format!("Started a plan with {count} task{}", if count == 1 { "" } else { "s" }), "Plan");
    ctx.save(job)?;
    Ok(Next::Rest)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Waiting,
    Running,
    /// Done, and the check agreed or there is nothing a check can read.
    Done,
    /// The check did not agree, and on a board a person dropped it after that.
    Short,
    Failed,
}

fn text_of<'a>(task: &'a Value, key: &str) -> &'a str {
    task[key].as_str().unwrap_or("")
}

fn state(ctx: &Ctx, task: &Value) -> Result<State> {
    if !text_of(task, "card").is_empty() {
        let card = ctx.get(text_of(task, "card"), "boardCard")?;
        let given = !text_of(task, "job").is_empty() || !text_of(task, "task").is_empty();
        return Ok(match card.text("state") {
            "done" => State::Done,
            "dropped" if card.has("reason") => State::Short,
            "dropped" => State::Failed,
            // A card that waits for a person is under way too: the plan goes on with their yes.
            _ if given => State::Running,
            _ => State::Waiting,
        });
    }
    if !text_of(task, "task").is_empty() {
        let item = ctx.get(text_of(task, "task"), "roomTask")?;
        return Ok(match item.text("state") {
            "completed" => State::Done,
            "cancelled" => State::Failed,
            _ => State::Running,
        });
    }
    if text_of(task, "job").is_empty() {
        return Ok(State::Waiting);
    }
    let job = ctx.get(text_of(task, "job"), "job")?;
    if jobs::is_active(&job) {
        return Ok(State::Running);
    }
    if job.text("status") != "completed" {
        return Ok(State::Failed);
    }
    let check = text_of(task, "check");
    if check.is_empty() {
        return Ok(State::Running);
    }
    let check = ctx.get(check, "job")?;
    if jobs::is_active(&check) {
        return Ok(State::Running);
    }
    let passed = check.text("status") == "completed" && matches!(board::verdict(check.text("result")), Some((true, _)));
    Ok(if passed { State::Done } else { State::Short })
}

fn result_of(ctx: &Ctx, task: &Value) -> Result<String> {
    if !text_of(task, "task").is_empty() {
        let item = ctx.get(text_of(task, "task"), "roomTask")?;
        let note = item.items("events").last().and_then(|e| e["note"].as_str()).unwrap_or("").to_string();
        return Ok(note);
    }
    if text_of(task, "job").is_empty() {
        return Ok(String::new());
    }
    Ok(ctx.get(text_of(task, "job"), "job")?.text("result").to_string())
}

/// Words an earlier run wrote, under their heading, for a later run to read.
pub(crate) type Earlier = (String, Entry);

/// A run of one agent for the plan. What it is given to read is kept apart from its prompt, and
/// takes along everything that was read to write it.
pub(crate) fn child(ctx: &Ctx, parent: &Entry, agent: &str, prompt: String, earlier: &[Earlier]) -> Result<Entry> {
    let send = Send { thread: parent.text("thread").into(), delegate: agent.into(), prompt, ..Send::default() };
    let mut job = submit(ctx, send, Submit { aside: true, ..Submit::default() })?;
    let ceiling = jobs::narrower(parent.text("permission"), job.text("permission"));
    job.set("permission", ceiling).set("planJob", parent.id.as_str());
    let receiver = ctx.get(agent, "agent")?;
    let room = if job.has("room") { Some(ctx.get(job.text("room"), "room")?) } else { None };
    let mut given = Vec::new();
    for (head, source) in earlier {
        let text = if history::may_receive(ctx, source, &receiver, room.as_ref())? {
            history::carry(ctx, &mut job, source)?;
            clip(source.text("result"), 8000)
        } else {
            "Not shown: you may not read what it used.".into()
        };
        given.push(format!("{head}\n{text}"));
    }
    if !given.is_empty() {
        job.set("given", given.join("\n\n"));
    }
    // The lines of the plan were written by a run that may have read more than this agent may.
    history::carry(ctx, &mut job, parent)?;
    if !history::may_receive(ctx, parent, &receiver, room.as_ref())? {
        let why = format!("{} may not read what this plan was made from.", receiver.text("name"));
        finish(ctx, &mut job, "failed", &why)?;
    }
    Ok(job)
}

/// How many tasks may run side by side: the room's own limit when it has one.
fn limit(ctx: &Ctx, job: &Entry) -> Result<usize> {
    let flows = ctx.all("workflow")?;
    let flow = flows.iter().find(|f| !job.text("room").is_empty() && f.text("room") == job.text("room"));
    Ok(flow.and_then(|f| f.get("spec")["parallel"].as_u64()).map_or(3, |n| n as usize))
}

/// Saves the run only when something starts, is late or ends, so waiting costs no writes.
fn advance(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let lead = validate_job(ctx, job)?.agent;
    let mut tasks = job.items("plan").to_vec();
    let mut changed = false;
    // A card that came back is done again by a new run, and the card knows which check agreed.
    for task in tasks.iter_mut() {
        if let Some(card) = ctx.load(text_of(task, "card"))? {
            for key in ["job", "check"] {
                let now = card.text(key);
                if !now.is_empty() && now != text_of(task, key) {
                    task[key] = now.into();
                    changed = true;
                }
            }
        }
    }
    // Check what came back, each against its own line. In a room the board does this.
    for (i, task) in tasks.iter_mut().enumerate() {
        if !text_of(task, "card").is_empty() {
            continue;
        }
        if text_of(task, "job").is_empty() {
            continue;
        }
        if !text_of(task, "check").is_empty() {
            let check = ctx.get(text_of(task, "check"), "job")?;
            let unclear = check.text("status") == "completed" && board::verdict(check.text("result")).is_none();
            if unclear && !check.has("askedAgain") {
                task["check"] = board::ask_again(ctx, &check)?.id.into();
                changed = true;
            }
            continue;
        }
        let done = ctx.get(text_of(task, "job"), "job")?;
        if done.text("status") != "completed" {
            continue;
        }
        let prompt = format!(
            "Check result {} of the plan. It is done when: {}\nAnswer PASS or FAIL as the first word, then one \
             sentence why.",
            i + 1,
            text_of(task, "done"),
        );
        let mut check = child(ctx, job, &lead.id, prompt, &[("Result:".into(), done)])?;
        check.set("planCheck", true);
        ctx.save(&mut check)?;
        task["check"] = check.id.as_str().into();
        changed = true;
    }
    let states = tasks.iter().map(|task| state(ctx, task)).collect::<Result<Vec<_>>>()?;
    let ready: Vec<usize> = (0..tasks.len())
        .filter(|&i| states[i] == State::Waiting)
        .filter(|&i| {
            let after = tasks[i]["after"].as_array().cloned().unwrap_or_default();
            after.iter().all(|n| {
                let at = n.as_u64().unwrap_or(0) as usize;
                states.get(at.wrapping_sub(1)) == Some(&State::Done)
            })
        })
        .collect();
    let busy = (0..tasks.len()).filter(|&i| states[i] == State::Running && text_of(&tasks[i], "task").is_empty());
    let mut free = limit(ctx, job)?.saturating_sub(busy.count());
    for i in ready.iter().copied() {
        let task = tasks[i].clone();
        let (agent, person) = (text_of(&task, "agent"), text_of(&task, "person"));
        let what = text_of(&task, "what");
        let mut earlier: Vec<Earlier> = Vec::new();
        for n in task["after"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            let before = &tasks[n as usize - 1];
            // A person's step left a room task with their note.
            let source = if text_of(before, "job").is_empty() {
                let mut note = ctx.get(text_of(before, "task"), "roomTask")?;
                note.set("result", result_of(ctx, before)?);
                note
            } else {
                ctx.get(text_of(before, "job"), "job")?
            };
            earlier.push((format!("Result of task {n}:"), source));
        }
        if !person.is_empty() {
            // In a private chat there is nobody to hand it to: it stays the person's own.
            if !job.has("room") {
                continue;
            }
            let text = format!("It is done when: {}", text_of(&task, "done"));
            let item = room_tasks::give(ctx, job.text("room"), person, &clip(what, 180), &text)?;
            board::given(ctx, text_of(&task, "card"), &item.id)?;
            tasks[i]["task"] = item.id.into();
        } else {
            if free == 0 {
                continue;
            }
            free -= 1;
            let prompt = format!("Task {} of a plan: {what}\nIt is done when: {}", i + 1, text_of(&task, "done"));
            let mut next = child(ctx, job, agent, prompt, &earlier)?;
            ctx.save(&mut next)?;
            if !text_of(&task, "card").is_empty() {
                board::working(ctx, text_of(&task, "card"), &next)?;
            }
            tasks[i]["job"] = next.id.into();
        }
        step(job, &format!("Task {} to {}", i + 1, text_of(&task, "name")), "Plan");
        changed = true;
    }
    // A late task is said once.
    for (i, task) in tasks.iter_mut().enumerate() {
        if task["late"] == true || text_of(task, "job").is_empty() {
            continue;
        }
        let next = ctx.get(text_of(task, "job"), "job")?;
        let held = next.text("status") == "waiting";
        let decides = ctx.load(text_of(task, "card"))?.is_some_and(|card| card.has("decide"));
        if decides || jobs::is_active(&next) && (held || now() - next.created > LATE) {
            let why = match (decides, held) {
                (true, _) => "waits for a yes on the board",
                (_, true) => "needs you",
                _ => "is taking more than half an hour",
            };
            step(job, &format!("Task {} of {} {why}", i + 1, text_of(task, "name")), "Plan");
            task["late"] = true.into();
            changed = true;
        }
    }
    let states = tasks.iter().map(|task| state(ctx, task)).collect::<Result<Vec<_>>>()?;
    let running = states.contains(&State::Running);
    if changed || running {
        if changed {
            job.set("plan", tasks);
            ctx.save(job)?;
        }
        return Ok(Next::Rest);
    }
    let report = report(ctx, &tasks, &states)?;
    // The report quotes the results, so it takes along what they were written from.
    for task in &tasks {
        for key in ["job", "check"] {
            if let Some(source) = ctx.load(text_of(task, key))? {
                history::carry(ctx, job, &source)?;
            }
        }
    }
    step(job, &format!("{} wrote the report", lead.text("name")), "Plan");
    finish(ctx, job, "completed", &report)?;
    Ok(Next::Rest)
}

fn report(ctx: &Ctx, tasks: &[Value], states: &[State]) -> Result<String> {
    let (mut done, mut missing, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (task, state)) in tasks.iter().zip(states).enumerate() {
        let head = format!("{}. {}: {}", i + 1, text_of(task, "name"), text_of(task, "what"));
        let result = clip(&result_of(ctx, task)?, 4000);
        match state {
            State::Done => done.push(format!("{head}\n{result}")),
            State::Short => {
                let why = match ctx.load(text_of(task, "card"))? {
                    Some(card) => card.text("reason").to_string(),
                    None => ctx.get(text_of(task, "check"), "job")?.text("result").to_string(),
                };
                missing.push(format!("{head}\nNot shown to meet: {}. {}", text_of(task, "done"), why.trim()));
            }
            State::Failed => failed.push(format!("{head}\n{result}")),
            _ if !text_of(task, "person").is_empty() => missing.push(format!("{head}\nYours to do.")),
            _ => missing.push(format!("{head}\nNot started, because a task before it did not finish.")),
        }
    }
    let part = |title: &str, lines: Vec<String>| {
        let body = if lines.is_empty() { "Nothing.".into() } else { lines.join("\n\n") };
        format!("## {title}\n\n{body}")
    };
    let report = [part("Done", done), part("Missing", missing), part("Failed", failed)].join("\n\n");
    Ok(clip(&report, 50_000))
}

/// Stop, or any other end that is not the report, takes every task with it.
fn stop(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    for task in job.items("plan") {
        for key in ["job", "check"] {
            if let Some(mut next) = ctx.load(text_of(task, key))? {
                jobs::interrupt(ctx, &mut next, "The plan stopped.")?;
            }
        }
        room_tasks::close(ctx, text_of(task, "task"), "The plan stopped.")?;
        board::drop_card(ctx, text_of(task, "card"), "The plan stopped.")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_back_as_written() {
        let text = "1. Nora: Draft the note | done when: it names the date\n2. Sam: Check it | done when: ok | after: 1";
        let lines = parse(text).unwrap();
        assert_eq!(lines[1].after, [1]);
        assert_eq!(lines[0].who, "Nora");
        assert!(parse("1. Nora: no done line").is_err());
        assert!(parse("1. Nora: x | done when: y | after: 2").is_err());
    }
}

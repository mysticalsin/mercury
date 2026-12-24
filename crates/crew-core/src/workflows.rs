//! Standing work in a room. Every configuration change is proposed and versioned.
//!
//! These are bounded, read-only processing steps with an optional new-page review. Each agent turn
//! runs through the same durable queue and permission boundary as an individual chat. There is no
//! arbitrary code, external transport or auto-save.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::fields::{Edit, Line, List, Text, Whole, parse};
use crate::jobs::{self, LOCAL, Scope, Send, Submit, finish, step, validate_job, waiting};
use crate::module::{Hook, Phase};
use crate::{Action, Command, Ctx, Entry, Module, Next, Result, Store, agents, brain, model_run, now, runner};
use crate::valid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Task {
    #[default]
    #[serde(rename = "Find passages")]
    Passages,
    #[serde(rename = "Action items")]
    Actions,
    Summarize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Delivery {
    #[default]
    #[serde(rename = "Return to chat")]
    Chat,
    #[serde(rename = "Review a page")]
    Page,
}

fn department() -> Text<1, 90> {
    Text::new("Department")
}

fn one() -> Whole<1, 3> {
    Whole(1)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    #[serde(default = "department")]
    name: Text<1, 90>,
    workers: List<Line, 1, 12>,
    reviewer: Line,
    #[serde(default = "one")]
    parallel: Whole<1, 3>,
    #[serde(default)]
    task: Task,
    #[serde(default)]
    delivery: Delivery,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    room: Line,
    revision: i64,
    #[serde(default)]
    spec: Option<Spec>,
    #[serde(default)]
    restore: Line,
    #[serde(default)]
    resume: bool,
}

fn current(ctx: &Ctx, room: &str) -> Result<Option<Entry>> {
    Ok(ctx.all("workflow")?.into_iter().find(|flow| flow.text("room") == room))
}

/// The owner of a room can pause all of its standing work.
pub fn paused(ctx: &Ctx, room: &str) -> Result<bool> {
    Ok(!room.is_empty() && current(ctx, room)?.is_some_and(|flow| flow.has("paused")))
}

fn workers(spec: &Value) -> Vec<String> {
    spec["workers"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

fn reviewer(spec: &Value) -> &str {
    spec["reviewer"].as_str().unwrap_or("")
}

fn check(ctx: &Ctx, room: &Entry, spec: &Value) -> Result<()> {
    let (mut people, roles) = (workers(spec), workers(spec));
    people.extend([reviewer(spec).to_string(), room.text("lead").to_string()]);
    valid(people.iter().all(|p| room.contains("agents", p)), "Choose agents who are still in this room.")?;
    let unique = roles.iter().collect::<std::collections::HashSet<_>>().len() == roles.len();
    valid(unique, "Select each worker once.")?;
    valid(!roles.iter().any(|r| r == reviewer(spec)), "Choose a reviewer who is not doing the work.")?;
    for id in &people {
        let person = agents::available(ctx, id)?;
        valid(!room.has("shared") || person.scope == "workspace", "Choose shared specialists.")?;
    }
    let lead = agents::available(ctx, room.text("lead"))?;
    valid(lead.contains("tools", "Delegation"), "The lead needs Delegation.")?;
    if spec["delivery"] == "Review a page" {
        let writes = lead.contains("tools", "Artifacts")
            && room.text("permission") != "Read only"
            && lead.text("permission") != "Read only";
        valid(writes, "Choose Return to chat for a read-only room.")?;
    }
    Ok(())
}

fn propose(ctx: &Ctx, p: Proposal) -> Result<Entry> {
    let room = ctx.own(&p.room, "room")?;
    let flow = current(ctx, &room.id)?;
    valid(flow.as_ref().map_or(0, |f| f.version) == p.revision, "The workflow changed. Reopen it.")?;
    let chosen = usize::from(p.spec.is_some()) + usize::from(!p.restore.is_empty()) + usize::from(p.resume);
    valid(chosen == 1, "Choose one workflow change.")?;
    let open = ctx.all("workflowProposal")?;
    let pending = open.iter().any(|plan| plan.text("room") == room.id && plan.text("state") == "pending");
    valid(!pending, "Decide the open change first.")?;
    let (spec, intent) = if p.resume {
        let flow = flow.as_ref().filter(|f| f.has("paused"));
        valid(flow.is_some(), "This workflow is not paused.")?;
        (flow.map_or(Value::Null, |f| f.get("spec").clone()), "Resume".to_string())
    } else if !p.restore.is_empty() {
        let version = ctx.get(&p.restore, "workflowVersion")?;
        valid(flow.is_some() && version.text("room") == room.id, "Pick a version in this room.")?;
        (version.get("spec").clone(), format!("Bring back v{}", version.int("number")))
    } else {
        let intent = if flow.is_some() { "Change" } else { "Start" };
        (serde_json::to_value(&p.spec)?, intent.to_string())
    };
    check(ctx, &room, &spec)?;
    let data = json!({
        "room": room.id, "state": "pending", "spec": spec, "intent": intent, "base": p.revision,
        "roomRevision": room.version, "lead": room.get("lead"),
    });
    ctx.create("workflowProposal", data, "room")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    id: Line,
    version: i64,
    accept: bool,
}

fn decide(ctx: &Ctx, p: Decision) -> Result<Entry> {
    let mut plan = ctx.own_at(&p.id, "workflowProposal", p.version)?;
    let room = ctx.own(plan.text("room"), "room")?;
    valid(plan.text("state") == "pending", "This decision is closed.")?;
    plan.set("state", if p.accept { "accepted" } else { "declined" }).set("decided", now());
    if !p.accept {
        ctx.save(&mut plan)?;
        return Ok(plan);
    }
    let flow = current(ctx, &room.id)?;
    let unchanged = plan.int("roomRevision") == room.version
        && flow.as_ref().map_or(0, |f| f.version) == plan.int("base");
    valid(unchanged, "The room or workflow changed. Decline this proposal and reopen the editor.")?;
    let spec = plan.get("spec").clone();
    check(ctx, &room, &spec)?;
    let number = flow.as_ref().map_or(1, |f| f.int("number") + 1);
    let version = ctx.create(
        "workflowVersion",
        json!({"room": room.id, "number": number, "proposal": plan.id, "spec": spec, "lead": room.get("lead"),
            "intent": plan.get("intent")}),
        "room",
    )?;
    let data = json!({"spec": spec, "number": number, "lead": room.get("lead"), "revision": version.id});
    let flow = match flow {
        Some(mut flow) => {
            flow.update(data);
            if plan.text("intent") == "Resume" {
                flow.set("paused", 0).set("pausedBy", "");
            }
            ctx.save(&mut flow)?;
            flow
        }
        None => {
            let mut data = data;
            data["room"] = room.id.as_str().into();
            data["paused"] = 0.into();
            data["pausedBy"] = "".into();
            ctx.create("workflow", data, "room")?
        }
    };
    plan.set("revision", version.id);
    ctx.save(&mut plan)?;
    Ok(flow)
}

fn pause(ctx: &Ctx, p: Edit) -> Result<Entry> {
    let mut flow = ctx.own_at(&p.id, "workflow", p.version.0)?;
    ctx.own(flow.text("room"), "room")?;
    valid(!flow.has("paused"), "Already paused.")?;
    flow.set("paused", now()).set("pausedBy", ctx.actor.as_str());
    ctx.save(&mut flow)?;
    Ok(flow)
}

/// `/work`: one card per line, assigned to the workers in order.
fn start(ctx: &Ctx, job: &mut Entry, _: &Entry, prompt: &str) -> Result<Next> {
    let Scope { room, agent, files, .. } = validate_job(ctx, job)?;
    let room = room.filter(|room| room.text("lead") == agent.id);
    valid(room.is_some(), "Run /work with the room lead.")?;
    let Some(room) = room else { return Ok(Next::Rest) };
    let flow = current(ctx, &room.id)?;
    valid(flow.is_some(), "Have the room owner start a workflow first.")?;
    let Some(flow) = flow else { return Ok(Next::Rest) };
    valid(!flow.has("paused"), "The room’s workflow is paused.")?;
    valid(flow.text("lead") == room.text("lead"), "Review the workflow after a lead change.")?;
    let shared_files = !job.has("handoff") && files.iter().all(|f| !f.has("agent"));
    valid(shared_files, "Use supporting files available to all roles in the room.")?;
    let spec = flow.get("spec").clone();
    check(ctx, &room, &spec)?;
    let writable = job.text("permission") != "Read only" || spec["delivery"] == "Return to chat";
    valid(writable, "Select Return to chat before running with Read only.")?;
    let text = if prompt.is_empty() { job.text("answer").to_string() } else { prompt.to_string() };
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    if lines.is_empty() {
        waiting(ctx, job, "question", "What should the team work on? Use one line per card.")?;
        return Ok(Next::Rest);
    }
    let fits = lines.len() <= 8 && lines.iter().all(|line| line.chars().count() <= 2000);
    valid(fits, "Use up to 8 cards of 2,000 characters each.")?;
    let roles = workers(&spec);
    let cards: Vec<Value> = lines
        .iter()
        .enumerate()
        .map(|(i, topic)| {
            json!({"topic": topic, "worker": roles[i % roles.len()], "reviewer": reviewer(&spec),
                "work": "", "review": ""})
        })
        .collect();
    let mut versions = Map::new();
    for id in roles.iter().map(String::as_str).chain([reviewer(&spec)]) {
        versions.insert(id.into(), agents::available(ctx, id)?.version.into());
    }
    let count = cards.len();
    job.set("phase", "coordinate").set("workflow", flow.get("revision").clone());
    job.set("cards", cards).set("roleVersions", versions);
    step(job, &format!("Split the request into {count} cards · v{}", flow.int("number")), "Workflows");
    ctx.save(job)?;
    Ok(Next::Rest)
}

fn card(job: &Entry, index: usize) -> Value {
    job.items("cards").get(index).cloned().unwrap_or_default()
}

fn id_of<'a>(card: &'a Value, role: &str) -> &'a str {
    card[role].as_str().unwrap_or("")
}

fn dispatch(ctx: &Ctx, parent: &mut Entry, index: usize, role: &str) -> Result<()> {
    let item = card(parent, index);
    let review = role == "review";
    let worker = item[if review { "reviewer" } else { "worker" }].as_str().unwrap_or("");
    let task = if review { "Review" } else { "Work" };
    let send = Send {
        thread: parent.text("thread").into(),
        delegate: worker.into(),
        prompt: format!("{task} · {}", item["topic"].as_str().unwrap_or("")),
        attachments: parent.strings("attachments"),
        ..Send::default()
    };
    let mut child = jobs::submit(ctx, send, Submit { child_of: parent.id.clone(), ..Submit::default() })?;
    child.set("card", index as i64).set("cardRole", role).set("permission", "Read only");
    ctx.save(&mut child)?;
    let mut cards = parent.items("cards").to_vec();
    if let Some(slot) = cards.get_mut(index) {
        slot[role] = child.id.as_str().into();
    }
    parent.set("cards", cards);
    step(parent, &format!("Card {} · {} · {task}", index + 1, child.text("agentName")), "Delegate");
    Ok(())
}

/// Everything a coordinating run may still rely on. Any stopped card stops the whole request.
fn validate_team(ctx: &Ctx, parent: &mut Entry) -> Result<()> {
    let versions = parent.get("roleVersions").as_object().cloned().unwrap_or_default();
    for (id, revision) in versions {
        let same = revision.as_i64() == Some(agents::available(ctx, &id)?.version);
        valid(same, "A role changed. Review the team and retry.")?;
    }
    for item in parent.items("cards") {
        for role in ["work", "review"] {
            let id = id_of(item, role);
            if id.is_empty() {
                continue;
            }
            let mut child = ctx.get(id, "job")?;
            if child.text("status") == "completed" {
                validate_job(ctx, &mut child)?;
            }
            let stopped = matches!(child.text("status"), "failed" | "denied" | "cancelled");
            valid(!stopped, "A card stopped. Inspect the card receipt and retry the whole request.")?;
        }
    }
    Ok(())
}

/// Saves the parent only when it dispatches or returns a result, so waiting costs no writes.
fn coordinate(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let lead = validate_job(ctx, job)?.agent;
    let spec = ctx.get(job.text("workflow"), "workflowVersion")?.get("spec").clone();
    let cards = job.items("cards").to_vec();
    let mut children = std::collections::HashMap::new();
    for item in &cards {
        for role in ["work", "review"] {
            let id = id_of(item, role);
            if !id.is_empty() {
                children.insert(id.to_string(), ctx.get(id, "job")?);
            }
        }
    }
    let busy = children.values().filter(|c| jobs::is_active(c)).count() as i64;
    let free = (spec["parallel"].as_i64().unwrap_or(1) - busy).max(0) as usize;
    let pending: Vec<(usize, &str)> = cards
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let (work, review) = (id_of(item, "work"), id_of(item, "review"));
            let worked = children.get(work).is_some_and(|c| c.text("status") == "completed");
            (review.is_empty() && (work.is_empty() || worked))
                .then_some((index, if work.is_empty() { "work" } else { "review" }))
        })
        .collect();
    if !pending.is_empty() && free > 0 {
        for (index, role) in pending.into_iter().take(free) {
            dispatch(ctx, job, index, role)?;
        }
        ctx.save(job)?;
        return Ok(Next::Rest);
    }
    if !pending.is_empty() || busy > 0 {
        return Ok(Next::Rest);
    }
    let mut lines: Vec<String> = Vec::new();
    let mut numbers: Vec<String> = Vec::new();
    for (i, item) in cards.iter().enumerate() {
        let (Some(result), Some(review)) = (children.get(id_of(item, "work")), children.get(id_of(item, "review")))
        else {
            continue;
        };
        let mut refs = Vec::new();
        for citation in result.items("citations") {
            let key = citation["id"].as_str().unwrap_or("").to_string();
            let number = match numbers.iter().position(|n| *n == key) {
                Some(at) => at + 1,
                None => {
                    job.push("citations", citation.clone());
                    numbers.push(key);
                    numbers.len()
                }
            };
            refs.push(format!("[{number}] {}", citation["title"].as_str().unwrap_or("")));
        }
        lines.push(format!("## {}. {}", i + 1, item["topic"].as_str().unwrap_or("")));
        lines.extend([result.text("result").to_string(), String::new()]);
        lines.extend([format!("**{} · Review**", review.text("agentName")), review.text("result").into()]);
        lines.extend(refs);
        lines.push(String::new());
    }
    let text = lines.join("\n").trim().to_string();
    valid(text.chars().count() <= 50_000, "The report is too long. Request fewer cards.")?;
    step(job, &format!("{} collected the checked results", lead.text("name")), "Workflows");
    if spec["delivery"] == "Review a page" {
        let title = spec["name"].as_str().unwrap_or("");
        let name = format!("{title} · {}", job.id.chars().take(8).collect::<String>());
        job.set("proposal", json!({"name": name, "tool": "page", "text": text}));
        waiting(ctx, job, "approval", &format!("Save {name}?"))?;
    } else {
        finish(ctx, job, "completed", &text)?;
    }
    Ok(Next::Rest)
}

/// Workers and reviewers read only evidence shared across all assigned roles.
fn run_card(ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let scope = validate_job(ctx, job)?;
    let mut parent = ctx.own(job.text("parentJob"), "job")?;
    let open = parent.text("status") == "running" && parent.text("phase") == "coordinate";
    valid(open, "Work is closed.")?;
    validate_job(ctx, &mut parent)?;
    let item = card(&parent, job.int("card") as usize);
    valid(id_of(&item, job.text("cardRole")) == job.id, "Card assignment changed.")?;
    let spec = ctx.get(parent.text("workflow"), "workflowVersion")?.get("spec").clone();
    let task = spec["task"].as_str().unwrap_or("Find passages").to_string();
    let topic = item["topic"].as_str().unwrap_or("").to_string();
    let mut material: Vec<String> =
        scope.files.iter().filter(|f| f.has("text")).map(|f| f.text("text").into()).collect();
    valid(material.len() == scope.files.len(), "One of the attachments has no readable text.")?;
    let local = job.text("model") == LOCAL;
    if job.text("cardRole") == "work" {
        if scope.agent.contains("tools", "Brain") {
            let mut hits = Vec::new();
            for hit in brain::search(ctx, &topic, "", scope.room.as_ref(), 5, true)? {
                // What was written from a note that is closed or locked now is not read.
                let record = ctx.load(hit["id"].as_str().unwrap_or(""))?;
                if !record.is_some_and(|record| crate::readers::kept_back(ctx, &record).unwrap_or(true)) {
                    hits.push(hit);
                }
            }
            crate::readers::seen_items(ctx, job, &hits)?;
            for hit in &mut hits {
                let excerpt = hit.as_object_mut().and_then(|h| h.shift_remove("excerpt")).unwrap_or_default();
                material.push(excerpt.as_str().unwrap_or("").into());
            }
            step(job, &format!("Read {} shared sources", hits.len()), "Brain");
            job.set("citations", hits);
        }
        valid(!material.is_empty() || !local, "No shared evidence. Attach text or add approved knowledge for the team.")?;
        let text = material.join("\n");
        if !local {
            let skill = format!("{task}. Work on this card only. Use plain text. No actions.");
            return model_run::request(ctx, job, &scope, &text, &skill);
        }
        let response = runner::extract(&text, &topic, 4, task == "Action items");
        step(job, &task, "Card");
        valid(!response.is_empty(), "No matching passages for this card. Review the inputs.")?;
        finish(ctx, job, "completed", &response)?;
        return Ok(Next::Rest);
    }

    let original = ctx.own(id_of(&item, "work"), "job")?;
    valid(original.text("status") == "completed", "Wait for the first agent to finish.")?;
    let cited = !original.items("citations").is_empty();
    valid(!cited || scope.agent.contains("tools", "Brain"), "The reviewer needs Brain to check the work.")?;
    job.set("citations", original.items("citations").to_vec());
    let scope = validate_job(ctx, job)?;
    for reference in job.items("citations") {
        let note = ctx.get(reference["id"].as_str().unwrap_or(""), "knowledge")?;
        material.push(note.text("text").into());
    }
    step(job, "Checked evidence access before handoff", "Review");
    if !local {
        let source =
            format!("Response to review:\n{}\n\nEvidence:\n{}", original.text("result"), material.join("\n"));
        let skill = "Review only this card. Identify unsupported conclusions. No actions.";
        return model_run::request(ctx, job, &scope, &source, skill);
    }
    let lines: Vec<&str> = original
        .text("result")
        .lines()
        .map(|line| line.strip_prefix("• ").unwrap_or(line).trim())
        .filter(|line| !line.is_empty())
        .collect();
    let matches = lines.iter().filter(|line| material.iter().any(|source| source.contains(**line))).count();
    step(job, "Compared returned lines with source text", "Review");
    let detail = "Verbatim check only. Meaning and accuracy still need human review.";
    let text = format!("{matches} of {} lines found in the evidence. {detail}", lines.len());
    finish(ctx, job, "completed", &text)?;
    Ok(Next::Rest)
}

/// A parent that ends without completing takes its cards with it.
fn stop_cards(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    for item in job.items("cards") {
        for role in ["work", "review"] {
            let id = id_of(item, role);
            if !id.is_empty() {
                let mut child = ctx.get(id, "job")?;
                jobs::interrupt(ctx, &mut child, "The parent workflow stopped.")?;
            }
        }
    }
    Ok(())
}

fn needs(ctx: &Ctx, item: &Entry) -> Result<Option<String>> {
    if item.kind != "workflowProposal" || item.text("state") != "pending" {
        return Ok(None);
    }
    let room = ctx.get(item.text("room"), "room")?;
    Ok((room.owner == ctx.actor).then(|| "Review a workflow".into()))
}

pub static MODULE: Module = Module {
    name: "workflows",
    actions: &[
        Action { name: "workflow.propose", run: |c, v| Ok(propose(c, parse(v)?)?.view()) },
        Action { name: "workflow.decide", run: |c, v| Ok(decide(c, parse(v)?)?.view()) },
        Action { name: "workflow.pause", run: |c, v| Ok(pause(c, parse(v)?)?.view()) },
    ],
    phases: &[Phase { name: "coordinate", run: coordinate, done: |_, _, _| Ok(Next::Rest) }],
    commands: &[Command { name: "work", run: start }],
    hooks: &[
        Hook {
            on: |job| job.has("parentJob"),
            plan: Some(run_card),
            // A card answers once. It is never offered tools.
            reply: Some(|ctx, job, reply| finish(ctx, job, "completed", reply)),
            ..Hook::NONE
        },
        Hook { on: |job| job.has("workflow"), check: Some(validate_team), ..Hook::NONE },
        Hook { on: |job| job.has("cards"), failed: Some(stop_cards), ..Hook::NONE },
    ],
    needs: Some(needs),
    ..Module::NONE
};

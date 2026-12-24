//! "Draft it with Mercury": the lead writes a Brain entry from what is saved about one area.
//! The draft names its sources and waits in To review. Without a source there is no draft.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::brain::{self, Add, SourceType};
use crate::catalog::AREAS;
use crate::entry::clip;
use crate::error::{require, valid};
use crate::fields::{Line, Text, parse};
use crate::jobs::{self, LOCAL, Send, Submit, finish, is_active, step, validate_job};
use crate::model_run;
use crate::module::{Action, Hook, Module, Next};
use crate::{Ctx, Entry, Result, agents, readers};

const NOTHING: &str = "What is saved about this is not enough to draft from.";
const NO_SOURCE: &str = "The draft named no source, so it is not offered.";
/// Enough to draft from, and small enough that every source reaches the model whole.
const SOURCES: usize = 20;
const EACH: usize = 1_200;

pub static MODULE: Module = Module {
    name: "brain_draft",
    actions: &[Action { name: "brain.draft", run: start }],
    hooks: &[Hook {
        on: |job| job.has("brainDraft"),
        carry: Some(|_, old, new| {
            new.set("brainDraft", old.get("brainDraft").clone());
            Ok(())
        }),
        plan: Some(prepare),
        reply: Some(reply),
        ..Hook::NONE
    }],
    ..Module::NONE
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    area: Line,
    #[serde(default)]
    slot: Text<0, 100>,
}

/// The lead's main chat, when a model answers there.
pub(crate) fn assistant(ctx: &Ctx) -> Result<(Entry, Entry)> {
    let lead = agents::lead(ctx)?;
    let thread = ctx.all("thread")?.into_iter().find(|t| {
        t.text("type") == "main" && t.text("target") == lead.id && t.owner == ctx.actor
    });
    let thread = thread.ok_or_else(|| crate::Error::new(404, "Mercury has no chat in this workspace."))?;
    let model = if thread.has("model") { thread.text("model") } else { lead.text("model") };
    valid(model != LOCAL, "Connect a model first.")?;
    valid(lead.contains("tools", "Brain"), "Let Mercury use the Brain first.")?;
    Ok((lead, thread))
}

/// What the lead may read about one area, newest first.
fn sources(ctx: &Ctx, agent: &Entry, area: &str) -> Result<Vec<Entry>> {
    let mut found = vec![];
    for item in ctx.all("knowledge")? {
        // A note kept for one agent stays with it, and a draft is read by all.
        if item.text("area") == area && !item.has("agent") && brain::permitted(ctx, &item, &agent.id, None)? {
            found.push(item);
        }
    }
    // What is filed elsewhere and says something about this area.
    for item in crate::records::material(ctx, agent, area)? {
        if !found.iter().any(|known| known.id == item.id) {
            found.push(item);
        }
    }
    found.sort_by_key(|item| std::cmp::Reverse((item.text("area") == area, item.updated)));
    found.truncate(SOURCES);
    Ok(found)
}

/// The draft of this area or section that is being written or still waits.
fn open(ctx: &Ctx, wanted: &Value) -> Result<Option<Entry>> {
    for job in ctx.all("job")? {
        if job.get("brainDraft") != wanted || job.owner != ctx.actor {
            continue;
        }
        if is_active(&job) {
            return Ok(Some(job));
        }
        let waiting = ctx.load(job.text("output"))?.is_some_and(|draft| draft.text("state") == "pending");
        require(!waiting, 409, "A draft of this already waits in To review.")?;
    }
    Ok(None)
}

fn start(ctx: &Ctx, data: Value) -> Result<Value> {
    let p: Draft = parse(data)?;
    let area = &*p.area;
    valid(AREAS.contains(&area), "Choose a Brain area.")?;
    let wanted = json!({"area": area, "slot": &*p.slot});
    if let Some(job) = open(ctx, &wanted)? {
        return Ok(job.view());
    }
    let (lead, thread) = assistant(ctx)?;
    valid(!sources(ctx, &lead, area)?.is_empty(), "Nothing is saved about this yet. Add a source first.")?;
    let what = if p.slot.is_empty() { area } else { &*p.slot };
    let send = Send {
        thread: thread.id.clone(),
        prompt: format!("Draft “{what}” for the Brain from what is saved about {area}."),
        ..Default::default()
    };
    let mut job = jobs::submit(ctx, send, Submit { aside: true, ..Default::default() })?;
    job.set("brainDraft", wanted);
    ctx.save(&mut job)?;
    Ok(job.view())
}

fn prepare(ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    let mut scope = validate_job(ctx, job)?;
    scope.room = None;
    // Its reference pages can be private, and the draft may only say what its sources say.
    scope.agent.set("references", json!([]));
    let area = job.get("brainDraft")["area"].as_str().unwrap_or("").to_string();
    let found = sources(ctx, &scope.agent, &area)?;
    valid(!found.is_empty() && job.text("model") != LOCAL, NOTHING)?;
    let mut material = String::new();
    for (n, item) in found.iter().enumerate() {
        let (title, text) = (clip(item.text("title"), 120), clip(item.text("text"), EACH));
        material = format!("{material}[{}] {title}\n{text}\n\n", n + 1);
        readers::seen(ctx, job, "item", std::slice::from_ref(&item.id))?;
        job.push("citations", model_run::cite(item));
    }
    step(job, &format!("Read {} saved in {area}", found.len()), "Brain");
    let how = "Write the text that was asked for, using only the numbered source material. Put the number of \
               its source, like [1], after each claim. Return only the text. If the material says nothing \
               about it, return the single word NOTHING.";
    model_run::request(ctx, job, &scope, &material, how)
}

/// The numbers the draft cites, when each of them is one of the `count` sources.
fn cited(text: &str, count: usize) -> BTreeSet<usize> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(\d{1,3})\]").expect("number"));
    let numbers = NUMBER.captures_iter(text).filter_map(|found| found[1].parse().ok());
    numbers.filter(|n| (1..=count).contains(n)).collect()
}

fn reply(ctx: &Ctx, job: &mut Entry, reply: &str) -> Result<()> {
    valid(!job.has("cut"), "The draft stopped at the model’s length limit. Raise Mercury’s effort and try again.")?;
    let text = reply.trim();
    valid(!text.is_empty() && text.trim_end_matches('.') != "NOTHING", NOTHING)?;
    let citations = job.items("citations").to_vec();
    let numbers = cited(text, citations.len());
    valid(!numbers.is_empty(), NO_SOURCE)?;
    let mut named = String::new();
    for n in numbers {
        named = format!("{named}\n[{n}] {}", citations[n - 1]["title"].as_str().unwrap_or(""));
    }
    // The model was given all of them, so one private one is enough, cited or not.
    let mut shared = ctx.admin;
    for cite in &citations {
        shared &= ctx.get(cite["id"].as_str().unwrap_or(""), "knowledge")?.scope == "workspace";
    }
    let wanted = job.get("brainDraft").clone();
    let (area, slot) = (wanted["area"].as_str().unwrap_or(""), wanted["slot"].as_str().unwrap_or(""));
    let text = format!("{text}\n\nSources:{named}");
    let input = Add {
        // A draft made from anything private stays private.
        scope: if shared { "workspace" } else { "private" }.into(),
        area: area.into(),
        slot: slot.into(),
        title: if slot.is_empty() { area } else { slot }.into(),
        text: text.clone(),
        description: "Drafted by Mercury".into(),
        kind: SourceType::Memory,
        ..Add::default()
    };
    let draft = brain::add(ctx, input, Some(job))?;
    job.set("output", draft.id.as_str());
    finish(ctx, job, "completed", &format!("{text}\n\nIt waits in Brain › To review."))
}

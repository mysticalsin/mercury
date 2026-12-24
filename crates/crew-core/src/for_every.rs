//! "Do this for every ...": after one finished piece of work, the run first lists what it found. The
//! person ticks, sees one done as an example and then starts the rest. A few run side by side, each
//! a run of its own with its own cards, and one table ends it.
//!
//! Everything it needs is on the run, so it goes on after a restart. An item gets its run in the same
//! write that notes it, and a run that was cut off is never started again: none is done twice.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::entry::clip;
use crate::fields::{Line, Text, parse};
use crate::jobs::{self, Send, Submit, finish, step, submit, validate_job, waiting};
use crate::module::{Command, Hook, Module, Next, Phase, Tool, ToolContext, ToolOutput};
use crate::store::Store;
use crate::work_plan::{Earlier, child};
use crate::{Action, Ctx, Entry, Error, Result, computer, history, model_run, stale, valid};

const LIST: &str = "list_items";
const MOST: usize = 200;
const AT_ONCE: usize = 3;
/// How an item's run says that it left the item alone.
const SKIP: &str = "SKIP:";

pub static MODULE: Module = Module {
    name: "for-every",
    actions: &[
        Action { name: "every.begin", run: |c, v| Ok(begin(c, parse(v)?)?.view()) },
        Action { name: "every.example", run: |c, v| Ok(example(c, parse(v)?)?.view()) },
        Action { name: "every.start", run: |c, v| Ok(start(c, parse(v)?)?.view()) },
    ],
    commands: &[Command { name: "for-every", run: find }],
    phases: &[Phase { name: "every", run: advance, done: |_, _, _| Ok(Next::Rest) }],
    tools: Some(tools),
    hooks: &[
        Hook {
            on: |job| job.has("batch"),
            failed: Some(stop),
            // Only the list's own buttons say yes to it.
            choices: &["items"],
            ..Hook::NONE
        },
        Hook { on: |job| job.has("batchFrom"), carry: Some(again), ..Hook::NONE },
    ],
    ..Module::NONE
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Begin {
    job: Line,
    what: Text<1, 200>,
}

/// A new message in the same chat that names the finished work it starts from.
fn begin(ctx: &Ctx, p: Begin) -> Result<Entry> {
    let from = ctx.own(&p.job, "job")?;
    let own = !["parentJob", "planJob", "batch"].iter().any(|key| from.has(key));
    valid(from.text("status") == "completed" && own, "Choose a finished piece of work.")?;
    let send = Send {
        thread: from.text("thread").into(),
        delegate: from.text("agent").into(),
        prompt: format!("/for-every {}", &*p.what),
        ..Send::default()
    };
    let mut job = submit(ctx, send, Submit { aside: true, ..Submit::default() })?;
    job.set("batchFrom", from.id.as_str()).set("typed", &*p.what);
    ctx.save(&mut job)?;
    Ok(job)
}

/// The run that looks for the items. It changes nothing.
fn find(ctx: &Ctx, job: &mut Entry, _: &Entry, what: &str) -> Result<Next> {
    let what = what.trim();
    valid(!what.is_empty(), "Say what to do this for, as in /for-every open invoice.")?;
    valid(job.text("model") != jobs::LOCAL, "Doing it for every one needs a connected model.")?;
    valid(job.text("permission") != "Read only", "Read only cannot do this.")?;
    let from = match job.text("batchFrom") {
        "" => history::previous(ctx, job)?.filter(|from| from.text("status") == "completed"),
        id => Some(ctx.own(id, "job")?),
    };
    let from = from.ok_or_else(|| Error::new(422, "Do it once first, then ask for every one."))?;
    job.set("batchFrom", from.id.as_str()).set("batchFind", what);
    let scope = validate_job(ctx, job)?;
    let mut material = String::new();
    if history::may_receive(ctx, &from, &scope.agent, scope.room.as_ref())? {
        history::carry(ctx, job, &from)?;
        material = format!(
            "The finished piece of work.\nRequest: {}\nResult: {}",
            from.text("prompt"),
            clip(from.text("result"), 8000)
        );
    }
    let skill = format!(
        "The person wants the finished piece of work done for every {what}. Find them all with your tools. Then \
         call {LIST} once with what you found. Do none of them now. If you find none, say so and call nothing."
    );
    model_run::request(ctx, job, &scope, &material, &skill)
}

fn tools(_: &Ctx, _: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    if !job.has("batchFind") || job.has("batch") {
        return Ok(vec![]);
    }
    let item = json!({"type": "object", "required": ["title"], "properties": {
        "title": {"type": "string", "description": "What it is, so the person knows it"},
        "detail": {"type": "string", "description": "What is needed to do this one"}}});
    let fields =
        json!({"type": "object", "required": ["items"], "properties": {"items": {"type": "array", "items": item}}});
    let about = "Give the person the list of everything you found. They tick what to do.";
    let mut tool = Tool::new(LIST, "List what was found", agent_engine::Risk::Read, about, fields, |ctx, input| {
        Box::pin(list(ctx, input))
    });
    tool.outside = false;
    Ok(vec![tool])
}

async fn list(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    ctx.edit(move |ctx, job, _| {
        let found = input["items"].as_array().cloned().unwrap_or_default();
        let items: Vec<Value> = found
            .iter()
            .filter_map(|item| {
                let title = clip(item["title"].as_str()?.trim(), 160).replace(['\n', '\r'], " ");
                let detail = clip(item["detail"].as_str().unwrap_or("").trim(), 2000);
                (!title.is_empty()).then(|| json!({"title": title, "detail": detail, "job": ""}))
            })
            .collect();
        valid(!items.is_empty(), "Give at least one item with a title.")?;
        valid(items.len() <= MOST, "Give up to 200 items. Say in your reply that there are more.")?;
        job.set("batch", items);
        ctx.save(job)?;
        let text = "The person has the list and ticks what to do. Do none of them yourself.";
        Ok(ToolOutput { text: text.into(), ..ToolOutput::default() })
    })
    .await
}

/// Puts the list on a card.
pub(crate) fn card(ctx: &Ctx, job: &mut Entry, reply: &str) -> Result<()> {
    if !reply.trim().is_empty() {
        step(job, &clip(reply.trim(), 2000), "For every one");
    }
    let count = job.items("batch").len();
    let titles: Vec<&str> = job.items("batch").iter().filter_map(|item| item["title"].as_str()).collect();
    let proposal = json!({"tool": "every", "name": job.text("batchFind"), "text": titles.join("\n")});
    job.set("proposal", proposal).set("batchStage", "choose");
    waiting(ctx, job, "approval", &format!("Found {count}. Which should be done?"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pick {
    id: Line,
    version: i64,
    ticked: Vec<usize>,
    #[serde(default)]
    stop: bool,
}

/// The waiting list of the person, at the version they saw.
fn listed(ctx: &Ctx, p: &Pick, stages: &[&str]) -> Result<(Entry, Vec<usize>)> {
    let job = ctx.own(&p.id, "job")?;
    let ready = job.text("status") == "waiting" && stages.contains(&job.text("batchStage"));
    if !ready || job.version != p.version {
        return stale();
    }
    let mut ticked = p.ticked.clone();
    ticked.sort_unstable();
    ticked.dedup();
    let count = job.items("batch").len();
    valid(!ticked.is_empty() && ticked.iter().all(|i| *i < count), "Tick at least one.")?;
    Ok((job, ticked))
}

fn go_on(ctx: &Ctx, job: &mut Entry, stage: &str) -> Result<()> {
    job.set("batchStage", stage).set("phase", "every").set("status", "queued");
    job.set("wait", "").set("question", "");
    ctx.save(job)
}

fn example(ctx: &Ctx, p: Pick) -> Result<Entry> {
    let (mut job, ticked) = listed(ctx, &p, &["choose"])?;
    job.set("batchPicked", ticked).set("batchStop", p.stop);
    step(&mut job, "Doing one as an example", "For every one");
    go_on(ctx, &mut job, "example")?;
    Ok(job)
}

/// Starts the rest, or goes on after a surprise. A list other than the one shown is asked about again.
fn start(ctx: &Ctx, p: Pick) -> Result<Entry> {
    let (mut job, ticked) = listed(ctx, &p, &["ready", "surprise"])?;
    let shown: Vec<usize> = job.items("batchPicked").iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect();
    if shown != ticked {
        let count = ticked.len();
        job.set("batchPicked", ticked).set("question", format!("The list changed. Start these {count}?"));
        ctx.save(&mut job)?;
        return Ok(job);
    }
    // What was surprising so far has been seen.
    let mut items = job.items("batch").to_vec();
    for item in &mut items {
        if outcome(ctx, item)?.is_some() {
            item["seen"] = true.into();
        }
    }
    let count = shown.len();
    step(&mut job, &format!("Started on {count}"), "For every one");
    job.set("batch", items);
    go_on(ctx, &mut job, "running")?;
    Ok(job)
}

/// How one item ended: `done`, `skipped` or `needs you`, with why. `None` while it has no result yet.
fn outcome(ctx: &Ctx, item: &Value) -> Result<Option<(&'static str, String)>> {
    let Some(run) = item["job"].as_str().filter(|id| !id.is_empty()) else { return Ok(None) };
    let run = ctx.get(run, "job")?;
    if jobs::is_active(&run) {
        return Ok(None);
    }
    let said = run.text("result").trim();
    Ok(Some(match run.text("status") {
        "completed" if said.starts_with(SKIP) => ("skipped", said[SKIP.len()..].trim().into()),
        "completed" if !run.items("undone").is_empty() => {
            ("needs you", "Part of it was not done. Open the run.".into())
        }
        "completed" => ("done", said.into()),
        "denied" => ("skipped", "You said no.".into()),
        _ => ("needs you", said.into()),
    }))
}

/// A run for one item. It reads the finished work, and the example once there is one.
fn begin_item(ctx: &Ctx, job: &Entry, item: &Value, example: Option<&Value>) -> Result<Entry> {
    let title = item["title"].as_str().unwrap_or("");
    let detail = item["detail"].as_str().unwrap_or("");
    let prompt = format!(
        "Do the finished piece of work shown to you, for this one only: {title}\n{detail}\nDo nothing for any \
         other. If this one is different in a way that matters, or you cannot do it, change nothing and start \
         your answer with {SKIP} and the reason."
    );
    let mut earlier: Vec<Earlier> =
        vec![("The finished work to follow:".into(), ctx.own(job.text("batchFrom"), "job")?)];
    if let Some(run) = example.and_then(|item| item["job"].as_str()).filter(|id| !id.is_empty()) {
        earlier.push(("The example the person saw:".into(), ctx.get(run, "job")?));
    }
    let mut run = child(ctx, job, job.text("agent"), prompt, &earlier)?;
    run.set("batchItem", title);
    // What was asked, and the files it was asked about: the result alone does not say what to repeat.
    let from = &earlier[0].1;
    let agent = ctx.get(job.text("agent"), "agent")?;
    let room = if run.has("room") { Some(ctx.get(run.text("room"), "room")?) } else { None };
    if history::may_receive(ctx, from, &agent, room.as_ref())? {
        let asked = clip(from.text("prompt"), 4000);
        let given = format!("The request it came from:\n{asked}\n\n{}", run.text("given"));
        run.set("given", given);
        if !from.strings("attachments").is_empty() {
            run.set("attachments", from.get("attachments").clone());
            run.set("fileVersions", from.get("fileVersions").clone());
            computer::outside(ctx, &run, None)?;
        }
    }
    ctx.save(&mut run)?;
    Ok(run)
}

/// Waits on the person again, with the list as it stands.
fn ask(ctx: &Ctx, job: &mut Entry, stage: &str, question: &str) -> Result<Next> {
    job.set("batchStage", stage);
    waiting(ctx, job, "approval", question)?;
    Ok(Next::Rest)
}

/// Saves the run only when something starts or ends, so waiting costs no writes.
fn advance(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    validate_job(ctx, job)?;
    let mut items = job.items("batch").to_vec();
    let picked: Vec<usize> = job.items("batchPicked").iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect();
    let first = *picked.first().ok_or_else(|| Error::new(422, jobs::UNSUPPORTED))?;
    if job.text("batchStage") == "example" {
        if items[first]["job"] == "" {
            let run = begin_item(ctx, job, &items[first], None)?;
            items[first]["job"] = run.id.into();
            job.set("batch", items).set("batchExample", first);
            ctx.save(job)?;
            return Ok(Next::Rest);
        }
        if outcome(ctx, &items[first])?.is_none() {
            return Ok(Next::Rest);
        }
        let rest = picked.iter().filter(|i| items[**i]["job"] == "").count();
        if rest > 0 {
            return ask(ctx, job, "ready", &format!("This is the example. Do the other {rest}?"));
        }
    }
    let example = items.get(job.int("batchExample") as usize).cloned();
    let (mut running, mut surprise) = (0, false);
    for &i in &picked {
        match outcome(ctx, &items[i])? {
            Some((how, _)) => surprise |= how != "done" && items[i]["seen"] != true,
            None if items[i]["job"] != "" => running += 1,
            None => {}
        }
    }
    let halt = surprise && job.has("batchStop");
    let mut started = false;
    for &i in picked.iter().filter(|_| !halt) {
        if running >= AT_ONCE {
            break;
        }
        if items[i]["job"] != "" {
            continue;
        }
        let run = begin_item(ctx, job, &items[i], example.as_ref())?;
        items[i]["job"] = run.id.into();
        step(job, &format!("Started {}", items[i]["title"].as_str().unwrap_or("")), "For every one");
        running += 1;
        started = true;
    }
    if started {
        job.set("batch", items);
        ctx.save(job)?;
        return Ok(Next::Rest);
    }
    if running > 0 {
        return Ok(Next::Rest);
    }
    if halt && picked.iter().any(|i| items[*i]["job"] == "") {
        return ask(ctx, job, "surprise", "One was not as expected. Go on with the rest?");
    }
    let table = table(ctx, &items, &picked)?;
    // The table quotes the results, so it takes along what they were written from.
    for &i in &picked {
        if let Some(run) = ctx.load(items[i]["job"].as_str().unwrap_or(""))? {
            history::carry(ctx, job, &run)?;
        }
    }
    job.set("batchStage", "done");
    finish(ctx, job, "completed", &table)?;
    Ok(Next::Rest)
}

fn table(ctx: &Ctx, items: &[Value], picked: &[usize]) -> Result<String> {
    let cell = |text: &str| clip(&text.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "/"), 160);
    let mut rows = Vec::new();
    let mut count = [0usize; 3];
    for &i in picked {
        let (how, why) = outcome(ctx, &items[i])?.unwrap_or(("needs you", "It was not started.".into()));
        count[["done", "skipped", "needs you"].iter().position(|h| *h == how).unwrap_or(2)] += 1;
        rows.push(format!("| {} | {how} | {} |", cell(items[i]["title"].as_str().unwrap_or("")), cell(&why)));
    }
    let [done, skipped, needs] = count;
    let head = format!("{done} done, {skipped} skipped, {needs} for you.");
    let left = items.len() - picked.len();
    let left = if left > 0 { format!(" {left} not ticked.") } else { String::new() };
    Ok(format!("{head}{left}\n\n| Item | Outcome | Note |\n| --- | --- | --- |\n{}", rows.join("\n")))
}

/// Another try of a search starts from the same finished work. Once items were started, a new list
/// could do them a second time.
fn again(_: &Ctx, old: &mut Entry, new: &mut Entry) -> Result<()> {
    let started = old.items("batch").iter().any(|item| item["job"] != "");
    valid(!started, "Some were already done. Ask again from the finished work, for the ones that are left.")?;
    new.set("batchFrom", old.get("batchFrom").clone());
    Ok(())
}

/// Stop, or any other end that is not the table, takes every run with it.
fn stop(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    for item in job.items("batch") {
        if let Some(mut run) = ctx.load(item["job"].as_str().unwrap_or(""))? {
            jobs::interrupt(ctx, &mut run, "You stopped doing it for every one.")?;
        }
    }
    Ok(())
}

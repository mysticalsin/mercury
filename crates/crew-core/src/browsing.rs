//! Bounded public reading for a chat, one request at a time.
//!
//! An agent only reads the pages a person named, on one allowed origin. Page text is data. It never
//! supplies another operation, address or access rule.

use std::sync::Arc;

use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::computer;
use crate::entry::clip;
use crate::error::{Result, require, stale, valid};
use crate::fields::{Id, Text, Version, Whole, parse};
use crate::jobs::{finish, step, validate_job};
use crate::store::exists;
use crate::web::{self, Failure};
use crate::{Action, Command, Ctx, Entry, Hook, Module, Next, Phase, Store, now, site_policy};

const MAX_PAGES: usize = 6;
const INTERRUPTED: &str = "The public read was interrupted. Review and retry.";

/// The chat or room this browser belongs to, while its user may still drive it.
fn target(ctx: &Ctx, job: &mut Entry) -> Result<String> {
    let scope = validate_job(ctx, job)?;
    let operator = ctx.config.at_desk(&ctx.actor);
    require(operator, 403, "Only the operator of this local reader can start a browser run.")?;
    let direct = ["skill", "schedule", "handoff", "attachments", "parentJob", "planJob", "delegatedBy"];
    valid(!direct.iter().any(|key| job.has(key)), "Ask directly in chat without a schedule, delegate, skill or attachment.")?;
    let agent = &scope.agent;
    match &scope.room {
        Some(room) => require(
            room.owner == ctx.actor && room.text("lead") == agent.id,
            403,
            "Ask the lead in a room you own.",
        )?,
        None => require(
            agent.owner == ctx.actor && agent.scope == "private",
            403,
            "Choose a private agent you own.",
        )?,
    }
    valid(agent.contains("tools", "Browser"), "Enable Browser under What it can use in the agent editor.")?;
    Ok(scope.thread.text("target").into())
}

fn address(ctx: &Ctx, url: &str, origin: &str) -> Result<()> {
    let same = web::checked_origin(ctx.config, url)? == origin;
    valid(
        same && site_policy::public_link(origin, url) && !url.contains('|'),
        "Choose public text pages from the same enabled site.",
    )
}

/// The page the run is on, after every permission was checked again.
fn check(ctx: &Ctx, job: &mut Entry) -> Result<String> {
    let target = target(ctx, job)?;
    let state = job.get("browser");
    valid(state["target"] == target, "The active browser has changed.")?;
    let at = state["pages"].as_array().map_or(0, Vec::len);
    let url = state["urls"][at].as_str().unwrap_or("").to_string();
    address(ctx, &url, state["origin"].as_str().unwrap_or(""))?;
    Ok(url)
}

fn begin(ctx: &Ctx, job: &mut Entry, _: &Entry, arg: &str) -> Result<Next> {
    let target = target(ctx, job)?;
    let (addresses, topic) = arg.split_once('|').unwrap_or((arg, ""));
    let urls: Vec<&str> = addresses.split_whitespace().collect();
    let distinct = urls.iter().enumerate().all(|(i, url)| !urls[..i].contains(url));
    let topic = topic.trim();
    valid(
        (1..=MAX_PAGES).contains(&urls.len()) && distinct && topic.chars().count() <= 160,
        "Use /browse with one to six different page addresses. Optionally add | and a short phrase.",
    )?;
    let origin = web::checked_origin(ctx.config, urls[0])?;
    for url in &urls {
        address(ctx, url, &origin)?;
    }
    let busy = exists(
        ctx.db,
        "SELECT 1 FROM entries WHERE workspace=? AND kind='job' AND \
         json_extract(data,'$.status') IN ('queued','running','waiting') AND json_extract(data,'$.browser.target')=?",
        [&ctx.wid, &target],
    )?;
    valid(!busy, "This browser already has a run. Finish it or hand it back first.")?;
    step(job, &format!("Reading {} public page(s) on {origin}", urls.len()), "Browser");
    job.set("phase", "browser").set("browser", json!({"target": target, "origin": origin, "urls": urls,
        "topic": topic, "pages": [], "due": 0, "delay": 1000, "blocked": "", "generation": 0}));
    ctx.save(job)?;
    Ok(Next::Rest)
}

fn int(job: &Entry, key: &str) -> i64 {
    job.get("browser")[key].as_i64().unwrap_or(0)
}

fn count(job: &Entry, key: &str) -> usize {
    job.get("browser")[key].as_array().map_or(0, Vec::len)
}

/// Stores fields of the browser's state.
fn remember(job: &mut Entry, fields: Value) {
    let mut state = job.get("browser").clone();
    if let (Some(state), Value::Object(fields)) = (state.as_object_mut(), fields) {
        state.extend(fields);
    }
    job.set("browser", state);
}

fn append(job: &mut Entry, page: Value) {
    let mut pages = job.get("browser")["pages"].as_array().cloned().unwrap_or_default();
    pages.push(page);
    remember(job, json!({"pages": pages}));
}

fn pause(ctx: &Ctx, job: &mut Entry, reason: &str) -> Result<()> {
    let generation = int(job, "generation") + 1;
    remember(job, json!({"blocked": reason, "generation": generation}));
    let question = if reason.is_empty() { "You have control of the browser." } else { reason };
    job.set("status", "waiting").set("wait", "browser").set("question", question);
    step(job, if reason.is_empty() { "You took over the browser" } else { reason }, "Browser");
    ctx.save(job)
}

/// The request a run sends next: the site's rules, or one page.
#[derive(Clone)]
struct Request {
    workspace: String,
    actor: String,
    job: String,
    generation: i64,
    url: String,
    addresses: Vec<String>,
    policy: bool,
}

/// Access and control are checked again after waiting for a thread.
async fn read(store: Arc<Store>, request: Request) -> Result<Value> {
    let current = store.view(&request.workspace, &request.actor, |ctx| {
        let mut job = ctx.own(&request.job, "job")?;
        let same = job.text("status") == "running"
            && job.text("phase") == "browser"
            && int(&job, "generation") == request.generation;
        let same = same && check(ctx, &mut job)? == request.url;
        Ok(same.then(|| (job.text("agentName").to_string(), job.text("model").to_string())))
    })?;
    let Some((agent, model)) = current else { return Ok(Value::Null) };
    let act = Act {
        kind: "web read",
        agent: &agent,
        model: &model,
        destination: &request.url,
        outcome: web::outcome_before(&store.config, &request.url),
        ..Act::default()
    };
    store.write(|db| actions::append(db, &request.actor, &act))?;
    if request.policy {
        let rules = site_policy::read(&store.config, &request.url).await?;
        let allowed: Vec<bool> = request.addresses.iter().map(|url| rules.accepts(url)).collect();
        return Ok(json!({"allowed": allowed, "delay": rules.delay}));
    }
    match web::fetch(&store.config, &request.url).await {
        Ok(page) if page.indexable => Ok(serde_json::to_value(page)?),
        Ok(_) => Ok(json!({"blocked": "This site does not allow saving text from this page."})),
        Err(Failure { error, denied: true }) => {
            Ok(json!({"blocked": format!("{} Sign-in is unavailable in this reader.", error.message)}))
        }
        Err(failure) => Err(failure.error),
    }
}

fn prepare(store: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    if now() < int(job, "due") {
        return Ok(Next::Rest);
    }
    let url = check(ctx, job)?;
    let state = job.get("browser");
    let policy = state.get("allowed").is_none();
    let excluded = !policy && state["allowed"][count(job, "pages")] != true;
    let addresses: Vec<String> =
        state["urls"].as_array().into_iter().flatten().filter_map(|url| url.as_str().map(String::from)).collect();
    if excluded {
        pause(ctx, job, "This site excludes this page from automated reading.")?;
        return Ok(Next::Rest);
    }
    let note = if policy { "Checking the site’s access rules".into() } else { format!("Reading {url}") };
    step(job, &note, "Browser");
    let request = Request {
        workspace: ctx.wid.clone(),
        actor: ctx.actor.clone(),
        job: job.id.clone(),
        generation: int(job, "generation"),
        url,
        addresses,
        policy,
    };
    Ok(Next::Spawn(Box::pin(read(store.clone(), request))))
}

/// The part of a page around the phrase, or its beginning.
pub fn excerpt(text: &str, phrase: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return "No readable text on this page.".into();
    }
    let mut start = 0;
    if !phrase.is_empty() {
        let pattern = RegexBuilder::new(&regex::escape(phrase)).case_insensitive(true).build();
        let Some(found) = pattern.ok().and_then(|pattern| pattern.find(&line).map(|found| found.start())) else {
            return "No match in the text read from this page.".into();
        };
        start = line[..found].chars().count().saturating_sub(180);
    }
    let rest: String = line.chars().skip(start).collect();
    let before = if start > 0 { "…" } else { "" };
    let after = if rest.chars().count() > 620 { "…" } else { "" };
    format!("{before}{}{after}", clip(&rest, 620))
}

/// Saves the run, and finishes it once every page was read or left out.
fn settle(ctx: &Ctx, job: &mut Entry) -> Result<()> {
    if count(job, "pages") < count(job, "urls") {
        return ctx.save(job);
    }
    let state = job.get("browser");
    let pages = state["pages"].as_array().cloned().unwrap_or_default();
    let read = pages.iter().filter(|page| page.get("excerpt").is_some()).count();
    let topic = state["topic"].as_str().filter(|t| !t.is_empty()).map_or(String::new(), |t| format!(" · {t}"));
    let mut lines = vec![format!("Read {read} of {} pages{topic}", pages.len())];
    for (n, page) in pages.iter().enumerate() {
        let text = |key: &str| page[key].as_str().unwrap_or("");
        lines.push(match page.get("skipped") {
            Some(_) => format!("{}. Left out {}\n{}", n + 1, text("url"), text("skipped")),
            None => {
                let title = if text("title").is_empty() { text("url") } else { text("title") };
                format!("{}. {title}\n{}", n + 1, text("excerpt"))
            }
        });
    }
    let status = if read > 0 { "completed" } else { "failed" };
    finish(ctx, job, status, &lines.join("\n\n"))
}

fn received(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    let result = result?;
    let url = check(ctx, job)?;
    valid(!result.is_null(), INTERRUPTED)?;
    if result.get("allowed").is_some() {
        let due = now() + result["delay"].as_i64().unwrap_or(1000);
        remember(job, json!({"allowed": result["allowed"], "delay": result["delay"], "due": due}));
        step(job, "Site rules checked", "Browser");
        ctx.save(job)?;
        return Ok(Next::Rest);
    }
    remember(job, json!({"due": now() + int(job, "delay")}));
    if let Some(reason) = result["blocked"].as_str() {
        pause(ctx, job, reason)?;
        return Ok(Next::Rest);
    }
    let page: web::Page = serde_json::from_value(result)?;
    valid(page.url == url, "The page address changed.")?;
    let topic = job.get("browser")["topic"].as_str().unwrap_or("").to_string();
    append(job, json!({"url": url, "title": page.title, "duration": page.duration, "truncated": page.truncated,
        "at": now(), "excerpt": excerpt(&page.text, &topic)}));
    // A page may ask for anything, so what was allowed for this chat ends.
    computer::outside(ctx, job, None)?;
    crate::command_safety::mark_tainted(job, "web");
    let note = format!("Read page {} of {}", count(job, "pages"), count(job, "urls"));
    step(job, &note, "Browser");
    settle(ctx, job)?;
    Ok(Next::Rest)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Order {
    Take,
    Resume,
    Skip,
    Replace,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    id: Id,
    version: Version,
    command: Order,
    generation: Whole<0, { i64::MAX }>,
    #[serde(default)]
    url: Text<0, 2048>,
}

fn control(ctx: &Ctx, p: Control) -> Result<Value> {
    let mut job = ctx.own(&p.id, "job")?;
    let using = job.has("browser") && job.text("phase") == "browser";
    valid(using, "This browser is no longer in use.")?;
    valid(p.url.is_empty() != (p.command == Order::Replace), "Only Continue here takes a new address.")?;
    // An in-flight page may have advanced since the last poll. A Take over remains valid only in
    // the same uninterrupted interval of agent control.
    if int(&job, "generation") != p.generation.0 || p.version.0 > job.version {
        return stale();
    }
    if p.command == Order::Take {
        valid(job.text("status") == "running", "The agent is no longer using this browser.")?;
        if job.remove("claim").as_str().is_some_and(|claim| !claim.is_empty()) {
            let due = now() + int(&job, "delay");
            remember(&mut job, json!({"due": due}));
            step(&mut job, "Discarding any reply already on its way", "Browser");
        }
        pause(ctx, &mut job, "")?;
        return Ok(job.view());
    }
    if p.version.0 != job.version {
        return stale();
    }
    let held = job.text("status") == "waiting" && job.text("wait") == "browser";
    valid(held, "You do not have control.")?;
    let url = check(ctx, &mut job)?;
    match p.command {
        Order::Replace => {
            let origin = job.get("browser")["origin"].as_str().unwrap_or("").to_string();
            address(ctx, &p.url, &origin)?;
            let mut urls = job.get("browser")["urls"].clone();
            let known = urls.as_array().is_some_and(|urls| urls.iter().any(|url| *url == *p.url));
            valid(!known, "Choose a different page on this site.")?;
            urls[count(&job, "pages")] = json!(&*p.url);
            remember(&mut job, json!({"urls": urls}));
            step(&mut job, &format!("Changed {url} to {}", &*p.url), "Browser");
        }
        Order::Skip => {
            let blocked = job.get("browser")["blocked"].as_str().filter(|b| !b.is_empty());
            let reason = blocked.unwrap_or("Skipped at your request.").to_string();
            append(&mut job, json!({"url": url, "skipped": reason, "at": now()}));
            step(&mut job, &format!("Left out {url}"), "Browser");
        }
        _ => {
            let blocked = job.get("browser")["blocked"].as_str().is_some_and(|b| !b.is_empty());
            valid(!blocked, "Skip this page or choose a different public page.")?;
        }
    }
    let mut state = job.get("browser").clone();
    state.as_object_mut().map(|state| state.shift_remove("allowed"));
    job.set("browser", state);
    let generation = int(&job, "generation") + 1;
    remember(&mut job, json!({"blocked": "", "generation": generation}));
    job.set("wait", "").set("question", "").set("status", "queued");
    step(&mut job, "You handed the browser back", "Browser");
    settle(ctx, &mut job)?;
    Ok(job.view())
}

pub static MODULE: Module = Module {
    name: "browsing",
    actions: &[Action { name: "browser.control", run: |c, v| control(c, parse(v)?) }],
    phases: &[Phase { name: "browser", run: prepare, done: received }],
    commands: &[Command { name: "browse", run: begin }],
    hooks: &[Hook {
        on: |job| job.has("browser"),
        stopped: "Any reply already on its way will be discarded.",
        ..Hook::NONE
    }],
    ..Module::NONE
};

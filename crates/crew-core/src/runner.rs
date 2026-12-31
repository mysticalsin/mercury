//! Real local tools and the choice between them and the job's model.
//!
//! There is no command execution here. Only the typed local operations below can propose a write.
//! Approval and application are separate. What a model does with tools is in `agent_run`.

use std::sync::{Arc, LazyLock};

use chrono::{DateTime, Local, NaiveDate, Offset};
use chrono_tz::Tz;
use futures::future::BoxFuture;
use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};

use crate::entry::clip;
use crate::extract::filename;
use crate::jobs::{LOCAL, Scope, UNSUPPORTED, finish, proposed, step, validate_job, waiting};
use crate::module::{self, Module, Phase, hooks};
use crate::{
    others,
    Ctx, Entry, Error, Next, Result, Store, agent_tools, attention, brain, library, model_run, now, readers, recall, recap, retrieval,
    retrieval::Weights, settings, skills, valid,
};

pub static MODULE: Module = Module {
    name: "runner",
    phases: &[
        Phase { name: "plan", run: prepare, done: said },
        Phase { name: "searching", run: prepare, done: searched },
        Phase { name: "apply", run: apply, done: applied },
    ],
    ..Module::NONE
};

const HELP: &str = "Local tools\n/search topic\n/today\n/needs (Mercury)\n/summary\n/actions\n/brief topic\n\
/page title | body\n/replace exact text | new text (after a page)\n/draft title | body\n/file name.txt | contents\n\
/save Folder | name.txt | contents (requires an enabled destination)\n\
/browse public-page-url another-url | phrase (requires Browser and an enabled site)\n\
/collections over 30 days (Collections or Ledger)\n\
/meeting-prep topic | participants | goal (Meeting prep, private chat)\n\
/month-close YYYY-MM (Bookkeeper)\n/revenue YYYY-MM (Revenue report skill)\n/weekly-numbers YYYY-MM-DD (Weekly numbers)\n\
/check-file new.txt | contents\n/room name (Mercury)\n/work card (room)\n\
/room name | Mercury, Analyst | first request\n/open-room name\n\
/change-room name | add Analyst | lead Analyst\n/delete-room name (owner)\n\
/remember text\n/correct note title | full replacement (Mercury)\n\
/forget note title (Mercury)\nUse + to attach files or delegate to an agent.";
const BUILT_IN: [&str; 10] =
    ["search", "today", "needs", "summary", "actions", "brief", "page", "draft", "file", "remember"];

fn pattern(text: &str) -> Regex {
    RegexBuilder::new(text).case_insensitive(true).build().expect("pattern")
}

/// Small, documented command language. Conservative about implicit writes.
pub fn parse(text: &str, agent: &Entry) -> (String, String) {
    static SENTENCES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"^what needs me\??$", "needs"),
            (r"^(?:please )?(?:plan|set up|create) a room(?: named| called)?\b", "room"),
            (r"^(?:please )?remember(?: that)?\s+", "remember"),
            (r"^(?:brief me on today|today['’]s brief|daily briefing|what(?:'s| is) on today)\b", "today"),
            (r"^(?:summari[sz]e|summary of)\b", "summary"),
            (r"^(?:list |find |extract )?(?:action items|next steps)\b", "actions"),
            (r"^(?:search|find|look up|ask the brain)\s+", "search"),
        ]
        .map(|(text, tool)| (pattern(text), tool))
        .into()
    });
    let text = skills::directed(text, agent);
    if let Some(command) = text.strip_prefix('/') {
        let (tool, rest) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
        return (tool.to_lowercase(), rest.trim_start().into());
    }
    for (sentence, tool) in SENTENCES.iter() {
        if let Some(found) = sentence.find(&text) {
            return ((*tool).into(), text[found.end()..].trim().into());
        }
    }
    ("chat".into(), text)
}

/// Only what works in this build.
fn help() -> String {
    let usable = |line: &&str| {
        line.strip_prefix('/').is_none_or(|rest| {
            let name =
                if rest.starts_with("room name |") { "create-room" } else { rest.split(' ').next().unwrap_or("") };
            BUILT_IN.contains(&name) || module::command(name).is_some()
        })
    };
    HELP.lines().filter(usable).collect::<Vec<_>>().join("\n")
}

fn today(ctx: &Ctx, job: &mut Entry, agent: &Entry) -> Result<String> {
    let prefs = settings::personal(ctx)?;
    let zone = prefs.get("zone").and_then(Value::as_str).unwrap_or("Automatic");
    let tz: Option<Tz> = zone.parse().ok();
    let date = |stamp: i64| -> Option<NaiveDate> {
        let at = DateTime::from_timestamp_millis(stamp)?;
        Some(tz.map_or_else(|| at.with_timezone(&Local).date_naive(), |tz| at.with_timezone(&tz).date_naive()))
    };
    let day = date(now()).ok_or_else(|| Error::new(422, "Check this computer’s clock."))?;
    let place = match tz {
        Some(_) => zone.to_string(),
        None if Local::now().offset().fix().local_minus_utc() == 0 => "UTC".into(),
        None => Local::now().format("UTC%:z").to_string(),
    };
    let here = |item: &Entry| item.text("room") == job.text("room") && item.id != job.id && !item.has("parentJob");
    let mut open = Vec::new();
    let mut done = Vec::new();
    // An earlier briefing is not something that was done today.
    let briefing = |item: &Entry| parse(item.text("prompt"), agent).0 == "today";
    for item in ctx.all("job")?.into_iter().filter(here) {
        match item.text("status") {
            "waiting" if item.text("wait") != "sleep" => open.push(item),
            "completed" if date(item.int("ended")) == Some(day) && !briefing(&item) => done.push(item),
            _ => {}
        }
    }
    let mut planned = ctx.all("schedule")?;
    planned.retain(|s| here(s) && s.has("enabled") && s.has("next") && date(s.int("next")) == Some(day));
    let mut lines = vec![format!("Today · {day} {place}"), String::new()];
    // What the Today page shows is the person's own: a room, and an agent without the Brain, get the
    // counts alone.
    let private = !job.has("room") && agent.owner == ctx.actor && (agent.has("lead") || agent.contains("tools", "Brain"));
    if private {
        let local = |at: i64| {
            let at = DateTime::from_timestamp_millis(at).unwrap_or_default();
            tz.map_or_else(|| at.with_timezone(&Local).naive_local(), |tz| at.with_timezone(&tz).naive_local())
        };
        lines.extend(recap::spoken(ctx, job, &local)?);
    }
    let groups = [
        (format!("{} waiting for a decision.", open.len()), open),
        (format!("{} completed today.", done.len()), done),
        (format!("{} scheduled later today.", planned.len()), planned),
    ];
    for (i, (title, items)) in groups.into_iter().enumerate() {
        step(job, &title, "Workspace");
        lines.push(format!("{}. {title}", i + 1));
        for item in &items[items.len().saturating_sub(5)..] {
            let name = if item.has("name") { item.text("name") } else { item.text("prompt") };
            lines.push(format!("• {}", clip(name, 100)));
        }
    }
    Ok(lines.join("\n"))
}

/// Lines, split again after sentence punctuation.
fn sentences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for line in text.lines() {
        let mut start = 0;
        let mut before = ' ';
        for (at, c) in line.char_indices() {
            if c.is_whitespace() && matches!(before, '.' | '?' | '!') {
                found.push(&line[start..at]);
                start = at;
            }
            before = c;
        }
        found.push(&line[start..]);
    }
    found.into_iter().map(str::trim).filter(|part| !part.is_empty()).collect()
}

/// The passages that best match `query`, in reading order. `actions` keeps only next steps.
pub fn extract(text: &str, query: &str, count: usize, actions: bool) -> String {
    static ACTION: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"\b(todo|will|need|follow up|must|should|please|due|action)\b|\[\s*\]"));
    let terms = brain::words(query);
    let mut ranked: Vec<(usize, usize, &str)> = sentences(text)
        .into_iter()
        .enumerate()
        .filter(|(_, line)| !actions || ACTION.is_match(line))
        .map(|(index, line)| (brain::words(line).iter().filter(|w| terms.contains(*w)).count(), index, line))
        .collect();
    ranked.sort_by_key(|(score, index, _)| (std::cmp::Reverse(*score), *index));
    ranked.truncate(count);
    ranked.sort_by_key(|(_, index, _)| *index);
    ranked.iter().map(|(_, _, line)| format!("• {}", clip(line, 850))).collect::<Vec<_>>().join("\n")
}

fn by_effort(job: &Entry, [low, auto, medium, high]: [usize; 4]) -> usize {
    match job.text("effort") {
        "Low" => low,
        "Medium" => medium,
        "High" => high,
        _ => auto,
    }
}

/// Approved sources this agent may read, recorded as the job's citations.
fn lookup(ctx: &Ctx, job: &mut Entry, scope: &Scope, query: &str) -> Result<Vec<String>> {
    if !scope.agent.contains("tools", "Brain") {
        return Ok(vec![]);
    }
    let count = by_effort(job, [2, 5, 6, 10]);
    let folders = !job.has("folderEvent");
    let mut found = brain::search(ctx, query, &scope.agent.id, scope.room.as_ref(), count, folders)?;
    let mut texts = Vec::new();
    for (i, hit) in found.iter_mut().enumerate() {
        let excerpt = hit.as_object_mut().and_then(|h| h.shift_remove("excerpt")).unwrap_or_default();
        texts.push(format!("{}\n{}", recall::heading(i + 1, hit), excerpt.as_str().unwrap_or("")));
    }
    if !found.is_empty() {
        crate::command_safety::mark_tainted(job, "brain");
    }
    step(job, &format!("{} matching approved sources", found.len()), "Brain");
    readers::seen_items(ctx, job, &found)?;
    job.set("citations", found);
    Ok(texts)
}

/// `/search` also reads the person's own files. A chat message reads them only by a tool its model asks
/// for. Reading may index the whole folder first, so it is done outside the transaction.
fn own_search(ctx: &Ctx, job: &Entry, scope: &Scope, query: &str) -> Option<BoxFuture<'static, Result<Value>>> {
    let may = scope.agent.contains("tools", "Brain");
    let vault = retrieval::own_notes(ctx, job, &scope.agent).filter(|_| may)?;
    let (model, weights) = (recall::model(ctx.config), Weights::mine(ctx));
    let (count, query) = (by_effort(job, [2, 5, 6, 10]), query.to_string());
    Some(Box::pin(async move {
        let found = tokio::task::spawn_blocking(move || {
            let notes = retrieval::notes(&vault, &query);
            let hits = retrieval::rank(&notes, model.as_deref(), &query, weights, false, count);
            let (hindsight, hindsight_notes) = retrieval::hindsight_summary(&vault, &query);
            json!({"hits": hits, "hindsight": hindsight, "hindsightNotes": hindsight_notes})
        });
        found.await.map_err(|_| Error::new(500, "The notes could not be read."))
    }))
}

/// The rest of `/search`, once the person's files have been read.
fn searched(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    let found = result?;
    let hits = found["hits"]
        .as_array()
        .or_else(|| found.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let hindsight = found["hindsight"].as_str();
    let hindsight_notes: Vec<String> = found["hindsightNotes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let scope = validate_job(ctx, job)?;
    let (_, arg) = parse(job.text("prompt"), &scope.agent);
    let mut docs = material(ctx, job, &scope.files)?;
    docs.extend(lookup(ctx, job, &scope, &arg)?);
    step(job, &format!("{} matching notes, tasks and meetings", hits.len()), "Brain");
    let text = |hit: &Value, key: &str| hit[key].as_str().unwrap_or("").to_string();
    docs.extend(hits.iter().map(|hit| format!("{} · {}\n{}", text(hit, "store"), text(hit, "title"), text(hit, "passage"))));
    let mut notes: Vec<String> = hits
        .iter()
        .filter(|hit| matches!(hit["store"].as_str(), Some("note" | "meeting")))
        .map(|hit| text(hit, "id"))
        .collect();
    if !docs.is_empty()
        && let Some(summary) = hindsight
    {
        docs.push(summary.to_string());
        for id in hindsight_notes {
            if !notes.contains(&id) {
                notes.push(id);
            }
        }
    }
    readers::seen(ctx, job, "note", &notes)?;
    agent_tools::note_read(job, notes);
    let result = answer(job, &scope, "search", &arg, docs.join("\n\n"))?;
    finish(ctx, job, "completed", &result)?;
    Ok(Next::Rest)
}

/// Text the job was started with: a linked item, attachments and a handed-off result.
pub fn material(ctx: &Ctx, job: &mut Entry, files: &[Entry]) -> Result<Vec<String>> {
    let mut docs = Vec::new();
    for read in hooks(job).iter().filter_map(|h| h.material) {
        docs.push(read(ctx, job)?);
    }
    if !files.is_empty() {
        let readable = files.iter().filter(|f| f.has("text"));
        docs = readable
            .map(|f| {
                let by = others::writer(ctx, f, &job.owner)?.map(|name| format!("\nWritten by {name}"));
                Ok(format!("{}{}\n{}", f.text("name"), by.unwrap_or_default(), f.text("text")))
            })
            .collect::<Result<_>>()?;
        step(job, &format!("Read {} of {} attachments as text", docs.len(), files.len()), "Attachments");
        // A picture without text can still be seen. `prepare` checks that something will look.
        if let Some(file) = files.iter().find(|f| !f.has("text") && f.text("type") != "Images") {
            let why = format!("{} has no readable text. Send your message again without it.", file.text("name"));
            valid(false, &why)?;
        }
    }
    if job.has("handoff") {
        docs.push(ctx.get(job.text("handoff"), "job")?.text("result").into());
        step(job, "Received a previous result", "Handoff");
    }
    if job.has("given") {
        docs.push(job.text("given").into());
    }
    Ok(docs)
}

const NO_EYES: &str =
    "Only a connected model answering a chat message can see a picture. Add a description first, or remove it.";

fn prepare(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    if let Some(plan) = hooks(job).iter().find_map(|h| h.plan) {
        return plan(ctx, job);
    }
    let scope = validate_job(ctx, job)?;
    // A task a model wrote is work to do, never one of the person's shortcuts.
    let shortcuts = !["beside", "handedBy", "planJob"].iter().any(|key| job.has(key));
    let (mut tool, mut arg) = match shortcuts {
        true => parse(job.text("prompt"), &scope.agent),
        false => ("chat".into(), job.text("prompt").into()),
    };
    let unseen = scope.files.iter().any(|f| !f.has("text") && f.text("type") == "Images");
    if tool == "search" && !job.has("skill") && !unseen && let Some(read) = own_search(ctx, job, &scope, &arg) {
        job.set("phase", "searching");
        return Ok(Next::Spawn(read));
    }
    let mut docs = material(ctx, job, &scope.files)?;
    let mut skill = String::new();
    if job.has("skill") {
        let spec = skills::resolve(ctx, job.text("skill"))?;
        let name = spec["name"].as_str().unwrap_or("");
        step(job, name, "Skill");
        skill = spec["instructions"].as_str().unwrap_or("").into();
        if tool == skills::slug(name) {
            tool = "chat".into();
        }
        valid(tool == "chat", "Use this skill with a plain message.")?;
        if let Some(run) = hooks(job).iter().find_map(|h| h.skill) {
            valid(!unseen, NO_EYES)?;
            return run(ctx, job, &scope, &arg);
        }
        valid(job.text("model") != LOCAL, "This instruction skill needs a connected model.")?;
    } else if tool == "chat" && shortcuts {
        for literal in module::all().filter_map(|m| m.literal) {
            let meant = literal(ctx, job, &scope.agent, &arg)?;
            if job.text("status") != "running" {
                return Ok(Next::Rest);
            }
            if let Some((name, text)) = meant {
                (tool, arg) = (name.into(), text);
                break;
            }
        }
    }
    // Skills can rename the tool above, so this looks at what will really run.
    valid(!unseen || (tool == "chat" && job.text("model") != LOCAL), NO_EYES)?;
    let result = match tool.as_str() {
        "needs" => {
            let agent = &scope.agent;
            let private = agent.has("lead") && agent.owner == ctx.actor && scope.room.is_none();
            valid(private && !job.has("schedule"), "Ask Mercury in your private chat.")?;
            attention::brief(ctx, job)?
        }
        "today" => today(ctx, job, &scope.agent)?,
        "page" | "draft" | "file" | "remember" | "brief" => return propose(ctx, job, &scope, &tool, &arg, docs),
        "help" => help(),
        "chat" | "search" | "summary" | "actions" => {
            if matches!(tool.as_str(), "chat" | "search") || docs.is_empty() {
                docs.extend(lookup(ctx, job, &scope, &arg)?);
            }
            let material = docs.join("\n\n");
            if tool == "chat" && job.text("model") != LOCAL {
                return model_run::request(ctx, job, &scope, &material, &skill);
            }
            answer(job, &scope, &tool, &arg, material)?
        }
        _ => match module::command(&tool) {
            Some(command) => return (command.run)(ctx, job, &scope.agent, &arg),
            None => return Err(Error::new(422, "Unknown tool. Use /help to list local tools.")),
        },
    };
    finish(ctx, job, "completed", &result)?;
    Ok(Next::Rest)
}

/// Extraction and search without a model. An open question with no matching source is refused
/// with directions, never answered.
fn answer(job: &mut Entry, scope: &Scope, tool: &str, arg: &str, material: String) -> Result<String> {
    let given = !scope.files.is_empty() || job.has("handoff") || job.has("given") || hooks(job).iter().any(|h| h.material.is_some());
    if matches!(tool, "summary" | "actions") || (tool == "chat" && given) {
        valid(!material.is_empty(), "No readable input. Attach a document or supply an approved source.")?;
        let actions = tool == "actions" || (tool == "chat" && scope.agent.text("task") == "actions");
        let label = if actions { "Extract actions" } else { "Extract summary" };
        step(job, "Selected relevant passages", label);
        let found = extract(&material, arg, by_effort(job, [3, 6, 8, 12]), actions);
        return Ok(if found.is_empty() { "No explicit next steps found.".into() } else { found });
    }
    if !material.is_empty() {
        return Ok(material);
    }
    valid(
        tool == "search",
        "Local tools found no matching knowledge. Use /help for available actions or select a configured chat model.",
    )?;
    Ok(retrieval::NOT_FOUND.into())
}

/// Show a page, draft, file or memory for review, or save it at once under Just do it.
fn propose(ctx: &Ctx, job: &mut Entry, scope: &Scope, tool: &str, arg: &str, mut docs: Vec<String>) -> Result<Next> {
    let required = match tool {
        "draft" => "Drafts",
        "remember" => "Memory",
        _ => "Artifacts",
    };
    valid(scope.agent.contains("tools", required), &format!("{required} is off for this agent."))?;
    valid(job.text("permission") != "Read only", "Read only prevents saving. No changes were made.")?;
    let answer = job.text("answer").to_string();
    let (title, body) = arg.split_once('|').unwrap_or((arg, ""));
    let (mut title, mut body) = (title.trim().to_string(), body.trim().to_string());
    if tool == "remember" {
        body = if arg.is_empty() { answer } else { arg.into() };
        title = clip(body.lines().next().unwrap_or("Memory"), 90);
    } else if tool == "brief" {
        if title.is_empty() {
            title = answer;
        }
        if title.is_empty() {
            waiting(ctx, job, "question", "What should the brief cover?")?;
            return Ok(Next::Rest);
        }
        docs.extend(lookup(ctx, job, scope, &title)?);
        valid(!docs.is_empty(), "No matching approved sources. Add knowledge or attach supporting material.")?;
        body = format!("# {title}\n\n{}", docs.join("\n\n"));
    } else if body.is_empty() {
        body = if answer.is_empty() { docs.join("\n\n") } else { answer };
    }
    if body.is_empty() {
        waiting(ctx, job, "question", "What text should I use?")?;
        return Ok(Next::Rest);
    }
    valid(body.chars().count() <= 50_000, "Use a shorter document for this action.")?;
    if title.is_empty() {
        title = if tool == "file" { "Untitled.txt" } else { "Untitled" }.into();
    }
    let name = filename(&title)?;
    job.set("proposal", json!({"tool": tool, "name": name, "text": body}));
    step(job, &format!("Prepared {name}"), required);
    others::mark(ctx, job)?;
    if job.text("permission") == "Ask me first" {
        let question = if tool == "remember" {
            "Add this to the Brain review queue?".to_string()
        } else {
            format!("Save {name}?")
        };
        waiting(ctx, job, "approval", &question)?;
    } else {
        job.set("phase", "apply").set("decision", "policy");
        ctx.save(job)?;
    }
    Ok(Next::Rest)
}

/// A command that worked outside the transaction returns its reply as text.
fn said(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    let reply = result?;
    validate_job(ctx, job)?;
    finish(ctx, job, "completed", reply.as_str().unwrap_or(""))?;
    Ok(Next::Rest)
}

fn apply(store: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    validate_job(ctx, job)?;
    let granted = match job.text("decision") {
        "approved" => job.text("permission") != "Read only",
        "policy" => job.text("permission") == "Just do it",
        _ => false,
    };
    valid(granted, "Approval required.")?;
    if let Some(phase) = hooks(job).iter().find_map(|h| h.apply) {
        return (phase.run)(store, ctx, job);
    }
    let change = job.get("proposal").clone();
    let field = |key: &str| change[key].as_str().unwrap_or("").to_string();
    let (scope, room, agent) = (job.scope.clone(), job.text("room").to_string(), job.text("agent").to_string());
    let (item, result) = if proposed(job) == "remember" {
        let memory =
            brain::Add {
                scope,
                room,
                agent,
                area: "Learnings".into(),
                title: field("name"),
                text: field("text"),
                ..brain::Add::default()
            };
        let item = brain::add(ctx, memory, Some(job))?;
        step(job, "Submitted for review", "Brain");
        (item, "Added to To review. It will be available once accepted.".to_string())
    } else {
        let kind = match proposed(job) {
            "draft" => "Drafts",
            "file" => "Text and code",
            "page" | "brief" => "Pages",
            // Only the feature that showed any other proposal knows what was approved.
            _ => return Err(Error::new(422, UNSUPPORTED)),
        };
        let page = library::Page {
            scope,
            room,
            agent,
            name: field("name"),
            text: field("text"),
            kind: kind.into(),
            working: false,
        };
        let item = library::author(ctx, page, Some(job))?;
        step(job, &format!("Created {}", item.text("name")), kind);
        let result = format!("Saved {} in {kind}.", item.text("name"));
        (item, result)
    };
    job.set("output", item.id).set("outputVersion", item.version);
    finish(ctx, job, "completed", &result)?;
    Ok(Next::Rest)
}

fn applied(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    match hooks(job).iter().find_map(|h| h.apply) {
        Some(phase) => (phase.done)(ctx, job, result),
        None => said(ctx, job, result),
    }
}

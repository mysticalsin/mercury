//! The board of a room: to do, working, checking, came back, done. One card, one owner.
//!
//! What a person completed on their room task, and their yes to a step of a plan, is done when they
//! say so: no model judges it. Anything else is done only with proof that fits the work, and after
//! somebody other than its owner has looked at it. The proof is taken by Mercury itself: the file is opened again, the page is read
//! again, the sent mail is looked for in Sent. Agents cannot write mail in a room, so mail proof is a
//! person's own sent card. A checker is another agent of the room, with another
//! model when there is one. It gets the task and the result and nothing else. After the third return a
//! person decides. A card with a room task and that task are one piece of work: the card follows what
//! is said on the task, and closes it when the card is done.
//! One case has nobody to look: a sole person's own mail in a shared room. Mercury found it in Sent,
//! and they close the card themselves.

use std::sync::Arc;

use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::entry::clip;
use crate::fields::{Line, Text, parse};
use crate::jobs::{self, LOCAL, Send, Submit, submit};
use crate::model_run::screened;
use crate::module::{Errand, Memory, Module};
use crate::{
    Action, Config, Ctx, Entry, Result, Store, agents, allow, history, library, mail_send, now, office, room_tasks,
    require, valid, web, workspaces,
};

/// The return that goes to a person.
const RETURNS: i64 = 3;
const KINDS: [&str; 5] = ["auto", "answer", "file", "page", "mail"];

pub static MODULE: Module = Module {
    name: "board",
    actions: &[
        Action { name: "card.add", run: |c, v| Ok(add(c, parse(v)?)?.view()) },
        Action { name: "card.start", run: |c, v| Ok(start(c, parse(v)?)?.view()) },
        Action { name: "card.hand-in", run: |c, v| Ok(hand_in(c, parse(v)?)?.view()) },
        Action { name: "card.decide", run: |c, v| Ok(decide(c, parse(v)?)?.view()) },
    ],
    tick: Some(tick),
    errand: Some(errand),
    needs: Some(needs),
    ..Module::NONE
};

fn number(card: &Entry) -> i64 {
    card.int("returns")
}

/// A new card. `who` is the agent or the person it belongs to, never both.
fn create(ctx: &Ctx, room: &str, title: &str, done: &str, who: (&str, &str), more: Value) -> Result<Entry> {
    let thread = agents::main(ctx, &ctx.get(room, "room")?)?;
    let mut fields = json!({
        "room": room, "thread": thread.id, "title": clip(title, 180), "done": clip(done, 600), "maker": who.0,
        "person": who.1, "kind": "auto", "address": "", "state": "todo", "job": "", "task": "", "plan": "",
        "check": "", "checker": "", "returns": 0, "reason": "", "decide": false, "why": "", "proof": null,
        "note": "", "file": "", "mail": "", "looking": false, "heard": 0,
    });
    if let (Some(fields), Value::Object(more)) = (fields.as_object_mut(), more) {
        fields.extend(more);
    }
    ctx.create("boardCard", fields, "room")
}

/// The card of one task of a plan.
pub(crate) fn plan_card(ctx: &Ctx, plan: &Entry, what: &str, done: &str, agent: &str, person: &str) -> Result<String> {
    let more = json!({"plan": plan.id});
    Ok(create(ctx, plan.text("room"), what, done, (agent, person), more)?.id)
}

/// The card of a task given to a person.
pub(crate) fn for_task(ctx: &Ctx, task: &Entry) -> Result<()> {
    let done = if task.text("text").is_empty() { task.text("title") } else { task.text("text") };
    let more = json!({"task": task.id});
    create(ctx, task.text("room"), task.text("title"), done, ("", task.text("assignee")), more)?;
    Ok(())
}

/// The run that now works on a card.
pub(crate) fn working(ctx: &Ctx, card: &str, run: &Entry) -> Result<()> {
    let mut card = ctx.get(card, "boardCard")?;
    card.set("state", "working").set("job", run.id.as_str());
    ctx.save(&mut card)
}

/// Ties a card to the room task that was just given to its person.
pub(crate) fn given(ctx: &Ctx, card: &str, task: &str) -> Result<()> {
    let mut card = ctx.get(card, "boardCard")?;
    card.set("task", task);
    ctx.save(&mut card)
}

/// Takes a card off the board and stops what runs for it. A finished card stays.
pub(crate) fn drop_card(ctx: &Ctx, id: &str, why: &str) -> Result<()> {
    let Some(mut card) = ctx.load(id)?.filter(|card| card.text("state") != "done") else { return Ok(()) };
    stop_runs(ctx, &card, why)?;
    card.set("state", "dropped").set("decide", false).set("looking", false);
    ctx.save(&mut card)
}

fn stop_runs(ctx: &Ctx, card: &Entry, why: &str) -> Result<()> {
    for key in ["job", "check"] {
        if let Some(mut run) = ctx.load(card.text(key))? {
            jobs::interrupt(ctx, &mut run, why)?;
        }
    }
    Ok(())
}

// ---- What a person does on the board ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    id: Line,
    version: i64,
    title: Text<1, 180>,
    done: Text<1, 600>,
    /// An agent's id or a person's address.
    who: Text<1, 254>,
    #[serde(default)]
    proof: Line,
    #[serde(default)]
    address: Text<0, 2000>,
}

fn add(ctx: &Ctx, p: Add) -> Result<Entry> {
    let room = ctx.at(&p.id, "room", p.version)?;
    let agent = room.contains("agents", &p.who);
    let person = *p.who == *room.owner || room.contains("members", &p.who);
    valid(agent || person, "Choose an agent or a person of this room.")?;
    let kind = if p.proof.is_empty() { "auto" } else { &*p.proof };
    valid(KINDS.contains(&kind), "Choose what shows that it is done.")?;
    valid(!agent || kind != "mail", "Agents cannot send mail in a room. Give a mail card to a person.")?;
    if kind == "page" {
        valid(web::checked_origin(ctx.config, &p.address).is_ok(), "Give the address of a page Mercury may read.")?;
    }
    let who = if agent { (&*p.who, "") } else { ("", &*p.who) };
    let more = json!({"kind": kind, "address": p.address});
    create(ctx, &room.id, &p.title, &p.done, who, more)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    id: Line,
    version: i64,
}

/// Only the person who made the card starts it: it runs as them, with their permission.
fn start(ctx: &Ctx, p: Card) -> Result<Entry> {
    let mut card = ctx.at(&p.id, "boardCard", p.version)?;
    allow(card.owner == ctx.actor)?;
    let waits = card.text("state") == "todo" && card.has("maker") && !card.has("plan");
    valid(waits, "This card does not wait to be started.")?;
    run(ctx, &mut card)?;
    ctx.save(&mut card)?;
    Ok(card)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandIn {
    id: Line,
    version: i64,
    note: Text<1, 4000>,
    #[serde(default)]
    file: Line,
    #[serde(default)]
    address: Text<0, 2000>,
    /// The person's own mail card that was sent.
    #[serde(default)]
    mail: Line,
}

fn hand_in(ctx: &Ctx, p: HandIn) -> Result<Entry> {
    let mut card = ctx.at(&p.id, "boardCard", p.version)?;
    allow(card.text("person") == ctx.actor)?;
    valid(["todo", "back"].contains(&card.text("state")), "This card is not waiting for your work.")?;
    valid(!card.has("decide") || number(&card) < RETURNS, "A person decides about this card now.")?;
    if !p.file.is_empty() {
        let file = ctx.get(&p.file, "artifact")?;
        let here = file.scope == "workspace" || file.text("room") == card.text("room");
        valid(here, "Choose a file the room can open.")?;
    }
    if !p.mail.is_empty() {
        let mail = ctx.own(&p.mail, "job")?;
        valid(mail_send::state(&mail) == "sent", "Choose a mail of yours that was sent.")?;
    }
    let step = card.has("plan");
    valid(!step || card.has("task"), "The plan has not reached this step yet. It comes to you when it does.")?;
    card.set("note", &*p.note).set("file", &*p.file).set("mail", &*p.mail);
    if !p.address.is_empty() {
        valid(web::checked_origin(ctx.config, &p.address).is_ok(), "Give the address of a page Mercury may read.")?;
        card.set("address", &*p.address);
    }
    if step {
        own_word(ctx, &mut card)?;
        finish_task(ctx, &card)?;
    } else {
        card.set("state", "checking").set("check", "").set("decide", false).set("proof", Value::Null);
    }
    ctx.save(&mut card)?;
    Ok(card)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decide {
    id: Line,
    version: i64,
    /// `accept`, `again` or `drop`.
    choice: Line,
    #[serde(default)]
    note: Text<0, 1000>,
}

fn decide(ctx: &Ctx, p: Decide) -> Result<Entry> {
    let mut card = ctx.at(&p.id, "boardCard", p.version)?;
    let room = ctx.get(card.text("room"), "room")?;
    allow(card.owner == ctx.actor || room.owner == ctx.actor)?;
    valid(!["done", "dropped"].contains(&card.text("state")), "This card is closed.")?;
    match &*p.choice {
        "drop" => {
            room_tasks::close(ctx, card.text("task"), "The card was dropped.")?;
            drop_card(ctx, &card.id, "The card was dropped.")?;
            return ctx.get(&card.id, "boardCard");
        }
        "accept" => {
            valid(card.has("decide"), "This card does not wait for a decision.")?;
            // Your own work is accepted by somebody else. One case has nobody else: your own mail that
            // Mercury itself found in Sent, on a card only you could ever accept.
            let alone = card.owner == ctx.actor && room.owner == ctx.actor;
            let seen = alone && card.get("proof")["kind"] == "mail";
            valid(card.text("person") != ctx.actor || seen, "Somebody else has to accept your own work.")?;
            valid(card.has("proof"), "There is no proof yet, so it cannot be done.")?;
            card.set("state", "done").set("decide", false).set("checker", ctx.actor.as_str());
            finish_task(ctx, &card)?;
        }
        "again" => {
            valid(card.has("decide"), "This card does not wait for a decision.")?;
            require(workspaces::at_work(ctx.db, &ctx.wid, &card.owner)?, 403, workspaces::GONE)?;
            // The run is the maker's, so a note somebody else wrote carries their name.
            let note = p.note.trim();
            if !note.is_empty() && card.owner == ctx.actor {
                card.set("reason", note);
            } else if !note.is_empty() {
                card.set("reason", format!("{} wrote: {note}", crate::others::name(ctx, &ctx.actor)));
            }
            let sent = card.has("mail");
            card.set("decide", false).set("why", "").set("check", "");
            if sent && !card.has("proof") {
                // Sent once is enough. Only Sent is looked in again.
                card.set("state", "checking");
            } else {
                card.set("state", "back").set("proof", Value::Null);
            }
        }
        _ => valid(false, "Choose accept, send again or drop.")?,
    }
    ctx.save(&mut card)?;
    Ok(card)
}

// ---- The way of a card ----

/// A person finished their own task, or said yes to their step of a plan. The yes is the proof of a
/// step; a task somebody ticked stays without one.
fn own_word(ctx: &Ctx, card: &mut Entry) -> Result<()> {
    stop_runs(ctx, card, "Its owner finished it.")?;
    card.set("state", "done").set("reason", "").set("decide", false).set("why", "").set("looking", false);
    let yes = if card.has("plan") { proof("yes", "Their own yes", "") } else { Value::Null };
    card.set("check", "").set("checker", "").set("proof", yes);
    Ok(())
}

/// What a checker answered, however it wrote it (`PASS`, `Pass.`, `**PASS**`), and its reason. `None`
/// is neither yes nor no.
pub(crate) fn verdict(said: &str) -> Option<(bool, &str)> {
    let said = said.trim_start_matches(|c: char| !c.is_alphanumeric());
    let end = said.find(|c: char| !c.is_alphabetic()).unwrap_or(said.len());
    let (first, rest) = said.split_at(end);
    let pass = match first.to_ascii_uppercase().as_str() {
        "PASS" | "PASSED" => true,
        "FAIL" | "FAILED" => false,
        _ => return None,
    };
    Some((pass, rest.trim_start_matches(|c: char| !c.is_alphanumeric())))
}

/// Puts the same check to the same checker once more, when its answer was neither.
pub(crate) fn ask_again(ctx: &Ctx, before: &Entry) -> Result<Entry> {
    let prompt = format!(
        "{}\nYour last answer began with neither PASS nor FAIL. Begin with one of the two.",
        before.text("prompt")
    );
    let delegate = before.text("agent").into();
    let send = Send { thread: before.text("thread").into(), delegate, prompt, ..Send::default() };
    let mut next = submit(ctx, send, Submit { aside: true, ..Submit::default() })?;
    for key in ["permission", "model", "given", "planCheck", "planJob", "boardRun"] {
        if let Some(value) = before.data.get(key) {
            next.set(key, value.clone());
        }
    }
    next.set("askedAgain", true);
    history::carry(ctx, &mut next, before)?;
    ctx.save(&mut next)?;
    Ok(next)
}

fn proof(kind: &str, name: &str, reference: &str) -> Value {
    json!({"kind": kind, "name": clip(name, 200), "ref": reference, "at": now()})
}

fn ask_person(card: &mut Entry, why: &str) {
    card.set("decide", true).set("why", why).set("looking", false);
}

/// Whether a run did something outside Mercury, so that it is not done again without a yes.
fn went_out(run: &Entry) -> bool {
    !run.items("sent").is_empty() || !mail_send::state(run).is_empty()
}

fn came_back(ctx: &Ctx, card: &mut Entry, why: &str) -> Result<()> {
    let returns = number(card) + 1;
    card.set("returns", returns).set("reason", clip(why, 600)).set("state", "back").set("check", "");
    card.set("proof", Value::Null).set("looking", false);
    // The task and its card are one piece of work: it is open again, with the reason.
    let plain = verdict(why).map_or(why, |(_, reason)| reason);
    room_tasks::came_back(ctx, card.text("task"), &format!("Came back from the check: {}", clip(plain, 600)))?;
    if returns >= RETURNS {
        ask_person(card, "It came back three times, so a person decides.");
    } else if card.has("maker") && ctx.load(card.text("job"))?.is_some_and(|run| went_out(&run)) {
        ask_person(card, "It already reached outside Mercury, so it is not done again without you.");
    }
    Ok(())
}

/// Starts the work of an agent's card, or does it again after it came back.
fn run(ctx: &Ctx, card: &mut Entry) -> Result<()> {
    let before = ctx.load(card.text("job"))?;
    let mut prompt = format!("Card: {}\nIt is done when: {}", card.text("title"), card.text("done"));
    if card.has("reason") {
        prompt = format!("{prompt}\nIt came back: {}\nDo it again and put that right.", card.text("reason"));
    }
    let send = Send { thread: card.text("thread").into(), delegate: card.text("maker").into(), prompt, ..Send::default() };
    let mut next = submit(ctx, send, Submit { aside: true, ..Submit::default() })?;
    next.set("boardRun", card.id.as_str());
    if let Some(before) = &before {
        let ceiling = jobs::narrower(before.text("permission"), next.text("permission"));
        next.set("permission", ceiling);
        history::carry(ctx, &mut next, before)?;
        let mut given = before.text("given").to_string();
        if before.text("status") == "completed" {
            given = format!("{given}\n\nYour earlier result:\n{}", clip(before.text("result"), 4000));
        }
        if !given.trim().is_empty() {
            next.set("given", given.trim());
        }
    }
    ctx.save(&mut next)?;
    card.set("job", next.id.as_str()).set("state", "working").set("check", "").set("proof", Value::Null);
    Ok(())
}

/// The agent that looks at a card: never its owner, with another model when the room has one.
fn checker(ctx: &Ctx, card: &Entry, used: &str) -> Result<Option<Entry>> {
    let room = ctx.get(card.text("room"), "room")?;
    let mut found = Vec::new();
    for id in room.strings("agents") {
        let Some(agent) = ctx.load(&id)?.filter(|a| !a.has("archived")) else { continue };
        let model = agent.text("model");
        let shared = !room.has("shared") || agent.scope == "workspace";
        if id != card.text("maker") && shared && model != LOCAL && ctx.config.may_run(model) {
            found.push(agent);
        }
    }
    found.sort_by_key(|a| (a.text("model") == used, room.text("lead") != a.id));
    Ok(found.into_iter().next())
}

/// Sends the task, the result and the proof to another agent. The maker's own words about the work
/// are not part of it, unless the words are the result.
fn judge(ctx: &Ctx, card: &mut Entry, shown: Value, material: &str) -> Result<()> {
    let name = shown["name"].as_str().unwrap_or("").to_string();
    card.set("proof", shown).set("looking", false);
    let made = made_by(ctx, card)?;
    let room = ctx.get(card.text("room"), "room")?;
    // In a shared room a private mail's words are not shown to the room.
    if card.has("mail") && room.has("shared") && made.as_ref().is_some_and(|mail| mail.scope == "private") {
        ask_person(card, "The mail is private to its owner, so another agent does not read it.");
        return Ok(());
    }
    let used = made.as_ref().map_or("", |run| run.text("model"));
    let Some(agent) = checker(ctx, card, used)? else {
        ask_person(card, "No other agent with a connected model can check this.");
        return Ok(());
    };
    if let Some(run) = &made
        && !history::may_receive(ctx, run, &agent, Some(&room))?
    {
        ask_person(card, "The checker may not read what this was made from.");
        return Ok(());
    }
    let prompt = format!(
        "Check the work on one card. The task: {}\nIt is done when: {}\nMercury's proof: {name}\nAnswer PASS or \
         FAIL as the first word, then one sentence why.",
        card.text("title"),
        card.text("done"),
    );
    let send = Send { thread: card.text("thread").into(), delegate: agent.id.clone(), prompt, ..Send::default() };
    let mut check = submit(ctx, send, Submit { aside: true, ..Submit::default() })?;
    check.set("permission", "Read only").set("planCheck", true).set("boardRun", card.id.as_str());
    check.set("model", agent.text("model")).set("given", format!("Result:\n{}", clip(material, 12_000)));
    if let Some(run) = &made {
        history::carry(ctx, &mut check, run)?;
    }
    ctx.save(&mut check)?;
    card.set("check", check.id.as_str()).set("checker", agent.text("name"));
    Ok(())
}

/// A file opens when its bytes are there and, for a document, the app's own reader reads them.
fn opens(ctx: &Ctx, file: &Entry) -> Result<bool> {
    if !file.has("uploaded") {
        return Ok(!file.text("text").trim().is_empty());
    }
    let data = library::content(ctx, &file.id)?;
    let ending = file.text("name").rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
    Ok(match ending.as_str() {
        "docx" | "xlsx" | "pptx" | "odt" => office::text(&data, &ending, 200).is_ok(),
        "pdf" => data.starts_with(b"%PDF"),
        _ => !data.is_empty(),
    })
}

fn made_files(card: &Entry, run: Option<&Entry>) -> Vec<String> {
    let mut ids = run.map_or_else(Vec::new, |run| run.strings("made"));
    let output = run.map_or("", |run| run.text("output"));
    for id in [output, card.text("file")] {
        if !id.is_empty() && !ids.iter().any(|known| known == id) {
            ids.push(id.into());
        }
    }
    ids
}

/// The kind of proof this card needs. Left open, it follows what was really made.
fn kind(card: &Entry, run: Option<&Entry>) -> &'static str {
    if let Some(kind) = KINDS.iter().skip(1).find(|kind| **kind == card.text("kind")) {
        return kind;
    }
    if card.has("mail") {
        "mail"
    } else if !made_files(card, run).is_empty() {
        "file"
    } else if run.is_none() && card.has("address") {
        "page"
    } else {
        "answer"
    }
}

fn address(card: &Entry) -> String {
    if card.has("address") {
        return card.text("address").into();
    }
    let words = [card.text("done"), card.text("title")].join(" ");
    let found = words.split_whitespace().find(|word| word.starts_with("https://"));
    found.unwrap_or("").trim_end_matches(['.', ',', ')', ';']).into()
}

/// The run behind a card: the mail that was handed in, or the agent's work.
fn made_by(ctx: &Ctx, card: &Entry) -> Result<Option<Entry>> {
    ctx.load(card.text(if card.has("mail") { "mail" } else { "job" }))
}

/// Takes the proof of a card that waits to be checked. What needs the network is left to [`errand`].
fn prove(ctx: &Ctx, card: &mut Entry) -> Result<()> {
    let run = made_by(ctx, card)?;
    let result = match &run {
        Some(run) => run.text("result").to_string(),
        None => card.text("note").to_string(),
    };
    match kind(card, run.as_ref()) {
        "file" => {
            let mut names = Vec::new();
            let mut seen = Vec::new();
            let mut first = String::new();
            let room = ctx.get(card.text("room"), "room")?;
            for id in made_files(card, run.as_ref()) {
                let Some(file) = ctx.load(&id)?.filter(|file| ctx.visible(file).unwrap_or(false)) else {
                    return came_back(ctx, card, "No proof: a file it made is gone.");
                };
                if !opens(ctx, &file)? {
                    let why = format!("No proof: {} does not open.", file.text("name"));
                    return came_back(ctx, card, &why);
                }
                // In a shared room a private file's words are not shown to the room.
                if room.has("shared") && file.scope == "private" {
                    card.set("proof", proof("file", &format!("{} opens", file.text("name")), &id));
                    ask_person(card, "The file is private to its owner, so another agent does not read it.");
                    return Ok(());
                }
                names.push(file.text("name").to_string());
                seen.push(format!("{}\n{}", file.text("name"), clip(file.text("text"), 6000)));
                if first.is_empty() {
                    first = id;
                }
            }
            if names.is_empty() {
                return came_back(ctx, card, "No proof: no file was made.");
            }
            let shown = proof("file", &format!("{} opened again", names.join(", ")), &first);
            judge(ctx, card, shown, &seen.join("\n\n"))
        }
        "mail" => {
            let state = run.as_ref().map_or("", mail_send::state);
            match state {
                "sent" => {
                    card.set("looking", true);
                }
                "saved" => ask_person(card, "The mail was saved as a draft, not sent."),
                "queued" | "sending" | "checking" => return Ok(()),
                "unsure" => ask_person(card, "It is not certain whether the mail went."),
                _ => return came_back(ctx, card, "No proof: no mail was sent."),
            }
            Ok(())
        }
        "page" => {
            if address(card).is_empty() {
                return came_back(ctx, card, "No proof: there is no page address to read again.");
            }
            card.set("looking", true);
            Ok(())
        }
        _ => {
            if result.trim().is_empty() {
                return came_back(ctx, card, "No proof: there is no result.");
            }
            judge(ctx, card, proof("answer", "The written result", ""), &result)
        }
    }
}

/// What a room task says about its person's card. Each change of the task is heard once.
fn follow_task(ctx: &Ctx, card: &mut Entry) -> Result<()> {
    let Some(task) = ctx.load(card.text("task"))?.filter(|task| task.version != card.int("heard")) else {
        return Ok(());
    };
    card.set("heard", task.version);
    let back = card.text("state") == "back";
    if card.text("person") != task.text("assignee") {
        card.set("person", task.text("assignee"));
        // What came back was somebody else's work.
        if back {
            card.set("state", "todo").set("reason", "").set("decide", false).set("why", "").set("check", "");
            card.set("proof", Value::Null).set("note", "").set("file", "").set("mail", "");
            return Ok(());
        }
    }
    let note = |event: &str| {
        let found = task.items("events").iter().rev().find(|e| e["event"] == event);
        found.and_then(|e| e["note"].as_str()).unwrap_or("").to_string()
    };
    match task.text("state") {
        // A person who has to decide about the card is not overtaken by the task.
        "completed" => {
            card.set("note", note("Completed"));
            own_word(ctx, card)?;
        }
        "cancelled" => {
            card.set("state", "dropped").set("decide", false);
        }
        "blocked" if !back => {
            card.set("state", "working").set("reason", format!("Blocked: {}", note("Blocked")));
        }
        "open" if !back => {
            let begun = task.items("events").iter().any(|e| e["event"] == "Progress" || e["event"] == "Resumed");
            if begun {
                card.set("state", "working").set("reason", "");
            }
        }
        _ => {}
    }
    Ok(())
}

/// A card that is done leaves no task open behind it.
fn finish_task(ctx: &Ctx, card: &Entry) -> Result<()> {
    room_tasks::complete(ctx, card.text("task"), card.text("person"), card.text("note"))
}

/// One step of one card.
fn advance(ctx: &Ctx, card: &mut Entry) -> Result<()> {
    // Its person may finish the task while a check of it still runs or waits.
    if card.text("state") == "checking"
        && let Some(task) = ctx.load(card.text("task"))?
    {
        if task.text("state") == "completed" {
            return own_word(ctx, card);
        }
        if card.has("decide") {
            card.set("heard", task.version);
            return Ok(());
        }
    }
    match card.text("state") {
        "todo" | "working" | "back" if card.has("task") => follow_task(ctx, card),
        "working" => {
            let Some(run) = ctx.load(card.text("job"))? else { return Ok(()) };
            if jobs::is_active(&run) {
                return Ok(());
            }
            if run.text("status") == "completed" {
                card.set("state", "checking");
            } else {
                card.set("state", "back").set("reason", clip(run.text("result"), 600));
                ask_person(card, "The work ended without finishing.");
            }
            Ok(())
        }
        "checking" if !card.has("check") => prove(ctx, card),
        "checking" => {
            let check = ctx.get(card.text("check"), "job")?;
            if jobs::is_active(&check) {
                return Ok(());
            }
            if check.text("status") != "completed" {
                ask_person(card, "The check could not be made.");
                return Ok(());
            }
            let said = check.text("result").trim();
            match verdict(said) {
                Some((true, _)) => {
                    card.set("state", "done").set("reason", "");
                    return finish_task(ctx, card);
                }
                Some((false, _)) => {}
                None if !check.has("askedAgain") => {
                    let next = ask_again(ctx, &check)?;
                    card.set("check", next.id.as_str());
                    return Ok(());
                }
                None => {
                    ask_person(card, "The check gave no clear yes or no, so a person decides.");
                    return Ok(());
                }
            }
            // The checker's words about a note stay with the check, where a lock reaches them.
            let why = if check.strings("notes").is_empty() {
                said.to_string()
            } else {
                "The reason quotes notes. Open the check to read it.".into()
            };
            came_back(ctx, card, &why)
        }
        // It came back and its agent does it again. A person hands in again by themselves.
        "back" if card.has("maker") => run(ctx, card),
        _ => Ok(()),
    }
}

/// As far as a card goes without waiting for a run, a person or the network.
fn steps(ctx: &Ctx, card: &mut Entry) -> Result<()> {
    for _ in 0..3 {
        let before = card.data.clone();
        advance(ctx, card)?;
        if card.data == before || card.has("decide") || card.has("looking") {
            break;
        }
    }
    Ok(())
}

/// Moves every open card on by one step. A step that fails is undone and goes to a person. Only cards
/// that can move are looked at: a card with a task when the task changed, others when no run of theirs
/// is still active. So there is no limit that waiting cards could fill.
fn tick(db: &Connection, config: &Arc<Config>, _: i64) -> Result<()> {
    let rows = db
        .prepare_cached(
            "SELECT e.workspace,e.id,e.owner FROM entries e JOIN members m ON m.workspace=e.workspace \
             AND m.address=e.owner WHERE e.kind='boardCard' AND NOT EXISTS (SELECT 1 FROM accounts a \
             JOIN credentials c ON c.account=a.instance WHERE a.address=e.owner AND c.disabled=1) \
             AND json_extract(e.data,'$.state') IN ('todo','working','checking','back') \
             AND CASE WHEN json_extract(e.data,'$.task')!='' \
                 AND (json_extract(e.data,'$.state')!='checking' OR json_extract(e.data,'$.decide')) \
             THEN EXISTS (SELECT 1 FROM entries t WHERE t.workspace=e.workspace \
                 AND t.id=json_extract(e.data,'$.task') AND t.version IS NOT json_extract(e.data,'$.heard')) \
             ELSE json_extract(e.data,'$.state')!='todo' \
                 AND NOT (json_extract(e.data,'$.state')='back' AND json_extract(e.data,'$.maker')='') \
                 AND NOT json_extract(e.data,'$.decide') AND NOT json_extract(e.data,'$.looking') \
                 AND NOT EXISTS (SELECT 1 FROM entries j WHERE j.workspace=e.workspace \
                     AND j.id=CASE json_extract(e.data,'$.state') WHEN 'working' THEN json_extract(e.data,'$.job') \
                         WHEN 'checking' THEN json_extract(e.data,'$.check') END \
                     AND json_extract(j.data,'$.status') IN ('queued','running','waiting')) \
             END ORDER BY e.rowid",
        )?
        .query_map(params![], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (workspace, id, owner) in rows {
        let ctx = Ctx::new(db, &workspace, &owner, config)?;
        let Some(mut card) = ctx.load(&id)? else { continue };
        let before = card.data.clone();
        db.execute_batch("SAVEPOINT card")?;
        let stepped = match ctx.visible(&card)? {
            true => steps(&ctx, &mut card),
            false => Ok(()),
        };
        if let Err(error) = stepped {
            db.execute_batch("ROLLBACK TO card")?;
            card.data = before.clone();
            ask_person(&mut card, &error.message);
        }
        if card.data != before {
            ctx.save(&mut card)?;
        }
        db.execute_batch("RELEASE card")?;
    }
    Ok(())
}

/// What a second look found: the proof and what the checker reads, or why there is none.
type Found = std::result::Result<(Value, String), String>;

fn looked(db: &Connection, ctx: &Ctx, id: &str, found: Found) -> Result<()> {
    let Some(mut card) = ctx.load(id)?.filter(|c| c.text("state") == "checking" && c.has("looking")) else {
        return Ok(());
    };
    // Its owner left the room. It waits, and nobody can change it for them.
    if !ctx.visible(&card)? {
        return Ok(());
    }
    match found {
        Ok((shown, material)) => {
            // A check that cannot be started goes to a person. Trying again would read again, for ever.
            db.execute_batch("SAVEPOINT look")?;
            if let Err(error) = judge(ctx, &mut card, shown, &material) {
                db.execute_batch("ROLLBACK TO look")?;
                ask_person(&mut card, &error.message);
            }
            db.execute_batch("RELEASE look")?;
        }
        Err(why) => ask_person(&mut card, &why),
    }
    ctx.save(&mut card)
}

/// What a second look does away from the database, or why there can be none.
type Look = std::result::Result<futures::future::BoxFuture<'static, Result<Value>>, String>;

fn look(store: &Arc<Store>, db: &Connection, ctx: &Ctx, card: &Entry) -> Result<Look> {
    let run = made_by(ctx, card)?;
    if kind(card, run.as_ref()) != "mail" {
        let (address, store, actor) = (address(card), store.clone(), ctx.actor.clone());
        return Ok(Ok(Box::pin(async move {
            // Written down before anything leaves this computer.
            let outcome = web::outcome_before(&store.config, &address);
            let act = Act { kind: "web read", destination: &address, outcome, ..Act::default() };
            store.write(|db| actions::append(db, &actor, &act))?;
            Ok(match web::fetch(&store.config, &address).await {
                Ok(page) => {
                    let name = if page.title.is_empty() { &page.url } else { &page.title };
                    let shown = proof("page", &format!("{name}, read again"), &page.url);
                    json!({"proof": shown, "seen": format!("{}\n{}", page.url, page.text)})
                }
                Err(failure) => json!({"why": format!("The page could not be read. {}", failure.error.message)}),
            })
        })));
    }
    let Some(run) = run else { return Ok(Err("The sent mail is gone, so it cannot be looked for.".into())) };
    // The mail belongs to the person who sent it, and only their account can look.
    let theirs = Ctx::new(db, &ctx.wid, &run.owner, &store.config)?;
    let Some(look) = mail_send::look_in_sent(&theirs, &run)? else {
        return Ok(Err("This connection cannot look in Sent, so this card cannot be shown as done.".into()));
    };
    // In a shared room not even the subject of a private mail is shown to the room.
    let private = ctx.get(card.text("room"), "room")?.has("shared") && run.scope == "private";
    let subject = run.get("proposal")["name"].as_str().unwrap_or("").to_string();
    let text = format!("Subject: {subject}\n{}", run.get("proposal")["text"].as_str().unwrap_or(""));
    Ok(Ok(Box::pin(async move {
        let found = look.await;
        Ok(if found["state"] != "sent" {
            let why = found["why"].as_str().unwrap_or("It was not found.");
            json!({"why": format!("The mail left, but Mercury did not find it in Sent. {why} Send back looks again.")})
        } else if private {
            json!({"proof": proof("mail", "The mail, found in Sent", ""), "seen": ""})
        } else {
            let link = found["link"].as_str().unwrap_or("");
            json!({"proof": proof("mail", &format!("{subject}, found in Sent"), link), "seen": text})
        })
    })))
}

/// Reads a page or looks in Sent, one card at a time.
fn errand(store: &Arc<Store>, db: &Connection, _: i64, _: &mut Memory) -> Result<Option<Errand>> {
    let rows = db
        .prepare_cached(
            "SELECT e.id,e.workspace,e.owner FROM entries e JOIN members m ON m.workspace=e.workspace \
             AND m.address=e.owner WHERE e.kind='boardCard' AND json_extract(e.data,'$.looking') \
             AND json_extract(e.data,'$.state')='checking' AND NOT EXISTS (SELECT 1 FROM accounts a JOIN credentials c \
             ON c.account=a.instance WHERE a.address=e.owner AND c.disabled=1) ORDER BY e.rowid",
        )?
        .query_map(params![], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, workspace, actor) in rows {
        let ctx = Ctx::new(db, &workspace, &actor, &store.config)?;
        let Some(mut card) = ctx.load(&id)? else { continue };
        if !ctx.visible(&card)? {
            continue;
        }
        db.execute_batch("SAVEPOINT look")?;
        let ready = look(store, db, &ctx, &card).unwrap_or_else(|error| Err(error.message));
        let work = match ready {
            Ok(work) => work,
            Err(why) => {
                db.execute_batch("ROLLBACK TO look")?;
                db.execute_batch("RELEASE look")?;
                ask_person(&mut card, &why);
                ctx.save(&mut card)?;
                return Ok(None);
            }
        };
        db.execute_batch("RELEASE look")?;
        let done = move |db: &Connection, config: &Arc<Config>, _: i64, _: &mut Memory, result: Result<Value>| {
            let ctx = Ctx::new(db, &workspace, &actor, config)?;
            let found: Found = match result {
                Ok(value) if value.get("proof").is_some() => {
                    let seen = screened(value["seen"].as_str().unwrap_or(""), &mut 0);
                    Ok((value["proof"].clone(), seen))
                }
                Ok(value) => Err(value["why"].as_str().unwrap_or("The proof could not be taken.").into()),
                Err(error) => Err(format!("The proof could not be taken. {}", error.message)),
            };
            looked(db, &ctx, &id, found)
        };
        return Ok(Some(Errand { work, done: Box::new(done) }));
    }
    Ok(None)
}

/// A card waits for a person: to decide about it, or to put right what came back.
fn needs(ctx: &Ctx, card: &Entry) -> Result<Option<String>> {
    if card.kind != "boardCard" || ["done", "dropped"].contains(&card.text("state")) {
        return Ok(None);
    }
    let returned = card.text("state") == "back" && card.text("person") == ctx.actor;
    let decides = card.has("decide")
        && (card.owner == ctx.actor || ctx.load(card.text("room"))?.is_some_and(|room| room.owner == ctx.actor));
    Ok((returned || decides).then(|| format!("Board · {}", card.text("title"))))
}

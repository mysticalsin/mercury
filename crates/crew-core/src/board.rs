//! The board of a room: to do, working, checking, came back, done. One card, one owner.
//!
//! A card is done only with proof that fits the work, and after somebody other than its owner has
//! looked at it. The proof is taken by Mercury itself: the file is opened again, the page is read
//! again, the sent mail is looked for in Sent. Agents cannot write mail in a room, so mail proof is a
//! person's own sent card. A checker is another agent of the room, with another
//! model when there is one. It gets the task and the result and nothing else. After the third return a
//! person decides.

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
    Action, Config, Ctx, Entry, Result, Store, agents, allow, history, library, mail_send, now, office, valid, web,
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
        "note": "", "file": "", "mail": "", "looking": false,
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
    card.set("note", &*p.note).set("file", &*p.file).set("mail", &*p.mail);
    if !p.address.is_empty() {
        valid(web::checked_origin(ctx.config, &p.address).is_ok(), "Give the address of a page Mercury may read.")?;
        card.set("address", &*p.address);
    }
    card.set("state", "checking").set("check", "").set("decide", false).set("proof", Value::Null);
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
            drop_card(ctx, &card.id, "The card was dropped.")?;
            return ctx.get(&card.id, "boardCard");
        }
        "accept" => {
            valid(card.has("decide"), "This card does not wait for a decision.")?;
            valid(card.text("person") != ctx.actor, "Somebody else has to accept your own work.")?;
            // A sent mail that Mercury could not find may be seen there by a person.
            if !card.has("proof") && card.has("mail") {
                card.set("proof", proof("mail", "A person found it in Sent", ""));
            }
            valid(card.has("proof"), "There is no proof yet, so it cannot be done.")?;
            card.set("state", "done").set("decide", false).set("checker", ctx.actor.as_str());
        }
        "again" => {
            valid(card.has("decide"), "This card does not wait for a decision.")?;
            if !p.note.trim().is_empty() {
                card.set("reason", p.note.trim());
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
        history::carry(&mut next, before);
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
    let used = made.as_ref().map_or("", |run| run.text("model"));
    let Some(agent) = checker(ctx, card, used)? else {
        ask_person(card, "No other agent with a connected model can check this.");
        return Ok(());
    };
    let room = ctx.get(card.text("room"), "room")?;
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
        history::carry(&mut check, run);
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
            let room = ctx.get(card.text("room"), "room")?;
            let state = run.as_ref().map_or("", mail_send::state);
            match state {
                "sent" => {
                    card.set("looking", true);
                    // In a shared room a private mail's words are not shown to the room.
                    if room.has("shared") && run.as_ref().is_some_and(|mail| mail.scope == "private") {
                        ask_person(card, "The mail is private to its owner, so another agent does not read it.");
                    }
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

/// What a room task says about its person's card.
fn follow_task(ctx: &Ctx, card: &mut Entry) -> Result<()> {
    let Some(task) = ctx.load(card.text("task"))? else { return Ok(()) };
    if card.text("person") != task.text("assignee") {
        card.set("person", task.text("assignee"));
    }
    let note = |event: &str| {
        let found = task.items("events").iter().rev().find(|e| e["event"] == event);
        found.and_then(|e| e["note"].as_str()).unwrap_or("").to_string()
    };
    match task.text("state") {
        "completed" => {
            card.set("note", note("Completed")).set("state", "checking");
        }
        "cancelled" => {
            card.set("state", "dropped");
        }
        "blocked" => {
            card.set("state", "working").set("reason", format!("Blocked: {}", note("Blocked")));
        }
        _ => {
            let begun = task.items("events").iter().any(|e| e["event"] == "Progress" || e["event"] == "Resumed");
            if begun {
                card.set("state", "working").set("reason", "");
            }
        }
    }
    Ok(())
}

/// One step of one card.
fn advance(ctx: &Ctx, card: &mut Entry) -> Result<()> {
    match card.text("state") {
        "todo" if card.has("task") => follow_task(ctx, card),
        "working" if card.has("task") => follow_task(ctx, card),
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
            if said.starts_with("PASS") {
                card.set("state", "done").set("reason", "");
                return Ok(());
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

/// Moves every open card on by one step. A step that fails is undone and goes to a person.
fn tick(db: &Connection, config: &Arc<Config>, _: i64) -> Result<()> {
    let rows = db
        .prepare_cached(
            "SELECT e.workspace,e.id,e.owner FROM entries e JOIN members m ON m.workspace=e.workspace \
             AND m.address=e.owner WHERE e.kind='boardCard' \
             AND json_extract(e.data,'$.state') IN ('todo','working','checking','back') \
             AND (json_extract(e.data,'$.state')!='todo' OR json_extract(e.data,'$.task')!='') \
             AND NOT (json_extract(e.data,'$.state')='back' AND json_extract(e.data,'$.maker')='') \
             AND NOT json_extract(e.data,'$.decide') AND NOT json_extract(e.data,'$.looking') \
             ORDER BY e.rowid LIMIT 100",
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

fn looked(ctx: &Ctx, id: &str, found: Found) -> Result<()> {
    let Some(mut card) = ctx.load(id)?.filter(|c| c.text("state") == "checking" && c.has("looking")) else {
        return Ok(());
    };
    match found {
        Ok((shown, material)) => judge(ctx, &mut card, shown, &material)?,
        Err(why) => ask_person(&mut card, &why),
    }
    ctx.save(&mut card)
}

/// Reads a page or looks in Sent, one card at a time.
fn errand(store: &Arc<Store>, db: &Connection, _: i64, _: &mut Memory) -> Result<Option<Errand>> {
    let sql = "SELECT e.id,e.workspace,e.owner FROM entries e JOIN members m ON m.workspace=e.workspace \
               AND m.address=e.owner WHERE e.kind='boardCard' AND json_extract(e.data,'$.looking') \
               AND json_extract(e.data,'$.state')='checking' ORDER BY e.rowid LIMIT 1";
    let row = |r: &rusqlite::Row| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?));
    let Some((id, workspace, actor)) = rusqlite::OptionalExtension::optional(db.query_row(sql, [], row))? else {
        return Ok(None);
    };
    let ctx = Ctx::new(db, &workspace, &actor, &store.config)?;
    let Some(mut card) = ctx.load(&id)? else { return Ok(None) };
    let run = made_by(&ctx, &card)?;
    let work: futures::future::BoxFuture<'static, Result<Value>> = if kind(&card, run.as_ref()) == "mail" {
        let Some(run) = run else { return Ok(None) };
        // The mail belongs to the person who sent it, and only their account can look.
        let theirs = Ctx::new(db, &workspace, &run.owner, &store.config)?;
        let Some(look) = mail_send::look_in_sent(&theirs, &run)? else {
            ask_person(&mut card, "This connection cannot look in Sent.");
            ctx.save(&mut card)?;
            return Ok(None);
        };
        let subject = run.get("proposal")["name"].as_str().unwrap_or("").to_string();
        let text = format!("Subject: {subject}\n{}", run.get("proposal")["text"].as_str().unwrap_or(""));
        Box::pin(async move {
            let found = look.await;
            Ok(if found["state"] == "sent" {
                let link = found["link"].as_str().unwrap_or("");
                json!({"proof": proof("mail", &format!("{subject}, found in Sent"), link), "seen": text})
            } else {
                json!({"why": format!("The mail left, but {}", found["why"].as_str().unwrap_or("it was not found"))})
            })
        })
    } else {
        let (address, store, actor) = (address(&card), store.clone(), actor.clone());
        Box::pin(async move {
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
        })
    };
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
        looked(&ctx, &id, found)
    };
    Ok(Some(Errand { work, done: Box::new(done) }))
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

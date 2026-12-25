//! "Are we ready?": what belongs to a question about a room, a name, a day or some words, in four
//! parts. Done holds only what has a proof Mercury took or can show now; what somebody ticked, or
//! an agent said it finished, stands apart. Made by rules from the one list of tasks, the records,
//! the boards, the sent mails and what waits for the person. Nothing is changed or sent here, and
//! what a card or a mail says is only shown, never done.

use std::collections::{HashMap, HashSet};

use agent_engine::Risk;
use chrono::{DateTime, Datelike, Days, NaiveDate, Weekday};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::search::fold;
use workspace_core::without_day;

use crate::agent_tools::Locks;
use crate::extract_claims::{self, holds};
use crate::fields::{Line, parse};
use crate::module::{Module, Tool, ToolContext, ToolOutput};
use crate::records::Claim;
use crate::{Action, Ctx, Entry, Result, attention, lead, mail_send, now, recap, records, tasks, todos, valid};

/// Lines of one part that are listed. The counts are of all of them.
const LISTED: usize = 50;
/// Decision cards shown with the answer.
const CARDS: usize = 3;
/// Other matches offered.
const OFFERED: usize = 5;

pub static MODULE: Module = Module {
    name: "ready",
    actions: &[Action { name: "ready.read", run: |c, v| read(c, parse(v)?) }],
    tools: Some(tools),
    ..Module::NONE
};

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Question {
    /// The person's own words.
    #[serde(default)]
    about: Option<Line>,
    /// A day, `YYYY-MM-DD`, or a word for one.
    #[serde(default)]
    until: Option<Line>,
    /// The room or record whose page the question was asked from.
    #[serde(default)]
    id: Option<Line>,
    #[serde(default)]
    zone: Option<Line>,
}

#[derive(Clone, Serialize)]
struct Proof {
    /// `answer`, `file`, `page` or `mail`.
    kind: String,
    name: String,
    #[serde(rename = "ref")]
    reference: String,
}

/// One line. `store` and `source` say what opens when it is pressed.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    text: String,
    store: String,
    source: String,
    source_title: String,
    /// Empty where nobody was asked for.
    who: String,
    /// `YYYY-MM-DD`, or empty.
    date: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    proof: Option<Proof>,
    /// The room it is of, for matching.
    #[serde(skip)]
    room: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Done,
    Ticked,
    Open,
    Blocked,
}

#[derive(Default)]
struct Found {
    items: Vec<(Part, Item)>,
    tasks: usize,
    cards: usize,
    dated: usize,
    mails: usize,
    /// Mails that a card already stands for.
    carded: HashSet<String>,
}

impl Found {
    fn add(&mut self, part: Part, item: Item) {
        self.items.push((part, item));
    }
}

/// An account's name, or "You".
fn person(ctx: &Ctx, address: &str) -> Result<String> {
    if address.is_empty() {
        return Ok(String::new());
    }
    if address == ctx.actor {
        return Ok("You".into());
    }
    let name: Option<String> = ctx
        .db
        .prepare_cached("SELECT name FROM accounts WHERE address=?")?
        .query_row(params![address], |r| r.get(0))
        .optional()?;
    Ok(name.filter(|name| !name.is_empty()).unwrap_or_else(|| address.into()))
}

fn name_of(ctx: &Ctx, id: &str) -> Result<String> {
    Ok(ctx.load(id)?.filter(|e| ctx.visible(e).unwrap_or(false)).map(|e| e.text("name").to_string()).unwrap_or_default())
}

/// Whether a file that was the proof is still what was checked.
fn standing(ctx: &Ctx, proof: &Proof, at: i64) -> Result<Option<&'static str>> {
    if proof.kind != "file" || proof.reference.is_empty() {
        return Ok(None);
    }
    let Some(file) = ctx.load(&proof.reference)? else { return Ok(Some("Out of date: the file is gone.")) };
    if !ctx.visible(&file)? {
        return Ok(Some("Out of date: you can no longer open the file."));
    }
    Ok((file.updated > at).then_some("Out of date: the file changed after it was checked."))
}

/// The cards of the boards, and the room tasks that have none.
fn boards(ctx: &Ctx, locks: &Locks, rooms: &HashMap<String, String>, found: &mut Found) -> Result<()> {
    let mut carded = HashSet::new();
    for card in ctx.all("boardCard")? {
        carded.insert(card.text("task").to_string());
        let state = card.text("state");
        let Some(room) = rooms.get(card.text("room")) else { continue };
        if state == "dropped" {
            continue;
        }
        found.cards += 1;
        found.carded.insert(card.text("mail").into());
        let who = match card.text("maker") {
            "" => person(ctx, card.text("person"))?,
            agent => name_of(ctx, agent)?,
        };
        let mut item = Item {
            text: card.text("title").into(),
            store: "board".into(),
            source: card.text("room").into(),
            source_title: format!("Board of {room}"),
            who,
            room: card.text("room").into(),
            ..Item::default()
        };
        let part = if card.has("decide") {
            item.reason = format!("Waits for a person: {}", card.text("why"));
            Part::Blocked
        } else {
            match state {
                "done" => {
                    let proof = card.get("proof");
                    match proof["kind"].as_str() {
                        Some(kind) => {
                            let text = |key: &str| proof[key].as_str().unwrap_or("").to_string();
                            // A written result opens the run that wrote it, not the board.
                            let reference = match (kind, text("ref")) {
                                ("answer", none) if none.is_empty() => card.text("job").to_string(),
                                (_, reference) => reference,
                            };
                            let proof = Proof { kind: kind.into(), name: text("name"), reference };
                            let stale = standing(ctx, &proof, card.get("proof")["at"].as_i64().unwrap_or(0))?;
                            item.proof = Some(proof);
                            match stale {
                                Some(why) => {
                                    item.reason = why.into();
                                    Part::Blocked
                                }
                                None => Part::Done,
                            }
                        }
                        None => Part::Ticked,
                    }
                }
                "back" => {
                    item.reason = format!("Came back: {}", card.text("reason"));
                    Part::Blocked
                }
                "checking" => {
                    item.reason = "Handed in, not checked yet".into();
                    Part::Ticked
                }
                _ => {
                    let run = ctx.load(card.text("job"))?.filter(|run| run.text("status") == "waiting");
                    if card.text("reason").starts_with("Blocked: ") {
                        item.reason = card.text("reason").into();
                        Part::Blocked
                    } else if let Some(run) = run {
                        item.reason = if run.text("wait") == "sleep" {
                            // The words of a run that read a locked note are not shown.
                            match locks.hidden(&run.owner, &run.data) {
                                Some(_) => "Waits for something outside".into(),
                                None => format!("Waits for something outside: {}", run.text("question")),
                            }
                        } else {
                            "Waits for a person: its run asks for a yes or an answer".into()
                        };
                        Part::Blocked
                    } else {
                        Part::Open
                    }
                }
            }
        };
        found.add(part, item);
    }
    for task in ctx.all("roomTask")? {
        let Some(room) = rooms.get(task.text("room")) else { continue };
        let state = task.text("state");
        if carded.contains(&task.id) || state == "cancelled" {
            continue;
        }
        found.tasks += 1;
        let mut item = Item {
            text: task.text("title").into(),
            store: "roomTask".into(),
            source: task.id.clone(),
            source_title: room.clone(),
            who: person(ctx, task.text("assignee"))?,
            room: task.text("room").into(),
            ..Item::default()
        };
        let part = match state {
            "blocked" => {
                let said = task.items("events").iter().rev().find(|e| e["event"] == "Blocked");
                item.reason = said.and_then(|e| e["note"].as_str()).unwrap_or("Blocked").into();
                Part::Blocked
            }
            "completed" => Part::Ticked,
            _ => Part::Open,
        };
        found.add(part, item);
    }
    Ok(())
}

/// The one list of tasks. A tick is somebody's word, so it is never Done.
fn listed(all: &[tasks::Task], found: &mut Found) {
    for task in all {
        found.tasks += 1;
        let who = match task.owner.as_str() {
            "" if task.unowned => "",
            "" => "You",
            name => name,
        };
        let item = Item {
            text: task.title.clone(),
            store: task.store.into(),
            source: task.source.clone(),
            source_title: task.source_title.clone(),
            who: who.into(),
            date: task.due.clone(),
            ..Item::default()
        };
        found.add(if task.done { Part::Ticked } else { Part::Open }, item);
    }
}

/// Promises and near dates that the sources speak of and no task holds.
fn said(ctx: &Ctx, claims: &[Claim], all: &[tasks::Task], today: NaiveDate, found: &mut Found) -> Result<()> {
    let filed: HashSet<(&str, String)> = all
        .iter()
        .filter_map(|t| t.written.as_ref().map(|(source, words)| (source.as_str(), without_day(words))))
        .collect();
    for promise in recap::promises(ctx, claims, today)? {
        let line = promise.line;
        // A to-do is in the list of tasks already, and so is a promise that was filed as one.
        if line.store == "todo" || filed.contains(&(line.source.as_str(), without_day(&line.text))) {
            continue;
        }
        found.dated += 1;
        let who = match line.source_title.split_once(" · ") {
            _ if promise.by_me => "You".to_string(),
            Some((name, _)) => name.to_string(),
            None => String::new(),
        };
        let item = Item {
            text: line.text,
            store: line.store,
            source: line.source,
            source_title: line.source_title,
            who,
            date: line.date,
            ..Item::default()
        };
        found.add(Part::Open, item);
    }
    let open: Vec<&tasks::Task> = all.iter().filter(|t| !t.done).collect();
    for line in recap::unattended(claims, &open, today) {
        found.dated += 1;
        let item = Item {
            text: line.text,
            store: line.store,
            source: line.source,
            source_title: line.source_title,
            date: line.date,
            ..Item::default()
        };
        found.add(Part::Open, item);
    }
    Ok(())
}

/// The person's own mails. One the account took is proof that it went; one the person marked is their word.
/// One written from a note that is locked now is left out: its subject or address may quote the note.
fn mails(ctx: &Ctx, locks: &Locks, found: &mut Found) -> Result<()> {
    for job in ctx.all("job")? {
        let state = mail_send::state(&job);
        if job.owner != ctx.actor || !["sent", "unsure"].contains(&state) || found.carded.contains(&job.id)
            || locks.hidden(&job.owner, &job.data).is_some()
        {
            continue;
        }
        found.mails += 1;
        let proposal = job.get("proposal");
        let subject = proposal["name"].as_str().unwrap_or("");
        let to: Vec<&str> = proposal["to"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let mut item = Item {
            text: format!("Mail: {subject}"),
            store: "job".into(),
            source: job.id.clone(),
            source_title: format!("To {}", to.join(", ")),
            who: "You".into(),
            ..Item::default()
        };
        let part = if state == "unsure" {
            item.reason = "It is not certain whether it went.".into();
            Part::Blocked
        } else if job.text("result").starts_with("Sent. You confirmed it.") {
            item.reason = "You marked it as sent".into();
            Part::Ticked
        } else {
            let link = job.get("delivery")["link"].as_str().unwrap_or("").to_string();
            item.proof = Some(Proof { kind: "mail".into(), name: "Sent by your account".into(), reference: link });
            Part::Done
        };
        found.add(part, item);
    }
    Ok(())
}

// ---- What the question is about ----

struct Named {
    kind: &'static str,
    id: String,
    name: String,
    /// The names it is known by, folded.
    known: Vec<String>,
}

impl Named {
    fn view(&self) -> Value {
        json!({"kind": self.kind, "id": self.id, "name": self.name})
    }
}

fn named(rooms: &[Entry], claims: &[Claim]) -> Vec<Named> {
    let mut out: Vec<Named> = rooms
        .iter()
        .map(|r| Named { kind: "room", id: r.id.clone(), name: r.text("name").into(), known: vec![fold(r.text("name"))] })
        .collect();
    for record in records::grouped(claims) {
        let mut known = vec![record.key.clone()];
        for claim in &record.claims {
            let other = claim.record.as_ref().map(|r| fold(&r.2)).unwrap_or_default();
            if !known.contains(&other) {
                known.push(other);
            }
        }
        out.push(Named { kind: "record", id: record.id, name: record.name, known });
    }
    out
}

const STOP: &str = "are we ready for the a an is it what whats missing by on to of in and or our my your this that \
    all done can do does with about until before how where stand stands status yet me us project day launch_ \
    sommes nous pret prets prete pretes pour le la les des du de qu que quoi est ce il manque sur et ou notre nos \
    mon ma mes avant jusqu au aux bien tout fait tous esta estamos listo listos para el que falta";

/// The words of the question that are worth looking for.
fn telling(text: &str) -> Vec<String> {
    let stop: HashSet<&str> = STOP.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        let word = fold(word);
        let digits = word.chars().all(|c| c.is_ascii_digit());
        if word.chars().count() >= 3 && !digits && !stop.contains(word.as_str()) && !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

const WEEKDAYS: [(&str, Weekday); 14] = [
    ("monday", Weekday::Mon),
    ("tuesday", Weekday::Tue),
    ("wednesday", Weekday::Wed),
    ("thursday", Weekday::Thu),
    ("friday", Weekday::Fri),
    ("saturday", Weekday::Sat),
    ("sunday", Weekday::Sun),
    ("lundi", Weekday::Mon),
    ("mardi", Weekday::Tue),
    ("mercredi", Weekday::Wed),
    ("jeudi", Weekday::Thu),
    ("vendredi", Weekday::Fri),
    ("samedi", Weekday::Sat),
    ("dimanche", Weekday::Sun),
];

fn ahead(today: NaiveDate, days: u64) -> NaiveDate {
    today.checked_add_days(Days::new(days)).unwrap_or(today)
}

/// The next day of this name. Today counts.
fn next(today: NaiveDate, day: Weekday) -> NaiveDate {
    let from = today.weekday().num_days_from_monday();
    ahead(today, u64::from((day.num_days_from_monday() + 7 - from) % 7))
}

/// The day a question names, and the words that named it.
fn when(text: &str, today: NaiveDate) -> (Option<NaiveDate>, HashSet<String>) {
    let folded = fold(text);
    let words: Vec<&str> = folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut used = HashSet::new();
    let mut found = None;
    let phrase = words.join(" ");
    let weeks = [("next week", 7), ("semaine prochaine", 7), ("this week", 0), ("cette semaine", 0), ("end of week", 0)];
    for (said, more) in weeks {
        if found.is_none() && holds(&phrase, said) {
            found = Some(ahead(next(today, Weekday::Sun), more));
            used.extend(said.split(' ').map(String::from));
        }
    }
    for word in &words {
        let day = match *word {
            "today" | "tonight" => Some(today),
            "aujourd" => {
                used.insert("hui".into());
                Some(today)
            }
            "tomorrow" | "demain" => Some(ahead(today, 1)),
            _ => WEEKDAYS.iter().find(|(name, _)| name == word).map(|(_, day)| next(today, *day)),
        };
        if let Some(day) = day {
            found.get_or_insert(day);
            used.insert((*word).into());
        }
    }
    for written in extract_claims::dates(text) {
        // Without a year it is the next such day.
        let day = match written.strip_prefix("--") {
            Some(rest) => [today.year(), today.year() + 1]
                .iter()
                .filter_map(|year| NaiveDate::parse_from_str(&format!("{year}-{rest}"), "%Y-%m-%d").ok())
                .find(|day| *day >= today),
            None => NaiveDate::parse_from_str(&written, "%Y-%m-%d").ok(),
        };
        if let Some(day) = day {
            found = Some(day);
            let months = "january february march april may june july august september october november december \
                janvier fevrier mars avril mai juin juillet aout septembre octobre novembre decembre";
            used.extend(months.split_whitespace().filter(|m| words.contains(m)).map(String::from));
        }
    }
    (found, used)
}

struct Subject {
    taken: Vec<Named>,
    others: Vec<Named>,
    words: Vec<String>,
    /// The name was taken on some of the words only: others of them are not in it.
    near: bool,
}

/// Rooms and records named in full come first, then those sharing a word, then the words alone.
fn subject(about: &str, words: Vec<String>, all: Vec<Named>) -> Subject {
    let said = fold(about);
    let (mut full, rest): (Vec<Named>, Vec<Named>) =
        all.into_iter().partition(|n| n.known.iter().any(|name| holds(&said, name)));
    let shared = |n: &Named| {
        words.iter().filter(|word| n.known.iter().any(|name| name.split(|c: char| !c.is_alphanumeric()).any(|w| w == *word))).count()
    };
    let mut part: Vec<(usize, Named)> = rest.into_iter().map(|n| (shared(&n), n)).filter(|(n, _)| *n > 0).collect();
    part.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| (a.1.kind != "room", &a.1.name).cmp(&(b.1.kind != "room", &b.1.name))));
    let mut part: Vec<Named> = part.into_iter().map(|(_, n)| n).collect();
    let mut taken: Vec<Named> = Vec::new();
    let mut others = Vec::new();
    let in_full = !full.is_empty();
    full.sort_by_key(|n| std::cmp::Reverse(n.name.chars().count()));
    for found in full {
        // "Acme" inside "Acme launch" is the longer one.
        let key = fold(&found.name);
        let inside = taken.iter().any(|t| fold(&t.name) != key && holds(&fold(&t.name), &key));
        if inside { others.push(found) } else { taken.push(found) }
    }
    let mut near = false;
    if taken.is_empty() && !part.is_empty() {
        let first = part.remove(0);
        near = shared(&first) < words.len();
        taken.push(first);
    }
    others.extend(part);
    others.truncate(OFFERED);
    // A name that only shares a word does not shut out what holds all the words.
    let words = if in_full { Vec::new() } else { words };
    Subject { taken, others, words, near }
}

fn hay(item: &Item, rooms: &HashMap<String, String>) -> String {
    let room = rooms.get(&item.room).map_or("", String::as_str);
    fold(&format!("{} {} {} {room}", item.text, item.source_title, item.who))
}

/// Keeps what belongs to the question. True where no name was taken and no line holds all the words.
fn keep(items: &mut Vec<(Part, Item)>, about: &Subject, rooms: &HashMap<String, String>) -> bool {
    if !about.taken.is_empty() {
        items.retain(|(_, item)| {
            let hay = hay(item, rooms);
            about.taken.iter().any(|n| n.id == item.room || n.known.iter().any(|name| holds(&hay, name)))
                || !about.words.is_empty() && about.words.iter().all(|w| holds(&hay, w))
        });
    } else if !about.words.is_empty() {
        let hays: Vec<String> = items.iter().map(|(_, item)| hay(item, rooms)).collect();
        let held: Vec<usize> = hays.iter().map(|hay| about.words.iter().filter(|w| holds(hay, w)).count()).collect();
        // All the words where anything holds all, else any of them.
        let wanted = if held.contains(&about.words.len()) { about.words.len() } else { 1 };
        let mut at = held.iter();
        items.retain(|_| at.next().is_some_and(|held| *held >= wanted));
        return wanted < about.words.len();
    }
    false
}

/// A name that only shares a word is not taken where another word of the question belongs to
/// something else: "the Contoso visit" is not the room "Northwind visit".
fn only_in_part(about: &mut Subject, items: &[(Part, Item)], rooms: &HashMap<String, String>) {
    let (true, Some(taken)) = (about.near, about.taken.first()) else { return };
    let named = |word: &str| taken.known.iter().any(|name| holds(name, word));
    let elsewhere = |word: &str| {
        items.iter().any(|(_, item)| {
            let hay = hay(item, rooms);
            holds(&hay, word) && item.room != taken.id && !taken.known.iter().any(|name| holds(&hay, name))
        })
    };
    let foreign: Vec<String> = about.words.iter().filter(|w| !named(w) && elsewhere(w)).cloned().collect();
    if !foreign.is_empty() {
        about.words = foreign;
        about.near = false;
        about.others.splice(0..0, about.taken.drain(..));
    }
}

/// The decision cards that belong: their ids.
fn decisions(ctx: &Ctx, locks: &Locks, about: &Subject, rooms: &HashMap<String, String>) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for (mut item, label) in attention::waiting(ctx)? {
        let waits = item.kind == "job" && item.text("wait") != "sleep";
        if !waits && !["decision", "workflowProposal"].contains(&item.kind.as_str()) {
            continue;
        }
        // Nor is a card found by words that may quote a locked note.
        if item.kind == "job" {
            locks.withhold(&item.owner, &mut item.data);
        }
        let proposal = item.get("proposal");
        let words = [
            label.as_str(),
            rooms.get(item.text("room")).map_or("", String::as_str),
            item.text("prompt"),
            item.text("question"),
            proposal["name"].as_str().unwrap_or(""),
            proposal["text"].as_str().unwrap_or(""),
        ];
        let hay = fold(&words.join(" "));
        let belongs = about.taken.iter().any(|n| n.id == item.text("room") || n.known.iter().any(|name| holds(&hay, name)))
            || !about.words.is_empty() && about.words.iter().all(|w| holds(&hay, w));
        if belongs {
            out.push(item.id.clone());
        }
    }
    Ok(out)
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// The one plain sentence above the answer.
fn sentence(done: usize, open: usize, blocked: usize, ticked: usize, cards: usize) -> String {
    let proven = count(done, "thing is done with proof", "things are done, each with proof");
    if open + blocked + cards == 0 {
        return match (done, ticked) {
            (_, 0) => format!("Yes: {proven}."),
            (0, _) => format!("Not proven yet: {}.", count(ticked, "thing was ticked and nobody checked it", "things were ticked and nobody checked them")),
            _ => format!("Not proven yet: {ticked} ticked and nobody checked, {done} done with proof."),
        };
    }
    let mut parts = Vec::new();
    for (n, one, many) in [
        (blocked, "is blocked", "are blocked"),
        (open, "is open", "are open"),
        (ticked, "is ticked but unchecked", "are ticked but unchecked"),
        (cards, "decision waits for you", "decisions wait for you"),
        (done, "is done", "are done"),
    ] {
        if n > 0 {
            let thing = if parts.is_empty() && !one.starts_with("decision") {
                if n == 1 { "thing " } else { "things " }
            } else {
                ""
            };
            parts.push(format!("{n} {thing}{}", if n == 1 { one } else { many }));
        }
    }
    format!("Not yet: {}.", parts.join(", "))
}

fn read(ctx: &Ctx, question: Question) -> Result<Value> {
    let text = |line: &Option<Line>| line.as_deref().unwrap_or("").trim().to_string();
    let (about, until, id) = (text(&question.about), text(&question.until), text(&question.id));
    valid(about.chars().count() <= 300, "Ask in one short sentence.")?;
    let zone = todos::clock(ctx, question.zone.as_deref().unwrap_or("UTC"))?;
    let today = DateTime::from_timestamp_millis(now()).unwrap_or_default().with_timezone(&zone).date_naive();

    let (named_day, used) = when(&about, today);
    let day = match until.as_str() {
        "" => named_day,
        until => {
            let day = NaiveDate::parse_from_str(until, "%Y-%m-%d").ok().or_else(|| when(until, today).0);
            valid(day.is_some(), "Choose a day.")?;
            day
        }
    };

    records::fresh(ctx)?;
    let claims = records::visible(ctx)?;
    let room_list: Vec<Entry> = ctx.all("room")?.into_iter().filter(|r| !r.has("archived")).collect();
    let rooms: HashMap<String, String> = room_list.iter().map(|r| (r.id.clone(), r.text("name").into())).collect();
    let names = named(&room_list, &claims);

    let mut about_it = if id.is_empty() {
        let words = telling(&about).into_iter().filter(|w| !used.contains(w)).collect();
        subject(&about, words, names)
    } else {
        // A record is found under any of the ids its claims name it by.
        let key = claims.iter().filter_map(|c| c.record.as_ref()).find(|r| r.0 == id).map(|r| r.3.clone());
        let found = names.into_iter().find(|n| n.id == id || key.as_ref().is_some_and(|key| n.kind == "record" && n.known.contains(key)));
        let Some(found) = found else { return Err(crate::Error::new(404, "Nothing is known under this name any more.")) };
        Subject { taken: vec![found], others: Vec::new(), words: Vec::new(), near: false }
    };

    let mut found = Found::default();
    let all = tasks::all(ctx)?;
    let locks = Locks::new(ctx.config);
    boards(ctx, &locks, &rooms, &mut found)?;
    listed(&all, &mut found);
    said(ctx, &claims, &all, today, &mut found)?;
    mails(ctx, &locks, &mut found)?;

    let asked = !about_it.taken.is_empty() || !about_it.words.is_empty() || day.is_some();
    let mut items = std::mem::take(&mut found.items);
    let mut cards = Vec::new();
    let mut in_part = false;
    if asked {
        only_in_part(&mut about_it, &items, &rooms);
        in_part = keep(&mut items, &about_it, &rooms);
        if let Some(day) = day {
            let day = day.to_string();
            // With nothing else named, only what is due by then. Else what has no day stays too.
            let alone = about_it.taken.is_empty() && about_it.words.is_empty();
            items.retain(|(_, item)| if item.date.is_empty() { !alone } else { item.date <= day });
        }
        cards = decisions(ctx, &locks, &about_it, &rooms)?;
    } else {
        items.clear();
    }
    items.sort_by_key(|(_, item)| (item.date.is_empty(), item.date.clone()));

    let of = |part: Part| items.iter().filter(move |(p, _)| *p == part).map(|(_, item)| item);
    let [done, ticked, open, blocked] = [Part::Done, Part::Ticked, Part::Open, Part::Blocked].map(|part| of(part).count());
    let looked = format!(
        "Looked through {}, {}, {} and {}.",
        count(found.tasks, "task", "tasks"),
        count(found.cards, "board card", "board cards"),
        count(found.dated, "promise or date", "promises and dates"),
        count(found.mails, "mail that left", "mails that left"),
    );
    let empty = items.is_empty() && cards.is_empty();
    let sentence = match &about_it.taken[..] {
        _ if !asked => "Name a room, a person, a company, a project or a day.".to_string(),
        [one] if empty && one.kind == "room" && day.is_none() => format!("There is nothing to check in {} yet.", one.name),
        _ if empty => "Nothing was found about this, so there is no answer to whether it is ready.".to_string(),
        _ => {
            let said = sentence(done, open, blocked, ticked, cards.len());
            // What was looked at may not be what was asked about, so it never begins with a yes.
            let lead = match &about_it.taken[..] {
                [one] if about_it.near => format!("For {}, the closest match", one.name),
                _ if in_part => "Only part of those words was found".into(),
                _ => String::new(),
            };
            match said.strip_prefix("Yes: ") {
                _ if lead.is_empty() => said,
                Some(rest) => format!("{lead}: {rest}"),
                None => format!("{lead}: {}", said.replacen("Not ", "not ", 1)),
            }
        }
    };
    let lines = |part: Part| of(part).take(LISTED).collect::<Vec<_>>();
    let taken: Vec<Value> = about_it.taken.iter().map(Named::view).collect();
    let others: Vec<Value> = about_it.others.iter().map(Named::view).collect();
    let more = cards.len().saturating_sub(CARDS);
    cards.truncate(CARDS);
    Ok(json!({
        "sentence": sentence,
        "taken": taken,
        "words": about_it.words,
        "until": day.map(|d| d.to_string()).unwrap_or_default(),
        "others": others,
        "lookedThrough": looked,
        "empty": empty,
        "counts": {"done": done, "ticked": ticked, "open": open, "blocked": blocked},
        "done": lines(Part::Done),
        "ticked": lines(Part::Ticked),
        "open": lines(Part::Open),
        "blocked": lines(Part::Blocked),
        "cards": cards,
        "moreCards": more,
    }))
}

// ---- Asked of the lead ----

const ABOUT: &str = "Answer whether something is ready: a room, a person, a company, a project, a day, or some words. \
Use it when the person asks \"are we ready for the launch\", \"what is missing for Friday\", \"where do we stand on \
Acme\" or \"sommes-nous prêts pour vendredi\". It only reads. The full answer, with what is done and its proof, what \
is open, what is blocked and what to decide, is shown to the person by itself. Give their words in about.";

fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    // It reads what the Brain holds, so it goes with that ability.
    if !lead::private(ctx, agent, job) || !agent.contains("tools", "Brain") {
        return Ok(vec![]);
    }
    let schema = json!({"type": "object", "required": ["about"], "properties": {
        "about": {"type": "string", "description": "What the person asks about, in their words"},
        "until": {"type": "string", "description": "YYYY-MM-DD, only when the person named a date"}}});
    let mut tool = Tool::new("check_ready", "Check readiness", Risk::Read, ABOUT, schema, |ctx, input| {
        Box::pin(check(ctx, input))
    });
    // Only Mercury's own counts come back, no words of any source.
    (tool.outside, tool.drafts) = (false, true);
    Ok(vec![tool])
}

async fn check(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    ctx.edit(move |ctx, job, _| {
        let asked = |key: &str| input[key].as_str().unwrap_or("").chars().take(300).collect::<String>();
        let (about, until) = (asked("about"), asked("until"));
        let mut question = json!({"about": about, "until": until});
        if let Some(zone) = lead::zone(ctx)? {
            question["zone"] = zone.into();
        }
        let answer = read(ctx, parse(question)?)?;
        // Only the question is kept. The answer is read again where it is shown, so it is never stale
        // and holds nothing that was locked or unshared since.
        job.set("ready", json!({"about": about, "until": until}));
        ctx.save(job)?;
        let said = format!(
            "{} The person now sees the whole answer under your reply. Say at most one short sentence from this one; \
             do not list, guess or add anything.",
            answer["sentence"].as_str().unwrap_or("")
        );
        Ok(ToolOutput { text: said, ..ToolOutput::default() })
    })
    .await
}

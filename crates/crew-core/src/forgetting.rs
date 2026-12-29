//! "Forget about ...": the one place where something is deleted for good. Every place that holds it
//! is listed first, only what the person ticks is removed, a salted mark stays so that no source
//! brings it back, and what Mercury cannot reach is said.

use std::collections::HashSet;

use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use workspace_core::{Mark, Marks, Term};

use crate::entry::clip;
use crate::fields::{Line, List, Text, parse};
use crate::jobs::ACTIVE;
use crate::{Action, Ctx, Entry, Module, Result, brain, brain_keeping, records, require, valid};

/// What stands where an automatic source would have said nothing else.
const LEFT_OUT: &str = "Left out: this is about something you asked Mercury to forget.";
/// What stands in a chat or another item where every line was taken out.
const TAKEN: &str = "(taken out)";

pub static MODULE: Module = Module {
    name: "forgetting",
    migrations: &[(
        "forgetting",
        // `owner` is empty for what holds for the whole workspace. Only words that changed are looked at again.
        "CREATE TABLE forgotten_marks (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, \
         owner TEXT NOT NULL, mark TEXT NOT NULL); \
         CREATE TABLE forget_queue (id TEXT PRIMARY KEY); \
         CREATE TRIGGER forget_made AFTER INSERT ON entries WHEN new.kind IN ('knowledge','source') \
         AND EXISTS (SELECT 1 FROM forgotten_marks WHERE workspace=new.workspace) \
         BEGIN INSERT OR IGNORE INTO forget_queue VALUES(new.id); END; \
         CREATE TRIGGER forget_changed AFTER UPDATE ON entries WHEN new.kind IN ('knowledge','source') \
         AND (json_extract(new.data,'$.title') IS NOT json_extract(old.data,'$.title') \
         OR json_extract(new.data,'$.text') IS NOT json_extract(old.data,'$.text') \
         OR json_extract(new.data,'$.original') IS NOT json_extract(old.data,'$.original') \
         OR json_extract(new.data,'$.description') IS NOT json_extract(old.data,'$.description')) \
         AND EXISTS (SELECT 1 FROM forgotten_marks WHERE workspace=new.workspace) \
         BEGIN INSERT OR IGNORE INTO forget_queue VALUES(new.id); END;",
    )],
    actions: &[
        Action { name: "forget.find", run: |c, v| find(c, parse(v)?) },
        Action { name: "forget.remove", run: |c, v| remove(c, parse(v)?) },
    ],
    before_commit: Some(sweep),
    ..Module::NONE
};

/// What `owner` asked to forget in this workspace, and what was forgotten for everybody in it.
pub(crate) fn marks(db: &Connection, workspace: &str, owner: &str) -> Result<Marks> {
    let mut statement = db.prepare_cached("SELECT mark FROM forgotten_marks WHERE workspace=? AND owner IN (?,'')")?;
    let rows = statement.query_map([workspace, owner], |r| r.get::<_, String>(0))?;
    let lines = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Marks(lines.iter().filter_map(|line| Mark::parse(line)).collect()))
}

fn field<'a>(data: &'a Map<String, Value>, key: &str) -> &'a str {
    data.get(key).and_then(Value::as_str).unwrap_or("")
}

/// What the person just wrote in an item themselves is left as they wrote it.
pub(crate) fn by_hand(ctx: &Ctx, id: &str) -> Result<()> {
    ctx.db.prepare_cached("DELETE FROM forget_queue WHERE id=?")?.execute([id])?;
    Ok(())
}

/// What a source brings in again loses the lines that name something forgotten, before the write is
/// saved. What a person types themselves is theirs to say.
fn sweep(db: &Connection) -> Result<()> {
    let queued = db
        .prepare_cached(
            "SELECT e.id,e.workspace,e.kind,e.owner,e.data FROM forget_queue q JOIN entries e ON e.id=q.id",
        )?
        .query_map([], |r| {
            let part = |at| r.get::<_, String>(at);
            Ok((part(0)?, part(1)?, part(2)?, part(3)?, part(4)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, workspace, kind, owner, data) in queued {
        let mut data: Map<String, Value> = serde_json::from_str(&data)?;
        let typed = match kind.as_str() {
            "source" => field(&data, "type") == "Memory" && field(&data, "job").is_empty(),
            _ => {
                let source: Option<String> = db
                    .prepare_cached("SELECT json_extract(data,'$.type') FROM entries WHERE id=?")?
                    .query_map([field(&data, "source")], |r| r.get::<_, Option<String>>(0))?
                    .next()
                    .transpose()?
                    .flatten();
                data.get("inferred") != Some(&Value::Bool(true)) && source.as_deref() == Some("Memory")
            }
        };
        if typed {
            continue;
        }
        let marks = marks(db, &workspace, &owner)?.for_ref(&id).for_ref(field(&data, "source"));
        let mut changed = false;
        for key in ["title", "text", "description", "original"] {
            let was = field(&data, key);
            if !marks.found_in(was) {
                continue;
            }
            let mut now = marks.strip(was);
            if now.trim().is_empty() && key != "description" {
                now = LEFT_OUT.into();
            }
            data.insert(key.into(), now.into());
            changed = true;
        }
        if changed {
            db.prepare_cached("UPDATE entries SET data=? WHERE id=?")?.execute(params![serde_json::to_string(&data)?, id])?;
        }
    }
    db.prepare_cached("DELETE FROM forget_queue")?.execute([])?;
    Ok(())
}

/// Every text inside a value.
fn holds(value: &Value, term: &Term) -> bool {
    match value {
        Value::String(text) => term.found_in(text),
        Value::Array(all) => all.iter().any(|v| holds(v, term)),
        Value::Object(all) => all.values().any(|v| holds(v, term)),
        _ => false,
    }
}

/// The fields of an item that are words a person reads. Only these are rewritten: who is in a room,
/// an address, what a card will do and every rule stay, and the person is told to change them.
fn free(item: &Entry) -> &'static [&'static str] {
    match item.kind.as_str() {
        "knowledge" | "source" => &["title", "text", "description", "original"],
        "job" if !ACTIVE.contains(&item.text("status")) => &["prompt", "typed", "answer", "result", "output", "steps"],
        "thread" => &["title", "name"],
        "todo" => &["title", "text"],
        "roomTask" => &["title", "text", "result"],
        "boardCard" => &["title", "done", "reason", "why", "note"],
        "roomPost" => &["text"],
        "room" => &["goal"],
        _ => &[],
    }
}

/// Takes the term out of every text of a value.
fn scrub(value: &mut Value, term: &Term) {
    match value {
        Value::String(text) if term.found_in(text) => {
            let left = term.strip(text);
            *text = if left.trim().is_empty() { TAKEN.into() } else { left };
        }
        Value::Array(all) => all.iter_mut().for_each(|v| scrub(v, term)),
        Value::Object(all) => all.values_mut().for_each(|v| scrub(v, term)),
        _ => {}
    }
}

fn in_data(data: &Map<String, Value>, term: &Term) -> bool {
    data.values().any(|v| holds(v, term))
}

/// Whether the term stands where ticking takes it out, and whether it stands where it does not. A
/// file is deleted as a whole.
fn stands(item: &Entry, term: &Term) -> (bool, bool) {
    if item.kind == "artifact" {
        return (in_data(&item.data, term), false);
    }
    let fields = free(item);
    let holding = |inside: bool| item.data.iter().any(|(key, v)| fields.contains(&key.as_str()) == inside && holds(v, term));
    (holding(true), holding(false))
}

fn may_remove(ctx: &Ctx, item: &Entry) -> bool {
    item.owner == ctx.actor || item.scope == "workspace" && ctx.admin
}

fn entry_kind(item: &Entry) -> &'static str {
    match item.kind.as_str() {
        "knowledge" | "source" => "brain",
        "job" | "thread" => "chat",
        "todo" | "roomTask" | "boardCard" => "task",
        "artifact" => "file",
        _ => "other",
    }
}

/// What a person calls this kind of item.
fn entry_kind_of(item: &Entry) -> &str {
    match item.kind.as_str() {
        "knowledge" | "source" => "Brain",
        "job" | "thread" => "chat",
        "roomTask" | "todo" => "task",
        "boardCard" => "board card",
        other => other,
    }
}

fn heading(item: &Entry) -> String {
    let named = ["title", "name", "prompt", "text", "goal", "field"].into_iter().map(|key| item.text(key)).find(|v| !v.is_empty());
    clip(named.unwrap_or(&item.kind).lines().next().unwrap_or(""), 90)
}

/// Whether the person may look at what this id stands for. One that stands for no item, such as a note
/// or a source that is gone, is judged by whose the line is.
fn open_to(ctx: &Ctx, id: &str) -> Result<bool> {
    ctx.load(id)?.map_or(Ok(true), |item| ctx.visible(&item))
}

/// The lines of Records that hold the term: those this person may delete, and how many of other
/// people they can see, which are only hidden from them.
struct Lines {
    claims: Vec<i64>,
    past: Vec<i64>,
    theirs: usize,
}

fn lines_of(ctx: &Ctx, term: &Term) -> Result<Lines> {
    // The person's own, and for a manager what comes from the workspace's shared knowledge.
    let held = |table: &str, name: &str, from: &str| -> Result<Vec<(i64, String)>> {
        let sql = format!(
            "SELECT c.rowid,c.text,ifnull({name},''),ifnull({id},''),c.source FROM {table} c {from} WHERE c.owner=?2 AND c.workspace IN \
             (?1,'') OR ?3 AND c.workspace=?1 AND c.store='knowledge' AND c.source IN (SELECT id FROM entries WHERE scope='workspace')",
            id = if table == "claims" { "c.id" } else { "''" }
        );
        let mut statement = ctx.db.prepare(&sql)?;
        let rows = statement.query_map(params![ctx.wid, ctx.actor, ctx.admin], |r| {
            let text = |at| r.get::<_, String>(at);
            Ok((r.get::<_, i64>(0)?, text(1)?, text(2)?, text(3)?, text(4)?))
        })?;
        let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut found = Vec::new();
        // What came from a room the person is not in stays, also when they wrote it.
        for (row, text, name, id, source) in rows {
            if (term.found_in(&text) || term.found_in(&name)) && open_to(ctx, &source)? {
                found.push((row, id));
            }
        }
        Ok(found)
    };
    let claims = held("claims", "r.name", "LEFT JOIN records r ON r.id=c.record")?;
    let past = held("claim_past", "c.name", "")?;
    let mine: HashSet<&str> = claims.iter().map(|c| c.1.as_str()).collect();
    let theirs = records::visible(ctx)?
        .iter()
        .filter(|c| c.owner != ctx.actor && !mine.contains(c.id.as_str()))
        .filter(|c| term.found_in(&c.text) || c.record.as_ref().is_some_and(|r| term.found_in(&r.2)))
        .count();
    Ok(Lines { claims: claims.iter().map(|c| c.0).collect(), past: past.iter().map(|p| p.0).collect(), theirs })
}

struct Found {
    places: Vec<Value>,
    /// Entries that hold it and that this person may not change.
    others: usize,
    locked: usize,
    /// Rooms of the workspace the person is not in.
    rooms: usize,
    /// Items that also name it where Mercury writes nothing.
    by_hand: Vec<String>,
}

fn place(key: String, kind: &str, title: &str, detail: &str) -> Value {
    json!({"key": key, "kind": kind, "title": title, "detail": detail})
}

fn search(ctx: &Ctx, term: &Term) -> Result<Found> {
    records::fresh(ctx)?;
    let all: i64 = ctx.db.query_row("SELECT COUNT(*) FROM entries WHERE workspace=? AND kind='room'", [&ctx.wid], |r| {
        r.get(0)
    })?;
    let rooms = usize::try_from(all).unwrap_or(0).saturating_sub(ctx.all("room")?.len());
    let mut found = Found { places: Vec::new(), others: 0, locked: 0, rooms, by_hand: Vec::new() };
    if let Some(vault) = ctx.config.notes_of(&ctx.actor).filter(|vault| vault.present().is_ok()) {
        let (places, locked) = vault.places_of(term);
        found.locked = locked;
        let open = vault.for_assistants();
        for p in places {
            // A task can name a locked note, whose title reaches no list.
            let title = match p.key.strip_prefix("task:") {
                Some(id) => open.task(id).map_or(p.title, |task| task.title),
                None => p.title,
            };
            found.places.push(place(format!("vault:{}", p.key), p.kind, &title, &p.detail));
        }
    }
    let mut earlier = ctx.db.prepare_cached("SELECT data FROM revisions WHERE entry=?")?;
    for item in ctx.everything()? {
        // A source goes with the knowledge made from it.
        if item.kind == "source" && ctx.all("knowledge")?.iter().any(|k| k.text("source") == item.id) {
            continue;
        }
        let (now, elsewhere) = stands(&item, term);
        let before = !now
            && earlier
                .query_map([&item.id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .iter()
                .any(|data| serde_json::from_str::<Value>(data).is_ok_and(|v| holds(&v, term)));
        if !(now || before || elsewhere) {
            continue;
        }
        if !may_remove(ctx, &item) {
            found.others += 1;
            continue;
        }
        if elsewhere && !(item.kind == "knowledge" && term.found_in(item.text("title"))) {
            found.by_hand.push(match item.kind.as_str() {
                "company" => "Company profile".to_string(),
                _ => format!("{} ({})", heading(&item), entry_kind_of(&item)),
            });
        }
        if !(now || before) {
            continue;
        }
        let kind = if before { "versions" } else { entry_kind(&item) };
        let detail = match (before, item.kind.as_str()) {
            (true, _) => "Its earlier versions that name it are deleted.",
            (_, "artifact") => "The whole file is deleted.",
            (_, "knowledge") if term.found_in(item.text("title")) => "Deleted for good, with its source and versions.",
            _ => "The lines that name it are taken out, and earlier versions that name it are deleted.",
        };
        let key = format!("{}:{}", if before { "earlier" } else { "entry" }, item.id);
        found.places.push(place(key, kind, &heading(&item), detail));
    }
    // A source whose own text names it, although the knowledge made from it does not.
    for item in ctx.all("knowledge")? {
        let listed = found.places.iter().any(|p| p["key"] == format!("entry:{}", item.id).as_str());
        if !listed && may_remove(ctx, &item) && ctx.load(item.text("source"))?.is_some_and(|s| in_data(&s.data, term)) {
            let detail = "The lines that name it are taken out of what it was made from.";
            found.places.push(place(format!("entry:{}", item.id), "brain", &heading(&item), detail));
        }
    }
    let deleted = ctx
        .db
        .prepare_cached("SELECT id,data FROM deleted_knowledge WHERE workspace=?")?
        .query_map([&ctx.wid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, data) in deleted {
        let data: Value = serde_json::from_str(&data)?;
        // What [`may_remove`] says of a live item, and a room's only while the person is in it.
        let item = &data["item"];
        let mine = item["owner"] == ctx.actor.as_str();
        let may = match item["scope"].as_str() {
            Some("room") => mine && open_to(ctx, item["data"]["room"].as_str().unwrap_or(""))?,
            Some("workspace") => mine || ctx.admin,
            _ => mine,
        };
        if may && holds(&data, term) {
            let title = data["item"]["data"]["title"].as_str().unwrap_or("Deleted knowledge").to_string();
            found.places.push(place(format!("deleted:{id}"), "trash", &title, "Can no longer be brought back."));
        }
    }
    let deleted = ctx
        .db
        .prepare_cached("SELECT id,owner,data FROM deleted_files WHERE workspace=?")?
        .query_map([&ctx.wid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, owner, data) in deleted {
        let data: Value = serde_json::from_str(&data)?;
        let item = &data["item"];
        let may = owner == ctx.actor || ctx.admin && item["scope"] == "workspace";
        let versions = data["versions"].as_array().into_iter().flatten();
        let earlier = versions.filter_map(|v| serde_json::from_str::<Value>(v[3].as_str()?).ok());
        if may && (holds(&item["data"], term) || earlier.into_iter().any(|v| holds(&v, term))) {
            let title = item["data"]["name"].as_str().unwrap_or("Deleted file").to_string();
            found.places.push(place(format!("deletedfile:{id}"), "trash", &title, "Can no longer be brought back."));
        }
    }
    let lines = lines_of(ctx, term)?;
    let count = lines.claims.len() + lines.past.len() + lines.theirs;
    if count > 0 {
        let title = format!("{count} {} in Records", if count == 1 { "line" } else { "lines" });
        let detail = match lines.theirs {
            0 => "Records leave these out from now on.",
            _ => "Your lines are deleted. Lines from other people's items stay theirs and are hidden from you.",
        };
        found.places.push(place("records:".into(), "record", &title, detail));
    }
    Ok(found)
}

fn cannot_reach(found: &Found) -> Vec<String> {
    let mut out = Vec::new();
    // Counted whatever they hold, so that the count tells nothing about them.
    match found.rooms {
        0 => {}
        1 => out.push("1 room you are not in was not looked into. What is in it stays.".to_string()),
        n => out.push(format!("{n} rooms you are not in were not looked into. What is in them stays.")),
    }
    match found.locked {
        0 => {}
        1 => out.push("A locked note was not looked into. It stays closed.".to_string()),
        n => out.push(format!("{n} locked notes were not looked into. Each stays closed.")),
    }
    if found.others > 0 {
        out.push(format!("Items of other people that name it, which only they or a manager can change: {}.", found.others));
    }
    if !found.by_hand.is_empty() {
        let more = found.by_hand.len().saturating_sub(10);
        let mut names = found.by_hand.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
        if more > 0 {
            names.push_str(&format!(" and {more} more"));
        }
        out.push(format!(
            "It also stands where Mercury does not write, such as who is in a room or what a waiting card will do. \
             Change these yourself: {names}."
        ));
    }
    out.extend(
        [
            "Backups made before today still hold it.",
            "Copies other people have, and the originals inside connected apps and websites.",
            "What was already sent to a model, a person or another program.",
            "The sound of recordings is not searched. Delete a recording under Meetings.",
            "Words inside attached files are not looked into, only their names.",
            "The record of actions stays, as your account of what left this computer.",
        ]
        .map(String::from),
    );
    out
}

fn term(about: &str) -> Result<Term> {
    Term::new(about).ok_or_else(|| crate::Error::new(422, "Write a name or a phrase of three letters or more."))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Find {
    about: Text<0, 200>,
    /// Joined spellings the person unticked.
    #[serde(default)]
    without: Vec<String>,
}

/// The other names the person joined to the typed one, however many joins lie between.
fn joined_to(ctx: &Ctx, typed: &Term) -> Result<Vec<String>> {
    let pairs: Vec<(String, String)> = ctx
        .db
        .prepare_cached("SELECT from_key,to_key FROM record_joins WHERE person=? AND same ORDER BY 1,2")?
        .query_map([&ctx.actor], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut names: Vec<&String> = pairs.iter().flat_map(|(a, b)| [a, b]).filter(|name| typed.found_in(name)).collect();
    let mut at = 0;
    while at < names.len() {
        for (a, b) in &pairs {
            for (one, other) in [(a, b), (b, a)] {
                if one == names[at] && !names.contains(&other) {
                    names.push(other);
                }
            }
        }
        at += 1;
    }
    // One that already holds the typed words is found anyway.
    Ok(names.into_iter().filter(|name| !typed.found_in(name)).cloned().collect())
}

/// The typed words with the joined names that stay ticked, and all of those names.
fn term_of(ctx: &Ctx, about: &str, without: &[String]) -> Result<(Term, Vec<String>)> {
    let mut term = term(about)?;
    let also = joined_to(ctx, &term)?;
    for name in also.iter().filter(|name| !without.contains(name)) {
        term.also(name);
    }
    Ok((term, also))
}

fn find(ctx: &Ctx, p: Find) -> Result<Value> {
    let (term, also) = term_of(ctx, &p.about, &p.without)?;
    let found = search(ctx, &term)?;
    let unreachable = cannot_reach(&found);
    Ok(json!({"about": p.about, "also": also, "without": p.without, "places": found.places, "cannot": unreachable}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    about: Text<0, 200>,
    keys: List<Line, 1, 500>,
    #[serde(default)]
    without: Vec<String>,
}

fn remove(ctx: &Ctx, p: Remove) -> Result<Value> {
    let (term, _) = term_of(ctx, &p.about, &p.without)?;
    let found = search(ctx, &term)?;
    let ticked: HashSet<&str> = p.keys.0.iter().map(|key| &**key).collect();
    let listed: Vec<&str> = found.places.iter().filter_map(|p| p["key"].as_str()).collect();
    require(ticked.iter().all(|key| listed.contains(key)), 409, "These places have changed. Look again.")?;
    valid(!ticked.is_empty(), "Tick what should be forgotten.")?;
    let vault = ctx.config.notes_of(&ctx.actor);
    let mut marks = term.marks();
    // What was left unticked stays as it is, also when its source writes it again.
    let kept = left(ctx, &listed, &ticked)?;
    marks.iter_mut().for_each(|mark| mark.kept.clone_from(&kept));
    // Said first, so that nothing that is removed comes back while the rest is still being done.
    if let Some(vault) = &vault {
        for mark in &marks {
            vault.keep_mark(mark).map_err(|why| crate::Error::new(500, why.to_string()))?;
        }
    }
    // Only a manager forgets something for everybody.
    let wide = ctx.admin
        && ticked.iter().any(|key| {
            let id = key.strip_prefix("entry:");
            id.is_some_and(|id| ctx.load(id).ok().flatten().is_some_and(|item| item.scope == "workspace"))
        });
    for owner in std::iter::once(ctx.actor.as_str()).chain(wide.then_some("")) {
        for mark in &marks {
            ctx.db.execute("INSERT INTO forgotten_marks VALUES(?,?,?)", params![ctx.wid, owner, mark.line()])?;
        }
    }
    // Lines are gathered before their sources change.
    let lines = lines_of(ctx, &term)?;
    let (mut done, mut failed) = (0, Vec::new());
    for listed in &found.places {
        let key = listed["key"].as_str().unwrap_or("");
        if !ticked.contains(key) {
            continue;
        }
        let result = match key.split_once(':') {
            Some(("vault", place)) => match &vault {
                Some(vault) => vault.forget_place(place, &term).map_err(|why| crate::Error::new(422, why.to_string())),
                None => Ok(()),
            },
            Some(("entry", id)) => forget_entry(ctx, id, &term),
            Some(("earlier", id)) => drop_revisions(ctx, id, &term),
            Some(("deleted", id)) => {
                ctx.db.execute("DELETE FROM deleted_knowledge WHERE id=? AND workspace=?", [id, &ctx.wid])?;
                Ok(())
            }
            Some(("deletedfile", id)) => {
                ctx.db.execute("DELETE FROM deleted_files WHERE id=? AND workspace=?", [id, &ctx.wid])?;
                Ok(())
            }
            Some(("records", _)) => forget_records(ctx, &lines),
            _ => Ok(()),
        };
        match result {
            Ok(()) => done += 1,
            // One place that cannot be changed now does not undo the others.
            Err(why) => failed.push(format!("{}: {}", listed["title"].as_str().unwrap_or(""), why.message)),
        }
    }
    // What was marked as received holds the words of its line.
    let received: Vec<(i64, String)> = ctx
        .db
        .prepare_cached("SELECT rowid,words FROM today_received WHERE workspace=? AND (person=? OR ?)")?
        .query_map(params![ctx.wid, ctx.actor, wide], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (row, _) in received.iter().filter(|(_, words)| term.found_in(words)) {
        ctx.db.execute("DELETE FROM today_received WHERE rowid=?", [row])?;
    }
    // The joins hold the names in plain words.
    let joins: Vec<(i64, String, String)> = ctx
        .db
        .prepare_cached("SELECT rowid,from_key,to_key FROM record_joins WHERE person=?")?
        .query_map([&ctx.actor], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (row, _, _) in joins.iter().filter(|(_, from, to)| term.found_in(from) || term.found_in(to)) {
        ctx.db.execute("DELETE FROM record_joins WHERE rowid=?", [row])?;
    }
    ctx.touch()?;
    Ok(json!({"done": done, "failed": failed, "cannot": cannot_reach(&found)}))
}

/// The ids the new mark leaves alone: those of the places that were listed and not ticked, with the
/// source of an item, unless something ticked is made from the same source.
fn left(ctx: &Ctx, listed: &[&str], ticked: &HashSet<&str>) -> Result<Vec<String>> {
    let refs = |key: &str| -> Result<Vec<String>> {
        let Some((kind, id)) = key.split_once(':') else { return Ok(Vec::new()) };
        Ok(match (kind, id.split_once(':')) {
            ("records", _) => vec!["records".into()],
            ("vault", Some((_, id))) => vec![id.split('/').next().unwrap_or(id).to_string()],
            ("entry" | "earlier", _) => {
                let source = ctx.load(id)?.map(|item| item.text("source").to_string()).filter(|s| !s.is_empty());
                std::iter::once(id.to_string()).chain(source).collect()
            }
            _ => vec![id.to_string()],
        })
    };
    let (mut kept, mut changed) = (Vec::new(), HashSet::new());
    for key in listed {
        if !ticked.contains(key) {
            kept.extend(refs(key)?);
        } else if ["vault:note:", "vault:meeting:", "entry:"].iter().any(|kind| key.starts_with(kind)) {
            changed.extend(refs(key)?);
        }
    }
    kept.retain(|id| !changed.contains(id));
    kept.sort_unstable();
    kept.dedup();
    Ok(kept)
}

fn drop_revisions(ctx: &Ctx, id: &str, term: &Term) -> Result<()> {
    let held = ctx
        .db
        .prepare_cached("SELECT rowid,data FROM revisions WHERE entry=?")?
        .query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (row, data) in held {
        if serde_json::from_str::<Value>(&data).is_ok_and(|v| holds(&v, term)) {
            ctx.db.execute("DELETE FROM revisions WHERE rowid=?", [row])?;
        }
    }
    Ok(())
}

fn scrubbed(ctx: &Ctx, mut item: Entry, term: &Term) -> Result<()> {
    let fields = free(&item);
    item.data.iter_mut().filter(|(key, _)| fields.contains(&key.as_str())).for_each(|(_, value)| scrub(value, term));
    ctx.save(&mut item)?;
    drop_revisions(ctx, &item.id, term)
}

fn forget_entry(ctx: &Ctx, id: &str, term: &Term) -> Result<()> {
    // It may be gone already, with something ticked before it.
    let Some(item) = ctx.load(id)? else { return Ok(()) };
    require(may_remove(ctx, &item), 403, "Only its owner can change it.")?;
    valid(!ACTIVE.contains(&item.text("status")) || item.kind != "job", "A run is still working on it.")?;
    match item.kind.as_str() {
        "artifact" => {
            ctx.db.execute("DELETE FROM binaries WHERE entry=?", [id])?;
            ctx.db.execute("DELETE FROM revisions WHERE entry=?", [id])?;
            ctx.delete(&item)
        }
        "knowledge" => {
            let source = ctx.load(item.text("source"))?;
            let whole = term.found_in(item.text("title")) || term.strip(item.text("text")).trim().is_empty();
            if !whole {
                if let Some(source) = source {
                    scrubbed(ctx, source, term)?;
                }
                return scrubbed(ctx, item, term);
            }
            // The mark of a forgotten contact holds for what is added by an agent or an import.
            brain_keeping::forget(ctx, &item)?;
            ctx.db.execute("DELETE FROM revisions WHERE entry=?", [id])?;
            ctx.delete(&item)?;
            let Some(source) = source else { return Ok(()) };
            if ctx.all("knowledge")?.iter().any(|other| other.text("source") == source.id) {
                return scrubbed(ctx, source, term);
            }
            ctx.db.execute("DELETE FROM revisions WHERE entry=?", [&source.id])?;
            brain::delete_source(ctx, &source)
        }
        _ => scrubbed(ctx, item, term),
    }
}

fn forget_records(ctx: &Ctx, lines: &Lines) -> Result<()> {
    ctx.db.execute_batch("PRAGMA secure_delete=ON")?;
    for row in &lines.claims {
        ctx.db.execute("DELETE FROM claims WHERE rowid=?", [row])?;
    }
    for row in &lines.past {
        ctx.db.execute("DELETE FROM claim_past WHERE rowid=?", [row])?;
    }
    // A name nothing is said under any more goes too.
    records::orphans(ctx.db)
}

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
use crate::{Action, Ctx, Entry, Module, Result, brain, brain_keeping, records, require, valid};

/// What stands where an automatic source would have said nothing else.
const LEFT_OUT: &str = "Left out: this is about something you asked Mercury to forget.";
/// What stands in a chat or another item where every line was taken out.
const TAKEN: &str = "(taken out)";

pub static MODULE: Module = Module {
    name: "forgetting",
    migrations: &[(
        "forgetting",
        // `owner` is empty for what holds for the whole workspace.
        "CREATE TABLE forgotten_marks (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, \
         owner TEXT NOT NULL, mark TEXT NOT NULL); \
         CREATE TABLE forget_kept (id TEXT PRIMARY KEY); \
         CREATE TABLE forget_queue (id TEXT PRIMARY KEY); \
         CREATE TRIGGER forget_made AFTER INSERT ON entries WHEN new.kind IN ('knowledge','source') \
         AND EXISTS (SELECT 1 FROM forgotten_marks WHERE workspace=new.workspace) \
         BEGIN INSERT OR IGNORE INTO forget_queue VALUES(new.id); END; \
         CREATE TRIGGER forget_changed AFTER UPDATE ON entries WHEN new.kind IN ('knowledge','source') \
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

/// What a source brings in again loses the lines that name something forgotten, before the write is
/// saved. What a person types themselves is theirs to say.
fn sweep(db: &Connection) -> Result<()> {
    let queued = db
        .prepare_cached(
            "SELECT e.id,e.workspace,e.kind,e.owner,e.scope,e.data FROM forget_queue q JOIN entries e ON e.id=q.id \
             WHERE q.id NOT IN (SELECT id FROM forget_kept)",
        )?
        .query_map([], |r| {
            let part = |at| r.get::<_, String>(at);
            Ok((part(0)?, part(1)?, part(2)?, part(3)?, part(4)?, part(5)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, workspace, kind, owner, scope, data) in queued {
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
        let marks = marks(db, &workspace, if scope == "private" { &owner } else { "" })?;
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

/// Takes the term out of every text of a value. A list loses the items that hold it.
fn scrub(value: &mut Value, term: &Term) {
    match value {
        Value::String(text) if term.found_in(text) => {
            let left = term.strip(text);
            *text = if left.trim().is_empty() { TAKEN.into() } else { left };
        }
        Value::Array(all) => all.retain(|v| !holds(v, term)),
        Value::Object(all) => all.values_mut().for_each(|v| scrub(v, term)),
        _ => {}
    }
}

fn in_data(data: &Map<String, Value>, term: &Term) -> bool {
    data.values().any(|v| holds(v, term))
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

fn heading(item: &Entry) -> String {
    let named = ["title", "name", "prompt", "text", "goal", "field"].into_iter().map(|key| item.text(key)).find(|v| !v.is_empty());
    clip(named.unwrap_or(&item.kind).lines().next().unwrap_or(""), 90)
}

/// What the records say under a name or in a line that holds the term.
fn said_in_records(ctx: &Ctx, term: &Term) -> Result<Vec<String>> {
    let claims = records::visible(ctx)?;
    let holds = claims.iter().filter(|c| term.found_in(&c.text) || c.record.as_ref().is_some_and(|r| term.found_in(&r.2)));
    Ok(holds.map(|c| c.id.clone()).collect())
}

struct Found {
    places: Vec<Value>,
    /// Entries that hold it and that this person may not change.
    others: usize,
    locked: usize,
}

fn place(key: String, kind: &str, title: &str, detail: &str) -> Value {
    json!({"key": key, "kind": kind, "title": title, "detail": detail})
}

fn search(ctx: &Ctx, term: &Term) -> Result<Found> {
    records::fresh(ctx)?;
    let mut found = Found { places: Vec::new(), others: 0, locked: 0 };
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
        let now = in_data(&item.data, term);
        let before = !now
            && earlier
                .query_map([&item.id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .iter()
                .any(|data| serde_json::from_str::<Value>(data).is_ok_and(|v| holds(&v, term)));
        // A source goes with the knowledge made from it.
        if !(now || before) || item.kind == "source" && ctx.all("knowledge")?.iter().any(|k| k.text("source") == item.id) {
            continue;
        }
        if !may_remove(ctx, &item) {
            found.others += 1;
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
        .prepare_cached("SELECT id,data FROM deleted_knowledge WHERE workspace=? AND (owner=? OR ?)")?
        .query_map(params![ctx.wid, ctx.actor, ctx.admin], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, data) in deleted {
        let data: Value = serde_json::from_str(&data)?;
        if holds(&data, term) {
            let title = data["item"]["data"]["title"].as_str().unwrap_or("Deleted knowledge").to_string();
            found.places.push(place(format!("deleted:{id}"), "trash", &title, "Can no longer be brought back."));
        }
    }
    let lines = said_in_records(ctx, term)?.len();
    if lines > 0 {
        let title = format!("{lines} {} in Records", if lines == 1 { "line" } else { "lines" });
        found.places.push(place("records:".into(), "record", &title, "Records leave these out from now on."));
    }
    Ok(found)
}

fn cannot_reach(found: &Found) -> Vec<String> {
    let mut out = Vec::new();
    match found.locked {
        0 => {}
        1 => out.push("A locked note was not looked into. It stays closed.".to_string()),
        n => out.push(format!("{n} locked notes were not looked into. Each stays closed.")),
    }
    if found.others > 0 {
        out.push(format!("Items of other people that name it, which only they or a manager can change: {}.", found.others));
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
}

fn find(ctx: &Ctx, p: Find) -> Result<Value> {
    let found = search(ctx, &term(&p.about)?)?;
    let unreachable = cannot_reach(&found);
    Ok(json!({"about": p.about, "places": found.places, "cannot": unreachable}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove {
    about: Text<0, 200>,
    keys: List<Line, 1, 500>,
}

fn remove(ctx: &Ctx, p: Remove) -> Result<Value> {
    let term = term(&p.about)?;
    let found = search(ctx, &term)?;
    let ticked: HashSet<&str> = p.keys.0.iter().map(|key| &**key).collect();
    let listed: Vec<&str> = found.places.iter().filter_map(|p| p["key"].as_str()).collect();
    require(ticked.iter().all(|key| listed.contains(key)), 409, "These places have changed. Look again.")?;
    valid(!ticked.is_empty(), "Tick what should be forgotten.")?;
    // What was left unticked stays as it is, also when its source writes it again.
    for key in listed.iter().filter(|key| !ticked.contains(**key)) {
        if let Some(("entry" | "earlier", id)) = key.split_once(':') {
            ctx.db.execute("INSERT OR IGNORE INTO forget_kept VALUES(?)", [id])?;
        }
    }
    let vault = ctx.config.notes_of(&ctx.actor);
    let mark = term.mark();
    // Said first, so that nothing that is removed comes back while the rest is still being done.
    if let Some(vault) = &vault {
        vault.keep_mark(&mark).map_err(|why| crate::Error::new(500, why.to_string()))?;
    }
    let wide = ticked.iter().any(|key| {
        let id = key.strip_prefix("entry:");
        id.is_some_and(|id| ctx.load(id).ok().flatten().is_some_and(|item| item.scope == "workspace"))
    });
    for owner in std::iter::once(ctx.actor.as_str()).chain(wide.then_some("")) {
        ctx.db.execute("INSERT INTO forgotten_marks VALUES(?,?,?)", params![ctx.wid, owner, mark.line()])?;
    }
    // Claims are gathered before their sources change.
    let claims = said_in_records(ctx, &term)?;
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
            Some(("records", _)) => forget_records(ctx, &claims, &term),
            _ => Ok(()),
        };
        match result {
            Ok(()) => done += 1,
            // One place that cannot be changed now does not undo the others.
            Err(why) => failed.push(format!("{}: {}", listed["title"].as_str().unwrap_or(""), why.message)),
        }
    }
    ctx.touch()?;
    Ok(json!({"done": done, "failed": failed, "cannot": cannot_reach(&found)}))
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
    item.data.values_mut().for_each(|value| scrub(value, term));
    ctx.save(&mut item)?;
    drop_revisions(ctx, &item.id, term)
}

fn forget_entry(ctx: &Ctx, id: &str, term: &Term) -> Result<()> {
    // It may be gone already, with something ticked before it.
    let Some(item) = ctx.load(id)? else { return Ok(()) };
    require(may_remove(ctx, &item), 403, "Only its owner can change it.")?;
    ctx.db.execute("DELETE FROM forget_kept WHERE id=?", [id])?;
    valid(!matches!(item.text("status"), "running" | "queued"), "A run is still working on it.")?;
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

fn forget_records(ctx: &Ctx, claims: &[String], term: &Term) -> Result<()> {
    ctx.db.execute_batch("PRAGMA secure_delete=ON")?;
    for id in claims {
        ctx.db.execute("DELETE FROM claims WHERE id=?", [id])?;
    }
    let past = ctx
        .db
        .prepare_cached("SELECT rowid,text,ifnull(name,'') FROM claim_past WHERE workspace=?1 OR owner=?2")?
        .query_map([&ctx.wid, &ctx.actor], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (row, text, name) in past {
        if term.found_in(&text) || term.found_in(&name) {
            ctx.db.execute("DELETE FROM claim_past WHERE rowid=?", [row])?;
        }
    }
    let names = ctx
        .db
        .prepare_cached("SELECT id,name FROM records WHERE workspace=?1 OR workspace='' AND owner=?2")?
        .query_map([&ctx.wid, &ctx.actor], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, name) in names {
        if term.found_in(&name) {
            ctx.db.execute("DELETE FROM records WHERE id=?", [id])?;
        }
    }
    Ok(())
}

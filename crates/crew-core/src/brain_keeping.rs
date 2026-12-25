//! What the Brain keeps after something is taken out of it, and the few things a person adds to a
//! record: who looks after a contact, and a line of the company brief drawn from a document.

use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::catalog::AREAS;
use crate::fields::{Id, Line, Text, Version, parse};
use crate::{Action, Config, Ctx, Entry, Error, Module, Result, brain, recall, require, uid, valid};

/// How long deleted shared knowledge can be brought back.
const KEPT: i64 = 30 * 24 * 60 * 60 * 1000;

pub static MODULE: Module = Module {
    name: "brain_keeping",
    migrations: &[(
        "brain_keeping",
        "CREATE TABLE forgotten_contacts (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, \
         owner TEXT NOT NULL, salt TEXT NOT NULL, mark BLOB NOT NULL); \
         CREATE TABLE deleted_knowledge (id TEXT PRIMARY KEY, workspace TEXT NOT NULL REFERENCES workspaces \
         ON DELETE CASCADE, owner TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, data TEXT NOT NULL, \
         deleted INTEGER NOT NULL);",
    )],
    actions: &[
        Action { name: "brain.restore", run: |c, v| Ok(restore(c, parse(v)?)?.view()) },
        Action { name: "brain.handler", run: |c, v| Ok(handler(c, parse(v)?)?.view()) },
        Action { name: "brain.brief", run: |c, v| Ok(brief(c, parse(v)?)?.view()) },
        Action { name: "brain.lines", run: |c, v| lines(c, parse(v)?) },
    ],
    tick: Some(tick),
    present: Some(present),
    ..Module::NONE
};

// Forgotten contacts.

/// What names a person: the name of the entry and the first email address written in it.
fn names(title: &str, text: &str) -> Vec<String> {
    static EMAIL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\w.+\-]+@[\w\-]+(\.[\w\-]+)+").expect("email"));
    let name = title.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let mut found: Vec<String> = EMAIL.find(text).map(|m| m.as_str().to_lowercase()).into_iter().collect();
    if !name.is_empty() {
        found.push(name);
    }
    found
}

fn mark(salt: &str, name: &str) -> Vec<u8> {
    digest(&SHA256, format!("{salt}\n{name}").as_bytes()).as_ref().to_vec()
}

fn holder<'a>(ctx: &'a Ctx, scope: &str) -> &'a str {
    if scope == "private" { &ctx.actor } else { "" }
}

/// The salted fingerprints of an entry that match something forgotten.
fn matches(ctx: &Ctx, scope: &str, title: &str, text: &str) -> Result<Vec<Vec<u8>>> {
    let names = names(title, text);
    let mut statement =
        ctx.db.prepare_cached("SELECT salt,mark FROM forgotten_contacts WHERE workspace=? AND owner IN (?,'')")?;
    let mut rows = statement.query(params![ctx.wid, holder(ctx, scope)])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let (salt, kept): (String, Vec<u8>) = (row.get(0)?, row.get(1)?);
        if names.iter().any(|name| mark(&salt, name) == kept) {
            found.push(kept);
        }
    }
    Ok(found)
}

/// Only fingerprints remain of a contact that was forgotten.
pub(crate) fn forget(ctx: &Ctx, item: &Entry) -> Result<()> {
    if item.text("area") != "People" {
        return Ok(());
    }
    for name in names(item.text("title"), &format!("{}\n{}", item.text("text"), item.text("description"))) {
        let salt = uid();
        ctx.db.prepare_cached("INSERT INTO forgotten_contacts VALUES(?,?,?,?)")?.execute(params![
            ctx.wid,
            holder(ctx, &item.scope),
            salt,
            mark(&salt, &name)
        ])?;
    }
    Ok(())
}

/// Whether an automatic source may not add this contact again. Adding by hand lifts the mark.
pub(crate) fn forgotten(ctx: &Ctx, scope: &str, title: &str, text: &str, by_hand: bool) -> Result<bool> {
    let found = matches(ctx, scope, title, text)?;
    if !by_hand {
        return Ok(!found.is_empty());
    }
    for kept in found {
        ctx.db.execute("DELETE FROM forgotten_contacts WHERE workspace=? AND mark=?", params![ctx.wid, kept])?;
    }
    Ok(false)
}

// Deleted shared knowledge.

fn whole(entry: &Entry) -> Value {
    json!({"id": entry.id, "owner": entry.owner, "scope": entry.scope, "created": entry.created,
        "version": entry.version, "data": entry.data})
}

/// Keeps a copy of shared knowledge about to be deleted. Private knowledge and contacts are gone.
pub(crate) fn keep(ctx: &Ctx, item: &Entry, source: &Entry) -> Result<()> {
    if item.scope == "private" || item.text("area") == "People" {
        return Ok(());
    }
    let data = json!({"item": whole(item), "source": whole(source)});
    ctx.db.prepare_cached("INSERT OR REPLACE INTO deleted_knowledge VALUES(?,?,?,?,?)")?.execute(params![
        item.id,
        ctx.wid,
        item.owner,
        serde_json::to_string(&data)?,
        crate::now()
    ])?;
    Ok(())
}

fn may_restore(ctx: &Ctx, item: &Value) -> Result<bool> {
    let owner = item["owner"].as_str() == Some(ctx.actor.as_str());
    Ok(match item["scope"].as_str() {
        Some("workspace") => ctx.admin,
        Some("room") => {
            let room = item["data"]["room"].as_str().unwrap_or("");
            let visible = match ctx.load(room)? {
                Some(room) => ctx.visible(&room)?,
                None => false,
            };
            visible && owner
        }
        _ => false,
    })
}

pub(crate) fn insert(ctx: &Ctx, kind: &str, record: &Value) -> Result<()> {
    let text = |key: &str| record[key].as_str().unwrap_or("");
    ctx.db.prepare_cached("INSERT OR IGNORE INTO entries VALUES (?,?,?,?,?,?,?,?,?)")?.execute(params![
        text("id"),
        ctx.wid,
        kind,
        text("owner"),
        text("scope"),
        serde_json::to_string(&record["data"])?,
        record["created"].as_i64().unwrap_or(0),
        crate::now(),
        record["version"].as_i64().unwrap_or(0) + 1
    ])?;
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    id: Id,
}

fn restore(ctx: &Ctx, p: Restore) -> Result<Entry> {
    let data: Option<String> = ctx
        .db
        .query_row(
            "SELECT data FROM deleted_knowledge WHERE id=? AND workspace=? AND deleted>?",
            params![&*p.id, ctx.wid, crate::now() - KEPT],
            |r| r.get(0),
        )
        .optional()?;
    let gone = || Error::new(404, "This can no longer be restored.");
    let data: Value = serde_json::from_str(&data.ok_or_else(gone)?)?;
    let (item, source) = (&data["item"], &data["source"]);
    require(may_restore(ctx, item)?, 403, "Only a manager of this knowledge can restore it.")?;
    insert(ctx, "source", source)?;
    insert(ctx, "knowledge", item)?;
    // A restored page of a website is read again with the others.
    let page = &source["data"];
    if let Some(mut website) = ctx.load(page["site"].as_str().unwrap_or(""))? {
        let mut excluded = website.strings("excluded");
        excluded.retain(|url| Some(url.as_str()) != page["url"].as_str());
        website.set("excluded", excluded);
        ctx.save(&mut website)?;
    }
    ctx.db.execute("DELETE FROM deleted_knowledge WHERE id=?", [&*p.id])?;
    ctx.touch()?;
    ctx.get(item["id"].as_str().unwrap_or(""), "knowledge")
}

/// The interface gets the names of what can be brought back, never the text.
fn present(ctx: &Ctx, items: &mut Vec<Value>) -> Result<()> {
    let mut statement = ctx.db.prepare_cached(
        "SELECT data,deleted FROM deleted_knowledge WHERE workspace=? AND deleted>? ORDER BY deleted DESC",
    )?;
    let mut rows = statement.query(params![ctx.wid, crate::now() - KEPT])?;
    while let Some(row) = rows.next()? {
        let (data, deleted): (String, i64) = (row.get(0)?, row.get(1)?);
        let data: Value = serde_json::from_str(&data)?;
        let item = &data["item"];
        if may_restore(ctx, item)? {
            items.push(json!({"kind": "deletedKnowledge", "id": item["id"], "workspace": ctx.wid,
                "owner": item["owner"], "scope": item["scope"], "title": item["data"]["title"],
                "area": item["data"]["area"], "deleted": deleted, "until": deleted + KEPT}));
        }
    }
    Ok(())
}

fn tick(db: &Connection, _: &Arc<Config>, at: i64) -> Result<()> {
    db.prepare_cached("DELETE FROM deleted_knowledge WHERE deleted<=?")?.execute([at - KEPT])?;
    Ok(())
}

// Who looks after a contact.

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Handler {
    id: Id,
    version: Version,
    #[serde(default)]
    agent: Line,
}

fn handler(ctx: &Ctx, p: Handler) -> Result<Entry> {
    let mut item = brain::managed(ctx, &p.id, "knowledge", Some(p.version.0))?;
    valid(item.text("area") == "People", "Only a person’s entry can have a contact.")?;
    if p.agent.is_empty() {
        item.remove("handledBy");
    } else {
        valid(!ctx.get(&p.agent, "agent")?.has("archived"), "Choose an active agent.")?;
        item.set("handledBy", &*p.agent);
    }
    ctx.save_with_history(&mut item)?;
    Ok(item)
}

// Brief lines drawn from documents.

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Brief {
    /// The knowledge the line is read from.
    id: Id,
    version: Version,
    line: Text<1, 600>,
    area: Line,
    slot: Text<1, 100>,
}

/// The person's yes to one suggested line. It keeps the audience of the document and names it.
fn brief(ctx: &Ctx, p: Brief) -> Result<Entry> {
    let from = ctx.at(&p.id, "knowledge", p.version.0)?;
    let source = ctx.get(from.text("source"), "source")?;
    let usable = from.text("state") == "approved" && source.has("enabled");
    valid(usable && from.text("text").contains(&*p.line), "This line is no longer in the document.")?;
    valid(AREAS.contains(&&*p.area) && *p.area != *"People", "Choose a Brain area.")?;
    let input = brain::Add {
        scope: from.scope.clone(),
        room: from.text("room").into(),
        agent: from.text("agent").into(),
        area: p.area.to_string(),
        slot: p.slot.to_string(),
        text: p.line.to_string(),
        ..brain::Add::default()
    };
    let mut item = brain::add(ctx, input, None)?;
    item.set("drawnFrom", source.id.as_str());
    ctx.save(&mut item)?;
    Ok(item)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lines {
    area: Line,
    slot: Text<1, 100>,
    /// What the part of the brief asks for, in words.
    #[serde(default)]
    about: Text<0, 600>,
}

/// Lines from documents that could answer an empty part of the brief. Nothing is saved.
fn lines(ctx: &Ctx, p: Lines) -> Result<Value> {
    let mut allowed = ctx.all("knowledge")?;
    let written: Vec<String> = allowed.iter().map(|item| item.text("text").trim().to_string()).collect();
    let mut documents = Vec::new();
    for item in allowed.drain(..) {
        let filed = item.text("area") == &*p.area && item.text("slot") == &*p.slot;
        if !filed && item.text("area") != "People" && brain::permitted(ctx, &item, "", None)? {
            documents.push(item);
        }
    }
    let query = format!("{} {}", &*p.slot, &*p.about);
    let mut found = Vec::new();
    for hit in recall::search(ctx, &documents, &query, 12)? {
        let Some(item) = documents.iter().find(|item| hit["id"] == item.id.as_str()) else { continue };
        let line = hit["excerpt"].as_str().and_then(|excerpt| excerpt.lines().next()).unwrap_or("").trim();
        // Only words that stand in the document as they are can be taken from it.
        let usable = line.chars().count() <= 600 && line.split_whitespace().count() > 2 && item.text("text").contains(line);
        if usable && !written.iter().any(|text| text == line) {
            found.push(json!({"id": item.id, "version": item.version, "line": line, "title": item.text("title")}));
        }
        if found.len() == 3 {
            break;
        }
    }
    Ok(json!({"lines": found}))
}

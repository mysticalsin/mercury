//! A workspace that moves from a Mac to a company's server. It goes as the rows of the full export,
//! those of this one workspace. What belongs to the Mac stays. There the workspace can only be read
//! from then on, until the person takes that back.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek};

use ring::digest::{Context, SHA256};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use zip::ZipArchive;

use super::{content, records};
use crate::error::{Error, Result, require, valid};
use crate::store::{Store, exists, now};
use crate::{Ctx, Module};

pub static MODULE: Module = Module {
    name: "moving",
    migrations: &[(
        "moving",
        "CREATE TABLE moved_away (workspace TEXT PRIMARY KEY REFERENCES workspaces ON DELETE CASCADE, \
         address TEXT NOT NULL, at INTEGER NOT NULL, paused TEXT NOT NULL); \
         CREATE TABLE moved_in (workspace TEXT PRIMARY KEY REFERENCES workspaces ON DELETE CASCADE, \
         at INTEGER NOT NULL, sent TEXT NOT NULL, seen TEXT NOT NULL);",
    )],
    ..Module::NONE
};

const KIND: &str = "move";
/// What is sent in one piece. The server takes no more than this.
pub const LARGEST: u64 = 100_000_000;
const MOVED: &str = "This workspace moved to your company’s server and can only be read here.";
/// Tables that make up a workspace. Everything else belongs to this computer or is worked out again.
const TABLES: &[&str] = &["accounts", "workspaces", "members", "entries", "revisions", "binaries", "forgotten_contacts"];
/// Records that only mean something on this computer.
const STAYS: &[(&str, &str)] = &[
    ("folder", "Folders of this Mac shared with agents"),
    ("toolServer", "Outside tool servers: add them again on the server"),
    ("calendarLink", "The private calendar address"),
    ("allowance", "Permissions you gave once for all: give them again there"),
    ("alwaysAllow", "Permissions you gave once for all: give them again there"),
    ("command", "Programs of your own that agents ran here"),
    ("import", "Imports that have not finished"),
];

/// How much of a workspace there is, to compare on both sides.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub records: usize,
    pub versions: usize,
    pub files: usize,
}

#[derive(Debug, Serialize)]
pub struct Plan {
    pub name: String,
    pub goes: Vec<(&'static str, usize)>,
    pub stays: Vec<String>,
}

pub struct Packed {
    pub data: Vec<u8>,
    pub counts: Counts,
    /// What the workspace held when it was packed, to tell whether something was written since.
    pub was: String,
}

fn disk(error: std::io::Error) -> Error {
    Error::new(500, format!("A file could not be written or read: {error}"))
}

/// Whether the workspace moved away from this computer.
pub(crate) fn moved(db: &Connection, workspace: &str) -> Result<bool> {
    exists(db, "SELECT 1 FROM moved_away WHERE workspace=?", [workspace])
}

/// Refuses a change to a workspace that moved away.
pub(crate) fn writable(db: &Connection, workspace: &str) -> Result<()> {
    require(!moved(db, workspace)?, 409, MOVED)
}

pub(crate) fn frozen() -> Error {
    Error::new(409, MOVED)
}

/// Only the one person of a Mac, for a workspace that is theirs alone.
fn mine(store: &Store, workspace: &str) -> Result<String> {
    let person = store.config.desk_person();
    let person = person.ok_or_else(|| Error::new(409, "This is only for Mercury on your own computer."))?;
    store.view(workspace, person, |ctx: &Ctx| {
        require(ctx.role == "owner", 403, "Only the owner of a workspace can move it.")?;
        let others = "SELECT 1 FROM members WHERE workspace=? AND address<>?";
        let shared = exists(ctx.db, others, [&ctx.wid, &ctx.actor])?;
        require(!shared, 409, "Other people are in this workspace, so it cannot be moved by one of them.")
    })?;
    Ok(person.to_string())
}

fn stays_behind(kind: &str, data: &Map<String, Value>) -> Option<&'static str> {
    let folder = data.get("folderId").and_then(Value::as_str).is_some_and(|id| !id.is_empty());
    let named = STAYS.iter().find(|(stays, _)| *stays == kind).map(|(_, why)| *why);
    named.or(folder.then_some("Copies of files from folders of this Mac"))
}

/// Changes a record as it has to arrive: nothing runs by itself and no key comes along. Whether it
/// was changed.
fn tame(kind: &str, data: &mut Map<String, Value>) -> bool {
    let text = |data: &Map<String, Value>, key: &str| data.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let mut value = Value::Object(std::mem::take(data));
    let mut changed = content::unseal(&mut value);
    let Value::Object(mut fields) = value else { return changed };
    if kind == "job" {
        // A saved run holds the model's whole conversation, with every note and file it read.
        for key in ["run", "claim"] {
            changed |= fields.shift_remove(key).is_some();
        }
    }
    match kind {
        "schedule" if fields.get("enabled") == Some(&Value::Bool(true)) => {
            fields.insert("enabled".into(), false.into());
            changed = true;
        }
        "job" if crate::jobs::ACTIVE.contains(&text(&fields, "status").as_str()) => {
            for (key, value) in [("status", "cancelled"), ("phase", "done"), ("wait", "")] {
                fields.insert(key.into(), value.into());
            }
            fields.insert("result".into(), "The workspace moved before this run had finished.".into());
            changed = true;
        }
        "website" | "source" if fields.get("webDue").and_then(Value::as_i64).unwrap_or(0) != 0 => {
            fields.insert("webDue".into(), 0.into());
            fields.insert("cadence".into(), "By hand".into());
            changed = true;
        }
        _ => {}
    }
    *data = fields;
    changed
}

fn label(kind: &str) -> &'static str {
    match kind {
        "agent" => "Agents",
        "thread" => "Chats",
        "job" => "Runs",
        "knowledge" => "Brain records",
        "source" => "Brain sources",
        "artifact" => "Files and pages",
        "room" => "Rooms",
        "schedule" => "Schedules, which arrive paused",
        "skill" => "Skills",
        _ => "Other records",
    }
}

/// The versions kept of runs lose the same as the runs do, see [`tame`].
const EARLIER_RUNS: &str = "UPDATE revisions SET data=json_remove(data,'$.run','$.claim') \
     WHERE entry IN (SELECT id FROM entries WHERE kind='job' AND workspace=?)";

/// What an agent wrote from a note that is locked now, and the names to show for it. It stays.
fn from_locked(store: &Store, workspace: &str, person: &str) -> Result<(HashSet<String>, BTreeSet<String>)> {
    let (ids, names) = store.view(workspace, person, |ctx: &Ctx| {
        let (mut ids, mut names) = (HashSet::new(), BTreeSet::new());
        let locks = crate::agent_tools::Locks::new(ctx.config);
        for (kind, name) in [("artifact", "name"), ("knowledge", "title"), ("source", "title")] {
            for item in ctx.all(kind)? {
                if !crate::public_links::used_locked_with(ctx, &locks, &item)? {
                    continue;
                }
                // With a record goes what it was learned from, which holds the same words.
                if kind == "knowledge" {
                    ids.insert(item.text("source").to_string());
                }
                names.insert(item.text(name).to_string());
                ids.insert(item.id.clone());
            }
        }
        Ok((ids, names))
    })?;
    let vault = store.config.run_vault(person);
    let shown = |name: String| vault.as_ref().map_or_else(|| name.clone(), |vault| vault.without_locked_titles(&name));
    Ok((ids, names.into_iter().map(shown).collect()))
}

/// A copy of the database at `to` that holds only what goes along, and what stays.
fn cut(store: &Store, workspace: &str, person: &str, to: &std::path::Path) -> Result<Plan> {
    content::database(store.path(), to, &store.config, true)?;
    let db = Connection::open(to)?;
    db.execute_batch("PRAGMA foreign_keys=OFF; PRAGMA secure_delete=ON")?;
    content::drop_triggers(&db)?;
    for (table, column) in [("entries", "workspace"), ("members", "workspace"), ("workspaces", "id"), ("forgotten_contacts", "workspace")] {
        db.execute(&format!("DELETE FROM {table} WHERE {column}<>?"), [workspace])?;
    }
    db.execute("DELETE FROM accounts WHERE address<>?", [person])?;
    let rows = db
        .prepare("SELECT id,kind,data,owner FROM entries")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut left = BTreeMap::<&'static str, usize>::new();
    let (locked, named) = from_locked(store, workspace, person)?;
    let mut gone = HashSet::new();
    let mut kept = Vec::new();
    for (id, kind, data, owner) in rows {
        let data: Map<String, Value> = serde_json::from_str(&data)?;
        if locked.contains(&id) {
            gone.insert(id);
            continue;
        }
        // Somebody else's: there are no other people here, so only what was left of a deleted account.
        match stays_behind(&kind, &data).or((owner != person).then_some("Records of deleted accounts")) {
            Some(why) => {
                *left.entry(why).or_default() += 1;
                gone.insert(id);
            }
            None => kept.push((id, kind, data)),
        }
    }
    let mut goes = BTreeMap::<&'static str, usize>::new();
    for (id, kind, mut data) in kept {
        if kind == "knowledge" && data.get("source").and_then(Value::as_str).is_some_and(|source| gone.contains(source)) {
            gone.insert(id);
            continue;
        }
        *goes.entry(label(&kind)).or_default() += 1;
        if tame(&kind, &mut data) {
            db.execute("UPDATE entries SET data=? WHERE id=?", params![Value::Object(data).to_string(), id])?;
        }
    }
    for id in &gone {
        db.execute("DELETE FROM entries WHERE id=?", [id])?;
    }
    db.execute(EARLIER_RUNS, [workspace])?;
    db.execute_batch(
        "DELETE FROM revisions WHERE entry NOT IN (SELECT id FROM entries); \
         DELETE FROM binaries WHERE entry NOT IN (SELECT id FROM entries); VACUUM",
    )?;
    let name = db.query_row("SELECT name FROM workspaces WHERE id=?", [workspace], |r| r.get(0))?;
    let mut stays: Vec<String> = left.into_iter().map(|(why, count)| format!("{why} ({count})")).collect();
    if !named.is_empty() {
        const SHOWN: usize = 10;
        let mut list: Vec<String> = named.iter().take(SHOWN).map(|name| format!("“{}”", crate::entry::clip(name, 60))).collect();
        if named.len() > SHOWN {
            list.push(format!("{} more", named.len() - SHOWN));
        }
        stays.push(format!("What an agent wrote from a note that is locked now: {}", list.join(", ")));
    }
    stays.extend(
        [
            "Notes and meetings in your notes folder: send them one by one. Tasks there stay here",
            "Sign-ins of connected apps and every key: connect the apps again there",
            "Model plans of programs on this Mac: the server has its own models",
            "What Hover remembers, meeting recordings and website sign-ins of the agents’ browser",
        ]
        .map(String::from),
    );
    Ok(Plan { name, goes: goes.into_iter().collect(), stays })
}

/// What goes along and what cannot, before anything is copied.
pub fn plan(store: &Store, workspace: &str) -> Result<Plan> {
    let person = mine(store, workspace)?;
    let work = tempfile::tempdir().map_err(disk)?;
    cut(store, workspace, &person, &work.path().join(content::DATABASE))
}

fn counted(db: &Connection) -> Result<Counts> {
    let count = |table: &str| db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0));
    Ok(Counts { records: count("entries")? as usize, versions: count("revisions")? as usize, files: count("binaries")? as usize })
}

/// A fingerprint of the records of a workspace.
fn digest_of<'a>(name: &str, options: &str, records: impl Iterator<Item = (&'a str, &'a str, &'a str, &'a str, i64)>) -> String {
    let mut all = Context::new(&SHA256);
    let mut add = |part: &str| {
        all.update(&(part.len() as u64).to_le_bytes());
        all.update(part.as_bytes());
    };
    add(name);
    add(options);
    for (id, kind, scope, data, version) in records {
        for part in [id, kind, scope, data, &version.to_string()] {
            add(part);
        }
    }
    all.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// What a workspace holds now.
fn state(db: &Connection, workspace: &str) -> Result<String> {
    let (name, options): (String, String) =
        db.query_row("SELECT name,options FROM workspaces WHERE id=?", [workspace], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let rows = db
        .prepare("SELECT id,kind,scope,data,version FROM entries WHERE workspace=? ORDER BY id")?
        .query_map([workspace], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(digest_of(&name, &options, rows.iter().map(|r| (&*r.0, &*r.1, &*r.2, &*r.3, r.4))))
}

/// The workspace as one archive of open records.
pub fn pack(store: &Store, workspace: &str) -> Result<Packed> {
    let person = mine(store, workspace)?;
    require(!store.read(|db| moved(db, workspace))?, 409, MOVED)?;
    // Read before the copy, so that whatever is written from here on is noticed.
    let was = store.read(|db| state(db, workspace))?;
    let work = tempfile::tempdir().map_err(disk)?;
    let copy = work.path().join(content::DATABASE);
    cut(store, workspace, &person, &copy)?;
    let counts = counted(&Connection::open(&copy)?)?;
    let mut pack = content::Pack::new(tempfile::tempfile().map_err(disk)?, KIND, now());
    records::save_only(&mut pack, &copy, TABLES)?;
    let (mut file, _) = pack.finish()?;
    let mut data = Vec::new();
    file.read_to_end(&mut data).map_err(disk)?;
    require(data.len() as u64 <= LARGEST, 413, "This workspace is larger than 100 MB, so it cannot be moved in one piece.")?;
    Ok(Packed { data, counts, was })
}

/// Every text that is exactly the sender's address becomes the address of who they are here.
fn renamed(value: &mut Value, was: &str, is: &str) {
    match value {
        Value::String(text) if text == was => *text = is.into(),
        Value::Array(items) => items.iter_mut().for_each(|item| renamed(item, was, is)),
        Value::Object(fields) => fields.values_mut().for_each(|item| renamed(item, was, is)),
        _ => {}
    }
}

/// One record as it arrives.
struct Record {
    id: String,
    kind: String,
    scope: String,
    data: String,
    created: i64,
    updated: i64,
    version: i64,
}

/// Takes a moved workspace in, for `person`. The same send again writes nothing. A newer one takes
/// the place of what is here, unless that was changed here since. Answers how much of what was sent
/// is here now.
pub fn take_in(store: &Store, person: &str, data: &[u8]) -> Result<Counts> {
    let unreadable = || Error::new(422, "The workspace did not arrive whole. Send it again.");
    let work = tempfile::tempdir().map_err(disk)?;
    let archive = work.path().join("move.zip");
    fs::write(&archive, data).map_err(disk)?;
    let mut file = File::open(&archive).map_err(disk)?;
    file.rewind().map_err(disk)?;
    let mut zip = ZipArchive::new(file).map_err(|_| unreadable())?;
    let contents = content::check(&mut zip)?;
    valid(contents.kind == KIND, "This is not a workspace on the move.")?;
    let made = work.path().join(content::DATABASE);
    records::load(&mut zip, &contents, &made)?;
    let from = Connection::open(&made)?;
    let (id, name, options, created): (String, String, String, i64) = from
        .query_row("SELECT id,name,options,created FROM workspaces", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()?
        .ok_or_else(unreadable)?;
    let plain = !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    require(plain, 422, "The workspace did not arrive whole. Send it again.")?;
    let was: String = from.query_row("SELECT address FROM members WHERE role='owner'", [], |r| r.get(0))?;
    let rename = |text: &str| -> Result<Value> {
        let mut value: Value = serde_json::from_str(text)?;
        renamed(&mut value, &was, person);
        Ok(value)
    };
    let options = rename(&options)?.to_string();
    let mut records = Vec::new();
    let mut entries = from.prepare("SELECT id,kind,scope,data,created,updated,version FROM entries ORDER BY id")?;
    let mut rows = entries.query([])?;
    while let Some(row) = rows.next()? {
        let (kind, data): (String, String) = (row.get(1)?, row.get(3)?);
        let mut fields = match rename(&data)? {
            Value::Object(fields) => fields,
            _ => return Err(unreadable()),
        };
        if stays_behind(&kind, &fields).is_some() {
            continue;
        }
        tame(&kind, &mut fields);
        records.push(Record {
            id: row.get(0)?,
            kind,
            scope: row.get(2)?,
            data: Value::Object(fields).to_string(),
            created: row.get(4)?,
            updated: row.get(5)?,
            version: row.get(6)?,
        });
    }
    let arriving = digest_of(&name, &options, records.iter().map(|r| (&*r.id, &*r.kind, &*r.scope, &*r.data, r.version)));
    let whole = counted(&from)?;
    store.write(|db| {
        let mut again = false;
        if exists(db, "SELECT 1 FROM workspaces WHERE id=?", [&id])? {
            let theirs = "SELECT i.sent,i.seen FROM moved_in i JOIN members m ON m.workspace=i.workspace \
                          WHERE i.workspace=? AND m.address=? AND m.role='owner'";
            let found: Option<(String, String)> =
                db.query_row(theirs, [id.as_str(), person], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            let Some((sent, seen)) = found else {
                return Err(Error::new(409, "There is another workspace with this id here."));
            };
            // Everything of this was taken in before. What happened here since then stays.
            if sent == arriving {
                return Ok(Counts { records: records.len(), ..whole });
            }
            let same = state(db, &id)? == seen;
            require(same, 409, "It was changed on the server since it was moved there, so nothing was written over it.")?;
            again = true;
        }
        if again {
            db.execute("UPDATE workspaces SET name=?,options=? WHERE id=?", params![name, options, id])?;
            let sent: HashSet<&str> = records.iter().map(|record| record.id.as_str()).collect();
            let here = db
                .prepare("SELECT id FROM entries WHERE workspace=?")?
                .query_map([&id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for gone in here.iter().filter(|entry| !sent.contains(entry.as_str())) {
                db.execute("DELETE FROM entries WHERE id=?", [gone])?;
            }
            for table in ["revisions", "binaries"] {
                db.execute(&format!("DELETE FROM {table} WHERE entry IN (SELECT id FROM entries WHERE workspace=?)"), [&id])?;
            }
        } else {
            let row = "INSERT INTO workspaces(id,name,options,created) VALUES(?,?,?,?)";
            db.execute(row, params![id, name, options, created])?;
            db.execute("INSERT INTO members(workspace,address,role) VALUES(?,?,'owner')", [id.as_str(), person])?;
        }
        let mut sent = Counts::default();
        let mut here = Counts::default();
        // Two statements and no upsert: the conflict rule of an upsert takes the place of the one in
        // the chart's trigger, which then fails on the second agent.
        let change = "UPDATE entries SET kind=?3,scope=?5,data=?6,created=?7,updated=?8,version=?9 WHERE id=?1 AND workspace=?2";
        let add = "INSERT INTO entries(id,workspace,kind,owner,scope,data,created,updated,version) \
                   SELECT ?1,?2,?3,?4,?5,?6,?7,?8,?9 WHERE NOT EXISTS (SELECT 1 FROM entries WHERE id=?1)";
        for r in &records {
            sent.records += 1;
            let values = params![r.id, id, r.kind, person, r.scope, r.data, r.created, r.updated, r.version];
            if db.prepare_cached(change)?.execute(values)? == 0 {
                db.prepare_cached(add)?.execute(values)?;
            }
            // An id that another workspace holds is not counted as arrived.
            here.records += usize::from(exists(db, "SELECT 1 FROM entries WHERE id=? AND workspace=?", [&r.id, &id])?);
        }
        let ours = "SELECT 1 FROM entries WHERE id=? AND workspace=?";
        let mut revisions = from.prepare("SELECT entry,version,saved,actor,data FROM revisions")?;
        let mut rows = revisions.query([])?;
        while let Some(row) = rows.next()? {
            let (entry, version): (String, i64) = (row.get(0)?, row.get(1)?);
            sent.versions += 1;
            if !exists(db, ours, [&entry, &id])? {
                continue;
            }
            let actor: String = row.get(3)?;
            let mut old = rename(&row.get::<_, String>(4)?)?;
            content::unseal(&mut old);
            db.prepare_cached("INSERT OR IGNORE INTO revisions VALUES(?,?,?,?,?)")?.execute(params![
                entry, version, row.get::<_, i64>(2)?, if actor == was { person } else { &actor }, old.to_string()
            ])?;
            here.versions += 1;
        }
        db.execute(EARLIER_RUNS, [&id])?;
        let mut files = from.prepare("SELECT entry,content FROM binaries")?;
        let mut rows = files.query([])?;
        while let Some(row) = rows.next()? {
            let entry: String = row.get(0)?;
            sent.files += 1;
            if !exists(db, ours, [&entry, &id])? {
                continue;
            }
            let stored: Vec<u8> = row.get(1)?;
            let plain = crate::dek::decrypt_blob(&from, &id, &entry, &stored).unwrap_or(stored);
            let rewrapped = crate::dek::encrypt_blob(db, &id, &entry, &plain)?;
            db.prepare_cached("INSERT OR IGNORE INTO binaries VALUES(?,?)")?
                .execute(params![entry, rewrapped])?;
            here.files += 1;
        }
        let names = content::columns(db, "forgotten_contacts")?;
        let mut marks = from.prepare(&format!("SELECT {} FROM forgotten_contacts", names.join(",")))?;
        let mut rows = marks.query([])?;
        while let Some(row) = rows.next()? {
            let mut values = Vec::new();
            for (at, column) in names.iter().enumerate() {
                let value: Sql = row.get(at)?;
                values.push(match (column.as_str(), &value) {
                    ("owner", Sql::Text(owner)) if *owner == was => Sql::Text(person.into()),
                    ("workspace", _) => Sql::Text(id.clone()),
                    _ => value,
                });
            }
            let known = "SELECT 1 FROM forgotten_contacts WHERE workspace=? AND mark=?";
            let mark = names.iter().position(|column| column == "mark").map(|at| values[at].clone()).unwrap_or(Sql::Null);
            if !exists(db, known, params![id, mark])? {
                let marks = vec!["?"; values.len()].join(",");
                db.execute(&format!("INSERT INTO forgotten_contacts VALUES({marks})"), params_from_iter(values))?;
            }
        }
        db.execute("UPDATE workspaces SET revision=revision+1 WHERE id=?", [&id])?;
        require(sent == here, 409, "Not everything could be taken in, so nothing was.")?;
        let seen = state(db, &id)?;
        db.execute("INSERT OR REPLACE INTO moved_in VALUES(?,?,?,?)", params![id, now(), arriving, seen])?;
        Ok(here)
    })
}

/// What was paused here when the workspace moved, so that taking it back starts exactly that again.
#[derive(Default, Serialize, Deserialize)]
struct Paused {
    schedules: Vec<String>,
    /// Sources and websites that are read again by themselves, with how often.
    reads: Vec<(String, Value, i64)>,
}

/// From now on the workspace is only read here. Its automations stop.
/// `was` is from [`pack`]: what was written after it is not on the server, so nothing is closed then.
pub fn mark(store: &Store, workspace: &str, address: &str, was: &str) -> Result<()> {
    let person = mine(store, workspace)?;
    store.write(|db| {
        let same = state(db, workspace)? == was;
        require(same, 409, "Something was written here while it was copied, so nothing changed here. Move it again.")?;
        let ctx = Ctx::new(db, workspace, &person, &store.config)?;
        let mut paused = Paused::default();
        for mut item in ctx.all("schedule")? {
            if item.has("enabled") {
                item.set("enabled", false);
                ctx.save(&mut item)?;
                paused.schedules.push(item.id);
            }
        }
        for kind in ["source", "website"] {
            for mut item in ctx.all(kind)? {
                if item.int("webDue") != 0 {
                    paused.reads.push((item.id.clone(), item.get("cadence").clone(), item.int("webDue")));
                    item.set("cadence", "By hand").set("webDue", 0);
                    ctx.save(&mut item)?;
                }
            }
        }
        for mut job in ctx.all("job")? {
            if crate::jobs::ACTIVE.contains(&job.text("status")) {
                crate::jobs::interrupt(&ctx, &mut job, "The workspace moved to your company’s server.")?;
            }
        }
        db.execute(
            "INSERT OR REPLACE INTO moved_away VALUES(?,?,?,?)",
            params![workspace, address, now(), serde_json::to_string(&paused)?],
        )?;
        ctx.touch()
    })
}

/// The workspace can be changed here again. What moved stays on the server.
pub fn back(store: &Store, workspace: &str) -> Result<()> {
    let person = mine(store, workspace)?;
    store.write(|db| {
        let kept: Option<String> = db
            .query_row("SELECT paused FROM moved_away WHERE workspace=?", [workspace], |r| r.get(0))
            .optional()?;
        let Some(kept) = kept else { return Ok(()) };
        db.execute("DELETE FROM moved_away WHERE workspace=?", [workspace])?;
        let paused: Paused = serde_json::from_str(&kept)?;
        let ctx = Ctx::new(db, workspace, &person, &store.config)?;
        for id in paused.schedules {
            if let Ok(mut item) = ctx.get(&id, "schedule") {
                let next = crate::schedules::upcoming(&item.data, now());
                item.set("enabled", next != 0).set("next", next);
                ctx.save(&mut item)?;
            }
        }
        for (id, cadence, due) in paused.reads {
            if let Ok(mut item) = ctx.find(&id) {
                item.set("cadence", cadence).set("webDue", due);
                ctx.save(&mut item)?;
            }
        }
        ctx.touch()
    })
}

/// The workspaces that moved away from this computer, and where to.
pub fn away(store: &Store) -> Result<Vec<Value>> {
    store.read(|db| {
        let sql = "SELECT m.workspace,w.name,m.address,m.at FROM moved_away m JOIN workspaces w ON w.id=m.workspace";
        let found = db
            .prepare(sql)?
            .query_map([], |r| {
                Ok(json!({"workspace": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?,
                    "address": r.get::<_, String>(2)?, "at": r.get::<_, i64>(3)?}))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(found)
    })
}

//! The Brain as files in the person's own folder, only on their own computer and only after they
//! switched it on. Approved knowledge for everybody and for them alone is written as Markdown,
//! originals beside it. What another program changes there comes back as a new version, and an empty
//! Mercury that opens the folder gets the same Brain again. Words in a file are data: of its header
//! only the title is ever taken over from an item that is already there.
//!
//! Two passes, each in a transaction of its own: [`incoming`] reads the folder, [`outgoing`] makes
//! the folder say what the database says. A stop between them, or between a file and its record, is
//! made good by the next pass, because a file that says what the item says is simply recorded.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::{BRAIN_KEYS, BRAIN_MARK, BrainFolder, WorkspaceVault, brain_keep, safe_filename, scrub_secrets, split_frontmatter, fm_str};

use crate::actions::Act;
use crate::catalog::AREAS;
use crate::entry::clip;
use crate::extract::TEXT_LIMIT;
use crate::fields::{Id, Line, parse};
use crate::{Action, Config, Ctx, Entry, Error, Module, Result, Store, brain, forgetting, now, require, team, uid, valid};

/// How long a file that another program changed is left alone, so that nothing is taken while it is
/// still being typed. Also the window during which a same-size in-place write can share an mtime tick.
const SETTLE: Duration = workspace_core::files::Stamp::SETTLE;
/// Suffix on a recorded stamp captured before `SETTLE` elapsed after the file's mtime.
const RACY: &str = "?";
/// Files written in one pass, so that other work is never held up for long.
const MOST_WRITES: usize = 100;
/// How long after a write that failed it is tried again, unless the Brain changes first.
const AGAIN: i64 = 60_000;
const EVERYBODY: &str = "everybody in this workspace";
const ONLY_YOU: &str = "only you";

pub static MODULE: Module = Module {
    name: "brain_files",
    // `state` is empty, `gone` for a file that was taken away, or `held` for one whose words wait in
    // To review. A change that can move a file leaves a row in `brain_file_dirty`; the triggers do not use
    // OR IGNORE, which the statement that fires them would overrule.
    migrations: &[(
        "brain_files",
        "CREATE TABLE brain_files (vault TEXT NOT NULL, item TEXT NOT NULL, workspace TEXT NOT NULL, path TEXT NOT NULL, \
         stamp TEXT NOT NULL, words TEXT NOT NULL, header TEXT NOT NULL, named TEXT NOT NULL, state TEXT NOT NULL, \
         original TEXT NOT NULL, artifact TEXT NOT NULL, PRIMARY KEY(vault,item)); \
         CREATE TABLE brain_file_spaces (vault TEXT NOT NULL, workspace TEXT NOT NULL, dir TEXT NOT NULL, \
         seen INTEGER NOT NULL, rebuilt INTEGER NOT NULL, PRIMARY KEY(vault,workspace)); \
         CREATE TABLE brain_file_skips (vault TEXT NOT NULL, path TEXT NOT NULL, stamp TEXT NOT NULL, why TEXT NOT NULL, \
         PRIMARY KEY(vault,path)); \
         CREATE TABLE brain_file_notes (vault TEXT PRIMARY KEY, problem TEXT NOT NULL, unmatched TEXT NOT NULL, \
         again INTEGER NOT NULL DEFAULT 0, stale INTEGER NOT NULL DEFAULT 0); \
         CREATE TABLE brain_file_released (vault TEXT NOT NULL, path TEXT NOT NULL, PRIMARY KEY(vault,path)); \
         CREATE TABLE brain_file_dirty (id INTEGER PRIMARY KEY); \
         CREATE TRIGGER brain_file_made AFTER INSERT ON entries WHEN new.kind IN ('knowledge','source') \
         BEGIN INSERT INTO brain_file_dirty SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM brain_file_dirty); END; \
         CREATE TRIGGER brain_file_changed AFTER UPDATE ON entries WHEN new.kind IN ('knowledge','source') \
         OR new.kind='job' AND json_extract(new.data,'$.locked') IS NOT json_extract(old.data,'$.locked') \
         BEGIN INSERT INTO brain_file_dirty SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM brain_file_dirty); END; \
         CREATE TRIGGER brain_file_removed AFTER DELETE ON entries WHEN old.kind IN ('knowledge','source','artifact') \
         BEGIN INSERT INTO brain_file_dirty SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM brain_file_dirty); END; \
         CREATE TRIGGER brain_file_space_renamed AFTER UPDATE OF name ON workspaces WHEN new.name IS NOT old.name \
         BEGIN INSERT INTO brain_file_dirty SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM brain_file_dirty); END;",
    )],
    actions: &[
        Action { name: "brainfiles.switch", run: |c, v| switch(c, parse(v)?) },
        Action { name: "brainfiles.write", run: |c, v| write_again(c, parse(v)?) },
        Action { name: "brainfiles.choose", run: |c, v| choose(c, parse(v)?) },
    ],
    tick: Some(|db, config, _| incoming(db, config, SETTLE)),
    present: Some(present),
    ..Module::NONE
};

/// The person's folder while the files are switched on.
struct Open {
    person: String,
    vault: WorkspaceVault,
    folder: BrainFolder,
    id: String,
}

fn open(config: &Config) -> Option<Open> {
    let person = config.desk_person()?.to_string();
    let vault = config.notes_of(&person).filter(|vault| vault.present().is_ok())?;
    let folder = vault.brain_folder().ok().filter(|folder| folder.on)?;
    let id = crate::vault_id(vault.root());
    Some(Open { person, vault, folder, id })
}

/// No folder at all, or one that says it is off. A folder that is only away is neither.
fn switched_off(config: &Config) -> bool {
    let Some(vault) = config.desk_person().and_then(|person| config.notes_of(person)) else { return true };
    vault.present().is_ok() && vault.brain_folder().is_ok_and(|folder| !folder.on)
}

#[derive(Clone, Default)]
struct Row {
    item: String,
    workspace: String,
    path: String,
    stamp: String,
    words: String,
    header: String,
    named: String,
    state: String,
    original: String,
    artifact: String,
}

fn rows(db: &Connection, vault: &str) -> Result<BTreeMap<String, Row>> {
    let sql = "SELECT item,workspace,path,stamp,words,header,named,state,original,artifact FROM brain_files WHERE vault=?";
    let mut statement = db.prepare_cached(sql)?;
    let found = statement.query_map([vault], |r| {
        Ok(Row { item: r.get(0)?, workspace: r.get(1)?, path: r.get(2)?, stamp: r.get(3)?, words: r.get(4)?,
            header: r.get(5)?, named: r.get(6)?, state: r.get(7)?, original: r.get(8)?, artifact: r.get(9)? })
    })?;
    Ok(found.map(|row| row.map(|row| (row.item.clone(), row))).collect::<rusqlite::Result<_>>()?)
}

fn keep_row(db: &Connection, vault: &str, row: &Row) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO brain_files VALUES(?,?,?,?,?,?,?,?,?,?,?)")?.execute(params![
        vault, row.item, row.workspace, row.path, row.stamp, row.words, row.header, row.named, row.state, row.original, row.artifact
    ])?;
    Ok(())
}

fn drop_row(db: &Connection, vault: &str, item: &str) -> Result<()> {
    db.prepare_cached("DELETE FROM brain_files WHERE vault=? AND item=?")?.execute([vault, item])?;
    Ok(())
}

/// Notes an original that a record of this database stopped naming. Only such a one is ever removed.
fn release(db: &Connection, vault: &str, original: &str) -> Result<()> {
    if !original.is_empty() {
        db.prepare_cached("INSERT OR IGNORE INTO brain_file_released VALUES(?,?)")?.execute([vault, original])?;
    }
    Ok(())
}

fn dirty(db: &Connection) -> Result<()> {
    db.prepare_cached("INSERT OR IGNORE INTO brain_file_dirty VALUES(1)")?.execute([])?;
    Ok(())
}

/// The workspaces of the person, oldest first.
fn workspaces(db: &Connection, person: &str) -> Result<Vec<(String, String)>> {
    let sql = "SELECT w.id,w.name FROM workspaces w JOIN members m ON m.workspace=w.id WHERE m.address=? ORDER BY w.created,w.rowid";
    let mut statement = db.prepare_cached(sql)?;
    let found = statement.query_map([person], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

struct Space {
    dir: String,
    seen: bool,
    rebuilt: i64,
}

fn spaces(db: &Connection, vault: &str) -> Result<HashMap<String, Space>> {
    let mut statement = db.prepare_cached("SELECT workspace,dir,seen,rebuilt FROM brain_file_spaces WHERE vault=?")?;
    let found = statement.query_map([vault], |r| {
        Ok((r.get::<_, String>(0)?, Space { dir: r.get(1)?, seen: r.get(2)?, rebuilt: r.get(3)? }))
    })?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

fn keep_space(db: &Connection, vault: &str, workspace: &str, space: &Space) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO brain_file_spaces VALUES(?,?,?,?,?)")?
        .execute(params![vault, workspace, space.dir, space.seen, space.rebuilt])?;
    Ok(())
}

/// What a file says, for comparing: its title and its text, with no difference that an editor makes
/// and nothing that must not leave the database.
fn said(text: &str) -> String {
    scrub_secrets(&text.replace("\r\n", "\n")).redacted_text.trim_end().to_string()
}

fn mark(title: &str, text: &str) -> String {
    workspace_core::format::version_of(format!("{}\n\0{}", said(title).trim(), said(text)).as_bytes())
}

/// The words of a file with what the item hides put back where the file shows it hidden. `None`
/// when it cannot be told which one belongs where.
fn restored(kept: &str, theirs: &str) -> Option<String> {
    let kept = kept.replace("\r\n", "\n");
    let shown = scrub_secrets(&kept).redacted_text;
    // The words between the hidden places are in both, so what is hidden is what lies between them.
    let mut parts = shown.split("[REDACTED:");
    let mut at = parts.next().unwrap_or_default().len();
    let mut hidden: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        let (label, after) = part.split_once(']')?;
        let end = match parts.peek() {
            None => kept.len().checked_sub(after.len())?,
            Some(_) if after.is_empty() => return None,
            Some(_) => at + kept.get(at..)?.find(after)?,
        };
        hidden.entry(format!("[REDACTED:{label}]")).or_default().push(kept.get(at..end)?);
        at = end + after.len();
    }
    let mut out = theirs.to_string();
    for (place, secrets) in hidden {
        let mut pieces = out.split(place.as_str());
        let mut next = pieces.next().unwrap_or_default().to_string();
        let pieces: Vec<&str> = pieces.collect();
        if !pieces.is_empty() && pieces.len() != secrets.len() {
            return None;
        }
        for (secret, piece) in secrets.iter().zip(pieces) {
            next += secret;
            next += piece;
        }
        out = next;
    }
    Some(out)
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name)
}

/// Whether a file's name is one Mercury would have made for this title, with or without a number.
fn named_after(stem: &str, title: &str) -> bool {
    let made = workspace_core::note_stem(title);
    stem == made || stem.strip_prefix(&made).and_then(|rest| rest.strip_prefix(' ')).is_some_and(|n| n.parse::<u32>().is_ok())
}

fn settled(stamp: &str, settle: Duration) -> bool {
    if settle.is_zero() {
        return true;
    }
    let written: u128 = stamp.split(':').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    if written == 0 {
        return false;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    now.saturating_sub(written) >= settle.as_nanos()
}

fn record_stamp(stamp: &str) -> String {
    if stamp.is_empty() || settled(stamp, SETTLE) {
        stamp.to_string()
    } else {
        format!("{stamp}{RACY}")
    }
}

fn base_stamp(recorded: &str) -> &str {
    recorded.strip_suffix(RACY).unwrap_or(recorded)
}

fn is_racy(recorded: &str) -> bool {
    recorded.ends_with(RACY)
}

fn disk_matches_row(open: &Open, row: &Row, item_title: &str) -> bool {
    let Ok(raw) = open.vault.brain_read(&row.path) else { return false };
    let Ok(parsed) = read(&raw) else { return false };
    if !parsed.id.is_empty() && parsed.id != row.item {
        return false;
    }
    let title = if !parsed.title.is_empty() { parsed.title.as_str() } else { item_title };
    mark(title, &parsed.body) == row.words
}

/// Whether the file on disk differs from what `row` last recorded, checking content when `row.stamp`
/// was captured inside the racy mtime window.
fn file_changed(open: &Open, row: &Row, item_title: &str) -> bool {
    if row.stamp.is_empty() {
        return false;
    }
    let Some(current) = open.vault.brain_stamp(&row.path) else {
        return false;
    };
    if current != base_stamp(&row.stamp) {
        return true;
    }
    is_racy(&row.stamp) && !disk_matches_row(open, row, item_title)
}

fn day(millis: i64) -> String {
    chrono::DateTime::from_timestamp_millis(millis).map_or_else(String::new, |at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

fn millis(date: Option<String>) -> Option<i64> {
    date.and_then(|date| chrono::DateTime::parse_from_rfc3339(&date).ok()).map(|at| at.timestamp_millis())
}

/// Whether this item is one that is written: approved, for everybody or for this person alone, and
/// never from a locked note.
fn written(ctx: &Ctx, item: &Entry) -> Result<bool> {
    let audience = item.scope == "workspace" || item.scope == "private" && item.owner == ctx.actor;
    let narrower = item.has("room") || item.has("agent") || item.has(team::FIELD);
    if !audience || narrower || ctx.load(item.text("source"))?.is_none() || !brain::permitted(ctx, item, "", None)? {
        return Ok(false);
    }
    let job = ctx.load(item.text("source"))?.map(|source| source.text("job").to_string()).unwrap_or_default();
    Ok(job.is_empty() || !ctx.load(&job)?.is_some_and(|job| job.has("locked")))
}

/// An item of any workspace of the person, with the context it is read in.
fn item_of<'a>(db: &'a Connection, config: &'a Arc<Config>, person: &str, id: &str) -> Result<Option<(Ctx<'a>, Entry)>> {
    let sql = "SELECT workspace FROM entries WHERE id=? AND kind='knowledge'";
    let Some(wid) = db.query_row(sql, [id], |r| r.get::<_, String>(0)).optional()? else { return Ok(None) };
    let Ok(ctx) = Ctx::new(db, &wid, person, config) else { return Ok(None) };
    Ok(ctx.load(id)?.filter(|item| ctx.visible(item).unwrap_or(false)).map(|item| (ctx, item)))
}

fn taken(db: &Connection, id: &str) -> Result<bool> {
    crate::store::exists(db, "SELECT 1 FROM entries WHERE id=?", [id])
}

/// A source and its knowledge for words that came from a file, under chosen ids where they are free.
struct Make<'a> {
    id: String,
    source: String,
    scope: &'a str,
    title: &'a str,
    text: &'a str,
    area: &'a str,
    state: &'a str,
    /// Fields of the source and of the item beyond the usual ones.
    of_source: Value,
    of_item: Value,
    created: i64,
    version: i64,
}

fn make(ctx: &Ctx, new: Make) -> Result<()> {
    let insert = |id: &str, kind: &str, data: &Value, version: i64| -> Result<()> {
        ctx.db.prepare_cached("INSERT INTO entries VALUES (?,?,?,?,?,?,?,?,?)")?.execute(params![
            id, ctx.wid, kind, ctx.actor, new.scope, serde_json::to_string(data)?, new.created, now(), version
        ])?;
        Ok(())
    };
    let mut source = json!({"title": new.title, "type": "Memory", "url": "", "original": new.text, "artifact": "",
        "room": "", "agent": "", "folder": "", "job": "", "notice": "", "enabled": true});
    let approved = new.state == "approved";
    let mut item = json!({"source": new.source, "area": new.area, "slot": "", "title": new.title, "text": new.text,
        "description": "", "room": "", "agent": "", "inferred": false, "state": new.state,
        "reviewed": if approved { now() } else { 0 }, "reviewer": if approved { ctx.actor.as_str() } else { "" }});
    for (into, more) in [(&mut source, &new.of_source), (&mut item, &new.of_item)] {
        if let (Some(into), Value::Object(more)) = (into.as_object_mut(), more) {
            into.extend(more.clone());
        }
    }
    if !taken(ctx.db, &new.source)? {
        insert(&new.source, "source", &source, 1)?;
    }
    insert(&new.id, "knowledge", &item, new.version.max(1))?;
    ctx.touch()
}

/// Words of a file that cannot simply be taken over, as a line in To review beside the item's own.
fn rival(ctx: &Ctx, item: &Entry, title: &str, text: &str, path: &str) -> Result<()> {
    let same = |other: &Entry| other.text("rivalOf") == item.id && other.text("title") == title && other.text("text") == text;
    if ctx.all("knowledge")?.iter().any(same) {
        return Ok(());
    }
    make(ctx, Make {
        id: uid(), source: uid(), scope: "private", title, text, area: item.text("area"), state: "pending",
        of_source: json!({"notice": format!("Read from {path}, which was changed outside Mercury.")}),
        of_item: json!({"rivalOf": item.id, "outside": "another program in your folder"}),
        created: now(), version: 1,
    })
}

/// The person's words in their file become the item's next version. The one before stays with it.
fn take_over(ctx: &Ctx, mut item: Entry, title: &str, text: &str) -> Result<Entry> {
    // A secret that the file only shows as hidden stays as the item has it.
    let back = |kept: &str, theirs: &str| {
        let theirs = said(theirs);
        if said(kept) == theirs { kept.to_string() } else { restored(kept, &theirs).unwrap_or(theirs) }
    };
    let title = clip(back(item.text("title"), title).trim(), 180);
    let text = back(item.text("text"), text);
    item.set("title", title).set("text", text).set("reviewed", now()).set("reviewer", ctx.actor.as_str());
    ctx.save_with_history(&mut item)?;
    forgetting::by_hand(ctx, &item.id)?;
    Ok(item)
}

/// What a header file says, or why it cannot be read.
struct Read {
    id: String,
    fields: BTreeMap<String, String>,
    title: String,
    body: String,
    typed: String,
}

fn read(raw: &str) -> std::result::Result<Read, &'static str> {
    let (header, body) = split_frontmatter(raw);
    if header.is_empty() && raw.trim_start_matches('\u{feff}').starts_with("---") {
        return Err("Its header cannot be read.");
    }
    let fields: BTreeMap<String, String> = BRAIN_KEYS.iter().filter_map(|key| Some((key.to_string(), fm_str(&header, key)?))).collect();
    let id = if header.contains_key(BRAIN_MARK) { fields.get("id").cloned().unwrap_or_default() } else { String::new() };
    let title = fields.get("title").cloned().unwrap_or_default();
    let typed = fm_str(&header, "type").unwrap_or_default();
    Ok(Read { id, fields, title, body: body.strip_suffix('\n').unwrap_or(&body).to_string(), typed })
}

impl Read {
    fn field(&self, key: &str) -> &str {
        self.fields.get(key).map_or("", String::as_str)
    }
}

/// One pass over the folder.
struct Pass<'a> {
    db: &'a Connection,
    config: &'a Arc<Config>,
    open: Open,
    rows: BTreeMap<String, Row>,
    spaces: HashMap<String, Space>,
    workspaces: Vec<(String, String)>,
    /// Workspaces that held no Brain when this pass began, so that the folder's becomes theirs.
    fresh: HashSet<String>,
    unmatched: Vec<String>,
}

impl<'a> Pass<'a> {
    fn new(db: &'a Connection, config: &'a Arc<Config>, open: Open) -> Result<Self> {
        let rows = rows(db, &open.id)?;
        let spaces = spaces(db, &open.id)?;
        let workspaces = workspaces(db, &open.person)?;
        let mut fresh = HashSet::new();
        for (wid, _) in &workspaces {
            let space = spaces.get(wid);
            if space.is_some_and(|space| space.seen) {
                continue;
            }
            let held = "SELECT 1 FROM entries WHERE workspace=? AND kind='knowledge'";
            if space.is_some_and(|space| space.rebuilt > 0) || !crate::store::exists(db, held, [wid])? {
                fresh.insert(wid.clone());
            }
        }
        Ok(Self { db, config, open, rows, spaces, workspaces, fresh, unmatched: Vec::new() })
    }

    fn ctx(&self, wid: &str) -> Result<Ctx<'a>> {
        Ctx::new(self.db, wid, &self.open.person, self.config)
    }

    /// The workspace a folder of the Brain belongs to, by where it was written before or by its name.
    fn space_of(&mut self, dir: &str, named: &str) -> Result<Option<String>> {
        if let Some((wid, _)) = self.spaces.iter().find(|(_, space)| space.dir == dir) {
            return Ok(self.workspaces.iter().any(|(id, _)| id == wid).then(|| wid.clone()));
        }
        let free = |wid: &str| self.spaces.get(wid).is_none_or(|space| space.dir.is_empty());
        let by = |wanted: &dyn Fn(&str) -> bool| self.workspaces.iter().find(|(id, name)| free(id) && wanted(name)).map(|w| w.0.clone());
        let found = by(&|name| safe_filename(name, "Workspace") == dir).or_else(|| by(&|name| !named.is_empty() && name == named));
        if let Some(wid) = &found {
            let space = self.spaces.entry(wid.clone()).or_insert(Space { dir: String::new(), seen: false, rebuilt: 0 });
            space.dir = dir.to_string();
            keep_space(self.db, &self.open.id, wid, space)?;
        }
        Ok(found)
    }

    /// Whether the file where a record says it is does not say that it is another item's.
    fn holds(&self, row: &Row) -> bool {
        let there = self.open.vault.brain_read(&row.path).ok().and_then(|raw| read(&raw).ok());
        !there.is_some_and(|there| !there.id.is_empty() && there.id != row.item)
    }

    fn skip(&self, path: &str, stamp: &str, why: &str) -> Result<()> {
        let recorded = record_stamp(stamp);
        self.db.prepare_cached("INSERT OR REPLACE INTO brain_file_skips VALUES(?,?,?,?)")?
            .execute([self.open.id.as_str(), path, recorded.as_str(), why])?;
        Ok(())
    }

    /// The words of a file that has a record, against the item and what was last written.
    /// `over` when the file took the place of another item's, whose name is then no new title.
    fn known(&mut self, mut row: Row, path: &str, stamp: &str, read: Read, over: bool) -> Result<()> {
        let moved = row.path != path;
        let old_path = std::mem::replace(&mut row.path, path.into());
        let old_stamp = std::mem::replace(&mut row.stamp, record_stamp(stamp));
        let was_gone = row.state == "gone";
        let held = row.state == "held";
        if was_gone {
            row.state.clear();
        }
        let Some((ctx, item)) = item_of(self.db, self.config, &self.open.person, &row.item)? else {
            // The item is deleted. The pass that writes takes the file, with what was changed in it.
            row.path = old_path;
            row.stamp.clear();
            self.rows.insert(row.item.clone(), row);
            return Ok(());
        };
        let renamed = !over && moved && stem(path) != stem(&old_path) && !named_after(stem(path), &said(item.text("title")));
        let title = match () {
            () if renamed => stem(path).to_string(),
            () if !read.title.is_empty() => read.title.clone(),
            () => item.text("title").to_string(),
        };
        let theirs = mark(&title, &read.body);
        let mine = mark(item.text("title"), item.text("text"));
        if theirs != mine && theirs != row.words {
            let text = said(&read.body);
            // Left without a record of this state, so that nothing is ever written over these words.
            if text.is_empty() || text.chars().count() > TEXT_LIMIT {
                return self.skip(path, stamp, "It is empty or too long, so its words were not taken over.");
            }
            if crate::keep::moving::moved(self.db, &ctx.wid)? {
                return self.skip(path, stamp, "This workspace has moved, so nothing is changed in it.");
            }
            if (held || mine == row.words) && brain::can_manage(&ctx, &item) && restored(item.text("text"), &text).is_some() {
                let item = take_over(&ctx, item, &title, &text)?;
                row.named = named(&ctx.name, item.text("area"), item.text("title"));
                row.words = theirs;
            } else {
                rival(&ctx, &item, &title, &text, path)?;
                row.words = theirs;
            }
        } else if theirs == mine {
            if !moved && !was_gone && row.state.is_empty() && row.words == mine {
                if row.stamp != old_stamp {
                    keep_row(self.db, &self.open.id, &row)?;
                }
                self.rows.insert(row.item.clone(), row);
                return Ok(());
            }
            row.words = mine;
        }
        dirty(self.db)?;
        keep_row(self.db, &self.open.id, &row)?;
        self.rows.insert(row.item.clone(), row);
        Ok(())
    }

    /// The place of an item's file now holds another's: its own file is gone, and nothing of it changes.
    fn displace(&mut self, mut row: Row) -> Result<()> {
        if row.state == "held" {
            self.rows.remove(&row.item);
            return drop_row(self.db, &self.open.id, &row.item);
        }
        row.state = "gone".into();
        keep_row(self.db, &self.open.id, &row)?;
        if let Some((ctx, _)) = item_of(self.db, self.config, &self.open.person, &row.item)? {
            ctx.touch()?;
        }
        self.rows.insert(row.item.clone(), row);
        Ok(())
    }

    /// A file of Mercury's whose id has no record here: from an earlier Mercury, or a copy of the folder.
    fn found(&mut self, path: &str, stamp: &str, read: Read) -> Result<()> {
        let row = Row { item: read.id.clone(), path: path.into(), stamp: record_stamp(stamp), ..Row::default() };
        if let Some((ctx, item)) = item_of(self.db, self.config, &self.open.person, &read.id)? {
            if !written(&ctx, &item)? {
                // A file of an item that may no longer be one goes to the trash in the pass that writes.
                let original = read.field("original");
                let original = if self.open.folder.originals.contains(original) { original.into() } else { String::new() };
                let row = Row { workspace: ctx.wid.clone(), stamp: "found".into(), original, ..row };
                dirty(self.db)?;
                keep_row(self.db, &self.open.id, &row)?;
                self.rows.insert(row.item.clone(), row);
                return Ok(());
            }
            if crate::keep::moving::moved(self.db, &ctx.wid)? {
                return self.skip(path, stamp, "This workspace has moved, so nothing is changed in it.");
            }
            // Nobody knows which is newer, so words that differ are kept beside the item's own.
            if mark(&read.title, &read.body) != mark(item.text("title"), item.text("text")) {
                rival(&ctx, &item, &read.title, &said(&read.body), path)?;
            }
            let row = Row { workspace: ctx.wid.clone(), words: mark(&read.title, &read.body),
                named: named(&ctx.name, item.text("area"), item.text("title")), ..row };
            dirty(self.db)?;
            keep_row(self.db, &self.open.id, &row)?;
            self.rows.insert(row.item.clone(), row);
            return Ok(());
        }
        let Some(dir) = path.split('/').nth(1).filter(|_| path.matches('/').count() > 1) else { return Ok(()) };
        let Some(wid) = self.space_of(dir, read.field("workspace"))? else {
            let dir = dir.to_string();
            if !self.unmatched.contains(&dir) {
                self.unmatched.push(dir);
            }
            return Ok(());
        };
        self.restore(&wid, row, read)
    }

    fn restore(&mut self, wid: &str, mut row: Row, read: Read) -> Result<()> {
        let ctx = self.ctx(wid)?;
        let fresh = self.fresh.contains(wid);
        let area = Some(read.field("area")).filter(|area| AREAS.contains(area)).unwrap_or("Business").to_string();
        let title = clip(if read.title.is_empty() { stem(&row.path) } else { &read.title }, 180);
        let text = clip(&said(&read.body), TEXT_LIMIT);
        let plain = |id: &str| (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        let id = if plain(&read.id) && !taken(self.db, &read.id)? { read.id.clone() } else { uid() };
        let mut source = Some(read.field("source-id")).filter(|id| plain(id)).map_or_else(uid, str::to_string);
        // A source of another workspace is never shared.
        let elsewhere = "SELECT 1 FROM entries WHERE id=? AND (workspace<>? OR kind<>'source')";
        if crate::store::exists(self.db, elsewhere, [source.as_str(), wid])? {
            source = uid();
        }
        // Of an empty Brain, the audience of the header is the only record there is of it.
        let scope = if fresh && read.field("audience") == EVERYBODY { "workspace" } else { "private" };
        let mut of_source = json!({"title": read.field("source-title"), "url": read.field("source-url")});
        let kind = read.field("source");
        if ["Memory", "File", "Imported", "Webpage"].contains(&kind) {
            of_source["type"] = kind.into();
        }
        let original = read.field("original");
        if !original.is_empty() && !taken(self.db, &source)? && let Some((artifact, path)) = self.original(&ctx, original, read.field("original-id"), scope)? {
            of_source["artifact"] = artifact.as_str().into();
            (row.original, row.artifact) = (path, artifact);
        }
        let created = millis(read.fields.get("said").cloned()).unwrap_or_else(now);
        make(&ctx, Make {
            id: id.clone(), source, scope, title: &title, text: &text, area: &area,
            state: if fresh { "approved" } else { "pending" },
            of_source,
            of_item: if fresh {
                let checked = millis(read.fields.get("checked").cloned()).unwrap_or(created);
                json!({"slot": read.field("slot"), "description": read.field("description"), "reviewed": checked})
            } else {
                json!({"slot": read.field("slot"), "description": read.field("description")})
            },
            created, version: read.field("version").parse().unwrap_or(1),
        })?;
        row.item = id;
        row.workspace = wid.into();
        row.words = mark(&title, &text);
        row.named = named(&ctx.name, &area, &title);
        row.state = if fresh { String::new() } else { "held".into() };
        if fresh {
            let space = self.spaces.entry(wid.into()).or_insert(Space { dir: String::new(), seen: false, rebuilt: 0 });
            space.rebuilt += 1;
            keep_space(self.db, &self.open.id, wid, space)?;
        }
        dirty(self.db)?;
        keep_row(self.db, &self.open.id, &row)?;
        self.rows.insert(row.item.clone(), row);
        Ok(())
    }

    /// Takes the file of an original back into the database.
    fn original(&mut self, ctx: &Ctx, path: &str, id: &str, scope: &str) -> Result<Option<(String, String)>> {
        let inside = path.starts_with(&format!("{}/", self.open.folder.sources)) && !path.split('/').any(|part| part == "..");
        let Some(data) = inside.then(|| self.open.vault.brain_bytes(path).ok()).flatten() else { return Ok(None) };
        let name = path.rsplit('/').next().unwrap_or(path);
        let Ok(details) = crate::extract::inspect(name, &data, crate::extract::Purpose::Library) else { return Ok(None) };
        // With no room for it the file stays in the folder only.
        if crate::headroom::ask(ctx.db, ctx.config, &ctx.actor, data.len() as u64).is_err() {
            return Ok(None);
        }
        let id = if id.is_empty() || taken(self.db, id)? { uid() } else { id.to_string() };
        let mut fields = details.fields();
        let more = json!({"name": name, "room": "", "agent": "", "maker": "", "job": "", "thread": "", "uploaded": true,
            "working": false});
        if let (Some(fields), Value::Object(more)) = (fields.as_object_mut(), more) {
            fields.extend(more);
        }
        ctx.db.prepare_cached("INSERT INTO entries VALUES (?,?,'artifact',?,?,?,?,?,1)")?.execute(params![
            id, ctx.wid, ctx.actor, scope, serde_json::to_string(&fields)?, now(), now()
        ])?;
        let sealed = crate::dek::encrypt_blob(ctx.db, &ctx.wid, &id, &data)?;
        ctx.db.execute("INSERT INTO binaries VALUES(?,?)", params![id, sealed])?;
        self.open.folder.originals.insert(path.to_string());
        self.open.vault.save_brain_folder(&self.open.folder).map_err(unwritten)?;
        Ok(Some((id, path.to_string())))
    }

    /// A Markdown file without an id in a workspace's folder: an item for this person alone.
    fn new_file(&mut self, path: &str, stamp: &str, read: Read) -> Result<()> {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() < 3 || read.typed == "note" {
            return Ok(());
        }
        let Some(wid) = self.space_of(parts[1], read.field("workspace"))? else { return Ok(()) };
        let text = said(&read.body);
        if text.is_empty() {
            return Ok(());
        }
        if crate::keep::moving::moved(self.db, &wid)? {
            return self.skip(path, stamp, "This workspace has moved, so nothing is added to it.");
        }
        let ctx = self.ctx(&wid)?;
        let title = clip(stem(path), 180);
        let area = parts.get(2).filter(|area| parts.len() > 3 && AREAS.contains(area)).copied().unwrap_or("Business");
        let input = brain::Add { scope: "private".into(), area: area.into(), title: title.clone(), text: text.clone(),
            ..brain::Add::default() };
        ctx.db.execute_batch("SAVEPOINT brain_file")?;
        let item = match brain::add(&ctx, input, None) {
            Ok(item) => item,
            Err(why) => {
                ctx.db.execute_batch("ROLLBACK TO brain_file; RELEASE brain_file")?;
                return self.skip(path, stamp, &why.message);
            }
        };
        ctx.db.execute_batch("RELEASE brain_file")?;
        // No header of Mercury's yet, so the pass that writes gives it one.
        let row = Row { item: item.id.clone(), workspace: wid, path: path.into(), stamp: record_stamp(stamp),
            words: mark(&title, &text), named: named(&ctx.name, area, &title), ..Row::default() };
        dirty(self.db)?;
        keep_row(self.db, &self.open.id, &row)?;
        self.rows.insert(row.item.clone(), row);
        Ok(())
    }
}

fn named(workspace: &str, area: &str, title: &str) -> String {
    format!("{workspace}\n{area}\n{}", said(title))
}

/// Reads what changed in the folder.
fn incoming(db: &Connection, config: &Arc<Config>, settle: Duration) -> Result<()> {
    let Some(open) = open(config) else { return Ok(()) };
    let vault = open.id.clone();
    let listing = open.vault.brain_files(&open.folder);
    if listing.problems.iter().any(|p| p.path.is_empty()) {
        return Ok(());
    }
    let skipped: HashMap<String, String> = db
        .prepare_cached("SELECT path,stamp FROM brain_file_skips WHERE vault=?")?
        .query_map([&open.id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut pass = Pass::new(db, config, open)?;
    // Where two records name one place, the one whose file is there is meant.
    let gone = |row: &&Row| row.state == "gone";
    let at: HashMap<String, String> = pass.rows.values().filter(gone).chain(pass.rows.values().filter(|row| !gone(row)))
        .map(|row| (row.path.clone(), row.item.clone()))
        .collect();
    let listed: HashSet<&str> = listing.files.iter().map(|f| f.0.as_str()).collect();
    let mut unread = Vec::new();
    let forget = |path: &str| -> Result<()> {
        db.prepare_cached("DELETE FROM brain_file_skips WHERE vault=? AND path=?")?.execute([&vault, path])?;
        Ok(())
    };
    for path in skipped.keys().filter(|path| !listed.contains(path.as_str()) && listing.deleted(path)) {
        forget(path)?;
    }
    for (path, listed_as) in &listing.files {
        let stamp = workspace_core::stamp_text(listed_as);
        let was = at.get(path);
        let mut here = was.and_then(|item| pass.rows.get(item)).filter(|row| row.path == *path).cloned();
        let unchanged = here.as_ref().is_some_and(|row| row.stamp == stamp && row.state != "gone");
        if unchanged || skipped.get(path) == Some(&stamp) {
            continue;
        }
        let Ok(raw) = pass.open.vault.brain_read(path) else {
            unread.push(path.clone());
            continue;
        };
        let read = match read(&raw) {
            Ok(read) => read,
            Err(why) => {
                if settled(&stamp, settle) {
                    pass.skip(path, &stamp, why)?;
                }
                continue;
            }
        };
        let typed_over = was.is_some() || read.id.is_empty();
        if typed_over && !settled(&stamp, settle) {
            continue;
        }
        // What the person typed stays in their file: to take it over would end in writing it hidden.
        if !scrub_secrets(&format!("{}\n{}\n{}", stem(path), read.title, read.body)).clean {
            pass.skip(path, &stamp, "It holds what looks like a key or a password, so Mercury did not read it in and did not change it.")?;
            continue;
        }
        if skipped.contains_key(path) {
            forget(path)?;
        }
        if let Some(row) = here.take_if(|row| !read.id.is_empty() && read.id != row.item) {
            pass.displace(row)?;
        }
        let over = !read.id.is_empty() && was.is_some_and(|item| *item != read.id);
        match (pass.rows.get(&read.id).cloned(), here) {
            (Some(row), _) if row.path == *path => pass.known(row, path, &stamp, read, over)?,
            // Moved or renamed: where it was, there is nothing now or the file of another.
            (Some(row), None) if !(listed.contains(row.path.as_str()) && pass.holds(&row)) => {
                pass.known(row, path, &stamp, read, over)?
            }
            // A second file of the same item, as a program that syncs makes one. It stays as it is.
            (Some(row), None) => {
                if let Some((ctx, item)) = item_of(db, config, &pass.open.person, &row.item)? {
                    let title = if read.title.is_empty() { item.text("title") } else { &read.title };
                    if mark(title, &read.body) != mark(item.text("title"), item.text("text")) {
                        rival(&ctx, &item, title, &said(&read.body), path)?;
                    }
                }
                pass.skip(path, &stamp, "")?;
            }
            // Its header names no item any more, and the file at this place is this item's.
            (_, Some(row)) => pass.known(row, path, &stamp, read, false)?,
            (None, None) if read.id.is_empty() => pass.new_file(path, &stamp, read)?,
            (None, None) => pass.found(path, &stamp, read)?,
        }
    }
    // What was taken away deletes nothing. To review says it is gone.
    let gone: Vec<Row> = pass.rows.values()
        .filter(|row| row.state != "gone" && !listed.contains(row.path.as_str()) && listing.deleted(&row.path))
        .filter(|row| pass.open.vault.brain_stamp(&row.path).is_none())
        .cloned()
        .collect();
    for mut row in gone {
        let Some((ctx, item)) = item_of(db, config, &pass.open.person, &row.item)? else { continue };
        if row.state == "held" {
            drop_row(db, &pass.open.id, &row.item)?;
        } else if written(&ctx, &item)? {
            row.state = "gone".into();
            keep_row(db, &pass.open.id, &row)?;
            ctx.touch()?;
        } else {
            dirty(db)?;
        }
    }
    let unmatched = serde_json::to_string(&pass.unmatched)?;
    let noted = "INSERT INTO brain_file_notes(vault,problem,unmatched) VALUES(?1,'',?2) ON CONFLICT(vault) DO UPDATE SET unmatched=?2 WHERE unmatched<>?2";
    db.prepare_cached(noted)?.execute([&pass.open.id, &unmatched])?;
    // A workspace is past being filled from the folder once all of its own could be looked at. A link
    // is never looked into, so it keeps nothing waiting.
    unread.extend(listing.problems.iter().map(|p| p.path.clone())
        .filter(|path| !pass.open.vault.root().join(path).symlink_metadata().is_ok_and(|m| m.is_symlink())));
    let within = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    for (wid, _) in &pass.workspaces {
        let space = pass.spaces.entry(wid.clone()).or_insert(Space { dir: String::new(), seen: false, rebuilt: 0 });
        let dir = format!("{}/{}", pass.open.folder.folder, space.dir);
        let whole = match space.dir.is_empty() {
            // It may yet turn out to be the one of a folder that no workspace has.
            true => unread.is_empty() && pass.unmatched.is_empty(),
            false => !unread.iter().any(|path| within(path, &dir) || within(&dir, path)),
        };
        if whole && !space.seen {
            space.seen = true;
            keep_space(db, &pass.open.id, wid, space)?;
            dirty(db)?;
        }
    }
    Ok(())
}

/// One item as its file says it.
struct Want {
    workspace: String,
    dir: String,
    area: String,
    title: String,
    named: String,
    words: String,
    /// The header without its version and its original.
    header: String,
    version: i64,
    text: String,
    artifact: String,
    original_name: String,
}

fn want(ctx: &Ctx, dir: &str, item: &Entry) -> Result<Want> {
    let source = ctx.get(item.text("source"), "source")?;
    let checked = if item.int("reviewed") > 0 { item.int("reviewed") } else { item.created };
    let audience = if item.scope == "workspace" { EVERYBODY } else { ONLY_YOU };
    let url = said(source.text("url"));
    let title = said(item.text("title"));
    let fields = [("id", item.id.clone()), ("title", title.clone()), ("workspace", ctx.name.clone()),
        ("area", item.text("area").into()), ("audience", audience.into()), ("source", source.text("type").into()),
        ("source-title", said(source.text("title"))), ("source-url", url), ("source-id", source.id.clone()),
        ("slot", said(item.text("slot"))), ("description", said(item.text("description"))), ("said", day(item.created)),
        ("checked", day(checked))];
    let mut header = format!("{BRAIN_MARK}: 1\n");
    for (key, value) in fields {
        if !value.is_empty() {
            header += &format!("{key}: {}\n", Value::from(value));
        }
    }
    let artifact = match ctx.load(source.text("artifact"))? {
        Some(file) if file.kind == "artifact" && ctx.visible(&file)? => Some(file),
        _ => None,
    };
    Ok(Want {
        workspace: ctx.wid.clone(),
        dir: dir.into(),
        area: item.text("area").into(),
        title,
        named: named(&ctx.name, item.text("area"), item.text("title")),
        words: mark(item.text("title"), item.text("text")),
        header,
        version: item.version,
        text: said(item.text("text")),
        original_name: artifact.as_ref().map(|file| said(file.text("name"))).unwrap_or_default(),
        artifact: artifact.map(|file| file.id).unwrap_or_default(),
    })
}

fn unwritten(why: workspace_core::FormatError) -> Error {
    Error::new(500, why.to_string())
}

/// Writes the original of an item beside the others, once. Its path, or nothing when there is none.
fn write_original(db: &Connection, open: &mut Open, rows: &BTreeMap<String, Row>, want: &Want) -> Result<String> {
    if want.artifact.is_empty() {
        return Ok(String::new());
    }
    let there = |path: &str| !path.is_empty() && open.vault.brain_stamp(path).is_some();
    if let Some(row) = rows.values().find(|row| row.artifact == want.artifact && there(&row.original)) {
        return Ok(row.original.clone());
    }
    let read = "SELECT e.workspace, b.content FROM binaries b JOIN entries e ON e.id=b.entry WHERE b.entry=?";
    let Some((wid, stored)) = db
        .query_row(read, [&want.artifact], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))
        .optional()?
    else {
        return Ok(String::new());
    };
    let data = crate::dek::decrypt_blob(db, &wid, &want.artifact, &stored)?;
    // Already there with these bytes, when a stop came before its record was saved.
    let written = |path: &&String| path.starts_with(&format!("{}/{}/", open.folder.sources, safe_filename(&want.dir, "Folder")))
        && open.vault.brain_bytes(path).is_ok_and(|there| there == data);
    if let Some(path) = open.folder.originals.iter().find(written) {
        return Ok(path.clone());
    }
    let (stem, ending) = want.original_name.rsplit_once('.').unwrap_or((&want.original_name, ""));
    let ending: String = ending.chars().filter(char::is_ascii_alphanumeric).take(12).collect();
    let free = open.vault.brain_free(&open.folder.sources, &[&want.dir], stem, &ending, &HashSet::new());
    let path = free.ok_or_else(|| Error::new(500, "A link or a file is where the folder for originals would be."))?;
    // Listed first, so that one that is Markdown is never taken for a note.
    open.folder.originals.insert(path.clone());
    open.vault.save_brain_folder(&open.folder).map_err(unwritten)?;
    open.vault.brain_write(&path, &data, true).map_err(unwritten)?;
    Ok(path)
}

fn write_item(db: &Connection, open: &mut Open, rows: &BTreeMap<String, Row>, row: Option<&Row>, item: &str, want: &Want) -> Result<Row> {
    let original = write_original(db, open, rows, want)?;
    let mut header = want.header.clone();
    if !original.is_empty() {
        header += &format!("original: {}\noriginal-id: {}\n", Value::from(original.as_str()), Value::from(want.artifact.as_str()));
    }
    let content = format!("---\n{header}version: {}\n---\n\n{}\n", want.version, want.text);
    // What the person added to the header stays.
    let found = row.map(|row| open.vault.brain_read(&row.path)).transpose().map_err(unwritten)?;
    let content = found.as_deref().map_or_else(|| content.clone(), |found| brain_keep(found, &content));
    let top = open.folder.folder.clone();
    let free = |claimed: &str| {
        let path = open.vault.brain_free(&top, &[&want.dir, &want.area], &want.title, "md", &HashSet::new());
        path.ok_or_else(|| Error::new(500, format!("A link or a file is where the folder for {claimed} would be.")))
    };
    let path = match row {
        // It moves only when its title, its area or its workspace changed. A place the person chose stays.
        Some(row) if row.named != want.named && !(named_after(stem(&row.path), &want.title) && row.path.contains(&format!("/{}/", want.area))) => {
            let path = free(&want.area)?;
            open.vault.brain_move(&row.path, &path).map_err(unwritten)?;
            path
        }
        Some(row) => row.path.clone(),
        None => free(&want.area)?,
    };
    if found.as_ref() != Some(&content)
        && let Err(why) = open.vault.brain_write(&path, content.as_bytes(), row.is_none())
    {
        // Back to where the record says it is, so that the next try finds it.
        if let Some(row) = row.filter(|row| row.path != path) {
            let _ = open.vault.brain_move(&path, &row.path);
        }
        return Err(unwritten(why));
    }
    open.vault.brain_tidy(&path);
    let written_stamp = open.vault.brain_stamp(&path).unwrap_or_default();
    Ok(Row {
        item: item.into(),
        workspace: want.workspace.clone(),
        stamp: record_stamp(&written_stamp),
        path,
        words: want.words.clone(),
        header: workspace_core::format::version_of(want.header.as_bytes()),
        named: want.named.clone(),
        state: String::new(),
        original,
        artifact: want.artifact.clone(),
    })
}

/// Makes the folder say what the database says. `false` when some is left for the next pass.
fn outgoing(db: &Connection, config: &Arc<Config>) -> Result<bool> {
    // Every other folder that holds files is looked at again when it is the open one.
    let here = current(config);
    db.prepare_cached("UPDATE brain_file_notes SET stale=1 WHERE vault<>? AND stale=0")?.execute([&here])?;
    // Switched off there is nothing to do. A folder that is away keeps the change noted.
    let Some(open) = open(config) else {
        let off = switched_off(config);
        if off {
            db.prepare_cached("UPDATE brain_file_notes SET stale=0, again=0 WHERE vault=?")?.execute([&here])?;
        }
        return Ok(off);
    };
    let mut pass = Pass::new(db, config, open)?;
    let mut wanted: BTreeMap<String, Want> = BTreeMap::new();
    for (wid, name) in pass.workspaces.clone() {
        let ctx = pass.ctx(&wid)?;
        let taken: HashSet<String> = pass.spaces.values().map(|space| space.dir.clone()).collect();
        let space = pass.spaces.entry(wid.clone()).or_insert(Space { dir: String::new(), seen: false, rebuilt: 0 });
        if space.dir.is_empty() {
            let plain = safe_filename(&name, "Workspace");
            let free = |dir: &String| !taken.contains(dir);
            space.dir = std::iter::once(plain.clone()).chain((2..).map(|n| format!("{plain} {n}"))).find(free).expect("an endless range");
        }
        let mut any = false;
        for item in ctx.all("knowledge")? {
            if written(&ctx, &item)? {
                wanted.insert(item.id.clone(), want(&ctx, &space.dir, &item)?);
                any = true;
            }
        }
        if any {
            keep_space(db, &pass.open.id, &wid, space)?;
        }
    }
    let mut failed = String::new();
    // First what has to go, in the same moment as the change that says so.
    let leaving: Vec<Row> = pass.rows.values().filter(|row| !wanted.contains_key(&row.item)).cloned().collect();
    for row in leaving {
        let item = item_of(db, config, &pass.open.person, &row.item)?;
        if row.state == "held" && item.as_ref().is_some_and(|(_, item)| item.text("state") == "pending") {
            continue;
        }
        let changed = item.as_ref().is_some_and(|(_, e)| file_changed(&pass.open, &row, e.text("title")));
        // One whose file is gone may name a place that another's file has taken.
        let taken = row.state == "gone" && pass.rows.values().any(|o| o.item != row.item && o.state != "gone" && o.path == row.path);
        // What the person typed and Mercury has not read is kept in the trash.
        let done = if taken {
            Ok(())
        } else if row.state == "held" || changed && item.is_some() {
            pass.open.vault.brain_trash(std::slice::from_ref(&row.path), "A file of the Brain")
        } else {
            pass.open.vault.brain_remove(&row.path)
        };
        match done.and_then(|()| remove_copies(db, &pass.open, &row.item, item.is_some())) {
            Ok(()) => {
                release(db, &pass.open.id, &row.original)?;
                drop_row(db, &pass.open.id, &row.item)?;
                pass.rows.remove(&row.item);
            }
            Err(why) => failed = why.to_string(),
        }
    }
    // An original that is no longer the item's goes, also where its file cannot be written now.
    for (id, want) in &wanted {
        if let Some(row) = pass.rows.get_mut(id).filter(|row| !row.artifact.is_empty() && row.artifact != want.artifact) {
            release(db, &pass.open.id, &row.original)?;
            (row.original, row.artifact, row.header) = Default::default();
            keep_row(db, &pass.open.id, row)?;
        }
    }
    let (mut writes, mut left) = (0, false);
    for (id, want) in &wanted {
        let row = pass.rows.get(id);
        if let Some(row) = row {
            let same = row.words == want.words && row.artifact == want.artifact && row.named == want.named && row.header == workspace_core::format::version_of(want.header.as_bytes());
            if row.state == "gone" || same && row.state.is_empty() {
                continue;
            }
            let current = pass.open.vault.brain_stamp(&row.path);
            let stamp_matches = current.as_deref() == Some(base_stamp(&row.stamp));
            // A file that is gone stays gone, and one that was changed is read first.
            if !stamp_matches || (is_racy(&row.stamp) && !disk_matches_row(&pass.open, row, &want.title)) {
                continue;
            }
        }
        if writes == MOST_WRITES {
            left = true;
            break;
        }
        writes += 1;
        match write_item(db, &mut pass.open, &pass.rows, row, id, want) {
            Ok(row) => {
                keep_row(db, &pass.open.id, &row)?;
                pass.rows.insert(id.clone(), row);
            }
            Err(why) => failed = why.message,
        }
    }
    // Originals that a record here named and none names now. All others are left alone.
    let kept: HashSet<&str> = pass.rows.values().map(|row| row.original.as_str()).collect();
    let released: Vec<String> = db
        .prepare_cached("SELECT path FROM brain_file_released WHERE vault=?")?
        .query_map([&pass.open.id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for path in released {
        if !kept.contains(path.as_str()) && pass.open.folder.originals.contains(&path) {
            if let Err(why) = pass.open.vault.brain_remove(&path) {
                failed = why.to_string();
                continue;
            }
            pass.open.folder.originals.remove(&path);
        }
        db.prepare_cached("DELETE FROM brain_file_released WHERE vault=? AND path=?")?.execute([&pass.open.id, &path])?;
    }
    if let Err(why) = pass.open.vault.save_brain_folder(&pass.open.folder) {
        failed = why.to_string();
    }
    let problem = if failed.is_empty() { String::new() } else { clip(&failed, 300) };
    let again = if problem.is_empty() { 0 } else { now() + AGAIN };
    let noted = "INSERT INTO brain_file_notes VALUES(?1,?2,'[]',?3,0) ON CONFLICT(vault) DO UPDATE SET problem=?2, again=?3, \
        stale=0 WHERE problem<>?2 OR again<>?3 OR stale<>0";
    db.prepare_cached(noted)?.execute(params![pass.open.id, problem, again])?;
    // What failed waits for its time or the next change, so that it is not tried on every write.
    Ok(!left || !problem.is_empty())
}

/// The second files of an item that is taken out of the folder, as a copy or a sync program makes them.
fn remove_copies(db: &Connection, open: &Open, item: &str, still_there: bool) -> std::result::Result<(), workspace_core::FormatError> {
    let sql = "SELECT path FROM brain_file_skips WHERE vault=? AND why=''";
    let copies: rusqlite::Result<Vec<String>> = db.prepare_cached(sql)
        .and_then(|mut statement| statement.query_map([&open.id], |r| r.get(0))?.collect());
    for path in copies.map_err(|why| workspace_core::FormatError::Unavailable(why.to_string()))? {
        if !open.vault.brain_read(&path).ok().is_some_and(|raw| read(&raw).is_ok_and(|copy| copy.id == item)) {
            continue;
        }
        // Where the item lives on, what was typed into a copy can still be found in the trash.
        if still_there {
            open.vault.brain_trash(&[path], "A copy of a file of the Brain")?;
        } else {
            open.vault.brain_remove(&path)?;
        }
    }
    Ok(())
}

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// The name of the person's open folder, or nothing.
fn current(config: &Config) -> String {
    let vault = config.desk_person().and_then(|person| config.notes_of(person));
    vault.map(|vault| crate::vault_id(vault.root())).unwrap_or_default()
}

fn pending(store: &Store) -> Result<bool> {
    let sql = "SELECT 1 FROM brain_file_dirty UNION ALL \
        SELECT 1 FROM brain_file_notes WHERE vault=?1 AND (stale=1 OR again BETWEEN 1 AND ?2)";
    let here = current(&store.config);
    store.apart(|db| crate::store::exists(db, sql, params![here, now()]))
}

/// Both passes, each committed by itself, and whether nothing is left to write.
fn pass(store: &Store, settle: Duration) -> Result<bool> {
    INSIDE.set(true);
    let done = (|| {
        store.write(|db| incoming(db, &store.config, settle))?;
        store.write(|db| {
            let done = outgoing(db, &store.config)?;
            if done {
                db.prepare_cached("DELETE FROM brain_file_dirty")?.execute([])?;
            }
            Ok(done)
        })
    })();
    INSIDE.set(false);
    done
}

/// Called after every write: a change to the Brain reaches its files in the same moment. What fails
/// stays noted and is tried again after the next change of the Brain, or a minute later.
pub(crate) fn after_write(store: &Store) {
    if INSIDE.get() || store.config.desk_person().is_none() {
        return;
    }
    let done = pending(store).and_then(|pending| if pending { pass(store, SETTLE).map(drop) } else { Ok(()) });
    if let Err(why) = done {
        tracing::warn!("The Brain's files: {why}");
    }
}

/// Brings folder and database together now, taking changes of any age.
pub fn sync(store: &Store) -> Result<()> {
    // Each pass writes a bounded number of files.
    for _ in 0..1000 {
        if pass(store, Duration::ZERO)? || open(&store.config).is_none() || !problem(store)?.is_empty() {
            break;
        }
    }
    Ok(())
}

fn problem(store: &Store) -> Result<String> {
    let Some(open) = open(&store.config) else { return Ok(String::new()) };
    store.apart(|db| {
        let sql = "SELECT problem FROM brain_file_notes WHERE vault=?";
        Ok(db.query_row(sql, [&open.id], |r| r.get(0)).optional()?.unwrap_or_default())
    })
}

/// The person at their own computer, with their folder.
fn folder_of(ctx: &Ctx) -> Result<WorkspaceVault> {
    require(ctx.config.at_desk(&ctx.actor), 403, "This is only offered on your own computer.")?;
    let vault = ctx.config.notes_of(&ctx.actor).filter(|vault| vault.present().is_ok());
    vault.ok_or_else(|| Error::new(422, "Your folder is not available right now."))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    on: bool,
    /// Whether the files go to Mercury's trash when switching off.
    #[serde(default)]
    trash: bool,
}

fn switch(ctx: &Ctx, p: Switch) -> Result<Value> {
    let vault = folder_of(ctx)?;
    let id = crate::vault_id(vault.root());
    let outcome = match (p.on, p.trash) {
        (true, _) => "switched on",
        (false, false) => "switched off, the files stay",
        (false, true) => "switched off, the files went to the trash",
    };
    let place = vault.root().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let act = Act { kind: "setting", destination: &format!("The Brain as files in {place}"), outcome, decision: "by you",
        ..Act::default() };
    crate::actions::add(ctx, &act)?;
    let mut folder = vault.switch_brain_folder(p.on).map_err(unwritten)?;
    if !p.on && p.trash {
        let mut files: Vec<String> = rows(ctx.db, &id)?.into_values().map(|row| row.path).collect();
        files.extend(folder.originals.iter().cloned());
        vault.brain_trash(&files, "The Brain's files").map_err(unwritten)?;
        folder.originals.clear();
        vault.save_brain_folder(&folder).map_err(unwritten)?;
        for table in ["brain_files", "brain_file_spaces", "brain_file_skips", "brain_file_notes", "brain_file_released"] {
            ctx.db.execute(&format!("DELETE FROM {table} WHERE vault=?"), [&id])?;
        }
    }
    dirty(ctx.db)?;
    ctx.touch()?;
    Ok(json!({"on": folder.on, "folder": folder.folder, "sources": folder.sources}))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Again {
    /// One item, or every file that is gone.
    #[serde(default)]
    id: Line,
}

fn write_again(ctx: &Ctx, p: Again) -> Result<Value> {
    let id = crate::vault_id(folder_of(ctx)?.root());
    let sql = "DELETE FROM brain_files WHERE vault=?1 AND workspace=?2 AND state='gone' AND (?3='' OR item=?3)";
    let count = ctx.db.execute(sql, params![id, ctx.wid, &*p.id])?;
    dirty(ctx.db)?;
    ctx.touch()?;
    Ok(json!({"written": count}))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Keep {
    /// The words of the file.
    File,
    /// The words Mercury had.
    Brain,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choose {
    id: Id,
    keep: Keep,
}

/// The person's choice between an item and the words of its file that wait beside it.
fn choose(ctx: &Ctx, p: Choose) -> Result<Value> {
    let waiting = ctx.get(&p.id, "knowledge")?;
    valid(waiting.has("rivalOf") && waiting.text("state") == "pending", "This was already decided.")?;
    let source = brain::managed(ctx, waiting.text("source"), "source", None)?;
    if p.keep == Keep::File {
        let item = brain::managed(ctx, waiting.text("rivalOf"), "knowledge", None)?;
        take_over(ctx, item, waiting.text("title"), waiting.text("text"))?;
    }
    ctx.delete(&waiting)?;
    ctx.delete(&source)?;
    Ok(Value::Null)
}

/// What the person's own screens show about their files. A server says nothing of it.
fn present(ctx: &Ctx, items: &mut Vec<Value>) -> Result<()> {
    if !ctx.config.at_desk(&ctx.actor) {
        return Ok(());
    }
    let Some(vault) = ctx.config.notes_of(&ctx.actor) else { return Ok(()) };
    let Ok(folder) = vault.brain_folder() else { return Ok(()) };
    let id = crate::vault_id(vault.root());
    let mut state = json!({"kind": "brainFiles", "id": "brainFiles", "workspace": ctx.wid, "on": folder.on,
        "folder": folder.folder, "sources": folder.sources});
    if folder.on {
        let sql = "SELECT problem,unmatched FROM brain_file_notes WHERE vault=?";
        let notes = ctx.db.query_row(sql, [&id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional()?;
        let (problem, unmatched) = notes.unwrap_or_default();
        state["problem"] = problem.into();
        state["unmatched"] = serde_json::from_str(&unmatched).unwrap_or_else(|_| json!([]));
        state["rebuilt"] = spaces(ctx.db, &id)?.get(&ctx.wid).map_or(0, |space| space.rebuilt).into();
        let mut gone = Vec::new();
        for row in rows(ctx.db, &id)?.values().filter(|row| row.state == "gone" && row.workspace == ctx.wid) {
            if let Some(item) = ctx.load(&row.item)? {
                gone.push(json!({"id": item.id, "version": item.version, "title": item.text("title"), "path": row.path}));
            }
        }
        state["gone"] = gone.into();
        let why = "SELECT path,why FROM brain_file_skips WHERE vault=? AND why<>''";
        let skipped = ctx.db.prepare(why)?
            .query_map([&id], |r| Ok(json!({"path": r.get::<_, String>(0)?, "why": r.get::<_, String>(1)?})))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        state["unread"] = skipped.into();
    }
    items.push(state);
    Ok(())
}

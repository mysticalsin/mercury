//! People, companies and projects, and what the sources say about them. Every claim points at the
//! place in its source, the way a citation does, and is shown only while the reader may still read
//! that very version of it: a record of the Brain that is approved and in use, or one of the person's
//! own notes and meetings that is not locked. So claims from private notes are private, and nothing
//! here is ever told to an agent. The company profile gets lines from shared knowledge, which wait
//! for a yes like every other line.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::search::fold;
use workspace_core::{Marks, MeetingRecord, WorkspaceVault};

use crate::extract_claims::{self, COMPANY, Found, Name, PERSON, PROJECT, Read, whole_day};
use crate::fields::{Id, Line, parse};
use crate::retrieval::{close, millis};
use crate::{Action, Config, Ctx, Entry, Errand, Memory, Module, Result, Store, brain, company, forgetting, require, staying, uid,
    valid, workspaces};

/// Sources read in one tick, so that reading never holds other work up.
const STEP: usize = 40;
/// Text of the person's files read in one step, in bytes. A larger file is a step of its own.
const BYTES: usize = 1_000_000;
/// Claims written down in one step, so that the database is never held for long.
const CHUNK: usize = 4000;
/// Text a request reads by itself. What is more waits for the background, which holds nothing up.
const AT_ONCE: usize = 256_000;
const NOON: i64 = 43_200_000;
/// Claims of one kind a list shows.
const LISTED: usize = 200;

pub static MODULE: Module = Module {
    name: "records",
    migrations: &[(
        "records_and_claims",
        "CREATE TABLE records (id TEXT PRIMARY KEY, workspace TEXT NOT NULL, owner TEXT NOT NULL REFERENCES accounts \
         ON DELETE CASCADE, kind TEXT NOT NULL, key TEXT NOT NULL, name TEXT NOT NULL, \
         aliases TEXT NOT NULL DEFAULT '[]', UNIQUE (workspace, owner, key)); \
         CREATE TABLE claims (id TEXT PRIMARY KEY, record TEXT REFERENCES records ON DELETE CASCADE, \
         workspace TEXT NOT NULL, owner TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, type TEXT NOT NULL, \
         text TEXT NOT NULL, value TEXT NOT NULL, date TEXT NOT NULL, speaker TEXT NOT NULL, says TEXT NOT NULL, \
         store TEXT NOT NULL, source TEXT NOT NULL, source_version TEXT NOT NULL, start INTEGER NOT NULL, \
         \"end\" INTEGER NOT NULL, stated_on INTEGER NOT NULL, confirmed_on INTEGER NOT NULL, valid_until INTEGER, \
         state TEXT NOT NULL, by TEXT NOT NULL); \
         CREATE INDEX claims_source ON claims (store, source); \
         CREATE TABLE claim_reads (store TEXT NOT NULL, source TEXT NOT NULL, owner TEXT NOT NULL REFERENCES \
         accounts ON DELETE CASCADE, version TEXT NOT NULL, PRIMARY KEY (store, source, owner)); \
         CREATE TABLE record_joins (workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE, \
         person TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE, from_key TEXT NOT NULL, to_key TEXT NOT NULL, \
         same INTEGER NOT NULL, PRIMARY KEY (workspace, person, from_key, to_key));",
    ), (
        "records_change_mark",
        "CREATE TABLE record_marks (changed INTEGER NOT NULL, read INTEGER NOT NULL); \
         INSERT INTO record_marks VALUES(1,0); \
         CREATE TRIGGER records_made AFTER INSERT ON entries WHEN new.kind IN ('knowledge','source') \
         BEGIN UPDATE record_marks SET changed=changed+1; END; \
         CREATE TRIGGER records_changed AFTER UPDATE ON entries WHEN new.kind IN ('knowledge','source') \
         BEGIN UPDATE record_marks SET changed=changed+1; END; \
         CREATE TRIGGER records_removed AFTER DELETE ON entries WHEN old.kind IN ('knowledge','source') \
         BEGIN UPDATE record_marks SET changed=changed+1; END;",
    )],
    actions: &[
        Action { name: "records.list", run: |c, _| list(c) },
        Action { name: "records.page", run: |c, v| page(c, parse(v)?) },
        Action { name: "records.join", run: |c, v| join(c, parse(v)?) },
        Action { name: "records.unjoin", run: |c, v| unjoin(c, parse(v)?) },
        Action { name: "records.review", run: |c, v| review(c, parse(v)?) },
    ],
    tick: Some(tick),
    errand: Some(errand),
    present: Some(present),
    ..Module::NONE
};

/// One text claims are read from.
#[derive(Clone)]
pub(crate) struct Doc {
    /// `knowledge`, `note` or `meeting`.
    pub store: &'static str,
    pub id: String,
    /// The workspace of a record. Empty for the person's own files, which belong to all of theirs.
    pub workspace: String,
    pub owner: String,
    pub version: String,
    pub title: String,
    pub text: String,
    pub date: i64,
    /// Whether the owner wrote it themselves, so that "I will" in it is theirs.
    own: bool,
    about: Option<Name>,
    slot: Option<&'static str>,
    /// What a meeting's record says was decided and is to be done.
    meeting: Option<Box<MeetingRecord>>,
    /// What the reader asked to forget, which no source says again.
    forgotten: Arc<Marks>,
}

pub(crate) fn key(name: &str) -> String {
    fold(name).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a title is somebody's name and not a sentence that begins with one.
fn named_like(title: &str) -> bool {
    let words: Vec<&str> = title.split_whitespace().collect();
    let part = |w: &str| {
        ["de", "van", "von", "du", "le", "la", "da", "del", "der", "bin", "al", "y"].contains(&w)
            || w.starts_with("d'") || w.chars().next().is_some_and(|c| c.is_alphabetic() && !c.is_lowercase())
    };
    words.len() <= 5 && !title.ends_with(['.', '!', '?']) && words.iter().all(|w| part(w))
}

pub(crate) fn knowledge(entry: &Entry) -> Doc {
    let title = entry.text("title").to_string();
    let about = match (entry.text("area"), entry.text("slot")) {
        ("People", _) => Some(PERSON),
        ("Customers", "Accounts") => Some(COMPANY),
        _ => None,
    };
    let slot = match entry.text("slot") {
        "What we sell" => Some("offer"),
        "Who we target" => Some("customers"),
        "Who we compete with" => Some("market"),
        _ => None,
    };
    Doc {
        store: "knowledge",
        id: entry.id.clone(),
        workspace: entry.workspace.clone(),
        owner: entry.owner.clone(),
        version: entry.version.to_string(),
        about: about
            .filter(|kind| title.chars().count() <= 60 && (*kind != PERSON || named_like(&title)))
            .map(|kind| Name { kind, name: title.clone() }),
        title,
        text: entry.text("text").to_string(),
        date: entry.updated,
        // Written by hand: not a file, a page, mail, a copy, a line drawn from a document or a program's.
        // Or a file the person said they wrote.
        own: entry.has("wrote") || !["inferred", "outside", "drawnFrom", "agent"].iter().any(|key| entry.has(key)),
        slot,
        meeting: None,
        forgotten: Arc::default(),
    }
}

/// The person's own notes and meetings. A locked note is not among them.
pub(crate) fn files(vault: &WorkspaceVault, person: &str) -> Vec<Doc> {
    let forgotten = Arc::new(vault.forgotten());
    let vault = vault.without_locked();
    let doc = |store, id: String, version, title, text, date| Doc {
        forgotten: match forgotten.0.iter().any(|mark| mark.kept.contains(&id)) {
            true => Arc::new(forgotten.for_ref(&id)),
            false => forgotten.clone(),
        },
        store,
        id,
        workspace: String::new(),
        owner: person.to_string(),
        version,
        title,
        text,
        date,
        own: true,
        about: None,
        slot: None,
        meeting: None,
    };
    let notes = vault.load_notes().into_iter();
    let mut out: Vec<Doc> = notes
        .map(|n| {
            // What a connected app brought in was written by whoever wrote it there.
            let own = n.source_app.is_none();
            Doc { own, ..doc("note", n.id, n.version, n.title, n.body, millis(&n.updated)) }
        })
        .collect();
    out.extend(vault.load_meetings().into_iter().map(|m| {
        let text = m.search_text();
        // A meeting has a day and no time: noon is that day in every zone people work in.
        let at = millis(&m.date) + if m.date.len() == 10 { NOON } else { 0 };
        let mut out = doc("meeting", m.id.clone(), m.version.clone(), m.title.clone(), text, at);
        out.meeting = Some(Box::new(m));
        out
    }));
    out
}

/// "Claire Dubois <claire@acme.com>" is Claire Dubois. An address alone names nobody.
fn attendee(written: &str) -> Option<Name> {
    let name = written.split(['<', '(']).next().unwrap_or("").trim().trim_matches('"');
    // The recorder's words for the two sides of a call are nobody's name.
    let side = matches!(name, "You" | "Others");
    (!side && name.chars().count() >= 3 && !name.contains('@')).then(|| Name { kind: PERSON, name: name.into() })
}

/// The id of a record and whether it is new.
fn record(db: &Connection, workspace: &str, owner: &str, name: &Name) -> Result<(String, bool)> {
    let key = key(&name.name);
    let made = db.prepare_cached("INSERT OR IGNORE INTO records (id,workspace,owner,kind,key,name) VALUES(?,?,?,?,?,?)")?
        .execute(params![uid(), workspace, owner, name.kind, key, name.name])?;
    let id = db
        .prepare_cached("SELECT id FROM records WHERE workspace=? AND owner=? AND key=?")?
        .query_row(params![workspace, owner, key], |r| r.get(0))?;
    Ok((id, made > 0))
}

/// The names to look for in what `owner` wrote: theirs, and those of their workspaces' shared Brain.
fn known(db: &Connection, owner: &str) -> Result<Vec<Name>> {
    let mut statement = db.prepare_cached(
        "SELECT DISTINCT r.kind,r.name FROM records r JOIN claims c ON c.record=r.id \
         LEFT JOIN entries e ON e.id=c.source AND c.store='knowledge' \
         WHERE c.owner=?1 OR (e.scope='workspace' AND e.workspace IN (SELECT workspace FROM members WHERE address=?1))",
    )?;
    let rows = statement.query_map([owner], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let kind = |kind: &str| [PERSON, COMPANY, PROJECT].into_iter().find(|k| *k == kind).unwrap_or(PERSON);
    Ok(rows.map(|row| row.map(|(k, name)| Name { kind: kind(&k), name })).collect::<rusqlite::Result<_>>()?)
}

/// Names a source gives by what it is, not by how it is written.
fn given(doc: &Doc) -> Vec<Name> {
    let mut out: Vec<Name> = doc.about.iter().cloned().collect();
    if let Some(meeting) = &doc.meeting {
        let owners = meeting.action_items.iter().filter_map(|item| item.owner.as_deref());
        out.extend(meeting.attendees.iter().map(String::as_str).chain(owners).filter_map(attendee));
    }
    out
}

/// What the meeting's own record says was decided and is to be done.
fn outcome(doc: &Doc, names: &[Name]) -> Vec<Found> {
    let Some(meeting) = &doc.meeting else { return Vec::new() };
    let mut out = Vec::new();
    let mut add = |kind, said: &str, value: String, date: String, speaker: String| {
        let Some(from) = doc.text.find(said).filter(|_| !said.is_empty()) else { return };
        if !extract_claims::readable(said).iter().any(|_| true) {
            return;
        }
        let (text, start, end) = extract_claims::place(&doc.text, from, from + said.len());
        let about: Vec<&Name> = names.iter().filter(|n| extract_claims::mentions(&text, &n.name) || n.name == speaker).collect();
        let about = if about.is_empty() { vec![None] } else { about.into_iter().map(Some).collect() };
        for about in about {
            out.push(Found { kind, about: about.cloned(), text: text.clone(), value: value.clone(), date: date.clone(),
                speaker: speaker.clone(), start, end });
        }
    };
    for decision in &meeting.decisions {
        let date = extract_claims::dates(decision).into_iter().find(|d| !d.is_empty()).unwrap_or_default();
        add("decision", decision, String::new(), date, String::new());
    }
    // The recorder writes the person's own side as "You", and an action loses that mark.
    let own_side = |said: &str| {
        meeting.transcript.lines().any(|line| {
            let line = line.trim();
            let line = line.strip_prefix('[').and_then(|stamped| stamped.split_once("] ")).map_or(line, |(_, line)| line);
            line.strip_prefix("You: ").is_some_and(|line| line.contains(said))
        })
    };
    for item in &meeting.action_items {
        let who = item.owner.as_deref().and_then(attendee).map(|name| name.name).unwrap_or_default();
        let due = item.due_day.clone().or_else(|| item.due.clone()).unwrap_or_default();
        let own = item.owner.as_deref().is_none_or(|owner| owner == "You") && own_side(&item.text) && extract_claims::promised(&item.text).as_deref() == Some("me");
        let who = if own { "me".to_string() } else { who };
        let kind = if who.is_empty() { "task" } else { "promise" };
        add(kind, &item.text, if item.done { "done" } else { "open" }.into(), due, who);
    }
    out
}

/// The names a source gives: the ones it writes and the ones it has by what it is.
fn named_in(doc: &Doc) -> Vec<Name> {
    let mut names = extract_claims::names(&doc.text);
    names.extend(given(doc));
    names
}

/// What a source says, with the names it gives itself and `all` those known besides.
fn found_in(doc: &Doc, own: &[Name], all: &[Name]) -> Vec<Found> {
    let mut theirs = all.to_vec();
    let mut had: HashSet<String> = theirs.iter().map(|name| key(&name.name)).collect();
    theirs.extend(own.iter().filter(|name| had.insert(key(&name.name))).cloned());
    // A note that is named after somebody is about them.
    let titled = theirs.iter().find(|name| key(&name.name) == key(&doc.title));
    let how = Read { outcomes: doc.meeting.is_none(), own: doc.own, about: doc.about.as_ref().or(titled), slot: doc.slot };
    let mut found = extract_claims::claims(&doc.text, &theirs, how);
    found.extend(outcome(doc, &theirs));
    let mut seen = HashSet::new();
    found.retain(|claim| {
        let about = claim.about.as_ref().map(|name| key(&name.name));
        !doc.forgotten.found_in(&claim.text) && seen.insert((about, claim.kind, claim.start, claim.value.clone()))
    });
    found
}

/// Takes away what was read from this source before. What a model found, for whoever asked, stays
/// while the source stays as it was.
fn start(db: &Connection, doc: &Doc) -> Result<()> {
    const STALE: &str = "c.store=?1 AND c.source=?2 AND (c.owner=?3 AND (c.by='rules' OR c.source_version!=?4) \
        OR ?1='knowledge' AND c.source_version!=?4)";
    db.prepare_cached(&format!("{RETIRE} WHERE c.state='kept' AND {STALE}"))?
        .execute(params![doc.store, doc.id, doc.owner, doc.version, doc.date])?;
    db.prepare_cached(&format!("DELETE FROM claims AS c WHERE {STALE}"))?
        .execute(params![doc.store, doc.id, doc.owner, doc.version])?;
    Ok(())
}

fn add(db: &Connection, doc: &Doc, found: &[Found]) -> Result<()> {
    found.iter().try_for_each(|claim| insert(db, doc, &doc.owner, claim, "", "kept", "rules"))
}

/// Ends the reading of one source, once all it says is written down.
fn finish(db: &Connection, doc: &Doc) -> Result<()> {
    let mine = params![doc.store, doc.id, doc.owner];
    // A line that is still there was first said when it was first read.
    db.prepare_cached(
        "UPDATE claims SET stated_on=min(claims.stated_on,p.first) FROM (SELECT text,min(stated_on) AS first \
         FROM claim_past WHERE store=?1 AND source=?2 AND owner=?3 GROUP BY text) AS p \
         WHERE claims.store=?1 AND claims.source=?2 AND claims.owner=?3 AND claims.text=p.text",
    )?
    .execute(mine)?;
    db.prepare_cached("UPDATE claims SET confirmed_on=stated_on WHERE store=?1 AND source=?2 AND owner=?3 AND by='rules'")?
        .execute(params![doc.store, doc.id, doc.owner])?;
    db.prepare_cached(
        "DELETE FROM claim_past WHERE store=?1 AND source=?2 AND owner=?3 AND text IN \
         (SELECT text FROM claims WHERE store=?1 AND source=?2 AND owner=?3)",
    )?
    .execute(params![doc.store, doc.id, doc.owner])?;
    db.prepare_cached("INSERT OR REPLACE INTO claim_reads VALUES(?,?,?,?)")?
        .execute(params![doc.store, doc.id, doc.owner, doc.version])?;
    Ok(())
}

/// Reads these sources again.
fn read<'a>(db: &Connection, docs: &'a [Doc]) -> Result<Vec<(&'a str, String)>> {
    let mut new = Vec::new();
    // What is read together knows each other's names, whichever source comes first.
    let mut together: HashMap<&str, Vec<Name>> = HashMap::new();
    let given: Vec<Vec<Name>> = docs.iter().map(named_in).collect();
    for (doc, names) in docs.iter().zip(&given) {
        for name in names.iter().filter(|name| !doc.forgotten.found_in(&name.name)) {
            together.entry(&doc.owner).or_default().push(name.clone());
            if record(db, &doc.workspace, &doc.owner, name)?.1 {
                new.push((doc.owner.as_str(), name.name.clone()));
            }
        }
    }
    let mut names: HashMap<&str, Vec<Name>> = HashMap::new();
    for (doc, own) in docs.iter().zip(&given) {
        if !names.contains_key(doc.owner.as_str()) {
            let mut all = known(db, &doc.owner)?;
            let mut had: HashSet<String> = all.iter().map(|name| key(&name.name)).collect();
            all.extend(together.get(doc.owner.as_str()).into_iter().flatten().filter(|n| had.insert(key(&n.name))).cloned());
            names.insert(&doc.owner, all);
        }
        let found = found_in(doc, own, &names[doc.owner.as_str()]);
        start(db, doc)?;
        add(db, doc, &found)?;
        finish(db, doc)?;
    }
    Ok(new)
}

/// Keeps the words of lines that are about to go, with the day they stopped being said. The last
/// value is that day.
const RETIRE: &str = "INSERT INTO claim_past SELECT c.record,c.workspace,c.owner,c.type,c.text,c.value,c.date,c.speaker,\
    c.says,c.store,c.source,c.start,c.\"end\",c.stated_on,?5,c.by,r.kind,r.name,r.key FROM claims c \
    LEFT JOIN records r ON r.id=c.record";

/// `reader` is whose claim it is: the owner of the source, or whoever asked a model to read it.
pub(crate) fn insert(db: &Connection, doc: &Doc, reader: &str, claim: &Found, says: &str, state: &str, by: &str) -> Result<()> {
    let about = match &claim.about {
        Some(name) => Some(record(db, &doc.workspace, &doc.owner, name)?.0),
        None => None,
    };
    db.prepare_cached("INSERT INTO claims VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,NULL,?,?)")?.execute(params![
        uid(), about, doc.workspace, reader, claim.kind, claim.text, whole_day(&claim.value, doc.date),
        whole_day(&claim.date, doc.date), claim.speaker, says,
        doc.store, doc.id, doc.version, claim.start as i64, claim.end as i64, doc.date, doc.date, state, by
    ])?;
    Ok(())
}

/// Records nothing is said about any more are removed with their names.
pub(crate) fn orphans(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM records WHERE id NOT IN (SELECT record FROM claims WHERE record IS NOT NULL)", [])?;
    Ok(())
}

/// Drops the claims and marks of one source of `owner`.
fn drop_source(db: &Connection, store: &str, source: &str, owner: &str) -> Result<()> {
    for table in ["claims", "claim_past"] {
        db.execute(&format!("DELETE FROM {table} WHERE store=? AND source=? AND owner=?"), params![store, source, owner])?;
    }
    db.execute("DELETE FROM claim_verdicts WHERE store=? AND source=? AND person=?", params![store, source, owner])?;
    db.execute("DELETE FROM claim_reads WHERE store IN (?1,'model '||?1) AND source=?2 AND owner=?3", params![store, source, owner])?;
    Ok(())
}

/// The sources claims were made from, of the person's own files.
fn from_files(db: &Connection, owner: &str) -> Result<Vec<(String, String)>> {
    let mut statement = db.prepare_cached(
        "SELECT store,source FROM claims WHERE owner=?1 AND store IN ('note','meeting') UNION \
         SELECT store,source FROM claim_reads WHERE owner=?1 AND store IN ('note','meeting') UNION \
         SELECT store,source FROM claim_past WHERE owner=?1 AND store IN ('note','meeting')",
    )?;
    let rows = statement.query_map([owner], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Removes what was taken from files that are no longer there to read, such as locked notes.
fn forget_gone<'a>(db: &Connection, owner: &str, there: impl Iterator<Item = (&'a str, &'a str)>) -> Result<bool> {
    let there: HashSet<(&str, &str)> = there.collect();
    let mut any = false;
    for (store, source) in from_files(db, owner)? {
        if !there.contains(&(store.as_str(), source.as_str())) {
            // Words of a locked note must not stay behind in the file of the database either.
            db.execute_batch("PRAGMA secure_delete=ON")?;
            drop_source(db, &store, &source, owner)?;
            any = true;
        }
    }
    if any {
        orphans(db)?;
    }
    Ok(any)
}

/// Call after a note was locked: what it said is removed at once.
pub(crate) fn forget_closed(store: &Store) -> Result<()> {
    // Nothing that was read before the lock is used after it.
    CLOSED.fetch_add(1, Ordering::SeqCst);
    LOADED.lock().expect("loaded").clear();
    PENDING.lock().expect("pending").clear();
    let owners = store.read(|db| {
        let mut statement = db.prepare(
            "SELECT owner FROM claims WHERE store IN ('note','meeting') UNION SELECT owner FROM claim_past WHERE store IN ('note','meeting')",
        )?;
        let rows = statement.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })?;
    for owner in owners {
        let Some(vault) = store.config.notes_of(&owner).filter(|vault| vault.present().is_ok()) else { continue };
        let there = files(&vault, &owner);
        store.write(|db| forget_gone(db, &owner, there.iter().map(|doc| (doc.store, doc.id.as_str()))))?;
    }
    Ok(())
}

fn due_knowledge(db: &Connection, limit: usize) -> Result<Vec<Doc>> {
    let mut statement = db.prepare_cached(
        "SELECT e.id,e.workspace FROM entries e LEFT JOIN claim_reads r ON r.store='knowledge' AND r.source=e.id \
         AND r.owner=e.owner WHERE e.kind='knowledge' AND json_extract(e.data,'$.state')='approved' \
         AND e.owner IN (SELECT address FROM accounts) AND (r.version IS NULL OR r.version!=CAST(e.version AS TEXT)) LIMIT ?",
    )?;
    let due = statement
        .query_map([limit as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for (id, workspace) in due {
        let row = db.query_row(
            "SELECT owner,scope,data,updated,version FROM entries WHERE id=?",
            [&id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?)),
        )?;
        let (owner, scope, data, updated, version) = row;
        let data = serde_json::from_str(&data)?;
        let forgotten = forgetting::marks(db, &workspace, &owner)?.for_ref(&id);
        let entry = Entry { id, workspace, kind: "knowledge".into(), owner, scope, data, created: 0, updated, version };
        let forgotten = Arc::new(forgotten.for_ref(entry.text("source")));
        out.push(Doc { forgotten, ..knowledge(&entry) });
    }
    Ok(out)
}

const UNREAD: &str = "DELETE FROM claim_reads WHERE store=? AND source=? AND owner=?";

/// The files of `owner` that hold one of `names`.
fn holding<'a>(docs: &'a [Doc], owner: &str, names: &[&str], quit: &AtomicBool) -> Vec<&'a Doc> {
    // Each text and each name is folded once, however many there are.
    let names: Vec<String> = names.iter().map(|name| fold(name)).collect();
    if names.is_empty() {
        return Vec::new();
    }
    let holds = |doc: &&Doc| {
        !quit.load(Ordering::Relaxed) && doc.owner == owner && {
            let text = fold(&doc.text);
            names.iter().any(|name| extract_claims::holds(&text, name))
        }
    };
    docs.iter().filter(holds).collect()
}

/// A new name may stand in sources that were read before it was known. Those are read once more.
/// `before` are the person's files that were read already; the others are still to come.
fn again(db: &Connection, new: &[(&str, String)], read: &[Doc], before: &[Doc]) -> Result<bool> {
    let mut any = false;
    let done = json!(read.iter().map(|doc| &doc.id).collect::<Vec<_>>()).to_string();
    let mut names: HashMap<&str, Vec<&str>> = HashMap::new();
    for (owner, name) in new {
        names.entry(owner).or_default().push(name);
    }
    for (owner, names) in names {
        any |= db
            .prepare_cached(
                "DELETE FROM claim_reads WHERE store='knowledge' AND owner=?1 AND source IN (SELECT id FROM entries \
                 WHERE kind='knowledge' AND owner=?1 AND EXISTS (SELECT 1 FROM json_each(?2) \
                 WHERE instr(lower(data),lower(value)))) AND source NOT IN (SELECT value FROM json_each(?3))",
            )?
            .execute(params![owner, json!(names).to_string(), done])?
            > 0;
        for doc in holding(before, owner, &names, &AtomicBool::new(false)) {
            any |= db.prepare_cached(UNREAD)?.execute(params![doc.store, doc.id, owner])? > 0;
        }
    }
    Ok(any)
}

/// Brings the claims up to date with up to `limit` sources of each store. `person`'s files are read
/// when one is named, as far as `room` bytes of text go. Says whether more is waiting.
fn sync(db: &Connection, config: &Arc<Config>, person: Option<&str>, limit: usize, room: &mut usize) -> Result<bool> {
    let gone = "store='knowledge' AND source NOT IN (SELECT id FROM entries WHERE kind='knowledge' \
        AND json_extract(data,'$.state')='approved')";
    db.execute(
        "DELETE FROM claim_past WHERE store='knowledge' AND source NOT IN (SELECT id FROM entries WHERE kind='knowledge')",
        [],
    )?;
    let waiting = "c.state='kept' AND c.store='knowledge' AND c.source IN (SELECT id FROM entries WHERE kind='knowledge' \
        AND json_extract(data,'$.state')!='approved')";
    db.execute(&format!("{RETIRE} WHERE {waiting}"), params![0, 0, 0, 0, crate::now()])?;
    let removed = db.execute(&format!("DELETE FROM claims WHERE {gone}"), [])?;
    db.execute(&format!("DELETE FROM claim_reads WHERE {gone}"), [])?;
    if removed > 0 {
        orphans(db)?;
    }
    let mut docs = due_knowledge(db, limit)?;
    let mut more = docs.len() >= limit;
    let mut there = Vec::new();
    let account = "SELECT 1 FROM accounts WHERE address=?";
    if let Some(person) = person
        && crate::store::exists(db, account, [person])?
        && let Some(vault) = config.notes_of(person).filter(|vault| vault.present().is_ok())
    {
        there = loaded(db, &vault).unwrap_or_else(|| files(&vault, person));
        forget_gone(db, person, there.iter().map(|doc| (doc.store, doc.id.as_str())))?;
        let mut mark = db.prepare_cached("SELECT version FROM claim_reads WHERE store=? AND source=? AND owner=?")?;
        let mut due = 0;
        let mut before = Vec::new();
        for doc in there {
            let version: Option<String> = mark.query_row(params![doc.store, doc.id, person], |r| r.get(0)).optional()?;
            if version.as_ref() == Some(&doc.version) {
                before.push(doc);
            } else if doc.text.len() > *room {
                // Left for the background.
            } else if due == limit {
                more = true;
            } else {
                due += 1;
                *room -= doc.text.len();
                docs.push(doc);
            }
        }
        there = before;
    }
    let new = read(db, &docs)?;
    more |= again(db, &new, &docs, &there)?;
    let touched: Vec<String> = match removed {
        0 => docs.iter().filter(|d| !d.workspace.is_empty()).map(|d| d.workspace.clone()).collect::<HashSet<_>>().into_iter().collect(),
        _ => db.prepare_cached("SELECT id FROM workspaces")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?,
    };
    for workspace in touched {
        propose(db, config, &workspace)?;
    }
    Ok(more)
}

/// Offers lines of the workspace's shared knowledge to the company profile. Nothing of a private
/// source is among them, and an agent is told none until somebody keeps it.
fn propose(db: &Connection, config: &Arc<Config>, workspace: &str) -> Result<()> {
    let owner: Option<String> = db
        .prepare_cached("SELECT address FROM members WHERE workspace=? AND role='owner' LIMIT 1")?
        .query_row([workspace], |r| r.get(0))
        .optional()?;
    let Some(owner) = owner else { return Ok(()) };
    let ctx = Ctx::new(db, workspace, &owner, config)?;
    let mut statement = db.prepare_cached(
        "SELECT c.type,c.text,e.id,json_extract(e.data,'$.area'),json_extract(e.data,'$.slot') FROM claims c \
         JOIN entries e ON e.id=c.source AND c.store='knowledge' \
         JOIN entries s ON s.id=json_extract(e.data,'$.source') \
         WHERE e.workspace=? AND e.scope='workspace' AND json_extract(e.data,'$.state')='approved' \
         AND c.source_version=CAST(e.version AS TEXT) AND c.state='kept' AND ifnull(json_extract(e.data,'$.agent'),'')='' \
         AND json_extract(s.data,'$.enabled') AND json_extract(s.data,'$.type')!='Webpage' \
         ORDER BY c.stated_on DESC,c.start",
    )?;
    let rows = statement.query_map([workspace], |r| {
        let part = |at| r.get::<_, Option<String>>(at).map(Option::unwrap_or_default);
        Ok((part(0)?, part(1)?, part(2)?, part(3)?, part(4)?))
    })?;
    let mut found: Vec<(&str, String, String)> = Vec::new();
    let replaced: HashSet<String> = db
        .prepare_cached("SELECT line FROM claim_verdicts WHERE workspace=? AND person=? AND verdict='replaced'")?
        .query_map(params![workspace, owner], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for row in rows {
        let (kind, text, source, area, slot) = row?;
        if replaced.contains(&staying::line_key("knowledge", &source, &text)) {
            continue;
        }
        let field = match (kind.as_str(), area.as_str()) {
            ("amount", "Business") => "prices",
            ("offer", _) => "offer",
            ("customers", _) => "customers",
            ("market", _) => "market",
            ("role", _) if area == "Business" || slot == "Team" => "people",
            _ => continue,
        };
        let text = text.trim_start_matches(['-', '*', '+', ' ']).to_string();
        if !found.iter().any(|known| known.1 == text) && found.len() < 12 {
            found.push((field, text, format!("brain:{source}")));
        }
    }
    company::propose(&ctx, &found)
}

/// What the files of each desk looked like when they were last read, by database and folder.
static SEEN: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Mutex::default);
/// The files of a desk as they were read outside any lock, with the state of the folder then. Kept
/// only while their claims are still being written, a step at a time.
type Read_ = HashMap<String, (u64, Arc<Vec<Doc>>)>;
static LOADED: LazyLock<Mutex<Read_>> = LazyLock::new(Mutex::default);

fn desk(db: &Connection, vault: &WorkspaceVault) -> String {
    format!("{}\n{}", db.path().unwrap_or(""), vault.root().display())
}

/// The files that were read already, when the folder still stands as it did then.
fn loaded(db: &Connection, vault: &WorkspaceVault) -> Option<Vec<Doc>> {
    let held = LOADED.lock().expect("loaded");
    let (revision, docs) = held.get(&desk(db, vault))?;
    (*revision == vault.revision()).then(|| docs.to_vec())
}

fn tick(db: &Connection, config: &Arc<Config>, _: i64) -> Result<()> {
    let (mark, read): (i64, i64) =
        db.prepare_cached("SELECT changed,read FROM record_marks")?.query_row([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if mark != read && !sync(db, config, None, STEP, &mut 0)? {
        db.prepare_cached("UPDATE record_marks SET read=?")?.execute([mark])?;
    }
    Ok(())
}

/// Counts the notes that were locked, so that nothing read before is written down after.
static CLOSED: AtomicU64 = AtomicU64::new(0);

/// One file that was read, and how much of what it says is written down.
struct Ready {
    doc: Doc,
    names: Vec<Name>,
    found: Vec<Found>,
    at: usize,
}

/// One step of reading a desk's files, waiting to be written down.
struct Pending {
    closed: u64,
    revision: u64,
    queue: VecDeque<Ready>,
    /// Every file that may be read, and the files to read once more for a name that is new. Both are
    /// seen to once, with the first part of the step.
    there: Option<Vec<(&'static str, String)>>,
    again: Vec<(&'static str, String)>,
    /// Names no record stood for, which the shared Brain may hold as well.
    new: Vec<String>,
    /// Nothing was waiting: the folder is read as it stands.
    idle: bool,
}

static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(Mutex::default);

/// Reads the next files of the person, outside of any write: one step, which `write_step` puts down.
fn prepare(store: &Store, vault: &WorkspaceVault, person: &str, at: &str, quit: &AtomicBool) -> Result<()> {
    let (closed, revision) = (CLOSED.load(Ordering::SeqCst), vault.revision());
    let held = LOADED.lock().expect("loaded").get(at).filter(|held| held.0 == revision).map(|held| held.1.clone());
    let docs = held.unwrap_or_else(|| {
        let docs = Arc::new(files(vault, person));
        LOADED.lock().expect("loaded").insert(at.to_string(), (revision, docs.clone()));
        docs
    });
    let (due, before, mut all, records) = store.read(|db| {
        let mut mark = db.prepare_cached("SELECT version FROM claim_reads WHERE store=? AND source=? AND owner=?")?;
        let (mut due, mut before, mut bytes) = (Vec::new(), Vec::new(), 0);
        for doc in docs.iter() {
            let version: Option<String> = mark.query_row(params![doc.store, doc.id, person], |r| r.get(0)).optional()?;
            if version.as_ref() == Some(&doc.version) {
                before.push(doc);
            } else if due.len() < STEP && bytes < BYTES {
                bytes += doc.text.len();
                due.push(doc);
            }
        }
        let records: HashSet<String> = db
            .prepare_cached("SELECT key FROM records WHERE workspace='' AND owner=?")?
            .query_map([person], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok((due, before, known(db, person)?, records))
    })?;
    let stopped = || crate::Error::new(503, "Mercury is closing.");
    let mut queue = VecDeque::new();
    let mut had: HashSet<String> = all.iter().map(|name| key(&name.name)).collect();
    let mut new = Vec::new();
    for doc in &due {
        require(!quit.load(Ordering::Relaxed), 503, "Mercury is closing.")?;
        let names = named_in(doc);
        for name in names.iter().filter(|name| !doc.forgotten.found_in(&name.name)) {
            if had.insert(key(&name.name)) {
                all.push(name.clone());
            }
            if !records.contains(&key(&name.name)) {
                new.push(name.name.clone());
            }
        }
        queue.push_back(Ready { doc: (*doc).clone(), names, found: Vec::new(), at: 0 });
    }
    for ready in &mut queue {
        if quit.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        ready.found = found_in(&ready.doc, &ready.names, &all);
    }
    let read: Vec<Doc> = before.iter().map(|doc| (*doc).clone()).collect();
    let names: Vec<&str> = new.iter().map(String::as_str).collect();
    let again = holding(&read, person, &names, quit).iter().map(|doc| (doc.store, doc.id.clone())).collect();
    let there = docs.iter().map(|doc| (doc.store, doc.id.clone())).collect();
    let idle = queue.is_empty();
    PENDING.lock().expect("pending").insert(at.to_string(), Pending { closed, revision, queue, there: Some(there), again, new, idle });
    Ok(())
}

/// Writes down the next part of what was read, a bounded one. Says whether the folder is done with.
fn write_step(db: &Connection, person: &str, vault: &WorkspaceVault, at: &str) -> Result<bool> {
    let Some(mut pending) = PENDING.lock().expect("pending").remove(at) else { return Ok(false) };
    // A file changed or a note was locked since it was read: it is read again.
    let stale = pending.closed != CLOSED.load(Ordering::SeqCst) || pending.revision != vault.revision();
    if stale || !crate::store::exists(db, "SELECT 1 FROM accounts WHERE address=?", [person])? {
        return Ok(false);
    }
    if let Some(there) = pending.there.take() {
        forget_gone(db, person, there.iter().map(|(store, id)| (*store, id.as_str())))?;
    }
    for (store, id) in pending.again.drain(..) {
        db.prepare_cached(UNREAD)?.execute(params![store, id, person])?;
    }
    let new: Vec<(&str, String)> = pending.new.drain(..).map(|name| (person, name)).collect();
    if again(db, &new, &[], &[])? {
        db.execute("UPDATE record_marks SET changed=changed+1", [])?;
    }
    if pending.idle {
        return Ok(true);
    }
    let mut room = CHUNK;
    while room > 0
        && let Some(ready) = pending.queue.front_mut()
    {
        let doc = &ready.doc;
        if ready.at == 0 {
            for name in ready.names.iter().filter(|name| !doc.forgotten.found_in(&name.name)) {
                record(db, &doc.workspace, &doc.owner, name)?;
            }
            start(db, doc)?;
        } else if crate::store::exists(
            db,
            "SELECT 1 FROM claim_reads WHERE store=? AND source=? AND owner=? AND version=?",
            [doc.store, &doc.id, &doc.owner, &doc.version],
        )? {
            // A request read it meanwhile.
            pending.queue.pop_front();
            continue;
        }
        let upto = ready.found.len().min(ready.at + room);
        add(db, doc, &ready.found[ready.at..upto])?;
        room = room.saturating_sub(upto - ready.at + 1);
        ready.at = upto;
        if upto < ready.found.len() {
            break;
        }
        finish(db, doc)?;
        pending.queue.pop_front();
    }
    PENDING.lock().expect("pending").insert(at.to_string(), pending);
    Ok(false)
}

/// Tells the reading to stop once nobody waits for it, as when Mercury is told to quit.
struct Quit(Arc<AtomicBool>);

impl Drop for Quit {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The files of the person at this computer, once something in their folder changed. They are read
/// outside of any write and written down a step at a time, so that a large folder holds nothing else
/// up. A server reads each person's when they open their records.
fn errand(store: &Arc<Store>, db: &Connection, _: i64, _: &mut Memory) -> Result<Option<Errand>> {
    let config = &store.config;
    let Some((person, vault)) = config.desk_person().and_then(|person| Some((person.to_string(), config.notes_of(person)?))) else {
        return Ok(None);
    };
    let at = desk(db, &vault);
    let revision = vault.revision();
    if SEEN.lock().expect("seen").get(&at) == Some(&revision) {
        return Ok(None);
    }
    let waiting = PENDING.lock().expect("pending").get(&at).is_some_and(|pending| !pending.queue.is_empty());
    let (key, owner, folder, store) = (at.clone(), person.clone(), vault.clone(), store.clone());
    let work = Box::pin(async move {
        if !waiting {
            let quit = Quit(Arc::default());
            let stop = quit.0.clone();
            let (done, read) = tokio::sync::oneshot::channel();
            // A thread of its own: quitting does not wait for it.
            std::thread::spawn(move || done.send(prepare(&store, &folder, &owner, &key, &stop)));
            read.await.unwrap_or_else(|_| Err(crate::Error::new(500, "The notes could not be read.")))?;
        }
        Ok(Value::Null)
    });
    Ok(Some(Errand {
        work,
        done: Box::new(move |db, _, _, _, read| {
            read?;
            if write_step(db, &person, &vault, &at)? {
                LOADED.lock().expect("loaded").remove(&at);
                SEEN.lock().expect("seen").insert(at, revision);
            }
            Ok(())
        }),
    }))
}

// Reading.

/// A claim the reader may see.
/// A record as a claim names it: id, kind, name and the key it stands under.
type About = (String, String, String, String);
/// A record as the mind graph takes it: id, name, kind and the notes and meetings about it.
type Dot = (String, String, String, Vec<String>);

/// The person's own files as they are now: version and title, by store and id.
type Files = HashMap<(&'static str, String), (String, String)>;

pub(crate) struct Claim {
    pub id: String,
    pub record: Option<About>,
    pub kind: String,
    pub text: String,
    pub value: String,
    pub date: String,
    pub speaker: String,
    pub says: String,
    pub store: String,
    pub source: String,
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub stated_on: i64,
    pub state: String,
    pub by: String,
    pub owner: String,
    /// The fingerprint decisions about this line are kept under, see [`staying::line_key`].
    pub line: String,
    /// When the person last said it is still true, or else when it was first said.
    pub confirmed_on: i64,
    /// What the person chose in its place, for a line that was replaced.
    pub replaced_by: Option<String>,
    /// Other sources that say the same, once joined: store, id and title.
    pub also: Vec<(String, String, String)>,
}

/// What the reader may see: claims of the records of this workspace they can read, and of their own
/// files, each only while its source still stands as it did.
pub(crate) fn visible(ctx: &Ctx) -> Result<Vec<Claim>> {
    visible_at(ctx, None)
}

/// [`visible`] as it was known at `until`: what had been said by then, the words a source held then,
/// and only what the person had decided by then.
fn visible_at(ctx: &Ctx, until: Option<i64>) -> Result<Vec<Claim>> {
    let joins = joined(ctx)?;
    let mut records: HashMap<String, Option<(String, String)>> = HashMap::new();
    for item in ctx.all("knowledge")? {
        let used = item.text("state") == "approved"
            && ctx.load(item.text("source"))?.is_some_and(|source| source.has("enabled"));
        records.insert(item.id.clone(), used.then(|| (item.version.to_string(), item.text("title").to_string())));
    }
    let vault = ctx.config.notes_of(&ctx.actor);
    let mut own: Option<Files> = None;
    let now = "SELECT c.id,c.type,c.text,c.value,c.date,c.speaker,c.says,c.store,c.source,c.source_version,c.start,c.\"end\",\
         c.stated_on,c.state,c.by,c.owner,r.id,r.kind,r.name,r.key,c.confirmed_on FROM claims c LEFT JOIN records r \
         ON r.id=c.record WHERE c.state!='rejected' AND (c.workspace=?1 OR c.workspace='' AND c.owner=?2) \
         AND (c.by!='model' OR c.owner=?2) AND c.stated_on<=?3";
    // Lines a source no longer holds, for a day when it still did. Only whoever wrote them sees them: what
    // was taken out, perhaps before sharing, stays out for everybody else. A colleague who had a model read
    // a shared record has rows under their own name, so the reader must own the record too.
    let past = "SELECT 'past'||rowid,type,text,value,date,speaker,says,store,source,'',start,\"end\",stated_on,'kept',by,owner,\
         record,kind,name,key,stated_on FROM claim_past WHERE (workspace=?1 OR workspace='') AND owner=?2 \
         AND (store!='knowledge' OR source IN (SELECT id FROM entries WHERE owner=?2)) AND stated_on<=?3 AND until>?3";
    let sql = match until {
        Some(_) => format!("{now} UNION ALL {past} ORDER BY 13 DESC,11"),
        None => format!("{now} ORDER BY c.stated_on DESC,c.start"),
    };
    let until = until.unwrap_or(i64::MAX);
    // What the reader forgot is not shown to them in lines that stay because they are other people's.
    let forgotten = forgetting::marks(ctx.db, &ctx.wid, &ctx.actor)?.for_ref("records");
    let mut statement = ctx.db.prepare_cached(&sql)?;
    let mut rows = statement.query(params![ctx.wid, ctx.actor, until])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let (store, source, version): (String, String, String) = (r.get(7)?, r.get(8)?, r.get(9)?);
        let standing = match store.as_str() {
            "knowledge" => records.get(&source).cloned().flatten(),
            _ => {
                let own = own.get_or_insert_with(|| {
                    let docs = vault.as_ref().map(|vault| files(vault, &ctx.actor)).unwrap_or_default();
                    docs.into_iter().map(|d| ((d.store, d.id), (d.version, d.title))).collect()
                });
                let store = if store == "note" { "note" } else { "meeting" };
                own.get(&(store, source.clone())).cloned()
            }
        };
        // A past line has no version of its own: it is shown while its source may still be read.
        let Some((_, title)) = standing.filter(|(now, _)| *now == version || version.is_empty()) else { continue };
        let record: Option<About> = match r.get::<_, Option<String>>(16)? {
            Some(id) => {
                let key: String = r.get(19)?;
                Some((id, r.get(17)?, r.get(18)?, resolve(&joins, &key)))
            }
            None => None,
        };
        let text: String = r.get(2)?;
        if !forgotten.is_empty() && r.get::<_, String>(15)? != ctx.actor {
            let theirs = forgotten.for_ref(&source);
            if theirs.found_in(&text) || record.as_ref().is_some_and(|about| theirs.found_in(&about.2)) {
                continue;
            }
        }
        // Rows written before a bare day was kept at noon read the same way.
        let day_of = |stamp: i64| if store == "meeting" && stamp % 86_400_000 == 0 { stamp + NOON } else { stamp };
        let stated_on = day_of(r.get(12)?);
        out.push(Claim {
            line: staying::line_key(&store, &source, &text),
            confirmed_on: day_of(r.get(20)?),
            replaced_by: None,
            also: Vec::new(),
            id: r.get(0)?,
            record,
            kind: r.get(1)?,
            text,
            value: whole_day(&r.get::<_, String>(3)?, stated_on),
            date: whole_day(&r.get::<_, String>(4)?, stated_on),
            speaker: r.get(5)?,
            says: r.get(6)?,
            store,
            source,
            title,
            start: r.get(10)?,
            end: r.get(11)?,
            stated_on,
            state: r.get(13)?,
            by: r.get(14)?,
            owner: r.get(15)?,
        });
    }
    staying::apply(ctx, &mut out, until)?;
    Ok(out)
}

/// The keys the reader has joined, each with the key it now stands under.
fn joined(ctx: &Ctx) -> Result<HashMap<String, String>> {
    let mut statement = ctx.db.prepare_cached("SELECT from_key,to_key FROM record_joins WHERE workspace=? AND person=? AND same")?;
    let rows = statement.query_map(params![ctx.wid, ctx.actor], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn resolve(joins: &HashMap<String, String>, key: &str) -> String {
    let mut at = key;
    for _ in 0..joins.len() {
        match joins.get(at) {
            Some(next) => at = next,
            None => break,
        }
    }
    at.to_string()
}

fn who(ctx: &Ctx, claim: &Claim) -> String {
    match claim.speaker.as_str() {
        "me" if claim.owner == ctx.actor => "You".into(),
        "us" => "We".into(),
        "me" => String::new(),
        name => name.into(),
    }
}

fn view(ctx: &Ctx, claim: &Claim) -> Value {
    json!({"id": claim.id, "type": claim.kind, "text": claim.text, "value": claim.value, "date": claim.date,
        "speaker": who(ctx, claim), "says": claim.says, "store": claim.store, "source": claim.source,
        "title": claim.title, "start": claim.start, "end": claim.end, "statedOn": claim.stated_on, "by": claim.by,
        "record": claim.record.as_ref().map(|r| r.2.as_str()), "confirmedOn": claim.confirmed_on,
        "old": claim.state == "kept" && staying::old(claim, crate::now()), "replacedBy": claim.replaced_by,
        "also": claim.also.iter().map(|(store, source, title)| json!({"store": store, "source": source, "title": title}))
            .collect::<Vec<_>>()})
}

/// One page's worth of a record: every claim under one name, after joining.
pub(crate) struct Listed<'a> {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub key: String,
    pub claims: Vec<&'a Claim>,
}

pub(crate) fn grouped(claims: &[Claim]) -> Vec<Listed<'_>> {
    let mut out: Vec<Listed> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for claim in claims.iter().filter(|claim| claim.state == "kept") {
        let Some((id, kind, name, under)) = &claim.record else { continue };
        let found = *at.entry(under).or_insert_with(|| {
            out.push(Listed { id: id.clone(), kind: kind.clone(), name: name.clone(), key: under.clone(), claims: Vec::new() });
            out.len() - 1
        });
        let listed = &mut out[found];
        // The name people joined the others into is the one shown.
        if key(name) == *under {
            (listed.id, listed.kind, listed.name) = (id.clone(), kind.clone(), name.clone());
        }
        listed.claims.push(claim);
    }
    out.sort_by_key(|listed| fold(&listed.name));
    out
}

const SUFFIXES: [&str; 9] = ["inc", "ltd", "llc", "gmbh", "sas", "sarl", "sa", "corp", "ag"];

/// Whether two names of one kind may mean the same: a company with and without its legal form, a
/// person by first name or initial and in full, or one spelling a letter apart.
fn alike(kind: &str, a: &str, b: &str) -> bool {
    let words = |name: &str| -> Vec<String> {
        let split = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
        split.filter(|w| kind != COMPANY || !SUFFIXES.contains(w)).map(String::from).collect()
    };
    let (x, y) = (words(a), words(b));
    let short = |short: &[String], full: &[String]| match short {
        [first] => full.len() > 1 && (&full[0] == first || full.last() == Some(first)),
        [initial, last] => initial.chars().count() == 1 && full.len() == 2 && full[0].starts_with(initial.as_str()) && &full[1] == last,
        _ => false,
    };
    x == y || kind == PERSON && (short(&x, &y) || short(&y, &x)) || close(a, b) && a.chars().count() >= 5
}

/// Also reads what a server has not read yet, and what was written a moment ago.
pub(crate) fn fresh(ctx: &Ctx) -> Result<()> {
    // The files are read once, however many steps it takes to write them down.
    let vault = ctx.config.notes_of(&ctx.actor).filter(|vault| vault.present().is_ok());
    let held = vault.filter(|vault| loaded(ctx.db, vault).is_none()).map(|vault| {
        let docs = Arc::new(files(&vault, &ctx.actor));
        let at = desk(ctx.db, &vault);
        LOADED.lock().expect("loaded").insert(at.clone(), (vault.revision(), docs));
        at
    });
    // At the desk the background reads what is large. A server has only this moment for it.
    let mut room = if ctx.config.desk_person().is_some() { AT_ONCE } else { usize::MAX };
    let done = (|| {
        for _ in 0..50 {
            if !sync(ctx.db, ctx.config, Some(&ctx.actor), 500, &mut room)? {
                break;
            }
        }
        Ok(())
    })();
    if let Some(at) = held {
        LOADED.lock().expect("loaded").remove(&at);
    }
    done
}

fn list(ctx: &Ctx) -> Result<Value> {
    fresh(ctx)?;
    let claims = visible(ctx)?;
    let records = grouped(&claims);
    let apart: HashSet<(String, String)> = ctx
        .db
        .prepare_cached("SELECT from_key,to_key FROM record_joins WHERE workspace=? AND person=? AND NOT same")?
        .query_map(params![ctx.wid, ctx.actor], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut offers = Vec::new();
    for (n, a) in records.iter().enumerate() {
        for b in records.iter().skip(n + 1).filter(|b| b.kind == a.kind) {
            let waved = apart.contains(&(a.key.clone(), b.key.clone()));
            if offers.len() < 10 && !waved && alike(&a.kind, &a.key, &b.key) {
                // The shorter name is joined into the fuller one.
                let (from, to) = if a.key.len() <= b.key.len() { (a, b) } else { (b, a) };
                offers.push(json!({"from": from.id, "fromName": from.name, "to": to.id, "toName": to.name}));
            }
        }
    }
    let now = crate::now();
    let of = |kinds: &[&str]| -> Vec<Value> {
        let mut seen = HashSet::new();
        let mut found: Vec<&Claim> =
            claims.iter().filter(|c| c.state == "kept" && kinds.contains(&c.kind.as_str())).collect();
        // What has become old comes after what is current.
        found.sort_by_key(|c| staying::old(c, now));
        // One line can name two records. A list shows it once.
        found.into_iter().filter(|c| seen.insert((&c.source, c.start, &c.kind, &c.value, &c.says))).take(LISTED)
            .map(|c| view(ctx, c)).collect()
    };
    let pairs = |found: Vec<(&Claim, &Claim)>| -> Vec<Value> {
        found.into_iter().map(|(a, b)| json!({"a": view(ctx, a), "b": view(ctx, b)})).collect()
    };
    let disagreements = pairs(staying::disagreements(ctx, &claims)?);
    let twice = pairs(staying::twice(ctx, &claims)?);
    let mut dates = of(&["date"]);
    dates.sort_by(|a, b| a["value"].as_str().cmp(&b["value"].as_str()));
    let waiting: Vec<Value> = claims.iter().filter(|c| c.state == "waiting").map(|c| view(ctx, c)).collect();
    let concluded: Vec<Value> =
        claims.iter().filter(|c| c.state == "kept" && !c.says.is_empty()).take(LISTED).map(|c| view(ctx, c)).collect();
    let listed: Vec<Value> = records
        .iter()
        .map(|r| {
            let sentences: HashSet<(&str, i64, &str, &str)> =
                r.claims.iter().map(|c| (c.source.as_str(), c.start, c.text.as_str(), c.says.as_str())).collect();
            json!({"id": r.id, "kind": r.kind, "name": r.name, "claims": sentences.len()})
        })
        .collect();
    let replaced = replaced(ctx, &claims, None);
    Ok(json!({"replaced": replaced, "records": listed, "decisions": of(&["decision"]), "promises": of(&["promise"]), "dates": dates,
        "waiting": waiting, "concluded": concluded, "offers": offers, "disagreements": disagreements, "twice": twice}))
}

/// The lines the reader chose against: all of them, or those of one record. A line shows once.
fn replaced(ctx: &Ctx, claims: &[Claim], under: Option<&str>) -> Vec<Value> {
    let mut seen = HashSet::new();
    claims
        .iter()
        .filter(|c| c.state == "replaced" && under.is_none_or(|key| c.record.as_ref().is_some_and(|r| r.3 == key)))
        .filter(|c| seen.insert((&c.source, c.start)))
        .map(|c| view(ctx, c))
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    id: Id,
    /// A day as `2026-03-14`: the page as it was known then.
    #[serde(default)]
    on: Line,
}

/// The key a record of the reader stands under, when they can see anything about it.
fn under(records: &[Listed], claims: &[Claim], id: &str) -> Result<String> {
    let own = claims.iter().filter_map(|c| c.record.as_ref()).find(|r| r.0 == id);
    let found = own.map(|r| r.3.clone()).filter(|key| records.iter().any(|r| &r.key == key));
    found.ok_or_else(|| crate::Error::new(404, "Nothing is known under this name any more."))
}

fn page(ctx: &Ctx, p: Open) -> Result<Value> {
    let until = match p.on.is_empty() {
        true => None,
        false => {
            let day = chrono::NaiveDate::parse_from_str(&p.on, "%Y-%m-%d").ok();
            let day = day.and_then(|day| day.and_hms_milli_opt(23, 59, 59, 999));
            let day = day.ok_or_else(|| crate::Error::new(422, "Choose a day."))?;
            Some(day.and_utc().timestamp_millis())
        }
    };
    // Who the page is about is read from what is known today, so that a day before that shows the name and no lines.
    let now = visible(ctx)?;
    let now_records = grouped(&now);
    let key_of = under(&now_records, &now, &p.id)?;
    let Some(found) = now_records.iter().find(|r| r.key == key_of) else { unreachable!("found above") };
    let claims = visible_at(ctx, until)?;
    let records = grouped(&claims);
    let joins = joined(ctx)?;
    let mut also: Vec<Value> = Vec::new();
    for from in joins.keys().filter(|from| resolve(&joins, from) == key_of) {
        also.push(json!({"key": from}));
    }
    let at = until.unwrap_or_else(crate::now);
    let mut current: Vec<&Claim> = records.iter().find(|r| r.key == key_of).map(|r| r.claims.clone()).unwrap_or_default();
    current.sort_by_key(|c| staying::old(c, at));
    // One row for each sentence, with all that it says.
    let mut at_line: HashMap<(&str, i64, &str, &str), usize> = HashMap::new();
    let mut lines: Vec<Value> = Vec::new();
    for claim in current {
        let n = *at_line.entry((&claim.source, claim.start, &claim.text, &claim.says)).or_insert_with(|| {
            let mut line = view(ctx, claim);
            line["types"] = json!([]);
            lines.push(line);
            lines.len() - 1
        });
        let types = lines[n]["types"].as_array_mut().expect("types");
        if !types.iter().any(|kind| kind == claim.kind.as_str()) {
            types.push(json!(claim.kind));
        }
    }
    let replaced = replaced(ctx, &claims, Some(&key_of));
    Ok(json!({"id": found.id, "kind": found.kind, "name": found.name, "claims": lines, "joined": also,
        "replaced": replaced, "on": p.on.to_string()}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    from: Id,
    to: Id,
    /// False says that they are not the same, and ends the offer.
    #[serde(default = "yes")]
    same: bool,
}

fn yes() -> bool {
    true
}

/// Joining is the reader's own way of seeing: the sources and what others see stay as they are.
fn join(ctx: &Ctx, p: Join) -> Result<Value> {
    let claims = visible(ctx)?;
    let records = grouped(&claims);
    let (from, to) = (under(&records, &claims, &p.from)?, under(&records, &claims, &p.to)?);
    valid(from != to, "These are one already.")?;
    let mut pair = [from, to];
    if !p.same {
        // Offers look the pair up in the order of the list, which may be either.
        ctx.db.execute("INSERT OR REPLACE INTO record_joins VALUES(?,?,?,?,0)", params![ctx.wid, ctx.actor, pair[1], pair[0]])?;
    }
    let [from, to] = &mut pair;
    ctx.db.execute("INSERT OR REPLACE INTO record_joins VALUES(?,?,?,?,?)", params![ctx.wid, ctx.actor, &*from, &*to, p.same])?;
    ctx.touch()?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unjoin {
    key: Line,
}

fn unjoin(ctx: &Ctx, p: Unjoin) -> Result<Value> {
    let gone = ctx.db.execute(
        "DELETE FROM record_joins WHERE workspace=? AND person=? AND from_key=? AND same",
        params![ctx.wid, ctx.actor, &*p.key],
    )?;
    require(gone > 0, 404, "These are not joined.")?;
    ctx.touch()?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    id: Id,
    keep: bool,
}

/// What a model concluded counts only once the person accepts it.
fn review(ctx: &Ctx, p: Review) -> Result<Value> {
    let claims = visible(ctx)?;
    let waiting = claims.iter().any(|c| c.id == *p.id && c.state == "waiting" && c.owner == ctx.actor);
    require(waiting, 404, "This isn’t waiting any more.")?;
    let state = if p.keep { "kept" } else { "rejected" };
    ctx.db.execute("UPDATE claims SET state=?,confirmed_on=? WHERE id=?", params![state, crate::now(), &*p.id])?;
    ctx.touch()?;
    Ok(Value::Null)
}

// Where else claims are used.

/// The kinds of claim an area of the Brain can be drafted from.
fn suits(area: &str) -> &'static [&'static str] {
    match area {
        "Business" => &["amount", "offer"],
        "People" => &["role"],
        "Customers" => &["customers", "market"],
        "Learnings" => &["decision", "promise"],
        _ => &[],
    }
}

/// The records of the Brain, filed elsewhere, that say something an area can be drafted from.
pub(crate) fn material(ctx: &Ctx, agent: &Entry, area: &str) -> Result<Vec<Entry>> {
    let mut statement = ctx.db.prepare_cached(
        "SELECT DISTINCT source,type FROM claims WHERE workspace=? AND store='knowledge' AND state='kept'",
    )?;
    let rows = statement.query_map([&ctx.wid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let wanted: HashSet<String> =
        rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter(|row| suits(area).contains(&row.1.as_str())).map(|row| row.0).collect();
    let mut out = Vec::new();
    for id in wanted {
        if let Some(item) = ctx.load(&id)?
            && ctx.visible(&item)?
            && !item.has("agent")
            && brain::permitted(ctx, &item, &agent.id, None)?
        {
            out.push(item);
        }
    }
    Ok(out)
}

/// The areas that can be drafted from claims although nothing is filed in them.
fn present(ctx: &Ctx, items: &mut Vec<Value>) -> Result<()> {
    let lead = crate::agents::lead(ctx)?;
    let mut areas = Vec::new();
    for area in ["Business", "People", "Customers", "Learnings"] {
        if !material(ctx, &lead, area)?.is_empty() {
            areas.push(area);
        }
    }
    if !areas.is_empty() {
        items.push(json!({"kind": "recordAreas", "id": "record-areas", "version": 0, "scope": "workspace", "areas": areas}));
    }
    Ok(())
}

/// The records of one person as the mind graph draws them: id, name, kind and the notes and meetings
/// that say something about each.
pub fn drawn(store: &Store, person: &str) -> Result<Vec<Dot>> {
    let session = store.read(|db| workspaces::session(db, person))?;
    let mut out: Vec<Dot> = Vec::new();
    for workspace in session["workspaces"].as_array().into_iter().flatten().filter_map(|w| w["id"].as_str()) {
        store.view(workspace, person, |ctx| {
            let claims = visible(ctx)?;
            for record in grouped(&claims) {
                let sources = record.claims.iter().filter(|c| c.store != "knowledge").map(|c| c.source.clone());
                let at = out.iter().position(|known| key(&known.1) == record.key).unwrap_or_else(|| {
                    out.push((record.id.clone(), record.name.clone(), record.kind.clone(), Vec::new()));
                    out.len() - 1
                });
                for source in sources {
                    if !out[at].3.contains(&source) {
                        out[at].3.push(source);
                    }
                }
            }
            Ok(())
        })?;
    }
    Ok(out)
}

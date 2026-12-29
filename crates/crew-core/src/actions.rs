//! The record of what was approved, sent and changed. Rows are only added, each holds the hash of
//! the one before, and the newest is also kept in the Keychain, so a changed or cut record is
//! noticed. It never holds words, keys or file contents: only a hash of the arguments.
//!
//! The Keychain is read and written only after a transaction ends, never while the database is
//! locked. What cannot be read is unknown, not absent: then nothing is concluded from it.

use std::cell::RefCell;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

use guard::secrets;
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, Row as Sql, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Ctx, Error, Module, Result, Store, now, uid, valid};

pub static MODULE: Module = Module {
    name: "actions",
    migrations: &[
        ("actions", include_str!("../migrations/actions.sql")),
        ("actions_uncompared", include_str!("../migrations/actions_uncompared.sql")),
    ],
    tick: Some(|db, _, at| prune(db, at)),
    ..Module::NONE
};

const UNRECORDED: &str = "Mercury could not write this into the record of actions, so it was not done.";
pub(crate) const DAY: i64 = 24 * 60 * 60 * 1000;
/// How long rows stay unless the person chooses otherwise.
pub const KEPT_DAYS: i64 = 365;
/// Says which database holds the record of a vault. Kept in the vault's state folder.
const POINTER: &str = "record-home.json";

/// One thing that happened, as the caller knows it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Act<'a> {
    /// `approval`, `refusal`, `send`, `command`, `file change`, `web read`, `sync`,
    /// `company push`, `assistant call`, `screen action`, `sign-in`, `disconnect`, `setting`, `lock`,
    /// `unlock`, `restore`, `account deletion`, `break`, `check` or `confirmed`.
    pub kind: &'a str,
    pub agent: &'a str,
    pub model: &'a str,
    /// A host or an app. A whole address is cut down to its host.
    pub destination: &'a str,
    /// Only their SHA-256 is kept.
    pub arguments: Option<&'a Value>,
    pub decision: &'a str,
    pub outcome: &'a str,
    /// Zero for now.
    pub at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub seq: i64,
    pub at: i64,
    pub person: String,
    pub agent: String,
    pub model: String,
    pub kind: String,
    pub destination: String,
    pub arguments: String,
    pub decision: String,
    pub outcome: String,
    pub previous: String,
    pub chain: String,
}

impl Row {
    fn hash(&self) -> String {
        let fields = json!([
            self.person,
            self.seq,
            self.at,
            self.agent,
            self.model,
            self.kind,
            self.destination,
            self.arguments,
            self.decision,
            self.outcome,
            self.previous
        ]);
        sha(&fields.to_string())
    }

    fn read(r: &Sql) -> rusqlite::Result<Self> {
        Ok(Self {
            seq: r.get("seq")?,
            at: r.get("at")?,
            person: r.get("person")?,
            agent: r.get("agent")?,
            model: r.get("model")?,
            kind: r.get("kind")?,
            destination: r.get("destination")?,
            arguments: r.get("arguments")?,
            decision: r.get("decision")?,
            outcome: r.get("outcome")?,
            previous: r.get("previous")?,
            chain: r.get("chain")?,
        })
    }
}

fn sha(text: &str) -> String {
    digest(&SHA256, text.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn destination(raw: &str) -> String {
    if raw.contains("://") {
        let url = url::Url::parse(raw).ok();
        return url.and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
    }
    raw.chars().take(120).collect()
}

// ---- What is kept outside the database ----

/// The newest row and the oldest, as the Keychain remembers them.
#[derive(Serialize, Deserialize)]
struct Anchor {
    first: i64,
    last: i64,
    head: String,
}

fn database(db: &Connection) -> Result<PathBuf> {
    let path = db.path().filter(|path| !path.is_empty());
    path.map(PathBuf::from).ok_or_else(|| Error::new(500, UNRECORDED))
}

fn folder(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new("."))
}

/// The Keychain account of `name` for this database alone.
fn account(path: &Path, name: &str) -> String {
    secrets::vault_account(&path.join(name), "record")
}

/// Where the sealed value goes when the Keychain is not used.
fn beside(path: &Path, account: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(account);
    name.into()
}

/// What is kept cannot be told: the Keychain is locked, or the sealed copy cannot be opened.
#[derive(Debug)]
struct Unknown;

type Held<T> = std::result::Result<Option<T>, Unknown>;

fn keep(path: &Path, name: &str, value: &str) -> Result<()> {
    let account = account(path, name);
    let sealed = secrets::seal_secret(folder(path), &account, value).map_err(|why| Error::new(500, why))?;
    one_copy(&beside(path, &account), &account, &sealed, drop_item)
}

/// Only one of the Keychain item and the file beside the database may live: the one written last.
fn one_copy(file: &Path, account: &str, sealed: &str, drop_item: fn(&str) -> bool) -> Result<()> {
    let done = if sealed.starts_with("keychain:") {
        match fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    } else {
        let written = workspace_core::write_private(file, sealed.as_bytes()).map_err(std::io::Error::other);
        written.and_then(|()| {
            // An item that stays would be read before the file, and it holds the older value.
            if drop_item(account) { Ok(()) } else { Err(std::io::ErrorKind::PermissionDenied.into()) }
        })
    };
    done.map_err(|_| Error::new(500, UNRECORDED))
}

/// Deletes the Keychain item, and says whether it is certainly gone.
fn drop_item(account: &str) -> bool {
    secrets::delete_secret(account);
    matches!(secrets::keychain_item(account), Ok(None))
}

fn kept(path: &Path, name: &str) -> Held<String> {
    let account = account(path, name);
    let item = secrets::keychain_item(&account);
    if let Ok(Some(value)) = item {
        return Ok(Some(value));
    }
    match fs::read_to_string(beside(path, &account)) {
        // Anything else would be taken as plain text, which anyone could write.
        Ok(sealed) if sealed.starts_with("rain-lock-v1:") => {
            secrets::open_secret(folder(path), &account, &sealed).map(Some).map_err(|_| Unknown)
        }
        Ok(_) => Err(Unknown),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => item.map_err(|_| Unknown),
        Err(_) => Err(Unknown),
    }
}

fn anchor(path: &Path, person: &str) -> Held<Anchor> {
    let kept = kept(path, person)?;
    kept.map(|text| serde_json::from_str(&text).map_err(|_| Unknown)).transpose()
}

fn keep_anchor(path: &Path, person: &str, anchor: &Anchor) -> Result<()> {
    keep(path, person, &serde_json::to_string(anchor)?)
}

fn home(db: &Connection) -> Result<Option<String>> {
    Ok(db.query_row("SELECT computer FROM action_record_home", [], |r| r.get(0)).optional()?)
}

// ---- Adding rows ----

/// What a transaction changed in one person's record.
struct Change {
    path: PathBuf,
    person: String,
    /// The number of the first row it added.
    added: Option<i64>,
    /// Old rows are due to go, counted from this time.
    prune: Option<i64>,
    /// Every row was removed with the account.
    forgotten: bool,
}

thread_local! {
    static CHANGED: RefCell<Vec<Change>> = const { RefCell::new(Vec::new()) };
}

fn changed(path: &Path, person: &str, set: impl FnOnce(&mut Change)) {
    CHANGED.with_borrow_mut(|all| {
        let known = all.iter().position(|change| change.path == path && change.person == person);
        let at = known.unwrap_or_else(|| {
            let (path, person) = (path.into(), person.into());
            all.push(Change { path, person, added: None, prune: None, forgotten: false });
            all.len() - 1
        });
        set(&mut all[at]);
    });
}

/// Called when a transaction ends. Only what was committed is compared with and remembered in the
/// Keychain, so a write that is rolled back never looks like a cut record.
pub(crate) fn ended(db: &Connection, committed: bool) {
    let all = CHANGED.take();
    if !committed {
        return;
    }
    for change in all {
        let done = (|| -> Result<()> {
            if change.forgotten {
                let account = account(&change.path, &change.person);
                secrets::delete_secret(&account);
                let _ = fs::remove_file(beside(&change.path, &account));
            }
            if let Some(first) = change.added {
                reconcile(db, &change.person, Some(first - 1), false)?;
            }
            change.prune.map_or(Ok(()), |at| remove_old(db, &change.person, at))
        })();
        if let Err(error) = done {
            tracing::error!("record of actions: {error}");
        }
    }
}

struct Tip {
    first: i64,
    last: i64,
    head: String,
}

fn tip(db: &Connection, person: &str) -> Result<Option<Tip>> {
    let sql = "SELECT (SELECT MIN(seq) FROM action_record WHERE person=?1),seq,chain FROM action_record \
               WHERE person=?1 ORDER BY seq DESC LIMIT 1";
    let tip = db.query_row(sql, [person], |r| Ok(Tip { first: r.get(0)?, last: r.get(1)?, head: r.get(2)? }));
    Ok(tip.optional()?)
}

/// Adds a row, numbered after `after` at least, and returns its number.
fn insert(db: &Connection, person: &str, act: &Act, after: i64) -> Result<i64> {
    let tip = tip(db, person)?;
    let mut row = Row {
        seq: tip.as_ref().map_or(0, |tip| tip.last).max(after) + 1,
        at: if act.at == 0 { now() } else { act.at },
        person: person.into(),
        agent: act.agent.into(),
        model: act.model.into(),
        kind: act.kind.into(),
        destination: destination(act.destination),
        arguments: act.arguments.map_or_else(String::new, |value| sha(&value.to_string())),
        decision: act.decision.into(),
        outcome: act.outcome.into(),
        previous: tip.map_or_else(String::new, |tip| tip.head),
        chain: String::new(),
    };
    row.chain = row.hash();
    db.prepare_cached("INSERT INTO action_record VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")?.execute(params![
        row.person,
        row.seq,
        row.at,
        row.agent,
        row.model,
        row.kind,
        row.destination,
        row.arguments,
        row.decision,
        row.outcome,
        row.previous,
        row.chain
    ])?;
    Ok(row.seq)
}

/// Adds a row inside the caller's transaction. A caller about to act outside stops on an error.
pub fn append(db: &Connection, person: &str, act: &Act) -> Result<()> {
    let written = database(db).and_then(|path| {
        let seq = insert(db, person, act, 0)?;
        changed(&path, person, |change| change.added = Some(change.added.map_or(seq, |first| first.min(seq))));
        Ok(())
    });
    written.map_err(|error| {
        tracing::error!("record of actions: {error}");
        Error::new(500, UNRECORDED)
    })
}

pub fn add(ctx: &Ctx, act: &Act) -> Result<()> {
    append(ctx.db, &ctx.actor, act)
}

/// [`append`] in a transaction of its own, for code that has no open one.
pub fn append_at(path: &Path, person: &str, act: &Act) -> Result<()> {
    if !path.is_file() {
        return Ok(());
    }
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(8))?;
    db.execute_batch("BEGIN IMMEDIATE")?;
    let done = (|| -> Result<()> {
        // A deleted account gets no new record.
        if db.prepare("SELECT 1 FROM accounts WHERE address=?")?.exists([person])? {
            append(&db, person, act)?;
        }
        Ok(db.execute_batch("COMMIT")?)
    })();
    if done.is_err() && !db.is_autocommit() {
        db.execute_batch("ROLLBACK")?;
    }
    ended(&db, done.is_ok());
    done
}

// ---- Comparing with the Keychain ----

/// One comparison or removal at a time, so that none remembers what another has just changed. The
/// lock is a file beside the database, because the MCP server writes it from a process of its own.
fn alone(path: &Path) -> Result<File> {
    let lock = fs::OpenOptions::new().create(true).append(true).open(beside(path, "record-lock"));
    lock.and_then(|file| file.lock().map(|()| file)).map_err(|_| Error::new(500, UNRECORDED))
}

/// The first row that was added while the Keychain could not be read, if none was compared since.
fn uncompared(db: &Connection, person: &str) -> Result<Option<i64>> {
    let sql = "SELECT seq FROM action_record_uncompared WHERE person=?";
    Ok(db.query_row(sql, [person], |r| r.get(0)).optional()?)
}

const ELSEWHERE: &str = "This record came from another computer. How many entries are missing cannot be told.";
const UNCOUNTED: &str = " How many entries are missing cannot be told.";
const OLDER: &str =
    "The file is older than the record on this Mac: a restore, a crash or a change by hand.";
const NO_VALUE: &str = "There was no check value for this record: a crash, or someone removed it. \
    How many entries are missing cannot be told.";
const UNREAD: &str = "Mercury could not read the check values of this record for a while.";
const BROKEN: &str = "Entries were removed or changed before this one.";

/// What the committed rows lack of what the Keychain remembers, as the kind and words of a row.
/// `before` is the newest row from before the transaction that just ended.
fn missing(db: &Connection, person: &str, anchor: &Anchor, before: i64) -> Result<Option<(&'static str, String)>> {
    let first = tip(db, person)?.map(|tip| tip.first);
    if first.is_some_and(|first| first > anchor.first) {
        return Ok(Some(("break", BROKEN.into())));
    }
    let sql = "SELECT chain FROM action_record WHERE person=? AND seq=?";
    let chain: Option<String> = db.query_row(sql, params![person, anchor.last], |r| r.get(0)).optional()?;
    let since = uncompared(db, person)?.filter(|since| *since <= anchor.last);
    Ok(match chain {
        Some(chain) if chain == anchor.head => None,
        // Entries written meanwhile took the numbers of the missing ones.
        _ if since.is_some() => {
            let since = since.unwrap_or_default();
            let lost = anchor.last - since + 1;
            let outcome = format!("{UNREAD} Nothing was compared from entry {since} on. {lost} newer entries are not in it.");
            Some(("check", outcome))
        }
        // It was there before and reads otherwise now.
        Some(_) if anchor.last <= before => Some(("break", BROKEN.into())),
        _ => {
            let lost = anchor.last - before;
            let lost = match lost > 0 {
                true => format!(" {lost} newer entries are not in it."),
                false => UNCOUNTED.into(),
            };
            Some(("check", format!("{OLDER}{lost}")))
        }
    })
}

/// Compares the committed rows with what the Keychain remembers, says in the record what is missing
/// and remembers the newest row. `false` when the Keychain cannot be read: then only a restore that
/// Mercury did itself is written down. Never call it inside a transaction.
fn reconcile(db: &Connection, person: &str, before: Option<i64>, restored: bool) -> Result<bool> {
    debug_assert!(db.is_autocommit());
    let path = database(db)?;
    let _alone = alone(&path)?;
    // Read first: whatever they promise is committed by now.
    let known = anchor(&path, person).and_then(|anchor| Ok((anchor, kept(&path, "computer")?)));
    db.execute_batch("BEGIN IMMEDIATE")?;
    let found = (|| -> Result<Option<(String, bool)>> {
        let last = tip(db, person)?.map_or(0, |tip| tip.last);
        let before = before.unwrap_or(last).min(last);
        let Ok((anchor, computer)) = &known else {
            let sql = "INSERT INTO action_record_uncompared VALUES(?,?) \
                       ON CONFLICT(person) DO UPDATE SET seq=MIN(seq,excluded.seq)";
            db.execute(sql, params![person, before + 1])?;
            if restored && before > 0 {
                let outcome = "A backup was restored. How many entries are not in it cannot be told.";
                insert(db, person, &Act { kind: "restore", outcome, ..Act::default() }, 0)?;
            }
            return Ok(None);
        };
        let seen = anchor.as_ref().map_or(0, |anchor| anchor.last);
        let home = home(db)?;
        let finding = if anchor.is_none() && before > 0 && home.is_some() && home != *computer {
            Some(("restore", ELSEWHERE.to_string()))
        } else if restored && (before > 0 || seen > 0) {
            let lost = seen - before;
            let lost = match lost > 0 {
                true => format!(" {lost} newer entries are not in it."),
                // With no check value there is nothing to count from.
                false if anchor.is_none() => UNCOUNTED.into(),
                false => String::new(),
            };
            Some(("restore", format!("A backup was restored.{lost}")))
        } else {
            match anchor {
                Some(anchor) if anchor.last > 0 => missing(db, person, anchor, before)?,
                None if before > 0 => Some(("check", NO_VALUE.to_string())),
                _ => None,
            }
        };
        if let Some((kind, outcome)) = finding {
            insert(db, person, &Act { kind, outcome: &outcome, ..Act::default() }, seen)?;
        }
        let here = computer.clone().unwrap_or_else(uid);
        if home.as_ref() != Some(&here) {
            db.execute("INSERT OR REPLACE INTO action_record_home VALUES(1,?)", [&here])?;
        }
        Ok(Some((here, uncompared(db, person)?.is_some())))
    })()
    .and_then(|here| {
        db.execute_batch("COMMIT")?;
        Ok(here)
    });
    if found.is_err() && !db.is_autocommit() {
        db.execute_batch("ROLLBACK")?;
    }
    let (Some((here, marked)), Ok((old, computer))) = (found?, known) else { return Ok(false) };
    if computer.is_none() {
        keep(&path, "computer", &here)?;
    }
    if let Some(tip) = tip(db, person)? {
        let same = old.is_some_and(|old| old.head == tip.head && old.first == tip.first);
        if !same {
            keep_anchor(&path, person, &Anchor { first: tip.first, last: tip.last, head: tip.head })?;
        }
    }
    if marked {
        db.execute("DELETE FROM action_record_uncompared WHERE person=?", [person])?;
    }
    Ok(true)
}

// ---- Places that know only the vault ----

#[derive(Serialize, Deserialize)]
struct Home {
    database: PathBuf,
    person: String,
}

fn pointer(vault: &Path) -> PathBuf {
    workspace_core::state::dir_for(vault).join(POINTER)
}

fn point(vault: &Path, home: &[u8]) {
    if let Err(error) = workspace_core::atomic_write(&pointer(vault), home) {
        tracing::error!("record of actions: {error}");
    }
}

/// From now on what happens with `vault` is recorded for `person` in `database`.
pub fn follow(vault: &Path, database: &Path, person: &str) {
    let home = Home { database: database.into(), person: person.into() };
    point(vault, &serde_json::to_vec(&home).unwrap_or_default());
}

/// Another vault was opened in the same Mercury.
pub fn carry(from: &Path, to: &Path) {
    if let Ok(home) = fs::read(pointer(from)) {
        point(to, &home);
    }
}

/// Records something done with a vault. A vault that no Mercury workspace has opened has no record.
pub fn outside(vault: &Path, act: &Act) -> Result<()> {
    let home = match fs::read(pointer(vault)) {
        Ok(home) => home,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(Error::new(500, UNRECORDED)),
    };
    let home: Home = serde_json::from_slice(&home).map_err(|_| Error::new(500, UNRECORDED))?;
    append_at(&home.database, &home.person, act)
}

/// [`outside`] for something that already happened, so that there is nothing left to stop.
pub fn noted(vault: &Path, act: &Act) {
    if let Err(error) = outside(vault, act) {
        tracing::error!("record of actions: {error}");
    }
}

// ---- Restores, age and deletion ----

fn people(db: &Connection) -> Result<Vec<String>> {
    let mut statement = db.prepare("SELECT address FROM accounts")?;
    let found = statement.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

/// At each start: a database from another computer, or one just restored, says so in its record.
pub(crate) fn opened(db: &Connection, restored: bool) -> Result<()> {
    let path = database(db)?;
    for person in people(db)? {
        // Nothing to say for someone who has no record yet.
        if !matches!(anchor(&path, &person), Ok(None)) || tip(db, &person)?.is_some() {
            reconcile(db, &person, None, restored)?;
        }
    }
    Ok(())
}

pub(crate) fn days(db: &Connection, person: &str) -> Result<i64> {
    let sql = "SELECT days FROM action_record_keep WHERE person=?";
    Ok(db.query_row(sql, [person], |r| r.get(0)).optional()?.unwrap_or(KEPT_DAYS))
}

/// Notes whose old rows are due to go. They are removed once this transaction has ended.
pub fn prune(db: &Connection, at: i64) -> Result<()> {
    let sql = "SELECT a.person FROM (SELECT person,MIN(seq) AS seq,COUNT(*) AS rows FROM action_record \
               GROUP BY person) f JOIN action_record a ON a.person=f.person AND a.seq=f.seq \
               LEFT JOIN action_record_keep k ON k.person=a.person \
               WHERE f.rows>1 AND COALESCE(k.days,?1)>0 AND a.at<?2-COALESCE(k.days,?1)*?3";
    let old = db
        .prepare_cached(sql)?
        .query_map(params![KEPT_DAYS, at, DAY], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for person in old {
        changed(&database(db)?, &person, |change| change.prune = Some(at));
    }
    Ok(())
}

/// Removes rows older than the person keeps them, from the old end only. The newest row stays.
fn remove_old(db: &Connection, person: &str, at: i64) -> Result<()> {
    let path = database(db)?;
    let _alone = alone(&path)?;
    let sql = "SELECT COALESCE((SELECT MIN(seq) FROM action_record WHERE person=?1 AND at>=?2),\
               (SELECT MAX(seq) FROM action_record WHERE person=?1))";
    let first: i64 = db.query_row(sql, params![person, at - days(db, person)? * DAY], |r| r.get(0))?;
    let Ok(Some(mut anchor)) = anchor(&path, person) else { return Ok(()) };
    let last = tip(db, person)?.map_or(0, |tip| tip.last);
    // Rows that are already missing stay noticed.
    if anchor.last < first || anchor.first >= first || missing(db, person, &anchor, last)?.is_some() {
        return Ok(());
    }
    // Remembered first: should the removal not be saved, extra old rows are no alarm.
    anchor.first = first;
    keep_anchor(&path, person, &anchor)?;
    db.execute("DELETE FROM action_record WHERE person=? AND seq<?", params![person, first])?;
    Ok(())
}

/// 0 keeps everything. Otherwise at least 30 days.
pub fn set_days(db: &Connection, person: &str, days: i64) -> Result<()> {
    valid(days == 0 || (30..=36_500).contains(&days), "Keep the record for at least 30 days, or forever.")?;
    db.execute("INSERT OR REPLACE INTO action_record_keep VALUES(?,?)", params![person, days])?;
    let outcome = if days == 0 { "Kept forever".into() } else { format!("Kept for {days} days") };
    append(db, person, &Act { kind: "setting", destination: "Record of actions", outcome: &outcome, ..Act::default() })
}

/// The record is the person's own data and goes with their account.
pub(crate) fn forget(db: &Connection, person: &str) -> Result<()> {
    db.execute("DELETE FROM action_record WHERE person=?", [person])?;
    db.execute("DELETE FROM action_record_keep WHERE person=?", [person])?;
    db.execute("DELETE FROM action_record_uncompared WHERE person=?", [person])?;
    changed(&database(db)?, person, |change| change.forgotten = true);
    Ok(())
}

// ---- Reading and checking ----

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Filter {
    /// Times in milliseconds.
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub kind: Option<String>,
    /// The `next` of the page before.
    pub before: Option<i64>,
    pub limit: Option<i64>,
}

/// Newest first, one page at a time.
pub fn list(db: &Connection, person: &str, filter: &Filter) -> Result<Value> {
    let limit = filter.limit.unwrap_or(100).clamp(1, 500);
    let sql = "SELECT * FROM action_record WHERE person=?1 AND (?2 IS NULL OR at>=?2) AND (?3 IS NULL OR at<=?3) \
               AND (?4 IS NULL OR kind=?4) AND (?5 IS NULL OR seq<?5) ORDER BY seq DESC LIMIT ?6";
    let mut rows = db
        .prepare(sql)?
        .query_map(params![person, filter.from, filter.to, filter.kind, filter.before, limit + 1], Row::read)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next = more.then(|| rows.last().map(|row| row.seq)).flatten();
    Ok(json!({"entries": rows, "next": next, "days": days(db, person)?}))
}

fn all(db: &Connection, person: &str) -> Result<Vec<Row>> {
    let mut statement = db.prepare("SELECT * FROM action_record WHERE person=? ORDER BY seq")?;
    let rows = statement.query_map([person], Row::read)?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub ok: bool,
    pub entries: usize,
    pub problems: Vec<String>,
    /// Things worth knowing that are no sign of tampering.
    pub notes: Vec<String>,
    /// Restores and missing entries. They stay in the result after the person confirmed them.
    pub gaps: Vec<Gap>,
    /// What the person is asked to confirm once.
    pub confirm: Vec<Question>,
    /// The Keychain could not be read, so missing rows would go unnoticed.
    pub unchecked: bool,
}

#[derive(Debug, Serialize)]
pub struct Question {
    pub entry: i64,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Gap {
    pub entry: i64,
    /// When it was noticed.
    pub at: i64,
    pub text: String,
    /// Who confirmed it and when. A restore is not asked about.
    pub by: Option<String>,
    pub confirmed: Option<i64>,
}

/// The entry a `confirmed` row answers, with every one before it.
fn answers(row: &Row) -> Option<i64> {
    let entry = (row.kind == "confirmed" && row.hash() == row.chain).then(|| row.decision.parse().ok())?;
    entry.filter(|entry| *entry < row.seq)
}

/// The `check` rows that no later row confirms.
fn waiting(rows: &[Row]) -> Vec<Question> {
    let answered = rows.iter().filter_map(answers).max().unwrap_or(0);
    let open = rows.iter().filter(|row| row.kind == "check" && row.seq > answered);
    open.map(|row| Question { entry: row.seq, text: row.outcome.clone() }).collect()
}

fn checked(rows: &[Row], unchecked: bool) -> Check {
    let (mut problems, mut notes) = (Vec::new(), Vec::new());
    let mut before: Option<&Row> = None;
    for row in rows {
        if row.hash() != row.chain {
            problems.push(format!("Entry {} was changed.", row.seq));
        }
        // A row that explains missing ones may follow a gap in the numbers.
        let explains = matches!(row.kind.as_str(), "restore" | "break" | "check");
        if let Some(before) = before {
            if row.previous != before.chain {
                problems.push(format!("The link before entry {} is broken.", row.seq));
            } else if row.seq != before.seq + 1 && !explains {
                problems.push(format!("Entries between {} and {} were removed.", before.seq, row.seq));
            }
        }
        if row.kind == "break" {
            problems.push(format!("Entries were removed or changed before entry {}.", row.seq));
        }
        before = Some(row);
    }
    if unchecked {
        notes.push("The check value could not be read from the Keychain, so missing entries cannot be seen.".into());
    }
    let confirm = waiting(rows);
    let noticed = rows.iter().filter(|row| matches!(row.kind.as_str(), "restore" | "check"));
    let gaps = noticed
        .filter(|row| !confirm.iter().any(|open| open.entry == row.seq))
        .map(|row| {
            let asked = row.kind == "check";
            let yes = rows.iter().find(|yes| asked && answers(yes).is_some_and(|entry| entry >= row.seq));
            let (by, confirmed) = (yes.map(|yes| yes.person.clone()), yes.map(|yes| yes.at));
            Gap { entry: row.seq, at: row.at, text: row.outcome.clone(), by, confirmed }
        })
        .collect();
    let ok = problems.is_empty() && confirm.is_empty() && !unchecked;
    Check { ok, entries: rows.len(), problems, notes, gaps, confirm, unchecked }
}

fn compared(store: &Store, person: &str) -> Result<(Vec<Row>, Check)> {
    let read = store.apart(|db| reconcile(db, person, None, false))?;
    let rows = store.read(|db| all(db, person))?;
    let check = checked(&rows, !read);
    Ok((rows, check))
}

pub fn verify(store: &Store, person: &str) -> Result<Check> {
    Ok(compared(store, person)?.1)
}

/// The person has seen what `entry` asks about. The row stays.
pub fn confirm(db: &Connection, person: &str, entry: i64) -> Result<()> {
    let open = waiting(&all(db, person)?).iter().any(|question| question.entry == entry);
    valid(open, "There is nothing to confirm there.")?;
    let decision = entry.to_string();
    append(db, person, &Act { kind: "confirmed", decision: &decision, outcome: "Confirmed by you", ..Act::default() })
}

/// One JSON object per line, oldest first, and the result of the check as the last line.
pub fn export(store: &Store, person: &str) -> Result<String> {
    let (rows, check) = compared(store, person)?;
    let mut out = String::new();
    for row in &rows {
        out += &serde_json::to_string(row)?;
        out.push('\n');
    }
    out += &json!({"check": check}).to_string();
    out.push('\n');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_does_not_outlive_a_later_keychain_write() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("copy");
        one_copy(&file, "record_test", "rain-lock-v1:older", |_| true).unwrap();
        assert!(file.is_file());
        one_copy(&file, "record_test", "keychain:record_test", |_| true).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn a_keychain_item_that_stays_is_no_successful_write() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("copy");
        assert!(one_copy(&file, "record_test", "rain-lock-v1:newer", |_| false).is_err());
    }
}

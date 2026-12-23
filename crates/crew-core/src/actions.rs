//! The record of what was approved, sent and changed. Rows are only added, each holds the hash of
//! the one before, and the newest is also kept in the Keychain, so a changed or cut record is
//! noticed. It never holds words, keys or file contents: only a hash of the arguments.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use guard::secrets;
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, Row as Sql, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Ctx, Error, Module, Result, backup, now, uid, valid};

pub static MODULE: Module = Module {
    name: "actions",
    migrations: &[("actions", include_str!("../migrations/actions.sql"))],
    tick: Some(|db, _, at| prune(db, at)),
    ..Module::NONE
};

const UNRECORDED: &str = "Mercury could not write this into the record of actions, so it was not done.";
const DAY: i64 = 24 * 60 * 60 * 1000;
/// How long rows stay unless the person chooses otherwise.
pub const KEPT_DAYS: i64 = 365;
/// Says which database holds the record of a vault. Kept in the vault's state folder.
const POINTER: &str = "record-home.json";

/// One thing that happened, as the caller knows it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Act<'a> {
    /// `approval`, `refusal`, `send`, `command`, `file change`, `web read`, `sync`,
    /// `company push`, `assistant call`, `sign-in`, `disconnect`, `setting`, `lock`, `unlock`,
    /// `restore`, `account deletion` or `break`.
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

fn keep(path: &Path, name: &str, value: &str) -> Result<()> {
    let account = account(path, name);
    let sealed = secrets::seal_secret(folder(path), &account, value).map_err(|why| Error::new(500, why))?;
    if sealed.starts_with("rain-lock-v1:") {
        fs::write(beside(path, &account), sealed).map_err(|_| Error::new(500, UNRECORDED))?;
    }
    Ok(())
}

fn kept(path: &Path, name: &str) -> Option<String> {
    let account = account(path, name);
    if cfg!(target_os = "macos")
        && let Ok(value) = secrets::open_secret(folder(path), &account, &format!("keychain:{account}"))
    {
        return Some(value);
    }
    let sealed = fs::read_to_string(beside(path, &account)).ok()?;
    // Anything else would be taken as plain text, which anyone could write.
    if !sealed.starts_with("rain-lock-v1:") {
        return None;
    }
    secrets::open_secret(folder(path), &account, &sealed).ok()
}

fn anchor(path: &Path, person: &str) -> Option<Anchor> {
    serde_json::from_str(&kept(path, person)?).ok()
}

fn keep_anchor(path: &Path, person: &str, anchor: &Anchor) -> Result<()> {
    keep(path, person, &serde_json::to_string(anchor)?)
}

/// Notes on the database that it was written on this computer.
fn settle_here(db: &Connection, path: &Path) -> Result<()> {
    let here = match kept(path, "computer") {
        Some(here) => here,
        None => {
            let here = uid();
            keep(path, "computer", &here)?;
            here
        }
    };
    db.execute("INSERT OR REPLACE INTO action_record_home VALUES(1,?)", [here])?;
    Ok(())
}

fn from_elsewhere(db: &Connection, path: &Path) -> Result<bool> {
    let home: Option<String> = db.query_row("SELECT computer FROM action_record_home", [], |r| r.get(0)).optional()?;
    Ok(home.is_some_and(|home| kept(path, "computer") != Some(home)))
}

// ---- Adding rows ----

thread_local! {
    /// Records changed by the transaction of this thread, as `(database, person)`.
    static CHANGED: RefCell<Vec<(PathBuf, String)>> = const { RefCell::new(Vec::new()) };
}

fn touched(path: &Path, person: &str) -> bool {
    CHANGED.with_borrow(|all| all.iter().any(|(at, who)| at == path && who == person))
}

fn touch(path: &Path, person: &str) {
    if !touched(path, person) {
        CHANGED.with_borrow_mut(|all| all.push((path.into(), person.into())));
    }
}

/// Called when a transaction ends. Only what was committed is remembered in the Keychain, so a
/// write that is rolled back never looks like a cut record.
pub(crate) fn ended(db: &Connection, committed: bool) {
    let changed = CHANGED.take();
    if !committed {
        return;
    }
    for (path, person) in changed {
        let done = tip(db, &person).and_then(|tip| match tip {
            Some(tip) => keep_anchor(&path, &person, &Anchor { first: tip.first, last: tip.last, head: tip.head }),
            None => {
                let account = account(&path, &person);
                secrets::delete_secret(&account);
                let _ = fs::remove_file(beside(&path, &account));
                Ok(())
            }
        });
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

/// Whether the rows the Keychain remembers are still there.
fn holds(db: &Connection, person: &str, anchor: &Anchor) -> Result<bool> {
    let sql = "SELECT 1 FROM action_record WHERE person=?1 AND seq=?2 AND chain=?3 \
               AND (SELECT MIN(seq) FROM action_record WHERE person=?1)<=?4";
    let found = db.prepare_cached(sql)?.exists(params![person, anchor.last, anchor.head, anchor.first])?;
    Ok(found)
}

fn insert(db: &Connection, person: &str, act: &Act, after: i64) -> Result<()> {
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
    Ok(())
}

/// Before the first row of a transaction: says in the record itself when rows are missing, so that
/// adding to it never hides that. `restored` is set right after a backup was put back.
fn settle(db: &Connection, path: &Path, person: &str, restored: bool) -> Result<()> {
    let anchor = anchor(path, person);
    let tip = tip(db, person)?;
    let restored = restored || backup::runs_to_stop(path);
    let elsewhere = anchor.is_none() && tip.is_some() && from_elsewhere(db, path)?;
    let missing = match &anchor {
        Some(anchor) => anchor.last > 0 && !holds(db, person, anchor)?,
        None => tip.is_some(),
    };
    if anchor.is_none() {
        settle_here(db, path)?;
    }
    let seen = anchor.as_ref().map_or(0, |anchor| anchor.last);
    let lost = seen - tip.as_ref().map_or(0, |tip| tip.last);
    let (kind, outcome) = if elsewhere {
        ("restore", "This record came from another computer.".to_string())
    } else if restored && (tip.is_some() || anchor.is_some()) {
        let lost = if lost > 0 { format!(" {lost} newer entries are not in it.") } else { String::new() };
        ("restore", format!("A backup was restored.{lost}"))
    } else if missing {
        ("break", "Entries were removed or changed before this one.".to_string())
    } else {
        return Ok(());
    };
    insert(db, person, &Act { kind, outcome: &outcome, ..Act::default() }, seen)?;
    touch(path, person);
    Ok(())
}

fn write(db: &Connection, person: &str, act: &Act) -> Result<()> {
    let path = database(db)?;
    if !touched(&path, person) {
        settle(db, &path, person, false)?;
    }
    insert(db, person, act, 0)?;
    touch(&path, person);
    Ok(())
}

/// Adds a row inside the caller's transaction. A caller about to act outside stops on an error.
pub fn append(db: &Connection, person: &str, act: &Act) -> Result<()> {
    write(db, person, act).map_err(|error| {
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
    let file = pointer(vault);
    let written = fs::create_dir_all(folder(&file)).and_then(|()| fs::write(&file, home));
    if let Err(error) = written {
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
        if anchor(&path, &person).is_some() || tip(db, &person)?.is_some() {
            settle(db, &path, &person, restored)?;
        }
    }
    Ok(())
}

fn days(db: &Connection, person: &str) -> Result<i64> {
    let sql = "SELECT days FROM action_record_keep WHERE person=?";
    Ok(db.query_row(sql, [person], |r| r.get(0)).optional()?.unwrap_or(KEPT_DAYS))
}

/// Removes rows older than each person keeps them, from the old end only. The newest row stays.
pub fn prune(db: &Connection, at: i64) -> Result<()> {
    let sql = "SELECT a.person,COALESCE(k.days,?1) FROM (SELECT person,MIN(seq) AS seq FROM action_record \
               GROUP BY person) f JOIN action_record a ON a.person=f.person AND a.seq=f.seq \
               LEFT JOIN action_record_keep k ON k.person=a.person \
               WHERE COALESCE(k.days,?1)>0 AND a.at<?2-COALESCE(k.days,?1)*?3";
    let old = db
        .prepare_cached(sql)?
        .query_map(params![KEPT_DAYS, at, DAY], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (person, days) in old {
        let sql = "SELECT COALESCE((SELECT MIN(seq) FROM action_record WHERE person=?1 AND at>=?2),\
                   (SELECT MAX(seq) FROM action_record WHERE person=?1))";
        let first: i64 = db.query_row(sql, params![person, at - days * DAY], |r| r.get(0))?;
        let path = database(db)?;
        let Some(mut anchor) = anchor(&path, &person) else {
            continue;
        };
        // Rows that are already missing stay noticed.
        if anchor.last < first || anchor.first >= first || !holds(db, &person, &anchor)? {
            continue;
        }
        // Remembered first: should the removal not be saved, extra old rows are no alarm.
        anchor.first = first;
        keep_anchor(&path, &person, &anchor)?;
        db.execute("DELETE FROM action_record WHERE person=? AND seq<?", params![person, first])?;
    }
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
    touch(&database(db)?, person);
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
}

fn checked(db: &Connection, person: &str, rows: &[Row]) -> Result<Check> {
    let (mut problems, mut notes) = (Vec::new(), Vec::new());
    let mut before: Option<&Row> = None;
    for row in rows {
        if row.hash() != row.chain {
            problems.push(format!("Entry {} was changed.", row.seq));
        }
        // A row that explains missing ones may follow a gap in the numbers.
        let explains = matches!(row.kind.as_str(), "restore" | "break");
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
        if row.kind == "restore" {
            notes.push(format!("Entry {}: {}", row.seq, row.outcome));
        }
        before = Some(row);
    }
    let path = database(db)?;
    match anchor(&path, person) {
        Some(anchor) if anchor.last > 0 => {
            if !rows.iter().any(|row| row.seq == anchor.last && row.chain == anchor.head) {
                problems.push("The newest entries were removed or changed.".into());
            }
            if rows.first().is_some_and(|row| row.seq > anchor.first) {
                problems.push("The oldest entries were removed.".into());
            }
        }
        _ if rows.is_empty() => {}
        _ if from_elsewhere(db, &path)? => {
            notes.push("This record came from another computer, so its newest entry cannot be compared.".into());
        }
        _ => problems.push("The check value in the Keychain is missing, so removed entries would go unnoticed.".into()),
    }
    Ok(Check { ok: problems.is_empty(), entries: rows.len(), problems, notes })
}

/// Call inside a write transaction, so that no row is added while it looks.
pub fn verify(db: &Connection, person: &str) -> Result<Check> {
    checked(db, person, &all(db, person)?)
}

/// One JSON object per line, oldest first, and the result of the check as the last line.
pub fn export(db: &Connection, person: &str) -> Result<String> {
    let rows = all(db, person)?;
    let mut out = String::new();
    for row in &rows {
        out += &serde_json::to_string(row)?;
        out.push('\n');
    }
    out += &json!({"check": checked(db, person, &rows)?}).to_string();
    out.push('\n');
    Ok(out)
}

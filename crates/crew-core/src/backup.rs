//! Keeps Mercury's database files safe: verified copies, finding damage and putting a copy back.
//!
//! Copies live beside each database in `<file>.backups`, readable by the owner only. They are made
//! with `VACUUM INTO`, which also reads what is still in the write-ahead log. Sealed values are
//! copied as they are. Nothing here is served over HTTP or put in an export.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{NaiveDateTime, Utc};
use ring::digest::{Context, SHA256};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use serde::Serialize;

use crate::error::{Error, Result, require, valid};
use crate::module;

/// Copies kept of each kind.
pub const KEEP: usize = 5;
const WAIT: Duration = Duration::from_secs(8);
const DAY: i64 = 24 * 60 * 60 * 1000;
const STAMP: &str = "%Y%m%dT%H%M%S%3f";

/// What this build knows about one database file.
pub struct Known {
    /// How a person calls it.
    pub what: &'static str,
    /// The newest `PRAGMA user_version` this build writes.
    pub version: i64,
    /// Named scripts in `module_migrations`.
    pub names: Vec<&'static str>,
    /// Holds runs, which must not go on by themselves in a copy that was put back.
    pub runs: bool,
}

/// The workspace database.
pub fn workspace() -> Known {
    Known {
        what: "workspace",
        version: crate::store::BASE.len() as i64,
        names: module::all().flat_map(|m| m.migrations).map(|(name, _)| *name).collect(),
        runs: true,
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Daily,
    Upgrade,
    Restore,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Daily => "daily",
            Kind::Upgrade => "upgrade",
            Kind::Restore => "restore",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Saved {
    pub file: String,
    /// Milliseconds since 1970.
    pub made: i64,
    pub kind: String,
    pub size: u64,
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}

/// Where the copies of `path` are.
pub fn folder(path: &Path) -> PathBuf {
    beside(path, ".backups")
}

/// Newest first.
pub fn list(path: &Path) -> Vec<Saved> {
    listed(path).unwrap_or_default()
}

/// Like [`list`], but a folder that can't be read is not taken for one without backups.
fn listed(path: &Path) -> io::Result<Vec<Saved>> {
    let entries = match fs::read_dir(folder(path)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Ok(file) = entry.file_name().into_string() else { continue };
        let Some((stamp, kind)) = file.strip_suffix(".sqlite").and_then(|name| name.split_once('-')) else { continue };
        let Ok(made) = NaiveDateTime::parse_from_str(stamp, STAMP) else { continue };
        let (made, kind) = (made.and_utc().timestamp_millis(), kind.to_owned());
        let size = match entry.metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            metadata => metadata?.len(),
        };
        found.push(Saved { made, kind, size, file });
    }
    found.sort_by(|a, b| b.file.cmp(&a.file));
    Ok(found)
}

fn open(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(WAIT)?;
    Ok(db)
}

enum Seen {
    Fine,
    Newer,
    Damaged,
}

fn examine(db: &Connection, known: &Known, check: &str) -> rusqlite::Result<Seen> {
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > known.version {
        return Ok(Seen::Newer);
    }
    let named = "SELECT 1 FROM sqlite_schema WHERE name='module_migrations'";
    if db.prepare(named)?.exists([])? {
        let mut names = db.prepare("SELECT name FROM module_migrations")?;
        for name in names.query_map([], |r| r.get::<_, String>(0))? {
            if !known.names.contains(&name?.as_str()) {
                return Ok(Seen::Newer);
            }
        }
    }
    let first: String = db.query_row(&format!("PRAGMA {check}"), [], |r| r.get(0))?;
    Ok(if first == "ok" { Seen::Fine } else { Seen::Damaged })
}

fn broken(error: &rusqlite::Error) -> bool {
    matches!(error.sqlite_error_code(), Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt))
}

/// Reads without writing, so that a file from a newer Mercury stays exactly as it was.
fn look(path: &Path, known: &Known, check: &str) -> rusqlite::Result<Seen> {
    let read = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY).and_then(|db| examine(&db, known, check));
    match read {
        // An interrupted write can only be finished by a connection that may write.
        Err(error) if matches!(error.sqlite_error_code(), Some(ErrorCode::CannotOpen | ErrorCode::ReadOnly)) => {
            open(path, OpenFlags::SQLITE_OPEN_READ_WRITE).and_then(|db| examine(&db, known, check))
        }
        other => other,
    }
}

fn newer(known: &Known) -> Error {
    Error::new(500, format!("This {} was opened by a newer version of Mercury.", known.what))
}

/// What is wrong with the file, in plain words, when it is damaged or gone. A file that is only busy
/// or can't be read is an error, not damage.
pub fn trouble(path: &Path, known: &Known) -> Result<Option<String>> {
    let what = known.what;
    let size = match fs::metadata(path) {
        Ok(found) => found.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(unreadable(what, &error)),
    };
    if size == 0 {
        let lost = !listed(path).map_err(|error| unreadable(what, &error))?.is_empty();
        return Ok(lost.then(|| format!("The {what} file is missing or empty, although Mercury has backups of it.")));
    }
    let damaged = || Ok(Some(format!("The {what} file is damaged and can’t be read.")));
    match look(path, known, "quick_check") {
        Ok(Seen::Fine) => Ok(None),
        Ok(Seen::Newer) => Err(newer(known)),
        Ok(Seen::Damaged) => damaged(),
        Err(error) if broken(&error) => damaged(),
        Err(error) => Err(unreadable(what, &error)),
    }
}

fn unreadable(what: &str, why: &dyn std::fmt::Display) -> Error {
    Error::new(500, format!("Mercury could not read the {what} file and left it as it is: {why}"))
}

fn private_folder(path: &Path) -> io::Result<()> {
    let mut maker = fs::DirBuilder::new();
    maker.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    maker.create(path)?;
    #[cfg(unix)]
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// A new, empty file only the owner can read.
fn private_file(path: &Path) -> io::Result<()> {
    let mut maker = fs::OpenOptions::new();
    maker.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut maker, 0o600);
    maker.open(path).map(drop)
}

fn write_copy(source: &Connection, part: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
    private_file(part)?;
    let version = |db: &Connection| db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
    source.execute("VACUUM INTO ?", [part.to_str().ok_or("the folder name is not plain text")?])?;
    let copy = open(part, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let check: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if check != "ok" || version(&copy)? != version(source)? {
        return Err("the copy does not match the original".into());
    }
    drop(copy);
    fs::File::open(part)?.sync_all()?;
    Ok(())
}

/// Removes what a copy left that was cut off long ago. A recent one may still be being written.
fn clear_cut_off(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let age = entry.metadata().and_then(|found| found.modified()).ok().and_then(|at| at.elapsed().ok());
        let old = age.is_some_and(|age| age > Duration::from_secs(60 * 60));
        if old && entry.file_name().to_string_lossy().contains(".partial") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn not_made(why: &dyn std::fmt::Display) -> Error {
    Error::new(500, format!("The backup could not be made: {why}"))
}

/// A complete, checked copy. Returns its file name. Older copies of this kind beyond [`KEEP`] go.
pub fn copy(path: &Path, kind: Kind) -> Result<String> {
    let source = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|error| not_made(&error))?;
    copy_from(&source, path, kind)
}

/// [`copy`] through a connection that may be the only one allowed to read the database.
fn copy_from(source: &Connection, path: &Path, kind: Kind) -> Result<String> {
    let failed = not_made;
    let to = folder(path);
    private_folder(&to).map_err(|error| failed(&error))?;
    clear_cut_off(&to);
    let (file, target) = loop {
        let file = format!("{}-{}.sqlite", Utc::now().format(STAMP), kind.name());
        let target = to.join(&file);
        if !target.exists() {
            break (file, target);
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let part = beside(&target, ".partial");
    let written = write_copy(source, &part).and_then(|()| Ok(fs::rename(&part, &target)?));
    if let Err(error) = written {
        let _ = fs::remove_file(&part);
        return Err(failed(&error));
    }
    for old in list(path).iter().filter(|c| c.kind == kind.name()).skip(KEEP) {
        let _ = fs::remove_file(to.join(&old.file));
    }
    Ok(file)
}

/// On a server the sealed backups take the place of the open copies. Once one has passed its check,
/// they go, all but the newest from before an update.
pub(crate) fn clear_open(path: &Path) {
    let all = list(path);
    let daily = all.iter().filter(|copy| copy.kind == Kind::Daily.name());
    let older = all.iter().filter(|copy| copy.kind == Kind::Upgrade.name()).skip(1);
    for old in daily.chain(older) {
        let _ = fs::remove_file(folder(path).join(&old.file));
    }
}

/// Keeps the file as it is now under the name of a copy from before an update, without reading it.
/// Only for a file that nothing writes to any more. Older copies beyond [`KEEP`] go.
pub(crate) fn set_aside(path: &Path, from: &Path) -> Result<PathBuf> {
    let to = folder(path);
    private_folder(&to).map_err(|error| not_made(&error))?;
    clear_cut_off(&to);
    let target = loop {
        let target = to.join(format!("{}-{}.sqlite", Utc::now().format(STAMP), Kind::Upgrade.name()));
        if !target.exists() {
            break target;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    // A volume without hard links gets a copy.
    fs::hard_link(from, &target)
        .or_else(|_| fs::copy(from, &target).map(drop))
        .map_err(|error| not_made(&error))?;
    for old in list(path).iter().filter(|c| c.kind == Kind::Upgrade.name()).skip(KEEP) {
        let _ = fs::remove_file(to.join(&old.file));
    }
    Ok(target)
}

/// Everything in the database, apart from who is signed in, which changes with every start.
fn fingerprint(path: &Path) -> rusqlite::Result<Vec<u8>> {
    let db = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut hash = Context::new(&SHA256);
    let tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT IN ('local_sessions','sqlite_sequence') ORDER BY name")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for table in tables {
        hash.update(table.as_bytes());
        let mut all = db.prepare(&format!("SELECT * FROM \"{}\"", table.replace('"', "\"\"")))?;
        let columns = all.column_count();
        let mut rows = all.query([])?;
        while let Some(row) = rows.next()? {
            for at in 0..columns {
                let (tag, bytes) = match row.get_ref(at)? {
                    ValueRef::Null => (0, Vec::new()),
                    ValueRef::Integer(n) => (1, n.to_le_bytes().to_vec()),
                    ValueRef::Real(n) => (2, n.to_le_bytes().to_vec()),
                    ValueRef::Text(text) => (3, text.to_vec()),
                    ValueRef::Blob(blob) => (4, blob.to_vec()),
                };
                hash.update(&[tag]);
                hash.update(&(bytes.len() as u64).to_le_bytes());
                hash.update(&bytes);
            }
        }
    }
    Ok(hash.finish().as_ref().to_vec())
}

/// For a database another module opens: copies it first when that is about to change its schema.
pub fn before_update(path: &Path, known: &Known) -> Result<()> {
    if fs::metadata(path).map_or(0, |found| found.len()) == 0 {
        return Ok(());
    }
    let db = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < known.version && db.prepare("SELECT 1 FROM sqlite_schema")?.exists([])? {
        copy(path, Kind::Upgrade).map_err(|why| {
            let kept = format!("Mercury could not make a safety copy of the {} file, so it was not changed.", known.what);
            Error::new(500, format!("{kept} {why}"))
        })?;
    }
    Ok(())
}

/// The regular backup: at most one a day, and only when something changed.
pub fn daily(path: &Path) -> Result<()> {
    if let Some(latest) = list(path).first() {
        let recent = crate::store::now() - latest.made < DAY;
        if recent || fingerprint(path)? == fingerprint(&folder(path).join(&latest.file)).unwrap_or_default() {
            return Ok(());
        }
    }
    copy(path, Kind::Daily).map(drop)
}

/// The named copy, when it is one of ours, whole and not from a newer Mercury. A refusal with 422
/// means there is no such copy to use. Any other means that it can't be judged now.
fn usable(path: &Path, known: &Known, file: &str) -> Result<PathBuf> {
    let unread = |why: &dyn std::fmt::Display| {
        Error::new(500, format!("Mercury could not read a backup right now, so it was not used: {why}"))
    };
    let found = listed(path).map_err(|error| unread(&error))?;
    valid(found.iter().any(|c| c.file == file), "That backup is not there any more.")?;
    let copy = folder(path).join(file);
    let damaged = || Error::new(422, "That backup is damaged, so it was not used.");
    match look(&copy, known, "integrity_check") {
        Ok(Seen::Fine) => Ok(copy),
        Ok(Seen::Newer) => Err(newer(known)),
        Ok(Seen::Damaged) => Err(damaged()),
        Err(error) if broken(&error) => Err(damaged()),
        Err(error) => Err(unread(&error)),
    }
}

/// The newest copy that can be put back, and why a newer one, or any, could not be judged.
pub fn last_good(path: &Path, known: &Known) -> (Option<Saved>, Option<Error>) {
    let found = match listed(path) {
        Ok(found) => found,
        Err(why) => {
            let why = format!("Mercury could not read the backups folder: {why}");
            return (None, Some(Error::new(500, why)));
        }
    };
    let mut skipped = None;
    for copy in found {
        match usable(path, known, &copy.file) {
            Ok(_) => return (Some(copy), skipped),
            Err(error) if error.status == 422 => {}
            Err(error) => {
                skipped.get_or_insert(error);
            }
        }
    }
    (None, skipped)
}

/// Writes a small file beside the database and waits until it is on the disk.
fn note_down(path: &Path, suffix: &str, text: &str) -> io::Result<()> {
    let mut maker = fs::OpenOptions::new();
    maker.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut maker, 0o600);
    let mut file = maker.open(beside(path, suffix))?;
    io::Write::write_all(&mut file, text.as_bytes())?;
    file.sync_all()?;
    #[cfg(unix)]
    fs::File::open(parent(path))?.sync_all()?;
    Ok(())
}

fn parent(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

fn remove(path: &Path, suffix: &str) -> io::Result<()> {
    match fs::remove_file(beside(path, suffix)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Beside a database from before a copy takes its place until the runs in it were stopped.
const UNSTOPPED: &str = ".stop-runs";

/// No run may start while this holds. Also when that can't be told.
pub fn runs_to_stop(path: &Path) -> bool {
    beside(path, UNSTOPPED).try_exists().unwrap_or(true)
}

pub(crate) fn runs_stopped(path: &Path) -> Result<()> {
    remove(path, UNSTOPPED)
        .map_err(|error| Error::new(500, format!("The restore could not be finished: {error}")))
}

/// A connection that has the database to itself, or `None` while another one has it open.
pub(crate) fn alone(path: &Path) -> Result<Option<Connection>> {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let db = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(Duration::ZERO)?;
        // Refused while any other connection, idle ones too, has read a database with a write-ahead log.
        match db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT") {
            Ok(()) => {
                db.busy_timeout(WAIT)?;
                return Ok(Some(db));
            }
            Err(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) => {}
            Err(error) => return Err(error.into()),
        }
        if Instant::now() >= until {
            return Ok(None);
        }
        drop(db);
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Replaces a readable database with a copy. The present state is copied first.
pub fn restore(path: &Path, known: &Known, file: &str) -> Result<()> {
    put_back(path, known, file, open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?)
}

fn put_back(path: &Path, known: &Known, file: &str, mut target: Connection) -> Result<()> {
    let chosen = usable(path, known, file)?;
    // Opened before the copy below, which may remove the oldest one.
    let source = open(&chosen, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    copy_from(&target, path, Kind::Restore).map_err(|error| {
        Error::new(500, format!("Nothing was restored, because the present state could not be backed up first. {error}"))
    })?;
    let fresh = known.runs && !runs_to_stop(path);
    if known.runs {
        note_down(path, UNSTOPPED, "")
            .map_err(|error| Error::new(500, format!("Nothing was restored: {error}")))?;
    }
    let done = (|| {
        // One transaction of the target: an interrupted restore leaves it as it was.
        let backup = Backup::new(&source, &mut target)?;
        let until = Instant::now() + WAIT;
        loop {
            match backup.step(-1)? {
                StepResult::Done => return Ok(()),
                _ => require(Instant::now() < until, 500, "The database is busy, so nothing was restored. Try again.")?,
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    })();
    if done.is_err() && fresh {
        let _ = remove(path, UNSTOPPED);
    }
    done
}

/// Puts `file` where a damaged or missing database was, or starts an empty one when no copy can be
/// used. The damaged file is kept under another name.
pub fn recover(path: &Path, known: &Known, file: Option<&str>) -> Result<()> {
    valid(trouble(path, known)?.is_some(), "Nothing is damaged, so nothing was replaced.")?;
    let failed = |why: io::Error| Error::new(500, format!("Nothing was replaced: {why}"));
    let next = beside(path, ".restoring");
    let _ = fs::remove_file(&next);
    match file {
        Some(file) => {
            let chosen = usable(path, known, file)?;
            private_file(&next).and_then(|()| fs::copy(chosen, &next)).map_err(failed)?;
        }
        None => {
            let (good, unread) = last_good(path, known);
            if let Some(why) = unread {
                return Err(why);
            }
            valid(good.is_none(), "There is a backup to restore.")?;
            private_file(&next).map_err(failed)?;
            open(&next, OpenFlags::SQLITE_OPEN_READ_WRITE)?.execute_batch("VACUUM")?;
        }
    }
    if known.runs && file.is_some() {
        note_down(path, UNSTOPPED, "").map_err(failed)?;
    }
    let aside = beside(path, &format!(".damaged-{}", Utc::now().format(STAMP)));
    // The logs go first: one left behind would be read into the new file.
    for suffix in ["-wal", "-shm", "-journal", ""] {
        match fs::rename(beside(path, suffix), beside(&aside, suffix)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error)),
            _ => {}
        }
    }
    fs::rename(&next, path).map_err(failed)?;
    let _ = fs::remove_file(beside(path, ".restore"));
    Ok(())
}

/// The copy that the next start will put back.
pub fn planned(path: &Path) -> Option<String> {
    fs::read_to_string(beside(path, ".restore")).ok()
}

/// A database in use is replaced at the next start, never under a running Mercury.
pub fn plan(path: &Path, known: &Known, file: &str) -> Result<()> {
    usable(path, known, file)?;
    cancel(path)?;
    workspace_core::write_private(&beside(path, ".restore"), file.as_bytes())
        .map_err(|error| Error::new(500, format!("The restore could not be noted down: {error}")))
}

pub fn cancel(path: &Path) -> Result<()> {
    match fs::remove_file(beside(path, ".restore")) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(Error::new(500, format!("The restore could not be cancelled: {error}")))
        }
        _ => Ok(()),
    }
}

/// Does a planned restore. `None` when none was planned. It stays planned while another process has
/// the database open, so that nothing is replaced under it.
pub fn restore_planned(path: &Path, known: &Known) -> Option<Result<()>> {
    planned(path)?;
    let target = match alone(path) {
        Ok(Some(target)) => target,
        Ok(None) => {
            let why = "The backup was not put back yet, because another Mercury has this workspace open. \
                Quit them all and open Mercury again.";
            return Some(Err(Error::new(409, why)));
        }
        Err(error) => return Some(Err(error)),
    };
    // Another start may have done it while this one waited.
    let file = planned(path)?;
    let done = put_back(path, known, file.trim(), target);
    // Either way it is not tried again by itself.
    let cleared = cancel(path);
    Some(done.and(cleared))
}

/// Removes every copy, so that what a person deleted for good does not stay in one.
pub fn forget(path: &Path) -> Result<()> {
    let failed = |why: io::Error| Error::new(500, format!("Old backups could not be removed: {why}"));
    cancel(path)?;
    // Daily backups go on only if somebody switches them on again.
    crate::keep::forget(path)?;
    // What a recovery that was cut off had copied.
    remove(path, ".restoring").map_err(failed)?;
    match fs::remove_dir_all(folder(path)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error)),
        _ => {}
    }
    let kept = beside(path, ".damaged-");
    let kept = kept.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    for entry in fs::read_dir(parent(path)).map_err(failed)?.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&kept) {
            fs::remove_file(entry.path()).map_err(failed)?;
        }
    }
    Ok(())
}

/// The account whose data is being deleted, by its lifetime id.
const FORGETTING: &str = ".forgetting";

/// Noted before an account deletion commits, so that a quit can't leave copies of what was deleted.
pub fn forget_later(path: &Path, instance: &str) -> Result<()> {
    note_down(path, FORGETTING, instance)
        .map_err(|error| Error::new(500, format!("Nothing was deleted, because it could not be noted down: {error}")))
}

/// After the deletion, and at every start until it succeeds: removes the old copies and rewrites the
/// database. Does neither when the deletion never committed.
pub fn finish_forgetting(path: &Path) -> Result<()> {
    let failed = |why: io::Error| Error::new(500, format!("Deleted data could not be cleared: {why}"));
    let instance = match fs::read_to_string(beside(path, FORGETTING)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        read => read.map_err(failed)?,
    };
    let db = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    // Waits for a deletion that is just committing.
    db.execute_batch("BEGIN IMMEDIATE")?;
    let there = db.prepare("SELECT 1 FROM accounts WHERE instance=?")?.exists([&instance])?;
    db.execute_batch("COMMIT")?;
    if !there {
        forget(path)?;
        // Deleted rows stay in free pages and in the log until both are rewritten.
        db.execute_batch("VACUUM")?;
        let busy: i64 = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        require(busy == 0, 500, "Deleted data will be cleared at the next start, because the database is busy.")?;
    }
    remove(path, FORGETTING).map_err(failed)
}

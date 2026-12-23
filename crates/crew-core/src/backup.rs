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
}

/// The workspace database.
pub fn workspace() -> Known {
    Known {
        what: "workspace",
        version: crate::store::BASE.len() as i64,
        names: module::all().flat_map(|m| m.migrations).map(|(name, _)| *name).collect(),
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
    let entries = fs::read_dir(folder(path)).into_iter().flatten().flatten();
    let mut found: Vec<Saved> = entries
        .filter_map(|entry| {
            let file = entry.file_name().into_string().ok()?;
            let (stamp, kind) = file.strip_suffix(".sqlite")?.split_once('-')?;
            let made = NaiveDateTime::parse_from_str(stamp, STAMP).ok()?.and_utc().timestamp_millis();
            let kind = kind.to_owned();
            let size = entry.metadata().ok()?.len();
            Some(Saved { made, kind, size, file })
        })
        .collect();
    found.sort_by(|a, b| b.file.cmp(&a.file));
    found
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
        let lost = !list(path).is_empty();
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

fn write_copy(path: &Path, part: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
    private_file(part)?;
    let source = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let version = |db: &Connection| db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
    source.execute("VACUUM INTO ?", [part.to_str().ok_or("the folder name is not plain text")?])?;
    let copy = open(part, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let check: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if check != "ok" || version(&copy)? != version(&source)? {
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

/// A complete, checked copy. Returns its file name. Older copies of this kind beyond [`KEEP`] go.
pub fn copy(path: &Path, kind: Kind) -> Result<String> {
    let failed = |why: &dyn std::fmt::Display| Error::new(500, format!("The backup could not be made: {why}"));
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
    let written = write_copy(path, &part).and_then(|()| Ok(fs::rename(&part, &target)?));
    if let Err(error) = written {
        let _ = fs::remove_file(&part);
        return Err(failed(&error));
    }
    for old in list(path).iter().filter(|c| c.kind == kind.name()).skip(KEEP) {
        let _ = fs::remove_file(to.join(&old.file));
    }
    Ok(file)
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

/// The named copy, when it is one of ours, whole and not from a newer Mercury.
fn usable(path: &Path, known: &Known, file: &str) -> Result<PathBuf> {
    valid(list(path).iter().any(|c| c.file == file), "That backup is not there any more.")?;
    let copy = folder(path).join(file);
    match look(&copy, known, "integrity_check") {
        Ok(Seen::Fine) => Ok(copy),
        Ok(Seen::Newer) => Err(newer(known)),
        _ => Err(Error::new(422, "That backup is damaged, so it was not used.")),
    }
}

/// The newest copy that can be put back.
pub fn last_good(path: &Path, known: &Known) -> Option<Saved> {
    list(path).into_iter().find(|c| usable(path, known, &c.file).is_ok())
}

/// Replaces a readable database with a copy. The present state is copied first.
pub fn restore(path: &Path, known: &Known, file: &str) -> Result<()> {
    let chosen = usable(path, known, file)?;
    // Opened before the copy below, which may remove the oldest one.
    let source = open(&chosen, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    copy(path, Kind::Restore).map_err(|error| {
        Error::new(500, format!("Nothing was restored, because the present state could not be backed up first. {error}"))
    })?;
    let mut target = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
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
            valid(last_good(path, known).is_none(), "There is a backup to restore.")?;
            private_file(&next).map_err(failed)?;
            open(&next, OpenFlags::SQLITE_OPEN_READ_WRITE)?.execute_batch("VACUUM")?;
        }
    }
    let aside = beside(path, &format!(".damaged-{}", Utc::now().format(STAMP)));
    // The logs go first: one left behind would be read into the new file.
    for suffix in ["-wal", "-shm", "-journal", ""] {
        match fs::rename(beside(path, suffix), beside(&aside, suffix)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error)),
            _ => {}
        }
    }
    if file.is_some() {
        // The next opening treats it like any other restore.
        let marker = beside(path, ".restored");
        private_file(&marker).map_err(failed)?;
    }
    fs::rename(&next, path).map_err(failed)?;
    let _ = fs::remove_file(beside(path, ".restore"));
    Ok(())
}

/// Whether a backup was put where a damaged file was, and the next opening has not settled it yet.
pub(crate) fn recovered(path: &Path) -> bool {
    beside(path, ".restored").exists()
}

pub(crate) fn settled(path: &Path) {
    let _ = fs::remove_file(beside(path, ".restored"));
}

/// The copy that the next start will put back.
pub fn planned(path: &Path) -> Option<String> {
    fs::read_to_string(beside(path, ".restore")).ok()
}

/// A database in use is replaced at the next start, never under a running Mercury.
pub fn plan(path: &Path, known: &Known, file: &str) -> Result<()> {
    usable(path, known, file)?;
    cancel(path)?;
    let marker = beside(path, ".restore");
    private_file(&marker)
        .and_then(|()| fs::write(&marker, file))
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

/// Does a planned restore. `None` when none was planned.
pub fn restore_planned(path: &Path, known: &Known) -> Option<Result<()>> {
    let file = planned(path)?;
    let done = restore(path, known, file.trim());
    // Either way it is not tried again by itself.
    let cleared = cancel(path);
    Some(done.and(cleared))
}

/// Removes every copy, so that what a person deleted for good does not stay in one.
pub fn forget(path: &Path) -> Result<()> {
    let failed = |why: io::Error| Error::new(500, format!("Old backups could not be removed: {why}"));
    cancel(path)?;
    match fs::remove_dir_all(folder(path)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error)),
        _ => {}
    }
    let kept = beside(path, ".damaged-");
    let kept = kept.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    for entry in fs::read_dir(parent).map_err(failed)?.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&kept) {
            fs::remove_file(entry.path()).map_err(failed)?;
        }
    }
    Ok(())
}

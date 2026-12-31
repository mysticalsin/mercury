//! The backup of a server: one sealed file a night with the database, every notes folder and the
//! company's settings, kept beside them in `backups/`. It is the same archive as the full backup on
//! a Mac, of the kind `server`.
//!
//! Saved keys and connected apps go in sealed with the backup key alone, and are sealed again with
//! the new server's own key when they come out, so that another server can take everything over.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Local, Timelike};
use guard::secrets::{MASTER_LETTERS, open_under, seal_under};
use ring::digest::{Context, SHA256};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workspace_core::WorkspaceVault;
use workspace_core::sync::folder::MOST_PATH;
use zip::ZipArchive;

use super::content::{self, Contents, DATABASE, Left, Pack};
use super::{ENDING, archives, disk, new_file, prune, restore, seal, stamp, whole};
use crate::account_removal::DELETED;
use crate::actions::{self, Act};
use crate::error::{Error, Result, require, valid};
use crate::module::Module;
use crate::store::{Config, Ctx, Store, exists, uid};
use crate::workspaces::LOCAL;

pub static MODULE: Module = Module {
    name: "deletions",
    migrations: &[("deletions", include_str!("../../migrations/deletions.sql"))],
    ..Module::NONE
};

/// The kind of the archive, in its list.
const KIND: &str = "server";
const HOUR: i64 = 60 * 60 * 1000;
const DAY: i64 = 24 * HOUR;
/// Left free on the disk besides the backup itself.
const SPARE: u64 = 100 * 1024 * 1024;
/// What a restore has made ready, inside the data folder.
const NEXT: &str = "restore.next";
const READY: &str = "ready";
const BEFORE: &str = "before-restore";
const COMPANY: &str = "company";
const PEOPLE: &str = "people";
const RAIN: &str = ".rain";

/// How much is in a server, to compare with what came back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    pub people: u64,
    pub notes: u64,
    pub chats: u64,
    pub files: u64,
}

/// One backup in the folder.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Made {
    pub name: String,
    pub size: u64,
    pub made: i64,
    pub sha256: String,
    pub counts: Counts,
    /// What it could not take. See [`missing`].
    #[serde(default)]
    pub missing: Vec<String>,
}

/// What the check of a backup found.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Checked {
    pub name: String,
    pub at: i64,
    pub ok: bool,
    pub counts: Counts,
    pub problem: String,
    pub missing: Vec<String>,
}

/// Kept in the backup folder.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// In the names of this server's backups. Only those are ever removed.
    id: String,
    /// The backup key, sealed with the server's own key.
    key: String,
    /// The owner has been shown the key.
    shown: bool,
    newest: Option<Made>,
    tried: i64,
    problem: String,
    checked: Option<Checked>,
    /// The newest backup that passed its check. It is never removed.
    good: String,
}

/// What was deleted, so that an older backup does not bring it back.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Gone {
    /// Kind, key, who, when. See `deletions.sql`.
    rows: BTreeSet<(String, String, String, i64)>,
    /// Deleted notes, by the account they belonged to.
    notes: BTreeMap<String, BTreeSet<String>>,
}

fn folder(data: &Path) -> PathBuf {
    data.join("backups")
}

fn database(data: &Path) -> PathBuf {
    data.join(DATABASE)
}

fn private(folder: &Path) -> Result<()> {
    let mut maker = fs::DirBuilder::new();
    maker.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    maker.create(folder).map_err(disk)
}

fn master_is_long_enough(master: &str) -> Result<()> {
    valid(
        master.len() >= MASTER_LETTERS,
        "The server’s secret key (MERCURY_SECRET_KEY) is missing or has fewer than 32 characters.",
    )
}

/// One backup, one check or one restore at a time, also between the server and its console.
fn lock(data: &Path) -> Result<File> {
    require(data.is_dir(), 422, "The data folder does not exist. Check --data.")?;
    private(&folder(data))?;
    let file = fs::File::options().create(true).truncate(false).write(true).open(folder(data).join(".lock"));
    let file = file.map_err(disk)?;
    file.lock().map_err(disk)?;
    Ok(file)
}

fn state(data: &Path) -> Result<State> {
    match fs::read(folder(data).join("state.json")) {
        Ok(text) => serde_json::from_slice(&text)
            .map_err(|_| Error::new(500, "The backup settings are damaged: backups/state.json.")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
        Err(error) => Err(disk(error)),
    }
}

fn save(data: &Path, state: &State) -> Result<()> {
    let text = serde_json::to_vec(state)?;
    written(&folder(data).join("state.json"), &text)
}

fn backup_key(data: &Path, master: &str, state: &State) -> Result<String> {
    require(!state.key.is_empty(), 409, "There is no backup key yet. Make a backup first.")?;
    open_under(data, master, &state.key).map_err(|_| {
        Error::new(500, "The backup key cannot be opened with this MERCURY_SECRET_KEY. Is it the same as before?")
    })
}

/// A file only the owner can read, written whole.
fn written(path: &Path, content: &[u8]) -> Result<()> {
    workspace_core::write_private(path, content)
        .map_err(|why| Error::new(500, format!("The backup settings could not be saved: {why}")))
}

/// Makes the backup key, when there is none yet.
fn with_key(data: &Path, master: &str, state: &mut State) -> Result<String> {
    if !state.key.is_empty() {
        return backup_key(data, master, state);
    }
    let key = seal::new_key()?;
    state.key = seal_under(master, &key).map_err(|why| Error::new(500, why))?;
    // The name stays when only the key changes, so that the older backups still go when their time is over.
    if state.id.is_empty() {
        state.id = uid().chars().filter(char::is_ascii_hexdigit).take(8).collect();
    }
    state.shown = false;
    save(data, state)?;
    Ok(key)
}

/// The backup key, for the owner to write down. It is shown once. `again` makes a new one, which the
/// backups from now on are locked with, and a backup with it at once.
pub fn show_key(data: &Path, master: &str, again: bool, now: i64) -> Result<String> {
    master_is_long_enough(master)?;
    let held = lock(data)?;
    let mut state = state(data)?;
    if again {
        state.key.clear();
        // The new key does not open the one there is, so it is not handed out as the newest.
        state.newest = None;
    }
    let key = with_key(data, master, &mut state)?;
    require(
        !state.shown,
        409,
        "The backup key was shown once already. If it is lost, make a new one and then a new backup.",
    )?;
    state.shown = true;
    save(data, &state)?;
    drop(held);
    // The key is shown only once, so a backup that fails must not keep it back. The page says what
    // went wrong, and the night tries again.
    if again && let Err(error) = make(data, master, now) {
        tracing::warn!("backup with the new key: {}", error.message);
    }
    Ok(key)
}

/// The SHA-256 of a file, as a backup's list states it.
pub fn checksum(path: &Path) -> Result<String> {
    let mut from = File::open(path).map_err(disk)?;
    let (mut hash, mut part) = (Context::new(&SHA256), vec![0u8; 1 << 16]);
    loop {
        let read = from.read(&mut part).map_err(disk)?;
        if read == 0 {
            return Ok(hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect());
        }
        hash.update(&part[..read]);
    }
}

pub(crate) fn size_of(path: &Path) -> u64 {
    let Ok(found) = fs::symlink_metadata(path) else { return 0 };
    if !found.is_dir() {
        return found.len();
    }
    fs::read_dir(path).into_iter().flatten().flatten().map(|entry| size_of(&entry.path())).sum()
}

/// The bytes of the database that hold something: what a copy of it takes. The room that deleted
/// things once took stays in the file and is not copied.
fn used_pages(database: &Path) -> u64 {
    let read = || -> rusqlite::Result<i64> {
        let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_secs(8))?;
        let sql = "SELECT (page_count - freelist_count) * page_size \
                   FROM pragma_page_count, pragma_freelist_count, pragma_page_size";
        db.query_row(sql, [], |r| r.get(0))
    };
    read().ok().and_then(|used| u64::try_from(used).ok()).unwrap_or_else(|| size_of(database))
}

/// What the next backup needs of the disk. It copies the database, packs that and the files, seals
/// the pack and opens it again to check it, and each step is cleared away before the one after the
/// next, so no more than twice what is kept is there at once.
pub(crate) fn needed(data: &Path) -> u64 {
    let files: u64 = [COMPANY, PEOPLE, RAIN].iter().map(|name| size_of(&data.join(name))).sum();
    used_pages(&database(data)).saturating_add(files).saturating_mul(2).saturating_add(SPARE)
}

/// What the next update of Mercury needs: its backup first, then the database once more.
pub fn update_needs(data: &Path) -> u64 {
    needed(data).saturating_add(used_pages(&database(data)))
}

fn room(data: &Path, free: Option<u64>) -> Result<()> {
    let needed = needed(data);
    let gigabytes = |bytes: u64| format!("{:.1} GB", bytes as f64 / 1e9);
    match free {
        Some(free) if free < needed => Err(Error::new(
            507,
            format!(
                "There is not enough free room on the disk for a backup: {} are free and about {} are needed. \
                 Make the disk larger.",
                gigabytes(free),
                gigabytes(needed)
            ),
        )),
        _ => Ok(()),
    }
}

/// Whether the file at this place in a notes folder is a note.
fn is_note(rel: &str) -> bool {
    rel.ends_with(".md") && !rel.split('/').any(|part| part.starts_with('.'))
}

fn count_rows(database: &Path, notes: u64) -> Result<Counts> {
    let db = Connection::open(database)?;
    let count = |sql: &str| -> Result<u64> { Ok(db.query_row(sql, [], |r| r.get::<_, i64>(0))?.max(0) as u64) };
    let people = format!("SELECT COUNT(*) FROM accounts WHERE address NOT IN ('{LOCAL}','{DELETED}')");
    // An uploaded file has its bytes beside it, a text file somebody typed holds them itself.
    let files = "SELECT COUNT(*) FROM entries e WHERE EXISTS(SELECT 1 FROM binaries b WHERE b.entry=e.id) \
                 OR e.kind='artifact' AND json_extract(e.data,'$.type') IS NOT 'Pages'";
    Ok(Counts {
        people: count(&people)?,
        notes,
        chats: count("SELECT COUNT(*) FROM entries WHERE kind='thread'")?,
        files: count(files)?,
    })
}

/// The accounts that have a folder, by the name of the folder.
fn people_folders(data: &Path) -> Vec<(String, PathBuf)> {
    let mut found: Vec<_> = fs::read_dir(data.join(PEOPLE))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_str()?.to_string();
            let notes = entry.path().join("notes");
            notes.is_dir().then_some((id, notes))
        })
        .collect();
    found.sort();
    found
}

fn pack(data: &Path, work: &Path, master: &str, key: &str, now: i64) -> Result<(File, Contents)> {
    require(database(data).is_file(), 422, "There is no workspace in the data folder. Check --data.")?;
    let locked = seal::normalized(key)?;
    // From the server's key to the backup key. Words are never written down.
    let under = |root: &Path, stored: &str| -> std::result::Result<String, String> {
        seal_under(&locked, &open_under(root, master, stored)?)
    };
    let company = data.join(COMPANY);
    let copy = work.join(DATABASE);
    let in_database = |stored: &str| under(&company, stored);
    let unopened = Cell::new(0);
    let counted = |stored: &str| in_database(stored).inspect_err(|_| unopened.set(unopened.get() + 1));
    content::database_as(&database(data), &copy, &Config::default(), false, Some(&counted))?;

    let mut pack = Pack::new(File::options().read(true).write(true).create_new(true).open(work.join("zip")).map_err(disk)?, KIND, now);
    pack.add_file(DATABASE, &copy)?;
    if unopened.get() > 0 {
        let why = "A saved key or sign-in in it could not be opened. Enter it again after a restore.";
        (0..unopened.get()).for_each(|_| pack.lose("The database", why));
    }
    let mut folders = vec![(company.clone(), format!("{COMPANY}/"), None), (data.join(RAIN), format!("{RAIN}/"), None)];
    folders.extend(people_folders(data).into_iter().map(|(id, notes)| (notes, format!("{PEOPLE}/{id}/notes/"), Some(id))));
    let db = Connection::open(&copy)?;
    for (root, name, account) in folders.into_iter().filter(|(root, ..)| root.is_dir()) {
        let address = account.as_deref().map(|account| address_of(&db, account)).transpose()?;
        // A folder that is still there of an account that is not: no backup holds it.
        if address.as_ref().is_some_and(Option::is_none) {
            continue;
        }
        let in_folder = |stored: &str| under(&root, stored);
        let before = pack.contents.not_included.len();
        content::folder_as(&mut pack, &root, &name, &[], false, Some(&in_folder))?;
        let Some(address) = address.flatten() else { continue };
        // The owner reads this list, and the name of somebody's file can say what is in it.
        for left in &mut pack.contents.not_included[before..] {
            left.what = in_notes_of(&address);
        }
    }
    drop(db);
    let notes = pack.contents.files.iter().filter_map(|file| file.path.strip_prefix(&format!("{PEOPLE}/")));
    let notes = notes.filter_map(|rest| rest.split_once("/notes/")).filter(|(_, rel)| is_note(rel)).count();
    pack.contents.counts = Some(count_rows(&copy, notes as u64)?);
    fs::remove_file(&copy).map_err(disk)?;
    pack.finish()
}

fn address_of(db: &Connection, account: &str) -> Result<Option<String>> {
    let sql = "SELECT address FROM accounts WHERE instance=?";
    Ok(db.query_row(sql, [account], |r| r.get(0)).optional()?)
}

fn in_notes_of(address: &str) -> String {
    format!("Something in the notes of {address}")
}

/// What a backup could not take, a line for each thing and reason.
fn missing(contents: &Contents) -> Vec<String> {
    let mut found = BTreeMap::<String, u64>::new();
    for left in contents.not_included.iter().filter(|left| left.lost) {
        *found.entry(format!("{}: {}", left.what, left.why)).or_default() += 1;
    }
    let line = |(line, times): (String, u64)| if times > 1 { format!("{line} ({times} times)") } else { line };
    found.into_iter().map(line).collect()
}

/// Opens a backup into a file of its own in `work`, and checks it against its own list.
fn open_archive(file: &Path, key: &str, work: &Path) -> Result<(ZipArchive<File>, Contents)> {
    let gone = |_| Error::new(422, "That file is not there or cannot be read.");
    let mut source = File::open(file).map_err(gone)?;
    let mut start = [0u8; 8];
    let sealed = source.read_exact(&mut start).is_ok() && seal::is_sealed(&start);
    require(sealed, 422, "This file is not a backup of a Mercury server, or it was cut off.")?;
    source.rewind().map_err(gone)?;
    let mut plain = tempfile::tempfile_in(work).map_err(disk)?;
    seal::open(key, &mut source, &mut plain).map_err(|mut error| {
        error.message = error.message.replace("recovery key", "backup key");
        error
    })?;
    plain.rewind().map_err(disk)?;
    let mut zip = ZipArchive::new(plain).map_err(|_| Error::new(422, seal::DAMAGED))?;
    let contents = content::check(&mut zip)?;
    require(contents.kind == KIND, 422, "This is a backup of Mercury on a Mac, not of a server.")?;
    Ok((zip, contents))
}

/// Opens a backup of a server with its key and checks every file in it against its own list, as a
/// Mac does with the copy it keeps. Nothing is kept of what was read.
pub fn check_copy(file: &Path, key: &str) -> Result<()> {
    let work = tempfile::tempdir().map_err(disk)?;
    open_archive(file, key, work.path()).map(drop)
}

/// The account and the path inside their notes folder of a path in the archive.
fn of_notes(path: &str) -> Option<(&str, &str)> {
    path.strip_prefix(PEOPLE)?.strip_prefix('/')?.split_once("/notes/")
}

/// Writes what is in the archive into the empty folder `into`, and says which paths it left out
/// because they are too long. A backup made before such paths were left out still holds them.
fn extract<'a>(zip: &mut ZipArchive<File>, contents: &'a Contents, into: &Path) -> Result<Vec<&'a str>> {
    let allowed = |path: &str| {
        path == DATABASE || [COMPANY, PEOPLE, RAIN].iter().any(|top| path.starts_with(&format!("{top}/")))
    };
    let folders = contents.folders.iter().map(String::as_str);
    let mut paths = contents.files.iter().map(|file| file.path.as_str());
    require(paths.clone().chain(folders).all(restore::inside), 422, seal::DAMAGED)?;
    require(paths.all(allowed), 422, seal::DAMAGED)?;
    private(into)?;
    let long = |path: &str| of_notes(path).map_or(path, |(_, inside)| inside).len() > MOST_PATH;
    let mut left = Vec::new();
    for listed in &contents.files {
        if long(&listed.path) {
            left.push(listed.path.as_str());
            continue;
        }
        let target = into.join(&listed.path);
        private(target.parent().unwrap_or(into))?;
        let mut from = zip.by_name(&listed.path).map_err(|_| Error::new(422, seal::DAMAGED))?;
        std::io::copy(&mut from, &mut new_file(&target)?).map_err(disk)?;
    }
    for name in &contents.folders {
        match long(name) {
            true => left.push(name),
            false => private(&into.join(name))?,
        }
    }
    Ok(left)
}

/// What the unpacked folder holds, counted in the same way as when the backup was made.
fn counted(stage: &Path) -> Result<Counts> {
    fn notes(folder: &Path, rel: &str) -> u64 {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries
            .map(|entry| {
                let rel = format!("{rel}{}", entry.file_name().to_string_lossy());
                match entry.path().is_dir() {
                    true => notes(&entry.path(), &format!("{rel}/")),
                    false => u64::from(is_note(&rel)),
                }
            })
            .sum()
    }
    let found = people_folders(stage).iter().map(|(_, folder)| notes(folder, "")).sum();
    let db = Connection::open(stage.join(DATABASE))?;
    let sound: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    require(sound == "ok", 422, "The database in this backup is damaged.")?;
    drop(db);
    count_rows(&stage.join(DATABASE), found)
}

/// Unpacks a backup into `into`, counts it against what its list says, and says what it never held.
fn unpack(file: &Path, key: &str, work: &Path, into: &Path) -> Result<(Counts, Vec<String>)> {
    let (mut zip, mut contents) = open_archive(file, key, work)?;
    let left = extract(&mut zip, &contents, into)?;
    let counts = counted(into)?;
    let mut said = contents.counts.clone().unwrap_or_default();
    // Named by whose they are, as when they were packed. They were counted then.
    let mut long = Vec::new();
    if !left.is_empty() {
        let db = Connection::open(into.join(DATABASE))?;
        for path in left {
            let notes = of_notes(path);
            let listed = contents.files.iter().any(|file| file.path == path);
            said.notes = said.notes.saturating_sub(u64::from(listed && notes.is_some_and(|(_, inside)| is_note(inside))));
            let address = notes.map(|(account, _)| address_of(&db, account)).transpose()?.flatten();
            let what = address.map_or_else(|| "The server’s own files".into(), |address| in_notes_of(&address));
            long.push(Left { what, why: content::TOO_LONG_HERE.into(), lost: true });
        }
    }
    contents.not_included.append(&mut long);
    let missing = missing(&contents);
    require(
        counts == said,
        422,
        "The backup does not give back what its own list says, so nothing was taken from it.",
    )?;
    Ok((counts, missing))
}

/// One backup, now. Older ones beyond seven days and four weeks go, never the last one that passed
/// its check.
pub fn make(data: &Path, master: &str, now: i64) -> Result<Made> {
    make_with_room(data, master, now, crate::storage::free_space(data))
}

/// [`make`] on a disk with `free` bytes free.
pub fn make_with_room(data: &Path, master: &str, now: i64, free: Option<u64>) -> Result<Made> {
    master_is_long_enough(master)?;
    let _lock = lock(data)?;
    let mut state = state(data)?;
    state.tried = now;
    let done = write(data, master, &mut state, now, free);
    match &done {
        Ok(made) => {
            state.newest = Some(made.clone());
            state.problem.clear();
            remember(data, &gone(data)?)?;
            // The one just made stays, also when a later one was written while it waited for its turn.
            prune(&folder(data), &state.id, &[&state.good, &made.name]);
        }
        Err(error) => state.problem = error.message.clone(),
    }
    save(data, &state)?;
    done
}

fn write(data: &Path, master: &str, state: &mut State, now: i64, free: Option<u64>) -> Result<Made> {
    room(data, free)?;
    let key = with_key(data, master, state)?;
    let work = tempfile::Builder::new().prefix("work-").tempdir_in(folder(data)).map_err(disk)?;
    let (mut packed, contents) = pack(data, work.path(), master, &key, now)?;
    let name = format!("mercury-{}-{}{ENDING}", state.id, stamp(now));
    let target = folder(data).join(&name);
    whole(&target, |part| {
        let mut file = new_file(part)?;
        seal::seal(&key, &mut packed, &mut file)?;
        file.sync_all().map_err(disk)?;
        // What is not sealed goes before the check takes its own room.
        drop(packed);
        fs::remove_file(work.path().join("zip")).map_err(disk)?;
        // Read back from the disk and checked against its own list.
        open_archive(part, &key, work.path()).map(drop)
    })?;
    let size = fs::metadata(&target).map_err(disk)?.len();
    let missing = missing(&contents);
    let counts = contents.counts.unwrap_or_default();
    Ok(Made { name, size, made: now, sha256: checksum(&target)?, counts, missing })
}

/// The backup of the night, when one is owed: the first as soon as somebody has an account, then one
/// after two in the morning, and at the latest thirty hours after the last. A failed one is tried
/// again after an hour.
pub fn nightly(data: &Path, master: &str, now: i64) -> Result<bool> {
    let state = state(data)?;
    let since = state.newest.as_ref().map(|newest| now - newest.made);
    let night = DateTime::from_timestamp_millis(now).is_some_and(|at| (2..7).contains(&at.with_timezone(&Local).hour()));
    let due = match since {
        None => true,
        Some(since) => since >= 30 * HOUR || (night && since >= 20 * HOUR),
    };
    if !due || (state.tried > 0 && (0..HOUR).contains(&(now - state.tried))) || !anybody(data)? {
        return Ok(false);
    }
    make(data, master, now).map(|_| true)
}

/// The check of the week, when one is owed.
pub fn weekly(data: &Path, master: &str, now: i64) -> Result<bool> {
    let state = state(data)?;
    let owed = state.checked.as_ref().is_none_or(|checked| now - checked.at >= 7 * DAY);
    if state.newest.is_none() || !owed {
        return Ok(false);
    }
    verify(data, master, None, now).map(|_| true)
}

fn anybody(data: &Path) -> Result<bool> {
    if !database(data).is_file() {
        return Ok(false);
    }
    let db = Connection::open_with_flags(database(data), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(std::time::Duration::from_secs(8))?;
    exists(&db, "SELECT 1 FROM accounts WHERE address NOT IN (?,?)", [LOCAL, DELETED])
}

/// The file of a backup of this folder, by its name. Nothing else can be asked for.
pub fn file_of(data: &Path, name: &str) -> Result<PathBuf> {
    let found = archives(&folder(data)).into_iter().find(|a| a.file.file_name().is_some_and(|n| n == name));
    found.map(|archive| archive.file).ok_or_else(|| Error::new(404, "There is no backup with this name."))
}

/// The newest backup: what a Mac that keeps a copy asks for.
pub fn newest(data: &Path) -> Result<Option<Made>> {
    let newest = state(data)?.newest;
    Ok(newest.filter(|made| file_of(data, &made.name).is_ok()))
}

/// Restores a backup into an empty folder, opens it and counts. A backup counts as good only then.
pub fn verify(data: &Path, master: &str, name: Option<&str>, now: i64) -> Result<Counts> {
    master_is_long_enough(master)?;
    let _lock = lock(data)?;
    let mut state = state(data)?;
    let name = match name.map(str::to_string).or_else(|| state.newest.as_ref().map(|n| n.name.clone())) {
        Some(name) => name,
        None => return Err(Error::new(404, "There is no backup yet.")),
    };
    let done = (|| {
        let file = file_of(data, &name)?;
        room(data, crate::storage::free_space(data))?;
        let key = backup_key(data, master, &state)?;
        let work = tempfile::Builder::new().prefix("check-").tempdir_in(folder(data)).map_err(disk)?;
        unpack(&file, &key, work.path(), &work.path().join("opened"))
    })();
    let checked = Checked {
        name: name.clone(),
        at: now,
        ok: done.is_ok(),
        counts: done.as_ref().ok().map(|(counts, _)| counts.clone()).unwrap_or_default(),
        missing: done.as_ref().ok().map(|(_, missing)| missing.clone()).unwrap_or_default(),
        problem: done.as_ref().err().map(|error| error.message.clone()).unwrap_or_default(),
    };
    if checked.ok {
        state.good = name;
        crate::backup::clear_open(&database(data));
    }
    state.checked = Some(checked);
    save(data, &state)?;
    done.map(|(counts, _)| counts)
}

/// What the owner's page and the console show.
pub fn status(data: &Path) -> Result<Value> {
    let state = state(data)?;
    let listed: Vec<_> = archives(&folder(data))
        .into_iter()
        .filter_map(|a| Some(json!({"name": a.file.file_name()?.to_str()?, "made": a.made, "size": a.size})))
        .collect();
    Ok(json!({
        "newest": state.newest, "checked": state.checked, "problem": state.problem, "keyShown": state.shown,
        "backups": listed,
    }))
}

// ---- What stays deleted ----

/// The list of deletions as it was last written down.
fn remembered(data: &Path) -> Result<Gone> {
    match fs::read(folder(data).join("deletions.json")) {
        Ok(text) => serde_json::from_slice(&text)
            .map_err(|_| Error::new(500, "The list of deletions is damaged: backups/deletions.json.")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Gone::default()),
        Err(error) => Err(disk(error)),
    }
}

/// Whether the server holds again what was once written down as taken away: a person switched on or
/// invited back.
fn back(db: &Connection, kind: &str, key: &str, who: &str) -> rusqlite::Result<bool> {
    match kind {
        "off" => db.prepare_cached("SELECT 1 FROM credentials WHERE account=? AND disabled=0")?.exists([key]),
        "member" => {
            let sql = "SELECT 1 FROM members m JOIN accounts a ON a.address=m.address \
                       WHERE m.workspace=? AND a.instance=?";
            db.prepare_cached(sql)?.exists([key, who])
        }
        _ => Ok(false),
    }
}

/// What the server in this folder knows to be deleted, with what was written down before. What has
/// been taken back since is no longer on the list.
fn gone(data: &Path) -> Result<Gone> {
    let mut gone = remembered(data)?;
    if database(data).is_file() {
        // A database that is damaged is what a restore is for, so it does not stop one.
        let read = (|| -> Result<()> {
            let db = Connection::open_with_flags(database(data), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            db.busy_timeout(std::time::Duration::from_secs(8))?;
            let mut taken_back = Vec::new();
            for row in &gone.rows {
                if back(&db, &row.0, &row.1, &row.2)? {
                    taken_back.push(row.clone());
                }
            }
            taken_back.iter().for_each(|row| _ = gone.rows.remove(row));
            let mut statement = db.prepare("SELECT kind,key,who,at FROM deletions")?;
            let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            for row in rows {
                gone.rows.insert(row?);
            }
            Ok(())
        })();
        if let Err(error) = read {
            tracing::warn!("list of deletions: {error}");
        }
    }
    for (account, notes) in people_folders(data) {
        let vault = match WorkspaceVault::open_or_init(&notes, "Notes") {
            Ok(vault) => vault,
            Err(error) => {
                tracing::warn!("list of deletions: {error}");
                continue;
            }
        };
        let mut ids = gone.notes.remove(&account).unwrap_or_default();
        ids.extend(vault.deleted_notes());
        // A note taken back from the trash is there again.
        if !ids.is_empty() {
            vault.load_notes().iter().for_each(|note| _ = ids.remove(&note.id));
        }
        if !ids.is_empty() {
            gone.notes.insert(account, ids);
        }
    }
    Ok(gone)
}

fn remember(data: &Path, gone: &Gone) -> Result<()> {
    written(&folder(data).join("deletions.json"), &serde_json::to_vec(gone)?)
}

/// Makes somebody else owner of a workspace whose owner is to go, so that the others keep it: of
/// every workspace of that person, or of `only` this one.
fn hand_over(db: &Connection, address: &str, only: Option<&str>) -> Result<()> {
    let owned = db
        .prepare("SELECT workspace FROM members WHERE address=?1 AND role='owner' AND (?2 IS NULL OR workspace=?2)")?
        .query_map(params![address, only], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for workspace in owned {
        let other: Option<String> = db
            .query_row(
                "SELECT address FROM members WHERE workspace=? AND address!=? ORDER BY role!='admin',rowid LIMIT 1",
                params![workspace, address],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(other) = other {
            db.execute("UPDATE members SET role='member' WHERE workspace=? AND address=?", params![workspace, address])?;
            db.execute("UPDATE members SET role='owner' WHERE workspace=? AND address=?", params![workspace, other])?;
        }
    }
    Ok(())
}

/// Takes out of the restored database what was deleted after the backup was made.
fn delete_again(db: &Connection, config: &Arc<Config>, gone: &Gone) -> Result<()> {
    let address = |instance: &str| -> Result<Option<String>> {
        let sql = "SELECT address FROM accounts WHERE instance=?";
        Ok(db.query_row(sql, [instance], |r| r.get(0)).optional()?)
    };
    // The latest time of each, where something happened more than once: the rows come in that order.
    let latest: BTreeMap<_, _> = gone.rows.iter().map(|(kind, key, who, at)| ((kind, key, who), at)).collect();
    for ((kind, key, who), at) in latest {
        match kind.as_str() {
            "workspace" if exists(db, "SELECT 1 FROM workspaces WHERE id=?", [key])? => {
                crate::outside::forget_all(db, "workspace", key)?;
                db.execute("DELETE FROM workspaces WHERE id=?", [key])?;
            }
            "account" => {
                let Some(person) = address(key)? else { continue };
                hand_over(db, &person, None)?;
                let review = crate::account_removal::preview(db, &person)?;
                let confirmed = serde_json::from_value(json!({"email": person, "review": review}))?;
                crate::account_removal::remove(db, config, &person, &confirmed)?;
            }
            "member" => {
                let Some(person) = address(who)? else { continue };
                // An invitation from before they were removed would let them in again. `at` is a
                // whole second.
                let invited = "DELETE FROM invitations WHERE workspace=? AND address=? AND created<?";
                db.execute(invited, params![key, person, at + 1000])?;
                let sql = "SELECT 1 FROM members WHERE workspace=? AND address=?";
                if !exists(db, sql, [key, &person])? {
                    continue;
                }
                hand_over(db, &person, Some(key))?;
                let owner = "SELECT address FROM members WHERE workspace=? AND role='owner' AND address!=?";
                let owner: Option<String> = db.query_row(owner, [key, &person], |r| r.get(0)).optional()?;
                if let Some(owner) = owner {
                    // As when a person removes them: what they shared stays, and 30 days run.
                    let removal = serde_json::from_value(json!({"address": person}))?;
                    crate::handover::remove(&Ctx::new(db, key, &owner, config)?, removal)?;
                    let since = "UPDATE departures SET at=? WHERE workspace=? AND address=?";
                    db.execute(since, params![at, key, person])?;
                }
            }
            "off" => {
                let owner = "SELECT 1 FROM server_settings WHERE key='owner' AND value=?";
                if let Some(person) = address(key)?
                    && !exists(db, owner, [key])?
                {
                    crate::sign_in::switch_off(db, config, key, &person, *at)?;
                }
            }
            _ => {}
        }
        // With the time it happened, not that of this restore.
        db.execute("INSERT OR REPLACE INTO deletions VALUES(?,?,?,?)", params![kind, key, who, at])?;
    }
    Ok(())
}

// ---- Putting one back ----

/// How a restore went.
#[derive(Debug, Serialize)]
pub struct Restored {
    /// What came back.
    pub counts: Counts,
    /// What is in the backup but was deleted since, and stays deleted.
    pub deleted: u64,
    /// What the backup could not take, or this restore could not bring. See [`missing`].
    pub missing: Vec<String>,
    /// This server did not know some people's passwords, so theirs are those of the day of the backup.
    #[serde(rename = "olderPasswords")]
    pub older_passwords: bool,
}

/// Makes everything in the backup ready inside the data folder. Nothing that is there changes until
/// [`apply`], which the next start of the server does.
pub fn prepare(data: &Path, master: &str, file: &Path, key: &str, now: i64) -> Result<Restored> {
    prepare_if(data, master, file, key, now, |mark| mark())
}

/// [`prepare`] for a restore that something may have overtaken while the file arrived. `take` gets
/// the step that makes the restore count at the next start, and runs it only while it still may.
pub fn prepare_if(
    data: &Path,
    master: &str,
    file: &Path,
    key: &str,
    now: i64,
    take: impl FnOnce(&dyn Fn() -> Result<()>) -> Result<()>,
) -> Result<Restored> {
    master_is_long_enough(master)?;
    let _lock = lock(data)?;
    let stage = data.join(NEXT);
    clear(&stage)?;
    let work = tempfile::Builder::new().prefix("restore-").tempdir_in(folder(data)).map_err(disk)?;
    let done = ready(data, master, file, key, work.path(), &stage).and_then(|restored| {
        take(&|| fs::write(stage.join(READY), stamp(now)).map_err(disk))?;
        keep_key(data, master, key)?;
        Ok(restored)
    });
    if done.is_err() {
        let _ = clear(&stage);
    }
    done
}

/// The key that opened the file is the key of this server from now on, so that the one its owner
/// kept opens the backups made after the restore too.
fn keep_key(data: &Path, master: &str, key: &str) -> Result<()> {
    let mut state = state(data)?;
    state.key = seal_under(master, &seal::normalized(key)?).map_err(|why| Error::new(500, why))?;
    state.shown = true;
    // What this server made before may be locked with another key, so it is not handed out.
    state.newest = None;
    state.tried = 0;
    if state.id.is_empty() {
        state.id = uid().chars().filter(char::is_ascii_hexdigit).take(8).collect();
    }
    save(data, &state)
}

/// After a restore nothing starts by itself until the owner says so.
pub fn resting(db: &Connection) -> Result<bool> {
    exists(db, "SELECT 1 FROM server_settings WHERE key=?", ["resting"])
}

/// "Start the schedules". A time that went by while the server rested is not made up for.
pub fn start_schedules(db: &Connection) -> Result<()> {
    let sql = "SELECT id,data FROM entries WHERE kind='schedule' AND json_extract(data,'$.enabled')=1";
    let rows = db
        .prepare(sql)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, data) in rows {
        let data: Value = serde_json::from_str(&data)?;
        let (next, at) = (data["next"].as_i64().unwrap_or(0), crate::now());
        if next > 0 && next <= at {
            let later = crate::schedules::upcoming(data.as_object().unwrap_or(&Default::default()), at);
            db.execute("UPDATE entries SET data=json_set(data,'$.next',?) WHERE id=?", params![later, id])?;
        }
    }
    db.execute("DELETE FROM server_settings WHERE key='resting'", [])?;
    // Every open window says that schedules rest, so every one reads again.
    db.execute("UPDATE workspaces SET revision=revision+1", [])?;
    Ok(())
}

/// Removes a folder this module makes, by its exact name.
fn clear(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(disk(error)),
        _ => Ok(()),
    }
}

/// Everything but the mark that lets [`apply`] take it.
fn ready(data: &Path, master: &str, file: &Path, key: &str, work: &Path, stage: &Path) -> Result<Restored> {
    let (before, missing) = unpack(file, key, work, stage)?;
    let locked = seal::normalized(key)?;
    // From the backup key to this server's own.
    let under = |stored: &str| -> std::result::Result<String, String> {
        seal_under(master, &open_under(stage, &locked, stored)?)
    };
    let mut folders = vec![stage.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).map_err(disk)? {
            let path = entry.map_err(disk)?.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let rel = path.strip_prefix(stage).ok().and_then(Path::to_str).unwrap_or_default();
            if content::settings_file(rel)
                && let Ok(mut value) = serde_json::from_slice::<Value>(&fs::read(&path).map_err(disk)?)
                && content::reseal(&mut value, &under).0
            {
                fs::write(&path, serde_json::to_vec_pretty(&value)?).map_err(disk)?;
            }
        }
    }
    let database = stage.join(DATABASE);
    let db = Connection::open(&database)?;
    let triggers = content::drop_triggers(&db)?;
    content::change_sealed(&db, Some(&under))?;
    for trigger in triggers {
        db.execute_batch(&trigger)?;
    }
    drop(db);

    let gone = gone(data)?;
    remember(data, &gone)?;
    let config = Arc::new(Config::default());
    // Opening it brings an older backup up to this version.
    let store = Store::open(database.clone(), config.clone()).map_err(|mut error| {
        if error.message.contains("newer version") {
            error.message = "This backup was made by a newer version of Mercury. Update this server, then restore again.".into();
            error.status = 422;
        }
        error
    })?;
    let known = passwords(data);
    let invited = standing(data, "invitations");
    let roles = standing(data, "members");
    let held = held(data);
    let older_passwords = store.write(|db| {
        delete_again(db, &config, &gone)?;
        keep_invitations(db, &invited)?;
        keep_roles(db, &roles)?;
        keep_held(db, &held)?;
        let older = keep_passwords(db, &known)?;
        // Everybody signs in again, and no link or code that was out still works.
        db.execute_batch(
            "DELETE FROM sessions; DELETE FROM session_proofs; DELETE FROM join_codes; DELETE FROM device_codes; \
             DELETE FROM sign_in_waits",
        )?;
        db.execute("INSERT OR REPLACE INTO server_settings VALUES('resting',?)", [crate::now().to_string()])?;
        // A key for an AI tool may have been taken away after the backup was made.
        db.execute("UPDATE credentials SET keys_ended=?", [crate::now()])?;
        let owner = "SELECT a.address FROM accounts a JOIN server_settings s ON s.value=a.instance WHERE s.key='owner'";
        if let Some(owner) = db.query_row(owner, [], |r| r.get::<_, String>(0)).optional()? {
            let act = Act { kind: "restore", decision: "approved", outcome: "a backup was restored", ..Act::default() };
            actions::append(db, &owner, &act)?;
        }
        Ok(older)
    })?;
    // As after a restore on a Mac: no run goes on by itself, and no public page or web address that
    // was stopped since is open again.
    crate::jobs::stop_restored(&store)?;
    store.release();
    drop(store);
    Connection::open(&database)?.query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))?;

    // The folders of those who are gone.
    let db = Connection::open(&database)?;
    for (account, _) in people_folders(stage) {
        if !exists(&db, "SELECT 1 FROM accounts WHERE instance=?", [&account])? {
            clear(&stage.join(PEOPLE).join(&account))?;
        }
    }
    keep_disconnected(data, stage, &db)?;
    drop(db);
    let counts = counted(stage)?;
    let deleted = (before.people + before.notes + before.chats + before.files)
        .saturating_sub(counts.people + counts.notes + counts.chats + counts.files);
    Ok(Restored { counts, deleted, missing, older_passwords })
}

/// How somebody's password is kept, by account: method, rounds, salt and hash.
type Passwords = BTreeMap<String, (String, i64, Option<Vec<u8>>, Option<Vec<u8>>)>;

/// The passwords as they are on this server now. Empty when it has no database that can be read.
fn passwords(data: &Path) -> Passwords {
    let read = || -> rusqlite::Result<Passwords> {
        let db = Connection::open_with_flags(database(data), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_secs(8))?;
        let mut statement = db.prepare("SELECT account,method,rounds,salt,hash FROM credentials")?;
        let rows = statement.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))))?;
        rows.collect()
    };
    read().unwrap_or_default()
}

/// Keeps the password each person has now, or none where it was taken back, so that one of the day of
/// the backup does not work again. Says whether there is somebody this server knew nothing about.
fn keep_passwords(db: &Connection, known: &Passwords) -> Result<bool> {
    let sql = "SELECT account FROM credentials WHERE hash IS NOT NULL";
    let restored = db.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    for (account, (method, rounds, salt, hash)) in known {
        let sql = "UPDATE credentials SET method=?,rounds=?,salt=?,hash=? WHERE account=?";
        db.execute(sql, params![method, rounds, salt, hash, account])?;
    }
    Ok(restored.iter().any(|account| !known.contains_key(account)))
}

/// Who is in a table of this kind now, and as what, by each workspace this server has.
type Standing = BTreeMap<String, BTreeMap<String, String>>;

/// `members` or `invitations` as they are on this server now. Empty when it has no database that can
/// be read.
fn standing(data: &Path, table: &str) -> Standing {
    let read = || -> rusqlite::Result<Standing> {
        let db = Connection::open_with_flags(database(data), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_secs(8))?;
        let sql = format!("SELECT w.id,t.address,t.role FROM workspaces w LEFT JOIN {table} t ON t.workspace=w.id");
        let mut statement = db.prepare(&sql)?;
        let mut rows = statement.query([])?;
        let mut found = Standing::new();
        while let Some(row) = rows.next()? {
            let listed = found.entry(row.get(0)?).or_default();
            if let (Some(address), Some(role)) = (row.get(1)?, row.get(2)?) {
                listed.insert(address, role);
            }
        }
        Ok(found)
    };
    read().unwrap_or_default()
}

/// Gives the members the role they have now, so that one that was lowered since the backup stays
/// lowered. A workspace keeps an owner: when the one it has now is not in the backup, the owner of
/// the backup stays it.
fn keep_roles(db: &Connection, now: &Standing) -> Result<()> {
    for (workspace, roles) in now {
        let sql = "SELECT address,role FROM members WHERE workspace=? ORDER BY role!='owner'";
        let restored = db
            .prepare(sql)?
            .query_map([workspace], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let owner = restored.iter().find(|(address, _)| roles.get(address).is_some_and(|role| role == "owner"));
        // The owner of the backup makes way first: there is only ever one.
        if let Some((owner, _)) = owner {
            let sql = "UPDATE members SET role='admin' WHERE workspace=? AND role='owner' AND address!=?";
            db.execute(sql, [workspace, owner])?;
        }
        for (address, before) in &restored {
            let Some(role) = roles.get(address) else { continue };
            if owner.is_some() || before != "owner" {
                let sql = "UPDATE members SET role=? WHERE workspace=? AND address=?";
                db.execute(sql, params![role, workspace, address])?;
            }
        }
    }
    Ok(())
}

/// The saved secrets and outside agents as they are now, by workspace: data, when changed, version.
type Held = BTreeMap<String, BTreeMap<String, (String, i64, i64)>>;

fn held(data: &Path) -> Held {
    let read = || -> rusqlite::Result<Held> {
        let db = Connection::open_with_flags(database(data), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_secs(8))?;
        let sql = "SELECT w.id,e.id,e.data,e.updated,e.version FROM workspaces w \
                   LEFT JOIN entries e ON e.workspace=w.id AND e.kind IN ('secret','outside')";
        let mut statement = db.prepare(sql)?;
        let mut rows = statement.query([])?;
        let mut found = Held::new();
        while let Some(row) = rows.next()? {
            let listed = found.entry(row.get(0)?).or_default();
            if let Some(id) = row.get(1)? {
                listed.insert(id, (row.get(2)?, row.get(3)?, row.get(4)?));
            }
        }
        Ok(found)
    };
    read().unwrap_or_default()
}

/// A secret or an outside agent that was removed since the backup does not come back, and one that
/// was changed since stays as it is now, with its key and with who may use it.
fn keep_held(db: &Connection, now: &Held) -> Result<()> {
    let sql = "SELECT workspace,id FROM entries WHERE kind IN ('secret','outside')";
    let restored = db
        .prepare(sql)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (workspace, id) in restored {
        let Some(listed) = now.get(&workspace) else { continue };
        match listed.get(&id) {
            Some((data, updated, version)) => {
                let sql = "UPDATE entries SET data=?,updated=?,version=? WHERE id=?";
                db.execute(sql, params![data, updated, version, id])?;
            }
            None => {
                // What was said with a removed agent goes with it, as when a person removes it.
                let turns = "DELETE FROM entries WHERE workspace=? AND kind='outsideTurn' \
                             AND json_extract(data,'$.agent')=?";
                db.execute(turns, [&workspace, &id])?;
                // And it leaves the rooms it was a guest of.
                let guests = "UPDATE entries SET data=json_set(data,'$.guests',json((SELECT json_group_array(json(g.value)) \
                              FROM json_each(entries.data,'$.guests') g WHERE json_extract(g.value,'$.id')!=?1))) \
                              WHERE workspace=?2 AND kind='room' AND EXISTS(SELECT 1 FROM \
                              json_each(entries.data,'$.guests') g WHERE json_extract(g.value,'$.id')=?1)";
                db.execute(guests, [&id, &workspace])?;
                db.execute("DELETE FROM entries WHERE id=?", [&id])?;
            }
        }
    }
    Ok(())
}

/// Takes out the invitations that are not open here any more, so that one that was answered or taken
/// back cannot be used again, and gives the others the role they have now. Those of a workspace this
/// server does not know stay as they are.
fn keep_invitations(db: &Connection, now: &Standing) -> Result<()> {
    let restored = db
        .prepare("SELECT workspace,address FROM invitations")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (workspace, address) in restored {
        let Some(open) = now.get(&workspace) else { continue };
        match open.get(&address) {
            Some(role) => {
                let sql = "UPDATE invitations SET role=? WHERE workspace=? AND address=?";
                db.execute(sql, params![role, workspace, address])?
            }
            None => db.execute("DELETE FROM invitations WHERE workspace=? AND address=?", [&workspace, &address])?,
        };
    }
    Ok(())
}

/// Lets `keep` change a settings file of the backup by the one that is here now. With no file here
/// now, this server knows nothing about it, and the backup's stays as it is.
fn narrow(staged: &Path, now: &Path, keep: impl FnOnce(&mut Value, &Value)) -> Result<()> {
    let read = |path: &Path| fs::read(path).ok().and_then(|text| serde_json::from_slice::<Value>(&text).ok());
    let (Some(mut then), Some(now)) = (read(staged), read(now)) else { return Ok(()) };
    let before = then.clone();
    keep(&mut then, &now);
    if then != before {
        fs::write(staged, serde_json::to_vec_pretty(&then)?).map_err(disk)?;
    }
    Ok(())
}

/// Sign-ins, connected apps and model keys are as this server has them now: what was disconnected,
/// removed or replaced since the backup does not come back, nor do the apps of accounts that are gone.
/// What this server cannot know, as a new one, comes back as it was.
fn keep_disconnected(data: &Path, stage: &Path, restored: &Connection) -> Result<()> {
    // The apps of the company's list: a file for each connection, which names its owner by address.
    let (here, staged) = (data.join(RAIN).join("connections"), stage.join(RAIN).join("connections"));
    let current = Connection::open_with_flags(database(data), OpenFlags::SQLITE_OPEN_READ_ONLY).ok();
    let account = "SELECT 1 FROM accounts WHERE address=?";
    for entry in fs::read_dir(staged).into_iter().flatten().flatten() {
        let record = fs::read(entry.path()).map_err(disk)?;
        let record: Value = serde_json::from_slice(&record).unwrap_or_default();
        let Some(owner) = record["connection"]["owner"].as_str() else { continue };
        let disconnected = here.is_dir()
            && !here.join(entry.file_name()).exists()
            && current.as_ref().is_some_and(|db| exists(db, account, [owner]).unwrap_or(false));
        if disconnected || !exists(restored, account, [owner])? {
            fs::remove_file(entry.path()).map_err(disk)?;
        } else {
            // It keeps its name when its key is replaced, so the one here now counts.
            narrow(&entry.path(), &here.join(entry.file_name()), |then, now| *then = now.clone())?;
        }
    }
    // The company's model keys and the apps its people sign in with.
    for file in ["providers.json", "oauth_apps.json"] {
        let file = Path::new(COMPANY).join(RAIN).join(file);
        narrow(&stage.join(&file), &data.join(&file), |then, now| *then = now.clone())?;
    }
    // Those kept beside a person's notes.
    for (person, notes) in people_folders(stage) {
        let here = data.join(PEOPLE).join(person).join("notes/.rain");
        let staged = notes.join(".rain");
        let file = "oauth_connections.json";
        narrow(&staged.join(file), &here.join(file), |then, now| {
            if let Some(then) = then.as_object_mut() {
                then.retain(|provider, _| now.get(provider).is_some());
                for (provider, connection) in then {
                    // Signed in again since: that sign-in counts. The notes are those of the backup,
                    // so it reads from the start.
                    if now[provider]["connectedAt"] != connection["connectedAt"] {
                        *connection = now[provider].clone();
                        if let Some(fields) = connection.as_object_mut() {
                            fields.insert("watermark".into(), Value::Null);
                        }
                    }
                }
            }
        })?;
        let file = "custom_mcp.json";
        narrow(&staged.join(file), &here.join(file), |then, now| {
            let there = |id: &Value| now.as_array().is_some_and(|now| now.iter().any(|server| &server["id"] == id));
            if let Some(then) = then.as_array_mut() {
                then.retain(|server| there(&server["id"]));
            }
        })?;
        let file = "enterprise.json";
        narrow(&staged.join(file), &here.join(file), |then, now| {
            // Signed out, or signed in elsewhere or with another token, since.
            if now["token"] == "" || ["serverUrl", "tokenHint"].iter().any(|key| then[key] != now[key]) {
                *then = now.clone();
            }
        })?;
    }
    Ok(())
}

// ---- What is cleared away ----

/// Removes what a backup or a restore that was cut off left behind: the database and everybody's notes,
/// unsealed. For the start of a server, when no upload can be under way.
pub fn tidy(data: &Path) -> Result<()> {
    let folder = folder(data);
    if !folder.is_dir() {
        return Ok(());
    }
    // A backup made from the console holds this while it works.
    let _lock = lock(data)?;
    for entry in fs::read_dir(&folder).map_err(disk)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let work = ["work-", "check-", "restore-"].iter().any(|start| name.starts_with(start));
        if work && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            clear(&entry.path())?;
        } else if name == ".upload" || name.ends_with(".partial") {
            fs::remove_file(entry.path()).map_err(disk)?;
        }
    }
    Ok(())
}

/// Takes away the notes folders of accounts that were deleted, also the one a restore set aside. It
/// goes by the database's own list of deletions, so that no folder is taken for being unknown. Who was
/// removed or switched off keeps theirs.
pub fn drop_deleted(data: &Path) -> Result<()> {
    if !database(data).is_file() {
        return Ok(());
    }
    let db = Connection::open_with_flags(database(data), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(std::time::Duration::from_secs(8))?;
    let deleted = "SELECT 1 FROM deletions WHERE kind='account' AND key=?1 \
                   AND NOT EXISTS(SELECT 1 FROM accounts WHERE instance=?1)";
    let aside = fs::read_dir(data.join(BEFORE)).into_iter().flatten().flatten().map(|entry| entry.path());
    for (place, live) in std::iter::once((data.to_path_buf(), true)).chain(aside.map(|path| (path, false))) {
        for entry in fs::read_dir(place.join(PEOPLE)).into_iter().flatten().flatten() {
            if !exists(&db, deleted, [entry.file_name().to_string_lossy()])? {
                continue;
            }
            // What is kept of a notes folder elsewhere on this computer: its index, earlier versions.
            if live {
                clear(&workspace_core::state::dir_for(&entry.path().join("notes")))?;
            }
            clear(&entry.path())?;
        }
    }
    Ok(())
}

/// Takes into use what [`prepare`] made ready. What was there is moved into `before-restore/`.
/// Nothing may have the data folder open. A call that was cut off is finished by the next one.
pub fn apply(data: &Path) -> Result<bool> {
    let stage = data.join(NEXT);
    let Ok(when) = fs::read_to_string(stage.join(READY)) else {
        // One that was never finished.
        clear(&stage)?;
        return Ok(false);
    };
    valid(!when.is_empty() && when.bytes().all(|b| b.is_ascii_digit() || b == b'-'), "The prepared restore is damaged.")?;
    let aside = data.join(BEFORE).join(&when);
    private(&aside)?;
    let keep = |name: &str| -> Result<()> {
        let (now, to) = (data.join(name), aside.join(name));
        match fs::symlink_metadata(&to).is_err() && fs::symlink_metadata(&now).is_ok() {
            true => fs::rename(&now, &to).map_err(disk),
            false => Ok(()),
        }
    };
    if stage.join(DATABASE).exists() {
        // The files SQLite keeps beside a database belong to the old one.
        for name in ["-wal", "-shm"] {
            keep(&format!("{DATABASE}{name}"))?;
        }
    }
    for name in [DATABASE, COMPANY, PEOPLE, RAIN] {
        if stage.join(name).exists() {
            keep(name)?;
            fs::rename(stage.join(name), data.join(name)).map_err(disk)?;
        }
    }
    for (_, notes) in people_folders(data) {
        if let Err(error) = workspace_core::state::settle_twin(&notes, true) {
            tracing::warn!("A restored notes folder keeps the name of another: {error}");
        }
    }
    // Here and not earlier: two folders of one identity cannot both be opened. The list is the one
    // that was written down before: what the folders hold now is the backup, not the server as it was.
    let gone = remembered(data)?;
    for (account, notes) in people_folders(data) {
        delete_notes_again(&notes, gone.notes.get(&account))?;
    }
    clear(&stage)?;
    // Only what the last restore moved aside is kept.
    for entry in fs::read_dir(data.join(BEFORE)).map_err(disk)?.flatten() {
        if entry.path() != aside {
            clear(&entry.path())?;
        }
    }
    Ok(true)
}

/// To the trash, from where a note can still be taken back.
fn delete_notes_again(folder: &Path, ids: Option<&BTreeSet<String>>) -> Result<()> {
    let Some(ids) = ids else { return Ok(()) };
    let failed = |why: &dyn std::fmt::Display| Error::new(500, format!("A deleted note could not be taken out: {why}"));
    let vault = WorkspaceVault::open_or_init(folder, "Notes").map_err(|why| failed(&why))?;
    for id in ids {
        vault.delete_note(id).map_err(|why| failed(&why))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A backup made before long paths were left out still holds them.
    #[test]
    fn a_restore_leaves_out_a_long_path_that_an_older_backup_holds_and_brings_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join(DATABASE);
        let store = Store::open(&database, Arc::new(Config::default())).unwrap();
        let account = "INSERT INTO accounts(address,name,instance) VALUES('pat@example.invalid','Pat','p1')";
        store.write(|db| Ok(db.execute_batch(account)?)).unwrap();
        store.release();
        drop(store);
        Connection::open(&database).unwrap().query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(())).unwrap();

        let mut pack = Pack::new(new_file(&dir.path().join("zip")).unwrap(), KIND, 0);
        pack.add_file(DATABASE, &database).unwrap();
        pack.add("people/p1/notes/kept.md", b"Kept.").unwrap();
        pack.add(&format!("people/p1/notes/{}deep.md", "d/".repeat(600)), b"Deep.").unwrap();
        pack.contents.folders.push(format!("people/p1/notes/{}empty", "e/".repeat(600)));
        pack.contents.counts = Some(count_rows(&database, 2).unwrap());
        let (mut packed, _) = pack.finish().unwrap();
        let key = seal::new_key().unwrap();
        let file = dir.path().join("old.mbk");
        packed.rewind().unwrap();
        seal::seal(&key, &mut packed, &mut new_file(&file).unwrap()).unwrap();

        let into = dir.path().join("opened");
        let (counts, missing) = unpack(&file, &key, dir.path(), &into).unwrap();
        assert_eq!(counts.notes, 1);
        assert!(into.join("people/p1/notes/kept.md").is_file());
        assert!(!into.join("people/p1/notes/d").exists() && !into.join("people/p1/notes/e").exists());
        let line = format!("Something in the notes of pat@example.invalid: {} (2 times)", content::TOO_LONG_HERE);
        assert_eq!(missing, [line]);
    }
}

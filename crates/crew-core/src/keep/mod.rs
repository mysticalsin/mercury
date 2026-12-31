//! Full backup and full export: notes, Brain, chats, files, tasks, meetings and settings in one
//! file, in a folder the person chooses. The daily backup is sealed with a recovery key that is
//! shown once; the export of everything is open files. Keys and sign-ins are in neither.
//!
//! Nothing is deleted from that folder except backups this computer made itself, by their names.

mod content;
pub mod moving;
mod records;
mod restore;
pub mod seal;
pub mod server;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveDateTime};
use guard::secrets;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zip::ZipArchive;

use crate::actions::{self, Act};
use crate::error::{Error, Result, require, valid};
use crate::store::{Store, uid, vault_id};

pub use content::{Contents, LIST, Left, Listed};
pub use restore::{Brought, bring_back, unsealed};

/// Days and weeks of which the newest backup is kept.
const DAYS: usize = 7;
const WEEKS: usize = 4;
const HOUR: i64 = 60 * 60 * 1000;
const ENDING: &str = ".mercurybackup";
const STAMP: &str = "%Y%m%d-%H%M%S%3f";
const KEY_FIELD: &str = "backup_key";

/// Kept beside the database, so that it belongs to this computer and is in no backup.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    folder: PathBuf,
    /// In the names of the backups this computer makes. Only those are ever removed.
    id: String,
    /// A `guard::secrets` reference to the recovery key.
    key: String,
    since: i64,
    last_ok: i64,
    tried: i64,
    problem: String,
    /// What should have been in the last backup and is not.
    missing: Vec<Left>,
    /// The person said yes to a cloud folder while On-device only was on.
    cloud_yes: bool,
}

/// One backup in a folder.
#[derive(Clone, Debug, Serialize)]
pub struct Archive {
    pub file: PathBuf,
    pub made: i64,
    pub size: u64,
}

fn beside(db: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(db);
    name.push(suffix);
    name.into()
}

fn home(db: &Path) -> &Path {
    db.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

fn state(db: &Path) -> Result<Option<State>> {
    match fs::read(beside(db, ".keep.json")) {
        Ok(text) => serde_json::from_slice(&text).map(Some).map_err(|_| {
            Error::new(500, "The backup settings are damaged. Switch backups off and on again.")
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::new(500, format!("The backup settings could not be read: {error}"))),
    }
}

fn save(db: &Path, state: &State) -> Result<()> {
    let text = serde_json::to_string(state)?;
    workspace_core::write_private(&beside(db, ".keep.json"), text.as_bytes())
        .map_err(|error| Error::new(500, format!("The backup settings could not be saved: {error}")))
}

/// The person at this computer. A server has nobody at a desk and keeps its backups its own way.
fn desk(store: &Store) -> Result<&str> {
    store.config.desk_person().ok_or_else(|| Error::new(409, "This is only for Mercury on your own computer."))
}

/// A full copy holds everything in the database, so it is only for a database of one person.
pub fn alone(store: &Store) -> Result<()> {
    let others = "SELECT 1 FROM accounts WHERE address NOT IN (?,?)";
    // The name under which deleted accounts are kept is nobody.
    let not_others = [desk(store)?, crate::account_removal::DELETED];
    let shared = store.read(|db| crate::store::exists(db, others, not_others))?;
    require(
        !shared,
        409,
        "Other people use this workspace file, so a full copy would hold their private things. \
         Download your own records instead.",
    )
}

/// Folders of iCloud Drive, OneDrive and the like, which send what is written into them.
pub fn in_cloud(folder: &Path) -> bool {
    let parts: Vec<_> = folder.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    parts.windows(2).any(|pair| pair[0] == "Library" && (pair[1] == "CloudStorage" || pair[1] == "Mobile Documents"))
        || folder.ancestors().any(synced_by_icloud)
}

/// Desktop or Documents while iCloud Drive syncs them. They keep their paths, and iCloud Drive then
/// has a folder of the same name.
fn synced_by_icloud(folder: &Path) -> bool {
    let (Some(home), Some(name)) = (folder.parent(), folder.file_name()) else { return false };
    if name != "Desktop" && name != "Documents" {
        return false;
    }
    let in_icloud = home.join("Library/Mobile Documents/com~apple~CloudDocs").join(name);
    // A folder that may not be looked at counts as there, which only means being asked.
    !matches!(fs::symlink_metadata(in_icloud), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
}

const MISSING: &str = "The folder is not there. Connect the disk or sign in to the cloud service it is on.";

/// The folder as it will be written to. `yes` is whether the person already said yes to a cloud
/// folder under On-device only.
fn usable(store: &Store, folder: &Path, yes: bool) -> Result<PathBuf> {
    valid(folder.is_absolute(), "Choose a folder by its full path.")?;
    // Never made here: a disk that is not plugged in must not become a folder on this one.
    let real = folder.canonicalize().ok().filter(|real| real.is_dir());
    let real = real.ok_or_else(|| Error::new(503, MISSING))?;
    workspace_core::state::keep_apart(&real).map_err(|why| Error::new(403, why))?;
    let root = store.config.root();
    let vault = root.as_deref().and_then(|root| root.canonicalize().ok());
    valid(
        !vault.is_some_and(|vault| real.starts_with(vault)),
        "Choose a folder outside your notes folder, best on another disk or in a cloud folder.",
    )?;
    let own = workspace_core::state::base_dir();
    let own = [home(store.path()).to_path_buf(), own];
    valid(
        !own.iter().any(|own| own.canonicalize().is_ok_and(|own| real.starts_with(own))),
        "Choose a folder outside Mercury’s own folder.",
    )?;
    if in_cloud(&real) && guard::policy::on_device_only(root.as_deref()) {
        if let Some(held) = guard::policy::held(root.as_deref()) {
            let why = format!(
                "{} This folder is synced to a cloud, so nothing was written. Choose a disk of your own.",
                held.why
            );
            return Err(Error::new(403, why));
        }
        if !yes {
            let question = format!(
                "On-device only is on. {} is synced to a cloud, so what is saved there leaves this Mac. \
                 Allow it for this folder?",
                real.display()
            );
            guard::policy::confirmed(&real.to_string_lossy(), &question)
                .map_err(|refused| Error::new(403, refused.message))?;
        }
    }
    Ok(real)
}

fn record(store: &Store, kind: &str, folder: &Path, outcome: &str) -> Result<()> {
    let destination = folder.display().to_string();
    let act = Act { kind, destination: &destination, decision: "approved", outcome, ..Act::default() };
    store.write(|db| actions::append(db, desk(store)?, &act))
}

/// Switches backups on, to `folder`. Returns the recovery key, which is not shown again.
pub fn switch_on(store: &Store, folder: &Path, now: i64) -> Result<String> {
    alone(store)?;
    let real = usable(store, folder, false)?;
    let root = store.config.root();
    let cloud_yes = in_cloud(&real) && guard::policy::on_device_only(root.as_deref());
    let key = seal::new_key()?;
    let db = store.path();
    let account = secrets::vault_account(home(db), KEY_FIELD);
    let sealed = secrets::seal_secret(home(db), &account, &key).map_err(|why| Error::new(500, why))?;
    record(store, "setting", &real, "daily backups switched on")?;
    let id = uid().chars().take(8).collect();
    save(db, &State { folder: real, id, key: sealed, since: now, cloud_yes, ..State::default() })?;
    Ok(key)
}

/// Stops the daily backup. The files that are there stay.
pub fn switch_off(store: &Store) -> Result<()> {
    if let Ok(Some(state)) = state(store.path()) {
        record(store, "setting", &state.folder, "daily backups switched off")?;
    }
    forget(store.path())
}

/// Removes this computer's backup settings and its copy of the key.
pub fn forget(db: &Path) -> Result<()> {
    if matches!(state(db), Ok(Some(_))) {
        secrets::delete_secret(&secrets::vault_account(home(db), KEY_FIELD));
    }
    match fs::remove_file(beside(db, ".keep.json")) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(Error::new(500, format!("Backups could not be switched off: {error}")))
        }
        _ => Ok(()),
    }
}

/// What Settings shows.
pub fn status(store: &Store) -> Result<Value> {
    let shared = alone(store).err().map(|why| why.message);
    let Some(state) = state(store.path())? else {
        return Ok(json!({"on": false, "shared": shared, "archives": []}));
    };
    let mut problem = state.problem.clone();
    if !state.folder.is_dir() {
        problem = MISSING.into();
    }
    let since = if state.last_ok > 0 { state.last_ok } else { state.since };
    let none_since = (!problem.is_empty()).then_some(since);
    Ok(json!({
        "on": true, "shared": shared, "folder": state.folder, "lastBackup": state.last_ok, "problem": problem,
        "noBackupSince": none_since, "unread": state.missing.len(), "missing": state.missing,
        "archives": archives(&state.folder),
    }))
}

// ---- Making one ----

/// The database, the notes folder and the list, packed into `to`.
fn build(store: &Store, kind: &str, to: File, now: i64) -> Result<(File, Contents)> {
    let db = store.path();
    let work = tempfile::tempdir().map_err(disk)?;
    let copy = work.path().join(content::DATABASE);
    let open = kind == "everything";
    let held = content::database(db, &copy, &store.config, open)?;
    let mut pack = content::Pack::new(to, kind, now);
    if open {
        records::save(&mut pack, &copy)?;
        pack.add("README.md", README.as_bytes())?;
    } else {
        pack.add(content::DATABASE, &fs::read(&copy).map_err(disk)?)?;
    }
    if held > 0 {
        let why = "Their words may quote a note that is locked now, so they are left out of this unlocked copy.";
        pack.lose(format!("Answers of {held} run(s) that read a locked note"), why);
    }
    let root = store.config.root();
    pack.contents.vault = root.as_deref().map(vault_id);
    match &root {
        Some(root) => {
            let root = root.canonicalize().map_err(|_| {
                Error::new(503, "The notes folder is not there right now, so nothing was saved.")
            })?;
            let at = home(db).canonicalize().map_err(disk)?;
            let name = db.file_name().unwrap_or_default();
            // The database and what lies beside it, should it be kept in the notes folder.
            let own: Vec<PathBuf> = ["", "-wal", "-shm", "-journal", ".backups", ".keep.json", ".keep.lock", ".restore"]
                .iter()
                .map(|suffix| beside(&at.join(name), suffix))
                .collect();
            content::notes(&mut pack, &root, &own, open)?;
        }
        None => pack.leave("Notes, tasks and meetings", "No notes folder is open."),
    }
    if fs::read_dir(workspace_core::state::base_dir().join("voice/meetings")).is_ok_and(|mut any| any.next().is_some()) {
        pack.leave("Meeting recordings", "Their sound and live transcript stay on this Mac. Meeting notes are saved.");
    }
    pack.contents.sign_ins = content::sign_ins(home(db), root.as_deref());
    for (what, why) in [
        ("Keys, passwords and sign-ins", "They are never saved. Sign in again and enter the keys again."),
        ("Website sign-ins of the agents’ browser", "Sign in on those websites again."),
        ("Connected Mac apps and outside AI tools", "Connect them again in Settings."),
        ("Folders shared with agents, and permissions for this Mac", "Choose and allow them again."),
        ("What Hover remembers", "It stays on the computer that learned it."),
        ("Search index, downloaded models and caches", "Mercury makes or downloads them again."),
    ] {
        pack.leave(what, why);
    }
    pack.finish()
}

fn disk(error: std::io::Error) -> Error {
    Error::new(500, format!("The file could not be written: {error}"))
}

/// A new file only the owner can read.
fn new_file(path: &Path) -> Result<File> {
    let mut maker = fs::OpenOptions::new();
    maker.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut maker, 0o600);
    maker.open(path).map_err(disk)
}

/// Writes through a partial file, so that a half file never has the name of a whole one.
fn whole<T>(target: &Path, write: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let part = beside(target, ".partial");
    let done = write(&part).and_then(|value| {
        require(!target.exists(), 500, "A file with this name is there already. Try again.")?;
        fs::rename(&part, target).map_err(disk)?;
        Ok(value)
    });
    if done.is_err() {
        // Only the file this call made, by its exact name.
        let _ = fs::remove_file(&part);
    }
    done
}

fn stamp(now: i64) -> String {
    DateTime::from_timestamp_millis(now).unwrap_or_default().format(STAMP).to_string()
}

fn write_backup(store: &Store, state: &State, now: i64) -> Result<(PathBuf, Vec<Left>)> {
    // Somebody may have joined since backups were switched on.
    alone(store)?;
    let folder = usable(store, &state.folder, state.cloud_yes)?;
    let account = secrets::vault_account(home(store.path()), KEY_FIELD);
    let key = secrets::open_secret(home(store.path()), &account, &state.key).map_err(|why| Error::new(500, why))?;
    // Written down before anything goes there.
    record(store, "sync", &folder, "writing a backup")?;
    let (mut packed, contents) = build(store, "backup", tempfile::tempfile().map_err(disk)?, now)?;
    let target = folder.join(format!("mercury-{}-{}{ENDING}", state.id, stamp(now)));
    whole(&target, |part| {
        let mut file = new_file(part)?;
        seal::seal(&key, &mut packed, &mut file)?;
        file.sync_all().map_err(disk)?;
        // Read back from the disk and checked against its own list.
        file.rewind().map_err(disk)?;
        let mut back = tempfile::tempfile().map_err(disk)?;
        seal::open(&key, &mut File::open(part).map_err(disk)?, &mut back)?;
        back.rewind().map_err(disk)?;
        content::check(&mut ZipArchive::new(back).map_err(|_| Error::new(500, seal::DAMAGED))?)?;
        Ok(())
    })?;
    Ok((target, contents.not_included.into_iter().filter(|left| left.lost).collect()))
}

/// One backup, now. Older ones of this computer beyond seven days and four weeks go.
pub fn make(store: &Store, now: i64) -> Result<PathBuf> {
    let db = store.path();
    let lock = fs::File::options().create(true).truncate(false).write(true).open(beside(db, ".keep.lock"));
    let lock = lock.map_err(disk)?;
    lock.lock().map_err(disk)?;
    let Some(mut state) = state(db)? else { return Err(Error::new(409, "Backups are not switched on.")) };
    state.tried = now;
    let done = write_backup(store, &state, now);
    match &done {
        Ok((target, missing)) => {
            (state.last_ok, state.problem, state.missing) = (now, String::new(), missing.clone());
            if let Some(folder) = target.parent() {
                // It was written, so a question about this folder was answered with yes. That holds
                // for the daily backup too.
                state.cloud_yes |= in_cloud(folder) && guard::policy::on_device_only(store.config.root().as_deref());
                // The one just made stays, also when a later one was written while it waited for its turn.
                prune(folder, &state.id, &[target.file_name().and_then(|name| name.to_str()).unwrap_or_default()]);
            }
        }
        Err(error) => state.problem = error.message.clone(),
    }
    // Switched off, or on again with another key, while this one was being written: what is there
    // now must stay.
    if self::state(db)?.is_some_and(|current| current.id == state.id) {
        save(db, &state)?;
    }
    done.map(|(target, _)| target)
}

/// The backup of the day, when one is owed. A failed one is tried again after an hour.
pub fn daily(store: &Store, now: i64) -> Result<bool> {
    let Some(state) = state(store.path())? else { return Ok(false) };
    let day = |at: i64| DateTime::from_timestamp_millis(at).map(|at| at.date_naive());
    let done_today = state.last_ok > 0 && day(state.last_ok) == day(now);
    let just_tried = state.tried > 0 && (0..HOUR).contains(&(now - state.tried));
    if done_today || just_tried {
        return Ok(false);
    }
    make(store, now).map(|_| true)
}

/// The computer and the time in the name of a backup, when it is exactly such a name.
fn named(name: &str) -> Option<(&str, NaiveDateTime)> {
    let (id, stamp) = name.strip_prefix("mercury-")?.strip_suffix(ENDING)?.split_once('-')?;
    let ours = id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit());
    let made = NaiveDateTime::parse_from_str(stamp, STAMP).ok()?;
    (ours && stamp.len() == 18).then_some((id, made))
}

/// Whether a name is exactly one a backup is given, so that it can be used as a file name.
pub fn is_backup_name(name: &str) -> bool {
    named(name).is_some()
}

/// The backups in a folder, of every computer, newest first.
pub fn archives(folder: &Path) -> Vec<Archive> {
    let mut found: Vec<Archive> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let (_, made) = named(name.to_str()?)?;
            let size = entry.metadata().ok().filter(fs::Metadata::is_file)?.len();
            Some(Archive { file: entry.path(), made: made.and_utc().timestamp_millis(), size })
        })
        .collect();
    found.sort_by(|a, b| b.made.cmp(&a.made).then_with(|| b.file.cmp(&a.file)));
    found
}

/// Removes this computer's backups that are no longer the newest of one of the last seven days or
/// four weeks with a backup. Those named in `spare` stay.
fn prune(folder: &Path, id: &str, spare: &[&str]) {
    let (mut days, mut weeks) = (BTreeSet::new(), BTreeSet::new());
    for archive in archives(folder) {
        let name = archive.file.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let Some((maker, made)) = named(name) else { continue };
        if maker != id {
            continue;
        }
        let week = made.iso_week();
        let of_day = days.len() < DAYS && days.insert(made.date());
        let of_week = weeks.len() < WEEKS && weeks.insert((week.year(), week.week()));
        if of_day || of_week || spare.contains(&name) {
            continue;
        }
        let mut start = [0u8; 8];
        let begins = File::open(&archive.file).and_then(|mut file| file.read_exact(&mut start));
        if begins.is_ok() && seal::is_sealed(&start) {
            let _ = fs::remove_file(&archive.file);
        }
    }
}

// ---- Everything, as open files ----

const README: &str = "# Everything in your Mercury\n\nThis copy is not encrypted, so keep it safe.\n\n\
    | Part | What it holds |\n\
    |---|---|\n\
    | `notes/` | Your notes folder as it is: notes, tasks, meetings, attachments and settings |\n\
    | `records/` | Every record of the workspace as JSON: agents, chats, Brain, settings and the rest |\n\
    | `originals/` | Your uploaded files and the pages that were made |\n\
    | `read/` | Readable copies of chats, knowledge and skills |\n\
    | `contents.json` | Every file with its checksum, what to sign in to again, and what is not in here |\n\n\
    To bring it into Mercury, open Settings, Privacy, Full backup, Bring everything back, and choose this file.\n";

/// Writes everything as one zip file of open files into `folder`.
pub fn export_everything(store: &Store, folder: &Path, now: i64) -> Result<Value> {
    alone(store)?;
    let folder = usable(store, folder, false)?;
    record(store, "sync", &folder, "writing an export of everything")?;
    let target = folder.join(format!("mercury-everything-{}.zip", stamp(now)));
    let contents = whole(&target, |part| {
        let (file, contents) = build(store, "everything", new_file(part)?, now)?;
        file.sync_all().map_err(disk)?;
        content::check(&mut ZipArchive::new(file).map_err(|_| Error::new(500, seal::DAMAGED))?)?;
        Ok(contents)
    })?;
    Ok(json!({
        "file": target, "files": contents.files.len(), "signIns": contents.sign_ins,
        "notIncluded": contents.not_included,
    }))
}

// ---- While the app runs ----

/// Makes the daily backup beside chat and website work.
pub struct Dispatcher {
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Dispatcher {
    /// Several local servers can share one database. `leading` says whether this one does the work.
    pub fn start(store: Arc<Store>, leading: impl Fn() -> bool + Send + 'static) -> Self {
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let run = move || {
            while !stop.load(Ordering::Relaxed) {
                if leading() {
                    match daily(&store, crate::store::now()) {
                        Err(error) if error.ended.is_some() => return,
                        Err(error) => tracing::warn!("backup: {error}"),
                        Ok(_) => {}
                    }
                }
                thread::park_timeout(Duration::from_secs(60));
            }
        };
        let thread = thread::Builder::new().name("backups".into()).spawn(run).ok();
        Self { stopped, thread }
    }

    pub fn stop(mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            // A backup under way is left to finish by itself rather than holding up quitting.
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
    }
}

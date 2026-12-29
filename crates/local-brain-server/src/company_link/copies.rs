//! A Mac keeps a copy of its company server's backups: once a day the newest encrypted archive is
//! fetched into a folder the person chose, checked, and seven are kept. The server decides who may:
//! only its owner, with a password once, and until that device is signed out.
//!
//! In that folder Mercury deletes only files it wrote itself, and only while they are still what it
//! wrote.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::extract::{Path as Part, State};
use axum::http::StatusCode;
use axum::{Json, response::IntoResponse};
use chrono::{DateTime, Local};
use crew_core::keep::{self, seal, server};
use guard::policy::{self, Policy};
use guard::secrets;
use reqwest::{Method, Response, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Companies, Company, Result, Stored, bad, here, name, no, permitted, record, refuse, request, root, said, send};
use crate::AppState;
use crate::reply::{Answer, Fault};

const FILE: &str = "company_copies.json";
/// What the backup key is sealed under, followed by the entry.
const KEY_FIELD: &str = "company_backup_key";
const KEPT: usize = 7;
/// Left free on the disk besides the copy.
const SPARE: u64 = 100 * 1024 * 1024;
const HOUR: i64 = 60 * 60 * 1000;
/// A part of the file that takes longer than this has stopped coming.
const QUIET: Duration = Duration::from_secs(60);

const FOLDER_GONE: &str = "The folder is not there. Connect the disk or sign in to the cloud service it is on.";
const NO_ROOM: &str = "There is not enough free room for the copy.";
const CUT_OFF: &str = "The copy was cut off. It goes on where it stopped at the next try.";
const NOT_WHOLE: &str = "The copy did not arrive as the server made it, so it was thrown away. It is fetched again at the next try.";
const WRONG_KEY: &str = "The backup key does not fit this backup. Enter the key this server makes its backups with.";
const NOT_ALLOWED: &str = "This Mac may no longer fetch the backups. Switch the copy on again.";

/// The list of entries is read, changed and written as one step.
static ENTRIES: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    /// Its own name: in the Keychain account, the lock and the unfinished file.
    id: String,
    /// Kept by address, so that connecting again with a new code loses nothing.
    address: String,
    folder: PathBuf,
    /// Sealed with `guard::secrets`, or empty.
    key: String,
    /// The person said yes to contacting this address while On-device only was on.
    asked: bool,
    /// That question named the folder as one that is synced to a cloud.
    cloud_yes: bool,
    since: i64,
    /// When the newest backup of the server was last seen to be here.
    ok: i64,
    tried: i64,
    problem: String,
    last: Option<Last>,
    /// The files Mercury wrote into the folder, the oldest first. Only these are ever removed.
    written: Vec<Written>,
    /// The unfinished file, by name.
    part: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Last {
    name: String,
    made: i64,
    size: u64,
    /// Opened with the backup key and checked, not only by size and checksum.
    opened: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Written {
    name: String,
    size: u64,
    sha256: String,
}

/// The copy of one company's backups, as the interface reads it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupCopy {
    /// The connection, or the entry itself when this Mac is signed out there.
    pub id: String,
    pub address: String,
    pub name: String,
    pub connected: bool,
    pub folder: PathBuf,
    pub has_key: bool,
    /// When the last copy was made, its size and whether it was opened with the key.
    pub last: Option<Value>,
    pub running: bool,
    pub problem: String,
    /// Since when the folder is behind the server, or 0.
    pub out_of_date_since: i64,
}

/// What the newest backup of a server is, as it says.
#[derive(Deserialize)]
struct Newest {
    name: String,
    size: u64,
    made: i64,
    sha256: String,
    #[serde(default)]
    copies: bool,
}

fn day(at: i64) -> Option<chrono::NaiveDate> {
    DateTime::from_timestamp_millis(at).map(|at| at.with_timezone(&Local).date_naive())
}

/// Once a day, and again after an hour when that did not work. While the server has made none today,
/// it is asked a few times more.
fn owed(entry: &Entry, now: i64) -> bool {
    if entry.tried > 0 && (0..HOUR).contains(&(now - entry.tried)) {
        return false;
    }
    let today = day(now);
    let made_today = entry.last.as_ref().is_some_and(|last| day(last.made) == today);
    entry.ok == 0 || day(entry.ok) != today || (!made_today && now - entry.ok >= 6 * HOUR)
}

/// Fetches what is owed, for every company. The clock of the app asks this.
pub async fn due(app: AppState) {
    if policy::on_server() {
        return;
    }
    Companies::here().copy_due(&root(&app), crew_core::now()).await;
}

fn account(id: &str) -> String {
    format!("{KEY_FIELD}_{id}")
}

/// One run at a time for one entry, also between two programs on this Mac.
fn hold(home: &Path, id: &str) -> Option<File> {
    let file = File::options().create(true).truncate(false).write(true).open(home.join(format!(".copy-{id}.lock"))).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

fn private_file(path: &Path, append: bool) -> std::io::Result<File> {
    let mut maker = File::options();
    maker.create(true).write(true).append(append).truncate(!append);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut maker, 0o600);
    maker.open(path)
}

fn length(path: &Path) -> Option<u64> {
    fs::symlink_metadata(path).ok().filter(fs::Metadata::is_file).map(|found| found.len())
}

/// A file Mercury wrote that is still what it wrote.
fn unchanged(folder: &Path, written: &Written) -> bool {
    let path = folder.join(&written.name);
    length(&path) == Some(written.size) && server::checksum(&path).is_ok_and(|sha| sha == written.sha256)
}

fn disk(error: std::io::Error) -> Fault {
    match error.kind() {
        std::io::ErrorKind::StorageFull => refuse(NO_ROOM),
        _ => refuse(format!("The file could not be written: {error}")),
    }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|_| Fault::new(StatusCode::INTERNAL_SERVER_ERROR, "The copy could not be checked."))
}

/// The folder as it will be written to. It is never made: a disk that is not plugged in must not
/// become a folder on this one.
fn usable(home: &Path, root: &Path, folder: &Path) -> Result<PathBuf> {
    let folder = match (folder.strip_prefix("~"), directories::UserDirs::new()) {
        (Ok(rest), Some(dirs)) => dirs.home_dir().join(rest),
        _ => folder.to_path_buf(),
    };
    if !folder.is_absolute() {
        return Err(refuse("Choose a folder by its full path."));
    }
    let real = folder.canonicalize().ok().filter(|real| real.is_dir()).ok_or_else(|| refuse(FOLDER_GONE))?;
    workspace_core::state::keep_apart(&real).map_err(no)?;
    let own = [home.to_path_buf(), workspace_core::state::base_dir(), root.to_path_buf()];
    if own.iter().any(|own| own.canonicalize().is_ok_and(|own| real.starts_with(own))) {
        return Err(refuse("Choose a folder outside Mercury’s own folder and your notes."));
    }
    Ok(real)
}

fn on_this_computer(address: &str) -> bool {
    url::Url::parse(address).ok().is_some_and(|url| url.host_str().is_some_and(here))
}

/// Whether this Mac may contact the address with nobody there to be asked. The organization's rule
/// has no exception. The person's own gave way when they said yes as they switched the copy on.
fn allowed(root: &Path, entry: &Entry) -> Result<()> {
    permitted(root, &entry.address)?;
    // What lands in a synced folder leaves this Mac, wherever it came from.
    let synced = keep::in_cloud(&entry.folder) && policy::on_device_only(Some(root));
    // A server tried on this computer is inside it.
    if on_this_computer(&entry.address) && !synced {
        return Ok(());
    }
    if Policy::current(Some(root)).on_device_only {
        return Err(no("Set by your organization: on-device only. Nothing was fetched."));
    }
    if synced && !entry.cloud_yes {
        return Err(no(format!(
            "On-device only is on and the folder is synced to a cloud, so nothing was fetched. Choose a disk of your own, \
             switch the copy on again to allow it, or {}.",
            policy::switch()
        )));
    }
    if !on_this_computer(&entry.address) && !entry.asked && policy::on_device_only(Some(root)) {
        return Err(no(format!("On-device only is on, so nothing was fetched. Switch the copy on again to allow it, or {}.", policy::switch())));
    }
    Ok(())
}

impl Companies {
    fn entries(&self) -> Result<Vec<Entry>> {
        Ok(workspace_core::files::settings(&self.home.join(FILE))?.unwrap_or_default())
    }

    fn save_entries<T>(&self, step: impl FnOnce(&mut Vec<Entry>) -> T) -> Result<T> {
        let _held = ENTRIES.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = self.entries()?;
        let done = step(&mut list);
        let content = serde_json::to_vec_pretty(&list).map_err(|error| error.to_string())?;
        workspace_core::write_private(&self.home.join(FILE), &content)?;
        Ok(done)
    }

    /// Writes down how a run stands. When the copy was set up anew meanwhile, only what the run did
    /// in the same folder: the files it wrote are counted whatever the settings are now.
    fn keep_entry(&self, entry: &Entry) -> Result<()> {
        self.save_entries(|list| {
            let Some(known) = list.iter_mut().find(|known| known.id == entry.id) else { return };
            if known.since == entry.since {
                *known = entry.clone();
            } else if known.folder == entry.folder {
                (known.written, known.part, known.last) = (entry.written.clone(), entry.part.clone(), entry.last.clone());
                if let Some(last) = known.last.as_mut().filter(|_| known.key != entry.key) {
                    last.opened = false;
                }
            }
        })
    }

    /// The entry of a connection, or of an entry whose connection is gone.
    fn entry(&self, id: &str) -> Result<Option<Entry>> {
        let address = self.find(id).ok().map(|company| company.address);
        let found = self.entries()?.into_iter().find(|entry| entry.id == id || Some(&entry.address) == address.as_ref());
        Ok(found)
    }

    fn connection(&self, address: &str) -> Result<Option<Stored>> {
        Ok(self.load()?.into_iter().find(|company| company.address == address))
    }

    /// Every copy that is switched on.
    pub fn copies(&self, now: i64) -> Result<Vec<BackupCopy>> {
        let entries = self.entries()?;
        entries.into_iter().map(|entry| self.shown(&entry, now)).collect()
    }

    fn shown(&self, entry: &Entry, now: i64) -> Result<BackupCopy> {
        let connection = self.connection(&entry.address)?;
        let mut problem = entry.problem.clone();
        if !entry.folder.is_dir() {
            problem = FOLDER_GONE.into();
        }
        if connection.is_none() {
            problem = format!("This Mac was signed out of {}. Connect it again, then switch the copy on again.", name(&entry.address));
        }
        let made = entry.last.as_ref().map_or(0, |last| last.made);
        let mut since = 0;
        if !problem.is_empty() {
            since = if entry.ok > 0 { entry.ok } else { entry.since };
        } else if entry.ok > 0 && now - entry.ok > 36 * HOUR {
            (since, problem) = (entry.ok, "Mercury has not asked the server since then.".into());
        } else if made > 0 && now - made > 48 * HOUR {
            (since, problem) = (made, "The server has made no newer backup since then.".into());
        }
        let last = entry.last.as_ref().map(|last| json!({"made": last.made, "size": last.size, "opened": last.opened}));
        Ok(BackupCopy {
            id: connection.map_or_else(|| entry.id.clone(), |company| company.id),
            connected: self.connection(&entry.address)?.is_some(),
            address: entry.address.clone(),
            name: name(&entry.address),
            folder: entry.folder.clone(),
            has_key: !entry.key.is_empty(),
            last,
            running: hold(&self.home, &entry.id).is_none(),
            problem,
            out_of_date_since: since,
        })
    }

    /// Removes the settings and the saved key. The files in the folder stay.
    pub(super) fn forget_copies(&self, address: &str) -> Result<()> {
        let gone = self.save_entries(|list| {
            let gone: Vec<_> = list.iter().filter(|entry| entry.address == address).cloned().collect();
            list.retain(|entry| entry.address != address);
            gone
        })?;
        for entry in gone {
            secrets::delete_sealed(&account(&entry.id), &entry.key);
        }
        Ok(())
    }

    /// Switches the copy on, or changes it. The password goes to the server once, which then lets
    /// this device fetch. An empty `key` keeps the one saved before, if there is one.
    pub async fn keep_copies(&self, root: &Path, id: &str, folder: &Path, password: &str, key: &str) -> Result<Company> {
        let company = self.find(id)?;
        let folder = usable(&self.home, root, folder)?;
        let key = key.trim();
        if !key.is_empty() {
            seal::normalized(key).map_err(|why| refuse(why.message))?;
        }
        let token = self.key(&company)?;
        // Only a question that is put now can be answered with yes.
        let asked = policy::on_device_only(Some(root));
        let cloud = keep::in_cloud(&folder) && asked;
        permitted(root, &company.address)?;
        let synced = if cloud { " The folder you chose is synced to a cloud." } else { "" };
        let question = format!(
            "On-device only is on. Contact {} now and once every day, to keep a copy of its backups on this Mac?{synced}",
            company.address
        );
        policy::outbound_by_hand(Some(root), &company.address, &question).map_err(|refused| no(refused.message))?;
        record(root, "setting", &company.address, "Keeping a copy of the backups on this Mac")?;
        let address = &company.address;
        for (path, body) in [("/api/door/confirm", json!({"password": password})), ("/api/admin/backup/copies", json!({}))] {
            let asked = request(address, Method::POST, path)?.bearer_auth(&token).json(&body);
            let response = send(address, asked).await?;
            if response.status() == StatusCode::UNAUTHORIZED && path.ends_with("copies") {
                return Err(refuse(format!("This Mac was signed out of {}. Connect it again.", name(&company.address))));
            }
            if !response.status().is_success() {
                return Err(said(response).await);
            }
        }

        let earlier = self.entries()?.into_iter().find(|entry| entry.address == company.address);
        let mut entry = earlier.unwrap_or_else(|| Entry { id: uuid::Uuid::new_v4().simple().to_string(), address: company.address.clone(), ..Entry::default() });
        // What lies in another folder is not this one's to manage.
        if entry.folder != folder {
            (entry.ok, entry.last, entry.written, entry.part) = (0, None, Vec::new(), String::new());
        }
        if !key.is_empty() {
            let sealed = secrets::seal_secret(&self.home, &account(&entry.id), key)?;
            entry.key = sealed;
            // What is there was not opened with this key.
            entry.ok = 0;
            if let Some(last) = &mut entry.last {
                last.opened = false;
            }
        }
        // A server on this computer is contacted without a question, so none named the folder.
        entry.cloud_yes = cloud && !on_this_computer(&company.address);
        (entry.folder, entry.asked, entry.since, entry.tried, entry.problem) =
            (folder, asked, crew_core::now(), 0, String::new());
        self.save_entries(|list| {
            list.retain(|known| known.address != entry.address);
            list.push(entry);
        })?;
        Ok(company.shown())
    }

    /// Switches the copy off and tells the server, under the rule of Disconnect. The files stay.
    pub async fn stop_copies(&self, root: &Path, id: &str) -> Result<bool> {
        let Some(entry) = self.entry(id)? else { return Ok(true) };
        record(root, "setting", &entry.address, "No longer keeping a copy of the backups")?;
        let told = match self.connection(&entry.address)? {
            Some(company) if !Policy::current(Some(root)).on_device_only && permitted(root, &company.address).is_ok() => {
                let token = self.key(&company)?;
                let asked = request(&company.address, Method::POST, "/api/door/devices/here/stop-copies")?;
                let answer = send(&company.address, asked.bearer_auth(token).json(&json!({}))).await;
                answer.is_ok_and(|response| response.status().is_success())
            }
            _ => false,
        };
        self.forget_copies(&entry.address)?;
        Ok(told)
    }

    /// [`Companies::copy_now`] for every entry that is owed a copy.
    pub async fn copy_due(&self, root: &Path, now: i64) {
        for entry in self.entries().unwrap_or_default() {
            if owed(&entry, now)
                && let Err(why) = self.copy_now(root, &entry.id, now).await
            {
                tracing::warn!("copy of a company's backup: {}", why.message);
            }
        }
    }

    /// Fetches the newest backup when it is not here yet. False when a run is under way already.
    /// What went wrong is written down with the entry and returned.
    pub async fn copy_now(&self, root: &Path, id: &str, now: i64) -> Result<bool> {
        let entry = self.entry(id)?.ok_or_else(|| refuse("The copy of this company’s backups is not switched on."))?;
        let Some(_held) = hold(&self.home, &entry.id) else { return Ok(false) };
        // Read again: the run before this one may have just written it.
        let Some(mut entry) = self.entry(&entry.id)? else { return Ok(false) };
        entry.tried = now;
        let done = self.fetch(root, &mut entry, now).await;
        match &done {
            Ok(()) => (entry.ok, entry.problem) = (now, String::new()),
            Err(why) => entry.problem = why.message.clone(),
        }
        self.keep_entry(&entry)?;
        done.map(|()| true)
    }

    async fn fetch(&self, root: &Path, entry: &mut Entry, now: i64) -> Result<()> {
        let company = self.connection(&entry.address)?.ok_or_else(|| refuse("This Mac is signed out there."))?;
        let signed_out = || refuse(format!("This Mac was signed out of {}. Connect it again, then switch the copy on again.", name(&company.address)));
        allowed(root, entry)?;
        let folder = entry.folder.clone();
        if !folder.is_dir() {
            return Err(refuse(FOLDER_GONE));
        }
        let token = self.key(&company)?;
        let address = &company.address;
        let asked = request(address, Method::GET, "/api/admin/backup/newest")?.bearer_auth(&token);
        let response = send(address, asked).await?;
        let newest: Newest = match response.status() {
            status if status.is_success() => {
                let body = crate::body::json(response).await.and_then(|body| serde_json::from_value(body).ok());
                body.ok_or_else(|| bad("The server sent an answer Mercury can’t read."))?
            }
            StatusCode::UNAUTHORIZED => return Err(signed_out()),
            _ => return Err(said(response).await),
        };
        if !newest.copies {
            return Err(refuse(NOT_ALLOWED));
        }
        // It becomes the name of a file here, so it can be nothing but the name of a backup.
        if !keep::is_backup_name(&newest.name) {
            return Err(bad("The server named its backup in a way Mercury does not accept."));
        }
        let key = match entry.key.is_empty() {
            true => None,
            false => Some(secrets::open_secret(&self.home, &account(&entry.id), &entry.key)?),
        };

        let target = folder.join(&newest.name);
        if target.exists() {
            let here = entry.last.as_ref().filter(|last| last.name == newest.name && (last.opened || key.is_none()));
            if here.is_some() && length(&target) == Some(newest.size) {
                return Ok(());
            }
            // Never written over: only the very same bytes count as the copy.
            let (file, sha) = (target.clone(), newest.sha256.clone());
            if !blocking(move || server::checksum(&file).is_ok_and(|found| found == sha)).await? {
                return Err(refuse(format!("{} is in the folder already with other content, so nothing was written over it.", newest.name)));
            }
            let opened = open(&target, key).await?;
            entry.last = Some(Last { name: newest.name, made: newest.made, size: newest.size, opened });
            return Ok(());
        }

        let part_name = format!("{}.{}.part", newest.name, entry.id);
        if !entry.part.is_empty() && entry.part != part_name {
            // The unfinished copy of an older backup, which Mercury wrote.
            let _ = fs::remove_file(folder.join(&entry.part));
        }
        entry.part = part_name.clone();
        entry.tried = now;
        self.keep_entry(entry)?;
        let part = folder.join(&part_name);
        let mut have = length(&part).unwrap_or(0);
        if have > newest.size {
            fs::remove_file(&part).map_err(disk)?;
            have = 0;
        }
        let short = |at: &Path, needed: u64| (self.free)(at).is_some_and(|free| free < needed.saturating_add(SPARE));
        // Opening it with the key takes a second file for a while.
        if short(&folder, newest.size - have) || (key.is_some() && short(&std::env::temp_dir(), newest.size)) {
            return Err(refuse(NO_ROOM));
        }
        if have < newest.size || !part.exists() {
            let mut asked = request(address, Method::GET, "/api/admin/backup/newest/file")?
                .bearer_auth(&token)
                // Each part has its own limit below.
                .timeout(Duration::from_secs(12 * 60 * 60));
            if have > 0 {
                asked = asked.header(header::RANGE, format!("bytes={have}-"));
            }
            let response = send(address, asked).await?;
            match response.status() {
                StatusCode::OK | StatusCode::PARTIAL_CONTENT => {}
                StatusCode::UNAUTHORIZED => return Err(signed_out()),
                StatusCode::FORBIDDEN => return Err(refuse(NOT_ALLOWED)),
                _ => return Err(said(response).await),
            }
            receive(response, &part, &newest).await?;
        }
        let (file, sha, size) = (part.clone(), newest.sha256.clone(), newest.size);
        let whole = blocking(move || length(&file) == Some(size) && server::checksum(&file).is_ok_and(|found| found == sha)).await?;
        if !whole {
            let _ = fs::remove_file(&part);
            return Err(refuse(NOT_WHOLE));
        }
        // A key that does not fit leaves the whole file, so that the right one needs no new download.
        let opened = open(&part, key).await?;
        // Switched off while it was coming: nothing new is left in the folder.
        if !self.entries()?.iter().any(|known| known.id == entry.id) {
            let _ = fs::remove_file(&part);
            return Ok(());
        }
        if target.exists() {
            return Err(refuse(format!("{} appeared in the folder meanwhile, so nothing was written over it.", newest.name)));
        }
        fs::rename(&part, &target).map_err(disk)?;
        entry.part.clear();
        entry.written.retain(|written| written.name != newest.name);
        entry.written.push(Written { name: newest.name.clone(), size: newest.size, sha256: newest.sha256 });
        entry.last = Some(Last { name: newest.name, made: newest.made, size: newest.size, opened });
        // Only now that the new one is whole.
        let extra = entry.written.len().saturating_sub(KEPT);
        let old: Vec<Written> = entry.written.drain(..extra).collect();
        blocking(move || {
            for written in old.iter().filter(|written| unchanged(&folder, written)) {
                let _ = fs::remove_file(folder.join(&written.name));
            }
        })
        .await
    }
}

/// Opens the file with the backup key, when there is one, and checks it. False without a key.
async fn open(file: &Path, key: Option<String>) -> Result<bool> {
    let Some(key) = key else { return Ok(false) };
    let file = file.to_path_buf();
    match blocking(move || server::check_copy(&file, &key)).await? {
        Ok(()) => Ok(true),
        Err(why) if why.message == seal::WRONG_KEY.replace("recovery key", "backup key") => Err(refuse(WRONG_KEY)),
        Err(why) => Err(refuse(why.message)),
    }
}

/// Writes the answer into the unfinished file: after what is there when the server goes on from
/// there, and from the start otherwise.
async fn receive(mut response: Response, part: &Path, newest: &Newest) -> Result<()> {
    let named = response.headers().get(header::CONTENT_DISPOSITION).and_then(|value| value.to_str().ok());
    if !named.is_some_and(|named| named.contains(&newest.name)) {
        return Err(refuse("The server made a new backup meanwhile. It is fetched at the next try."));
    }
    let resumed = response.status() == StatusCode::PARTIAL_CONTENT;
    let mut file = private_file(part, resumed).map_err(disk)?;
    let mut size = if resumed { length(part).unwrap_or(0) } else { 0 };
    loop {
        let chunk = match tokio::time::timeout(QUIET, response.chunk()).await {
            Ok(Ok(Some(chunk))) => chunk,
            Ok(Ok(None)) => break,
            _ => return Err(bad(CUT_OFF)),
        };
        size += chunk.len() as u64;
        if size > newest.size {
            let _ = fs::remove_file(part);
            return Err(refuse(NOT_WHOLE));
        }
        if let Err(error) = file.write_all(&chunk) {
            // What fills a full disk goes again.
            if error.kind() == std::io::ErrorKind::StorageFull {
                let _ = fs::remove_file(part);
            }
            return Err(disk(error));
        }
    }
    file.sync_all().map_err(disk)?;
    match size < newest.size {
        true => Err(bad(CUT_OFF)),
        false => Ok(()),
    }
}

// ---- What the settings of a company ask ----

/// What the dialog shows: the copy as it stands and, where the server can be asked without a
/// question of its own, whether this person owns it.
pub(super) async fn show(State(app): State<AppState>, Part(id): Part<String>) -> Answer {
    let companies = Companies::here();
    let company = companies.find(&id)?;
    let copy = companies.copies(crew_core::now())?.into_iter().find(|copy| copy.id == id);
    let owner = companies.owns(&root(&app), &company).await;
    Ok(Json(json!({"copy": copy, "owner": owner})))
}

impl Companies {
    /// Whether the server says this person owns it. `None` when it was not asked or did not say.
    pub(super) async fn owns(&self, root: &Path, company: &Stored) -> Option<bool> {
        permitted(root, &company.address).ok()?;
        policy::outbound(Some(root), &company.address, false).ok()?;
        let token = self.key(company).ok()?;
        let asked = request(&company.address, Method::GET, "/api/session").ok()?.bearer_auth(token);
        let response = send(&company.address, asked).await.ok()?;
        crate::body::json(response).await?["server"]["owner"].as_bool()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct On {
    folder: PathBuf,
    password: String,
    #[serde(default)]
    key: String,
}

/// Starts a run and waits a moment for it, so that a small one is done when the answer arrives.
async fn start(app: &AppState, id: String) -> Result<Value> {
    let root = root(app);
    let run = tokio::spawn(async move { Companies::here().copy_now(&root, &id, crew_core::now()).await.map(drop) });
    // What went wrong is kept with the copy, where the page reads it.
    let _ = tokio::time::timeout(Duration::from_secs(3), run).await;
    Ok(json!({"copies": Companies::here().copies(crew_core::now())?}))
}

pub(super) async fn on(State(app): State<AppState>, Part(id): Part<String>, Json(asked): Json<On>) -> Answer {
    Companies::here().keep_copies(&root(&app), &id, &asked.folder, &asked.password, &asked.key).await?;
    Ok(Json(start(&app, id).await?))
}

pub(super) async fn now(State(app): State<AppState>, Part(id): Part<String>) -> Answer {
    Ok(Json(start(&app, id).await?))
}

pub(super) async fn off(State(app): State<AppState>, Part(id): Part<String>) -> Result<axum::response::Response> {
    let told = Companies::here().stop_copies(&root(&app), &id).await?;
    Ok(Json(json!({"told": told})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_device_only_holds_until_the_yes_and_the_organization_has_no_exception() {
        let root = tempfile::tempdir().unwrap();
        let mut entry = Entry { address: "https://company.invalid".into(), ..Entry::default() };
        // A new folder is on-device only.
        let why = allowed(root.path(), &entry).unwrap_err();
        assert!(why.message.contains("On-device only is on"), "{}", why.message);
        entry.asked = true;
        assert!(allowed(root.path(), &entry).is_ok());
        // The yes to the address says nothing about a synced folder.
        entry.folder = root.path().join("Library/CloudStorage/Drive");
        let why = allowed(root.path(), &entry).unwrap_err();
        assert!(why.message.contains("synced to a cloud"), "{}", why.message);
        entry.cloud_yes = true;
        assert!(allowed(root.path(), &entry).is_ok());
        let strict = Policy { on_device_only: true, ..Default::default() };
        guard::policy::set_for_test(root.path(), strict);
        let why = allowed(root.path(), &entry).unwrap_err();
        assert!(why.message.contains("organization"), "{}", why.message);
    }
}

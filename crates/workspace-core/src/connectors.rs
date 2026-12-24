//! Copies notes, messages and files from other apps into the vault. The other app's data is
//! only ever read, from a private snapshot. Each sync reads what changed since the last one,
//! moves copies of deleted items to the trash, and never takes something it could not look at
//! for deleted.

mod databases;
mod mac;
mod plist;
pub mod documents;
#[cfg(test)]
mod mac_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use databases::decode_apple_notes_zdata;
pub use documents::strip_rtf;

use crate::defense::scrub_secrets;
use crate::files::Problem;
use crate::format::{FormatError, NoteItem, atomic_write, version_of};
use crate::insights::counted;
use crate::vault::{NoteEdit, WorkspaceVault, copy_mark, now};

/// Raised when the text made from an item changes, so that every item is read once more.
const READER: u32 = 1;
const PER_REPORT: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    Permission,
    Missing,
    Paused,
    Busy,
    Failed,
}

/// Why a sync did not run, and where a person can fix it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorError {
    pub kind: ErrorKind,
    pub message: String,
    pub settings_path: Option<String>,
    pub settings_url: Option<String>,
}

const FULL_DISK: &str = "System Settings > Privacy & Security > Full Disk Access";
const FULL_DISK_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
const FILES: &str = "System Settings > Privacy & Security > Files and Folders";
const FILES_URL: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders";

impl ConnectorError {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), settings_path: None, settings_url: None }
    }

    fn failed(what: impl fmt::Display) -> Self {
        Self::new(ErrorKind::Failed, what.to_string())
    }

    /// Says what kept Mercury from opening `path`, which belongs to `app`.
    fn opening(app: &str, path: &Path, error: &io::Error, database: bool) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied => {
                let (settings, url) = if database { (FULL_DISK, FULL_DISK_URL) } else { (FILES, FILES_URL) };
                Self {
                    settings_path: Some(settings.into()),
                    settings_url: Some(url.into()),
                    ..Self::new(ErrorKind::Permission, format!("macOS does not let Mercury read {app} yet. Open {settings}, turn on Mercury, then sync again."))
                }
            }
            io::ErrorKind::NotFound => Self::new(ErrorKind::Missing, format!("{app} was not found at {}.", path.display())),
            _ => Self::failed(format!("{app} could not be read: {error}")),
        }
    }
}

impl fmt::Display for ConnectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConnectorError {}

impl From<rusqlite::Error> for ConnectorError {
    fn from(e: rusqlite::Error) -> Self {
        Self::failed(format!("The app's database has a form Mercury does not know: {e}"))
    }
}

impl From<FormatError> for ConnectorError {
    fn from(e: FormatError) -> Self {
        Self::failed(e)
    }
}

impl From<io::Error> for ConnectorError {
    fn from(e: io::Error) -> Self {
        Self::failed(e)
    }
}

type Result<T> = std::result::Result<T, ConnectorError>;

/// The items of a source as they are now.
#[derive(Debug, Default)]
struct Found {
    /// Reference to a text that is different when the item is different.
    items: BTreeMap<String, String>,
    /// References that could not be looked at, or the start of them.
    problems: Vec<Problem>,
    /// The start of the references of a folder that has nothing in it.
    empty: Vec<String>,
    /// Items protected by the other app's own password.
    locked: usize,
}

fn inside(place: &str, reference: &str) -> bool {
    place.is_empty() || reference.strip_prefix(place).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Found {
    fn deleted(&self, reference: &str) -> bool {
        // A problem without a path means that anything may be where it could not be looked.
        let mut hidden = self.problems.iter().map(|p| p.path.as_str()).chain(self.empty.iter().map(String::as_str));
        !self.items.contains_key(reference) && !hidden.any(|place| inside(place, reference))
    }
}

/// One item, ready to be saved as a note.
#[derive(Debug, Clone, Default)]
pub struct Text {
    pub title: String,
    pub folder: String,
    pub body: String,
    pub tags: Vec<String>,
    pub category: &'static str,
    pub created: Option<String>,
    pub updated: Option<String>,
}

trait Source {
    fn items(&mut self) -> Result<Found>;
    /// `None` when the item has no text.
    fn read(&mut self, reference: &str) -> Result<Option<Text>>;
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ConnectorConfig {
    id: String,
    enabled: bool,
    paused: bool,
    custom_path: Option<String>,
    watched_folders: Vec<String>,
    selected_chats: Vec<String>,
    last_synced_at: Option<String>,
    last_error: Option<String>,
    settings_path: Option<String>,
    settings_url: Option<String>,
    last_report: Option<SyncConnectorReport>,
}

/// What the last sync left behind. Kept per connector, outside the vault.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Progress {
    vault: String,
    /// The state of the source after the last complete sync. The same state needs no work.
    watermark: String,
    items: BTreeMap<String, Seen>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    stamp: String,
    /// False for an item without text, which has no note.
    copied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorDescriptor {
    pub id: String,
    pub name: String,
    pub category: String, // apple | productivity | messaging | knowledge | files
    pub description: String,
    pub read_only: bool,
    pub requires_fda: bool,
    pub default_path: Option<String>,
    pub effective_path: Option<String>,
    pub detected_on_disk: bool,
    pub enabled: bool,
    pub paused: bool,
    pub watched_folders: Vec<String>,
    pub selected_chats: Vec<String>,
    pub last_synced_at: Option<String>,
    /// Copies from this app that are in the vault now.
    pub synced_count: usize,
    pub last_error: Option<String>,
    /// Where macOS keeps the switch that is missing.
    pub settings_path: Option<String>,
    pub settings_url: Option<String>,
    pub last_report: Option<SyncConnectorReport>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncConnectorReport {
    pub connector_id: String,
    /// Copies in the vault after this sync.
    pub synced_notes: usize,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub skipped: usize,
    pub removed_stale: usize,
    pub locked: usize,
    pub problems: Vec<Problem>,
    pub synced_at: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConnectorUpdateInput {
    pub enabled: Option<bool>,
    pub paused: Option<bool>,
    pub custom_path: Option<String>,
    pub watched_folders: Option<Vec<String>>,
    pub selected_chats: Option<Vec<String>>,
}

struct Meta {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    description: &'static str,
    database: bool,
}

const CATALOG: &[Meta] = &[
    Meta { id: "apple_notes", name: "Apple Notes", category: "apple", description: "Copies your notes with headings, lists and checklists. Notes locked with a password are left out.", database: true },
    Meta { id: "imessage", name: "Messages", category: "messaging", description: "Copies conversations, one note for each chat and month. Name the chats you want, or leave it empty for all.", database: true },
    Meta { id: "apple_reminders", name: "Apple Reminders", category: "apple", description: "Copies each reminder list with due dates, priorities and what is done.", database: true },
    Meta { id: "things3", name: "Things", category: "productivity", description: "Copies the inbox, projects and areas with their to-dos.", database: true },
    Meta { id: "obsidian", name: "Obsidian", category: "knowledge", description: "Copies the Markdown notes of your Obsidian vaults.", database: false },
    Meta { id: "whatsapp", name: "WhatsApp", category: "messaging", description: "Copies conversations from WhatsApp for Mac, one note for each chat and month.", database: true },
    Meta { id: "apple_podcasts", name: "Apple Podcasts", category: "apple", description: "Copies the shows you follow and the episodes you played.", database: true },
    Meta { id: "apple_mail", name: "Apple Mail", category: "apple", description: "Copies your mail, one note for each message, with people and dates. Junk, trash, drafts and unsent mail are left out, by the mailbox names used in English, French, Spanish, Portuguese, German, Italian and Dutch.", database: true },
    Meta { id: "apple_calendar", name: "Apple Calendar", category: "apple", description: "Copies your events, one note for each calendar and month.", database: true },
    Meta { id: "contacts", name: "Contacts", category: "apple", description: "Copies your contacts, one note for each person or organisation.", database: true },
    Meta { id: "safari", name: "Safari", category: "apple", description: "Copies your reading list, one note for each page, and your bookmarks.", database: true },
    Meta { id: "feeds", name: "Feeds", category: "knowledge", description: "Copies new entries of the RSS and Atom feeds you name, one address on each line.", database: false },
    Meta { id: "apple_health", name: "Apple Health export", category: "apple", description: "Copies a summary for each month of the export file you choose.", database: false },
    Meta { id: "local_folders", name: "Folders", category: "files", description: "Copies the text of Markdown, text, CSV, JSON, RTF, HTML and PDF files from folders you choose.", database: false },
];

fn meta(id: &str) -> Result<&'static Meta> {
    CATALOG.iter().find(|m| m.id == id).ok_or_else(|| ConnectorError::new(ErrorKind::Missing, format!("There is no connector called {id}.")))
}

/// Where each app keeps its data. More than one place only for Obsidian.
fn default_paths(id: &str) -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    let groups = home.join("Library/Group Containers");
    match id {
        "apple_notes" => vec![groups.join("group.com.apple.notes/NoteStore.sqlite")],
        "imessage" => vec![home.join("Library/Messages/chat.db")],
        "apple_reminders" => vec![groups.join("group.com.apple.reminders/Container_v1/Stores")],
        "things3" => {
            let base = groups.join("JLMPQHK86H.com.culturedcode.ThingsMac");
            let inner = "Things Database.thingsdatabase/main.sqlite";
            let data = fs::read_dir(&base).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("ThingsData-"));
            let found: Vec<PathBuf> = data.map(|e| e.path().join(inner)).filter(|p| p.exists()).take(1).collect();
            if found.is_empty() { vec![base.join(inner)] } else { found }
        }
        "obsidian" => {
            let list = fs::read(home.join("Library/Application Support/obsidian/obsidian.json")).ok();
            let list: serde_json::Value = list.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            let vaults = list["vaults"].as_object().into_iter().flat_map(|v| v.values());
            vaults.filter_map(|v| v["path"].as_str().map(PathBuf::from)).collect()
        }
        "apple_mail" => vec![home.join("Library/Mail")],
        "apple_calendar" => {
            let places = [groups.join("group.com.apple.calendar/Calendar.sqlitedb"), home.join("Library/Calendars/Calendar.sqlitedb")];
            let found = places.iter().position(|p| p.exists()).unwrap_or(0);
            vec![places[found].clone()]
        }
        "contacts" => vec![home.join("Library/Application Support/AddressBook")],
        "safari" => vec![home.join("Library/Safari/Bookmarks.plist")],
        "whatsapp" => vec![groups.join("group.net.whatsapp.WhatsApp.shared/ChatStorage.sqlite")],
        "apple_podcasts" => vec![groups.join("243LU875E5.groups.com.apple.podcasts/Documents/MTLibrary.sqlite")],
        _ => Vec::new(),
    }
}

impl ConnectorConfig {
    fn paths(&self) -> Vec<PathBuf> {
        match &self.custom_path {
            _ if self.id == "local_folders" => self.watched_folders.iter().chain(&self.custom_path).map(PathBuf::from).collect(),
            _ if self.id == "feeds" => self.watched_folders.iter().map(PathBuf::from).collect(),
            Some(path) => vec![PathBuf::from(path)],
            None => default_paths(&self.id),
        }
    }

    fn open(&self, vault: &WorkspaceVault) -> Result<Box<dyn Source>> {
        let meta = meta(&self.id)?;
        let paths = self.paths();
        if self.id == "feeds" {
            return Err(ConnectorError::failed("Feeds are read over the web, by Mercury itself."));
        }
        if paths.is_empty() {
            let what = match self.id.as_str() {
                "local_folders" => "Choose at least one folder first.",
                "apple_health" => "Choose your export first: in the Health app, your picture, then Export All Health Data.",
                _ => "No Obsidian vault was found. Choose its folder.",
            };
            return Err(ConnectorError::new(ErrorKind::Missing, what));
        }
        if mac::handles(&self.id) {
            return mac::open(&self.id, meta.name, &paths[0]);
        }
        if meta.database { databases::open(&self.id, meta.name, &paths[0], &self.selected_chats) } else { documents::open(&self.id, meta.name, &paths, vault.root()) }
    }

    /// Changes whenever the source or the choice of what to copy may have changed.
    fn watermark(&self) -> String {
        let meta = meta(&self.id).expect("a known connector");
        // Mail and Contacts are folders, which are listed anyway.
        if !meta.database && self.id != "apple_health" || matches!(self.id.as_str(), "apple_mail" | "contacts") {
            // Folders are listed anyway, which finds changes deep inside them.
            return String::new();
        }
        let files = self.paths().iter().map(|p| databases::state_of(p)).collect::<Vec<_>>().join("|");
        format!("{READER};{};{files}", self.selected_chats.join(","))
    }
}

/// The choices a person made. Without the chosen chats a sync would copy every chat, so a
/// file that cannot be read stops it.
fn load_configs(vault: &WorkspaceVault) -> Result<HashMap<String, ConnectorConfig>> {
    let path = vault.state_dir().join("connectors.json");
    let list: Vec<ConnectorConfig> = match fs::read(&path) {
        Ok(list) => serde_json::from_slice(&list).map_err(|_| ConnectorError::failed(format!("Your choices for the connectors, in {}, are damaged. Delete the file and choose again.", path.display())))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    Ok(list.into_iter().map(|c| (c.id.clone(), c)).collect())
}

fn save_configs(vault: &WorkspaceVault, configs: &HashMap<String, ConnectorConfig>) -> Result<()> {
    let mut list: Vec<&ConnectorConfig> = configs.values().collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(atomic_write(&vault.state_dir().join("connectors.json"), &serde_json::to_vec_pretty(&list).map_err(ConnectorError::failed)?)?)
}

fn config_of(configs: &HashMap<String, ConnectorConfig>, id: &str) -> ConnectorConfig {
    configs.get(id).cloned().unwrap_or_else(|| ConnectorConfig { id: id.into(), ..Default::default() })
}

fn progress_file(vault: &WorkspaceVault, id: &str) -> PathBuf {
    vault.state_dir().join(format!("sync-{id}.json"))
}

fn load_progress(vault: &WorkspaceVault, id: &str) -> std::result::Result<Progress, FormatError> {
    let identity = vault.identity()?;
    let file = progress_file(vault, id);
    // Only a file that is not there means nothing was synced. Anything else is said, or every
    // item would be read and copied again.
    let unread = |why: &str| FormatError::Unavailable(format!("The record of what was synced cannot be read, {}. {why}", file.display()));
    let saved: Option<Progress> = match fs::read(&file) {
        Ok(content) => Some(serde_json::from_slice(&content).map_err(|_| unread("It is damaged. Remove it to read the app again."))?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(unread(&e.to_string())),
    };
    Ok(saved.filter(|p| p.vault == identity).unwrap_or(Progress { vault: identity, ..Default::default() }))
}

/// Never with the name of a note that is locked, also when a sync read its progress before the
/// lock: the vault is held while it is checked and written.
fn save_progress(vault: &WorkspaceVault, id: &str, progress: &Progress) -> Result<()> {
    let _lock = vault.lock()?;
    let locked: HashSet<String> = vault.load_notes().into_iter().filter(|n| n.locked).filter_map(|n| n.source_ref).collect();
    let mut kept = progress.clone();
    kept.items.retain(|reference, _| !locked.contains(&hidden_ref(reference)));
    write_progress(vault, id, &kept)
}

fn write_progress(vault: &WorkspaceVault, id: &str, progress: &Progress) -> Result<()> {
    Ok(atomic_write(&progress_file(vault, id), &serde_json::to_vec(progress).map_err(ConnectorError::failed)?)?)
}

/// The notes that came from one app or account, by their reference there.
fn copies_of(vault: &WorkspaceVault, id: &str) -> HashMap<String, NoteItem> {
    let mut notes: Vec<NoteItem> = vault.load_notes().into_iter().filter(|n| n.source_app.as_deref() == Some(id)).collect();
    // A file copied in the Finder names the same item. The one with the shorter name is Mercury's,
    // which is also how the two are told apart by their ids.
    notes.sort_by_key(|n| (n.path.rsplit('/').next().map_or(0, str::len), n.path.clone()));
    let mut copies = HashMap::new();
    for note in notes {
        if let Some(reference) = note.source_ref.clone() {
            copies.entry(reference).or_insert(note);
        }
    }
    copies
}

/// What a locked copy keeps of the app's own name for it, which may hold the title.
pub(crate) fn hidden_ref(reference: &str) -> String {
    format!("locked:{}", crate::lock::digest("", reference))
}

fn copy_of<'a>(copies: &'a HashMap<String, NoteItem>, reference: &str) -> Option<&'a NoteItem> {
    copies.get(reference).or_else(|| copies.get(&hidden_ref(reference)))
}

impl WorkspaceVault {
    /// The note made from one item of a source, also when it has been locked since.
    pub fn note_from(&self, app: &str, reference: &str) -> Option<NoteItem> {
        copy_of(&copies_of(self, app), reference).cloned()
    }
}

/// The connectors that have sync progress on this computer.
fn synced(vault: &WorkspaceVault) -> std::io::Result<Vec<String>> {
    let mut ids = Vec::new();
    for entry in fs::read_dir(vault.state_dir())? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        ids.extend(name.strip_prefix("sync-").and_then(|n| n.strip_suffix(".json")).map(String::from));
    }
    Ok(ids)
}

/// Takes the app's name for a note out of the sync progress, for when the note is locked. False
/// when that could not be done everywhere. The caller holds the vault.
pub(crate) fn forget_reference(vault: &WorkspaceVault, reference: &str) -> bool {
    let Ok(ids) = synced(vault) else { return false };
    let mut done = true;
    for id in ids {
        match load_progress(vault, &id) {
            Ok(mut progress) => {
                if progress.items.remove(reference).is_some() {
                    done &= write_progress(vault, &id, &progress).is_ok();
                }
            }
            Err(_) => done = false,
        }
    }
    done
}

pub(crate) fn references_left(vault: &WorkspaceVault, reference: &str) -> bool {
    synced(vault).map_or(true, |ids| ids.iter().any(|id| load_progress(vault, id).map_or(true, |p| p.items.contains_key(reference))))
}

/// Gives the lock back by saying so. Closing the file is not enough: a program that is started at that
/// moment holds a copy of the open file until it runs, and the next sync would be refused.
struct Alone(fs::File);

impl Drop for Alone {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Holds off a second sync, also one in another Mercury window.
fn alone(vault: &WorkspaceVault) -> Result<Alone> {
    let file = fs::File::options().create(true).truncate(false).write(true).open(vault.state_dir().join("connectors.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Alone(file)),
        Err(fs::TryLockError::WouldBlock) => Err(ConnectorError::new(ErrorKind::Busy, "A sync is already running. Try again when it is done.")),
        Err(fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

pub fn list_connectors(vault: &WorkspaceVault) -> Vec<ConnectorDescriptor> {
    let configs = load_configs(vault).unwrap_or_default();
    let mut copies: HashMap<String, usize> = HashMap::new();
    for note in vault.load_notes() {
        if let Some(app) = note.source_app {
            *copies.entry(app).or_default() += 1;
        }
    }
    let describe = |meta: &Meta| {
        let config = config_of(&configs, meta.id);
        let paths = config.paths();
        let shown = |paths: &[PathBuf]| paths.first().map(|p| p.display().to_string());
        ConnectorDescriptor {
            id: meta.id.into(),
            name: meta.name.into(),
            category: meta.category.into(),
            description: meta.description.into(),
            read_only: true,
            requires_fda: meta.database,
            default_path: shown(&default_paths(meta.id)),
            effective_path: shown(&paths),
            detected_on_disk: if meta.id == "feeds" { !config.watched_folders.is_empty() } else { paths.iter().any(|p| p.exists()) },
            enabled: config.enabled,
            paused: config.paused,
            watched_folders: config.watched_folders,
            selected_chats: config.selected_chats,
            last_synced_at: config.last_synced_at,
            synced_count: copies.get(meta.id).copied().unwrap_or(0),
            last_error: config.last_error,
            settings_path: config.settings_path,
            settings_url: config.settings_url,
            last_report: config.last_report,
        }
    };
    CATALOG.iter().map(describe).collect()
}

pub fn update_connector(vault: &WorkspaceVault, id: &str, input: ConnectorUpdateInput) -> Result<ConnectorDescriptor> {
    meta(id)?;
    let _alone = alone(vault)?;
    let trimmed = |list: Vec<String>| list.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let mut configs = load_configs(vault)?;
    let mut config = config_of(&configs, id);
    config.enabled = input.enabled.unwrap_or(config.enabled);
    config.paused = input.paused.unwrap_or(config.paused);
    if let Some(path) = input.custom_path {
        config.custom_path = Some(path.trim().to_string()).filter(|p| !p.is_empty());
    }
    if let Some(folders) = input.watched_folders {
        config.watched_folders = trimmed(folders);
    }
    if let Some(chats) = input.selected_chats {
        config.selected_chats = trimmed(chats);
    }
    configs.insert(id.into(), config);
    save_configs(vault, &configs)?;
    Ok(list_connectors(vault).into_iter().find(|d| d.id == id).expect("a known connector"))
}

/// What a connector that Mercury reads itself, such as feeds, is set to watch. `None` while it is
/// paused.
pub fn watched(vault: &WorkspaceVault, id: &str) -> Result<Option<(bool, Vec<String>)>> {
    let config = config_of(&load_configs(vault)?, id);
    Ok((!config.paused).then_some((config.enabled, config.watched_folders)))
}

/// Keeps how such a connector's sync went, as `sync_connector` does for the others.
pub fn note_sync(vault: &WorkspaceVault, id: &str, done: std::result::Result<&SyncConnectorReport, &str>) -> Result<()> {
    note_held_sync(vault, &hold_sync(vault)?, id, done)
}

/// The turn of one sync. No other starts, stops or removes anything while it is held.
pub struct SyncHold(#[allow(dead_code)] Alone);

/// For a reader of Mercury's own, such as feeds, to save what it read. Busy while another sync runs.
pub fn hold_sync(vault: &WorkspaceVault) -> Result<SyncHold> {
    alone(vault).map(SyncHold)
}

/// [`note_sync`] by whoever holds the turn.
pub fn note_held_sync(vault: &WorkspaceVault, _held: &SyncHold, id: &str, done: std::result::Result<&SyncConnectorReport, &str>) -> Result<()> {
    meta(id)?;
    let mut configs = load_configs(vault)?;
    let mut config = config_of(&configs, id);
    match done {
        Ok(report) => {
            config.enabled = true;
            config.last_error = None;
            config.last_synced_at = Some(report.synced_at.clone());
            config.last_report = Some(report.clone());
        }
        Err(why) => config.last_error = Some(why.to_string()),
    }
    configs.insert(id.into(), config);
    save_configs(vault, &configs)
}

/// Turns a connector off and, when asked, moves its copies to the trash. The app keeps its own.
pub fn disconnect_connector(vault: &WorkspaceVault, id: &str, remove_copies: bool) -> Result<usize> {
    let name = meta(id)?.name;
    let _alone = alone(vault)?;
    let mut configs = load_configs(vault)?;
    let mut removed = 0;
    if remove_copies {
        for note in vault.load_notes().iter().filter(|n| n.source_app.as_deref() == Some(id)) {
            removed += usize::from(vault.trash_note(&note.id, name)?);
        }
    }
    if remove_copies {
        let _ = fs::remove_file(progress_file(vault, id));
    } else {
        // Everything is read again when it is connected again, but edits must still be noticed.
        let mut progress = load_progress(vault, id)?;
        progress.watermark.clear();
        progress.items.values_mut().for_each(|seen| seen.stamp.clear());
        save_progress(vault, id, &progress)?;
    }
    let old = config_of(&configs, id);
    // The choice of folders and chats stays, for the day it is connected again.
    configs.insert(id.into(), ConnectorConfig { id: id.into(), custom_path: old.custom_path, watched_folders: old.watched_folders, selected_chats: old.selected_chats, ..Default::default() });
    save_configs(vault, &configs)?;
    Ok(removed)
}

/// An event of the Mac's calendar. `start` is in Unix milliseconds.
#[derive(Debug, Clone)]
pub struct CalendarEvent {
    pub title: String,
    pub start: i64,
    pub all_day: bool,
    pub people: Vec<String>,
}

/// The events of the Mac's calendar between two moments, read only. None while the person has not
/// connected it, or has paused it.
pub fn calendar_events(vault: &WorkspaceVault, from: i64, to: i64) -> Option<Result<Vec<CalendarEvent>>> {
    let config = config_of(&load_configs(vault).ok()?, "apple_calendar");
    if !config.enabled || config.paused {
        return None;
    }
    let path = config.paths().into_iter().next()?;
    Some(mac::events_between("Apple Calendar", &path, from, to))
}

/// Reads what changed in one app since the last sync.
pub fn sync_connector(vault: &WorkspaceVault, id: &str, path: Option<&str>) -> Result<SyncConnectorReport> {
    meta(id)?;
    let _alone = alone(vault)?;
    let mut configs = load_configs(vault)?;
    let mut config = config_of(&configs, id);
    if config.paused {
        return Err(ConnectorError::new(ErrorKind::Paused, "This connector is paused. Resume it before you sync."));
    }
    if let Some(path) = path.map(str::trim).filter(|p| !p.is_empty()) {
        config.custom_path = Some(path.into());
    }
    let done = run(vault, &config);
    (config.last_error, config.settings_path, config.settings_url) = match &done {
        Ok(_) => Default::default(),
        Err(e) => (Some(e.message.clone()), e.settings_path.clone(), e.settings_url.clone()),
    };
    if let Ok(report) = &done {
        config.enabled = true;
        config.last_synced_at = Some(report.synced_at.clone());
        config.last_report = Some(report.clone());
    }
    configs.insert(id.into(), config);
    save_configs(vault, &configs)?;
    done
}

fn run(vault: &WorkspaceVault, config: &ConnectorConfig) -> Result<SyncConnectorReport> {
    let id = config.id.as_str();
    let name = meta(id)?.name;
    let mut progress = load_progress(vault, id)?;
    // Taken before reading, so a change made meanwhile is read next time.
    let watermark = config.watermark();
    let copies = copies_of(vault, id);
    let mut report = SyncConnectorReport { connector_id: id.into(), synced_at: now(), ..Default::default() };
    if !watermark.is_empty() && progress.watermark == watermark {
        report.unchanged = progress.items.len();
        report.synced_notes = copies.len();
        report.message = format!("Nothing changed in {name}.");
        return Ok(report);
    }

    let unreadable = !vault.problems().is_empty();
    let mut source = config.open(vault)?;
    let mut found = source.items()?;
    if found.items.is_empty() {
        // With chosen chats, nothing is what is left when none of them is there any more.
        found.empty = if config.selected_chats.is_empty() { vec![String::new()] } else { Vec::new() };
    }
    report.locked = found.locked;
    let mut complete = found.problems.is_empty();
    for (reference, stamp) in &found.items {
        // A sync never touches a locked note, and keeps no record that names it.
        if copy_of(&copies, reference).is_some_and(|n| n.locked) {
            progress.items.remove(reference);
            report.unchanged += 1;
            continue;
        }
        let seen = progress.items.get(reference);
        if seen.is_some_and(|s| s.stamp == *stamp) {
            report.unchanged += 1;
            continue;
        }
        // Its copy was made here or elsewhere and is gone: the person removed it. It stays so.
        // The new stamp is not noted, and the source is listed again next time, so that a copy
        // restored from the trash is brought up to date.
        if !unreadable && seen.is_some_and(|s| s.copied) && copy_of(&copies, reference).is_none() {
            complete = false;
            report.unchanged += 1;
            continue;
        }
        let text = match source.read(reference) {
            Ok(Some(text)) => text,
            Ok(None) => {
                report.skipped += 1;
                progress.items.insert(reference.clone(), Seen { stamp: stamp.clone(), ..Default::default() });
                continue;
            }
            Err(e) => {
                complete = false;
                report.skipped += 1;
                report.problems.push(Problem { path: reference.clone(), reason: e.message });
                continue;
            }
        };
        let away = unreadable && seen.is_some_and(|s| s.copied);
        match save(vault, id, reference, text, copy_of(&copies, reference), away) {
            Ok(change) => {
                match change {
                    Change::Added => report.added += 1,
                    Change::Updated => report.updated += 1,
                    Change::None => report.unchanged += 1,
                }
                progress.items.insert(reference.clone(), Seen { stamp: stamp.clone(), copied: true });
            }
            Err(e) => {
                complete = false;
                report.skipped += 1;
                report.problems.push(Problem { path: reference.clone(), reason: e.to_string() });
            }
        }
    }

    // A copy this computer never saw in the app came from another computer with the same vault.
    let gone: Vec<(&String, &NoteItem)> = copies.iter().filter(|(reference, _)| progress.items.contains_key(*reference) && found.deleted(reference)).collect();
    for (reference, note) in gone {
        report.removed_stale += usize::from(vault.trash_note(&note.id, name)?);
        progress.items.remove(reference);
    }
    progress.items.retain(|reference, _| !found.deleted(reference));
    // An empty source after a full one means a signed-out account or an unmounted disk far more
    // often than a person who deleted everything.
    for place in &found.empty {
        let kept = copies.keys().filter(|reference| inside(place, reference)).count();
        if kept > 0 {
            complete = false;
            let (what, how) = if place.is_empty() { (name, "Disconnect it") } else { ("This folder", "Take it off the list") };
            let reason = format!("{what} is empty now. Your {} in this vault were kept. {how} to remove them.", counted(kept, "copy", "copies"));
            report.problems.push(Problem { path: place.clone(), reason });
        }
    }
    report.skipped += found.problems.len();
    report.problems.extend(found.problems);
    report.problems.truncate(PER_REPORT);
    progress.watermark = if complete { watermark } else { String::new() };
    save_progress(vault, id, &progress)?;

    report.synced_notes = vault.load_notes().iter().filter(|n| n.source_app.as_deref() == Some(id)).count();
    report.message = format!("{} added, {} updated, {} removed.", report.added, report.updated, report.removed_stale);
    if report.locked > 0 {
        report.message += &format!(" {} not read.", counted(report.locked, "locked note was", "locked notes were"));
    }
    if report.skipped > 0 {
        report.message += &format!(" {} skipped.", counted(report.skipped, "item was", "items were"));
    }
    Ok(report)
}

/// What an account has sent before: reference to the stamp it had.
pub fn account_items(vault: &WorkspaceVault, id: &str) -> BTreeMap<String, String> {
    load_progress(vault, id).unwrap_or_default().items.into_iter().map(|(reference, seen)| (reference, seen.stamp)).collect()
}

/// Saves what an account sent, as reference, stamp and text, and moves the copies of what is
/// `gone` there to the trash.
pub fn save_account_items(vault: &WorkspaceVault, id: &str, name: &str, items: Vec<(String, String, Text)>, gone: &[String]) -> Result<SyncConnectorReport> {
    let mut progress = load_progress(vault, id)?;
    let copies = copies_of(vault, id);
    let unreadable = !vault.problems().is_empty();
    let mut failed = None;
    let mut report = SyncConnectorReport { connector_id: id.into(), synced_at: now(), ..Default::default() };
    for (reference, stamp, text) in items {
        if copy_of(&copies, &reference).is_some_and(|n| n.locked) {
            progress.items.remove(&reference);
            report.unchanged += 1;
            continue;
        }
        let copied = progress.items.get(&reference).is_some_and(|s| s.copied);
        // As in `run`: a copy the person removed is not made again.
        if copied && !unreadable && copy_of(&copies, &reference).is_none() {
            report.unchanged += 1;
            continue;
        }
        let away = unreadable && copied;
        match save(vault, id, &reference, text, copy_of(&copies, &reference), away) {
            Ok(change) => {
                match change {
                    Change::Added => report.added += 1,
                    Change::Updated => report.updated += 1,
                    Change::None => report.unchanged += 1,
                }
                progress.items.insert(reference, Seen { stamp, copied: true });
            }
            Err(why) => failed = failed.or(Some(why)),
        }
    }
    for reference in gone {
        if let Some(note) = copies.get(reference) {
            report.removed_stale += usize::from(vault.trash_note(&note.id, name)?);
        }
        progress.items.remove(reference);
    }
    save_progress(vault, id, &progress)?;
    if let Some(why) = failed {
        return Err(why.into());
    }
    report.synced_notes = copies_of(vault, id).len();
    report.message = format!("{} added, {} updated, {} removed.", report.added, report.updated, report.removed_stale);
    Ok(report)
}

/// A copy kept in the vault, as a list may show it. Locked notes are never among them.
#[derive(Debug, Clone, Serialize)]
pub struct KeptCopy {
    pub id: String,
    pub title: String,
    pub updated: String,
}

/// How many copies of each source are in the vault, locked ones counted too.
pub fn source_copy_counts(vault: &WorkspaceVault) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for source in vault.load_notes().into_iter().filter_map(|note| note.source_app) {
        *counts.entry(source).or_default() += 1;
    }
    counts
}

/// The copies of one source that may be listed, newest first.
pub fn source_copies(vault: &WorkspaceVault, id: &str) -> Vec<KeptCopy> {
    let mut copies: Vec<KeptCopy> = vault
        .load_notes()
        .into_iter()
        .filter(|note| !note.locked && note.source_app.as_deref() == Some(id))
        .map(|note| KeptCopy { id: note.id, title: note.title, updated: note.updated })
        .collect();
    copies.sort_by(|a, b| b.updated.cmp(&a.updated));
    copies
}

/// Moves the chosen copies of one source to the trash. Anything else named is left alone.
pub fn trash_source_copies(vault: &WorkspaceVault, id: &str, chosen: &[String], by: &str) -> Result<usize> {
    let _alone = alone(vault)?;
    let mut removed = 0;
    for copy in source_copies(vault, id).iter().filter(|copy| chosen.contains(&copy.id)) {
        removed += usize::from(vault.trash_note(&copy.id, by)?);
    }
    Ok(removed)
}

/// The copy of one item of an account, if there is one: whether it is locked, and its title when
/// it is not.
pub fn account_copy(vault: &WorkspaceVault, id: &str, reference: &str) -> Option<(bool, String)> {
    let copies = copies_of(vault, id);
    let note = copy_of(&copies, reference)?;
    Some((note.locked, if note.locked { String::new() } else { note.title.clone() }))
}

/// Forgets an account and moves its copies to the trash.
pub fn remove_account_items(vault: &WorkspaceVault, id: &str, name: &str) -> Result<usize> {
    let mut removed = 0;
    for note in copies_of(vault, id).values() {
        removed += usize::from(vault.trash_note(&note.id, name)?);
    }
    let _ = fs::remove_file(progress_file(vault, id));
    Ok(removed)
}

enum Change {
    Added,
    Updated,
    None,
}

/// Writes one item. A copy that a person edited is kept as a note of its own, and a title a
/// person gave it stays. `away` is set when the copy exists but may be a file that cannot be
/// read now.
fn save(vault: &WorkspaceVault, app: &str, reference: &str, text: Text, copy: Option<&NoteItem>, away: bool) -> std::result::Result<Change, FormatError> {
    let title = text.title.split_whitespace().collect::<Vec<_>>().join(" ");
    // What the person asked to forget does not come back with a copy.
    let forgotten = vault.forgotten();
    // A copy the person left as it is stays whole.
    let forgotten = match copy {
        Some(note) => forgotten.for_ref(&note.id),
        None => forgotten,
    };
    if forgotten.found_in(&title) {
        return Ok(Change::None);
    }
    // As it is stored, without credentials.
    let body = scrub_secrets(&forgotten.strip(&text.body)).redacted_text;
    let mark = copy_mark(&body, &title);
    let mut edit = NoteEdit { title: Some(title.clone()), body: Some(body), source_title: Some(title), created: text.created, updated: text.updated, ..Default::default() };
    let Some(note) = copy else {
        if away {
            return Err(FormatError::Unavailable("The copy of this may be one of the files in your vault that cannot be read right now.".into()));
        }
        vault.save_note(NoteEdit {
            category: Some(text.category.into()),
            folder: Some(text.folder),
            tags: Some(text.tags),
            source_app: Some(app.into()),
            source_ref: Some(reference.into()),
            ..edit
        })?;
        return Ok(Change::Added);
    };
    if note.locked {
        return Ok(Change::None);
    }
    vault.unchanged(&note.path)?;
    // A copy from before there was a mark counts as unchanged. One that was unlocked again has
    // a mark that nothing equals.
    let sent = note.source_copy.as_deref();
    let (text_here, title_here) = (version_of(note.body.trim().as_bytes()), version_of(note.title.as_bytes()));
    if sent.and_then(|s| s.split_once(':')).is_some_and(|(_, title)| title != title_here) {
        edit.title = Some(note.title.clone());
    }
    let same_text = mark.starts_with(&text_here);
    if !same_text && sent.is_some_and(|s| !s.starts_with(&text_here)) {
        vault.save_note(NoteEdit {
            title: Some(format!("{} (your edits)", note.title)),
            body: Some(note.body.clone()),
            folder: Some(note.folder.clone()),
            tags: Some(note.tags.clone()),
            ..Default::default()
        })?;
    } else if same_text && edit.title.as_deref() == Some(&note.title) && sent == Some(&mark) {
        return Ok(Change::None);
    }
    edit.id = Some(note.id.clone());
    edit.version = Some(note.version.clone());
    vault.save_note(edit)?;
    Ok(Change::Updated)
}

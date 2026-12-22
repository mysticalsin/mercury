//! Copies notes, messages and files from other apps into the vault. The other app's data is
//! only ever read, from a private snapshot. Each sync reads what changed since the last one,
//! moves copies of deleted items to the trash, and never takes something it could not look at
//! for deleted.

mod databases;
mod documents;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use databases::decode_apple_notes_zdata;
pub use documents::strip_rtf;

use crate::embed::sha256_hex;
use crate::files::Problem;
use crate::format::{FormatError, NoteItem, atomic_write};
use crate::insights::counted;
use crate::vault::{NoteEdit, WorkspaceVault, now};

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
    /// Items protected by the other app's own password.
    locked: usize,
}

impl Found {
    fn deleted(&self, reference: &str) -> bool {
        let hidden = |p: &Problem| p.path == reference || reference.strip_prefix(&p.path).is_some_and(|rest| rest.starts_with('/'));
        !self.items.contains_key(reference) && !self.problems.iter().any(hidden)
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
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Progress {
    vault: String,
    /// The state of the source after the last complete sync. The same state needs no work.
    watermark: String,
    items: BTreeMap<String, Seen>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Seen {
    stamp: String,
    /// Of the text Mercury wrote, to notice when a person edited the copy.
    text: String,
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
        "whatsapp" => vec![groups.join("group.net.whatsapp.WhatsApp.shared/ChatStorage.sqlite")],
        "apple_podcasts" => vec![groups.join("243LU875E5.groups.com.apple.podcasts/Documents/MTLibrary.sqlite")],
        _ => Vec::new(),
    }
}

impl ConnectorConfig {
    fn paths(&self) -> Vec<PathBuf> {
        match &self.custom_path {
            _ if self.id == "local_folders" => self.watched_folders.iter().chain(&self.custom_path).map(PathBuf::from).collect(),
            Some(path) => vec![PathBuf::from(path)],
            None => default_paths(&self.id),
        }
    }

    fn open(&self, vault: &WorkspaceVault) -> Result<Box<dyn Source>> {
        let meta = meta(&self.id)?;
        let paths = self.paths();
        if paths.is_empty() {
            let what = if self.id == "local_folders" { "Choose at least one folder first." } else { "No Obsidian vault was found. Choose its folder." };
            return Err(ConnectorError::new(ErrorKind::Missing, what));
        }
        if meta.database { databases::open(&self.id, meta.name, &paths[0], &self.selected_chats) } else { documents::open(&self.id, meta.name, &paths, vault.root()) }
    }

    /// Changes whenever the source or the choice of what to copy may have changed.
    fn watermark(&self) -> String {
        let meta = meta(&self.id).expect("a known connector");
        if !meta.database {
            // Folders are listed anyway, which finds changes deep inside them.
            return String::new();
        }
        let files = self.paths().iter().map(|p| databases::state_of(p)).collect::<Vec<_>>().join("|");
        format!("{READER};{};{files}", self.selected_chats.join(","))
    }
}

fn load_configs(vault: &WorkspaceVault) -> HashMap<String, ConnectorConfig> {
    let list = fs::read(vault.state_dir().join("connectors.json")).ok();
    let list: Vec<ConnectorConfig> = list.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    list.into_iter().map(|c| (c.id.clone(), c)).collect()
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

fn load_progress(vault: &WorkspaceVault, id: &str) -> Progress {
    let identity = vault.load_manifest().id;
    let saved: Option<Progress> = fs::read(progress_file(vault, id)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    saved.filter(|p| p.vault == identity).unwrap_or(Progress { vault: identity, ..Default::default() })
}

fn save_progress(vault: &WorkspaceVault, id: &str, progress: &Progress) -> Result<()> {
    Ok(atomic_write(&progress_file(vault, id), &serde_json::to_vec(progress).map_err(ConnectorError::failed)?)?)
}

/// The notes that came from one app or account, by their reference there.
fn copies_of(vault: &WorkspaceVault, id: &str) -> HashMap<String, NoteItem> {
    vault.load_notes().into_iter().filter(|n| n.source_app.as_deref() == Some(id)).filter_map(|n| Some((n.source_ref.clone()?, n))).collect()
}

/// Holds off a second sync, also one in another Mercury window.
fn alone(vault: &WorkspaceVault) -> Result<fs::File> {
    let file = fs::File::options().create(true).truncate(false).write(true).open(vault.state_dir().join("connectors.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(ConnectorError::new(ErrorKind::Busy, "A sync is already running. Try again when it is done.")),
        Err(fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

pub fn list_connectors(vault: &WorkspaceVault) -> Vec<ConnectorDescriptor> {
    let configs = load_configs(vault);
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
            detected_on_disk: paths.iter().any(|p| p.exists()),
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
    let mut configs = load_configs(vault);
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

/// Turns a connector off and, when asked, moves its copies to the trash. The app keeps its own.
pub fn disconnect_connector(vault: &WorkspaceVault, id: &str, remove_copies: bool) -> Result<usize> {
    let name = meta(id)?.name;
    let _alone = alone(vault)?;
    let mut removed = 0;
    if remove_copies {
        for note in vault.load_notes().iter().filter(|n| n.source_app.as_deref() == Some(id)) {
            removed += usize::from(vault.trash_note(&note.id, name)?);
        }
    }
    let _ = fs::remove_file(progress_file(vault, id));
    let mut configs = load_configs(vault);
    let old = config_of(&configs, id);
    // The choice of folders and chats stays, for the day it is connected again.
    configs.insert(id.into(), ConnectorConfig { id: id.into(), custom_path: old.custom_path, watched_folders: old.watched_folders, selected_chats: old.selected_chats, ..Default::default() });
    save_configs(vault, &configs)?;
    Ok(removed)
}

/// Reads what changed in one app since the last sync.
pub fn sync_connector(vault: &WorkspaceVault, id: &str, path: Option<&str>) -> Result<SyncConnectorReport> {
    meta(id)?;
    let _alone = alone(vault)?;
    let mut configs = load_configs(vault);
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
    let mut progress = load_progress(vault, id);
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

    let mut source = config.open(vault)?;
    let found = source.items()?;
    report.locked = found.locked;
    let mut complete = found.problems.is_empty();
    for (reference, stamp) in &found.items {
        let seen = progress.items.get(reference);
        if seen.is_some_and(|s| s.stamp == *stamp) {
            report.unchanged += 1;
            continue;
        }
        let text = match source.read(reference) {
            Ok(Some(text)) => text,
            Ok(None) => {
                report.skipped += 1;
                progress.items.insert(reference.clone(), Seen { stamp: stamp.clone(), text: String::new() });
                continue;
            }
            Err(e) => {
                complete = false;
                report.skipped += 1;
                report.problems.push(Problem { path: reference.clone(), reason: e.message });
                continue;
            }
        };
        let copy = copies.get(reference);
        let written = seen.map(|s| s.text.clone()).unwrap_or_default();
        match save(vault, id, reference, text, copy, &written) {
            Ok((hash, change)) => {
                match change {
                    Change::Added => report.added += 1,
                    Change::Updated => report.updated += 1,
                    Change::None => report.unchanged += 1,
                }
                progress.items.insert(reference.clone(), Seen { stamp: stamp.clone(), text: hash });
            }
            Err(e) => {
                complete = false;
                report.skipped += 1;
                report.problems.push(Problem { path: reference.clone(), reason: e.to_string() });
            }
        }
    }

    let gone: Vec<(&String, &NoteItem)> = copies.iter().filter(|(reference, _)| found.deleted(reference)).collect();
    if found.items.is_empty() && !gone.is_empty() && config.selected_chats.is_empty() {
        // An empty source after a full one means a signed-out account far more often than
        // a person who deleted everything.
        complete = false;
        let reason = format!("{name} is empty now. Your {} in this vault were kept. Disconnect it to remove them.", counted(gone.len(), "copy", "copies"));
        report.problems.push(Problem { path: String::new(), reason });
    } else {
        for (reference, note) in gone {
            report.removed_stale += usize::from(vault.trash_note(&note.id, name)?);
            progress.items.remove(reference);
        }
        progress.items.retain(|reference, _| !found.deleted(reference));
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
    load_progress(vault, id).items.into_iter().map(|(reference, seen)| (reference, seen.stamp)).collect()
}

/// Saves what an account sent, as reference, stamp and text, and moves the copies of what is
/// `gone` there to the trash.
pub fn save_account_items(vault: &WorkspaceVault, id: &str, name: &str, items: Vec<(String, String, Text)>, gone: &[String]) -> Result<SyncConnectorReport> {
    let mut progress = load_progress(vault, id);
    let copies = copies_of(vault, id);
    let mut report = SyncConnectorReport { connector_id: id.into(), synced_at: now(), ..Default::default() };
    for (reference, stamp, text) in items {
        let written = progress.items.get(&reference).map(|s| s.text.clone()).unwrap_or_default();
        let (text, change) = save(vault, id, &reference, text, copies.get(&reference), &written)?;
        match change {
            Change::Added => report.added += 1,
            Change::Updated => report.updated += 1,
            Change::None => report.unchanged += 1,
        }
        progress.items.insert(reference, Seen { stamp, text });
    }
    for reference in gone {
        if let Some(note) = copies.get(reference) {
            report.removed_stale += usize::from(vault.trash_note(&note.id, name)?);
        }
        progress.items.remove(reference);
    }
    save_progress(vault, id, &progress)?;
    report.synced_notes = copies_of(vault, id).len();
    report.message = format!("{} added, {} updated, {} removed.", report.added, report.updated, report.removed_stale);
    Ok(report)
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

/// Writes one item. A copy that a person edited is kept as a note of its own.
fn save(vault: &WorkspaceVault, app: &str, reference: &str, text: Text, copy: Option<&NoteItem>, written: &str) -> std::result::Result<(String, Change), FormatError> {
    let hash = |body: &str| sha256_hex(body.trim().as_bytes())[..16].to_string();
    // What is stored can differ from what was read, because credentials are taken out.
    let stored = |note: &NoteItem| hash(&note.body);
    let mut edit = NoteEdit { title: Some(text.title), body: Some(text.body), created: text.created, updated: text.updated, ..Default::default() };
    if let Some(note) = copy {
        if note.locked {
            return Ok((written.into(), Change::None));
        }
        if !written.is_empty() && stored(note) != written {
            vault.save_note(NoteEdit {
                title: Some(format!("{} (your edits)", note.title)),
                body: Some(note.body.clone()),
                folder: Some(note.folder.clone()),
                tags: Some(note.tags.clone()),
                ..Default::default()
            })?;
        } else if edit.title.as_deref() == Some(&note.title) && edit.body.as_deref().map(hash) == Some(stored(note)) {
            return Ok((stored(note), Change::None));
        }
        edit.id = Some(note.id.clone());
        return Ok((stored(&vault.save_note(edit)?), Change::Updated));
    }
    let note = vault.save_note(NoteEdit {
        category: Some(text.category.into()),
        folder: Some(text.folder),
        tags: Some(text.tags),
        source_app: Some(app.into()),
        source_ref: Some(reference.into()),
        ..edit
    })?;
    Ok((stored(&note), Change::Added))
}

//! One vault on disk. Files are parsed once and read again only when they change. Every
//! write holds a lock that other Mercury processes respect, checks the version the edit was
//! made from, and updates the search index before it returns.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::files::{Problem, ReadError, Reader, Stamp, away, list, settings};
use crate::format::*;
use crate::lock::{Known, lock_id};
use crate::graph::MOST_MENTIONS;
use crate::links::{extract_inline_tags, extract_wikilinks, link_first_mention};
use crate::meetings::{self, CreateMeetingInput, MeetingEdit, MeetingRecord};
use crate::meetings::minutes::{Draft, Reviewed};
use crate::transcript::{self, Spoken};
use crate::search::{Doc, Index, IndexStats, SearchHit, SearchResults};
use crate::defense::{scrub_keys, with_passwords_of};
use crate::{SavedView, places, seed, state};

pub(crate) use folders::folder_name;
use parsing::{parse_orb, parse_run, parse_skill, parse_task};
pub(crate) use parsing::parse_note;
pub use notes::Renamed;

/// Changes made outside Mercury appear in search after at most this long.
const STALE: Duration = Duration::from_secs(2);
pub(crate) const LOCKED_BODY: &str = "[Locked Note]";

type Result<T> = std::result::Result<T, FormatError>;

#[derive(Clone)]
enum Item {
    Note(Arc<NoteItem>),
    Task(Arc<TaskItem>),
    Meeting(Arc<MeetingRecord>),
    Skill(Arc<SkillItem>),
    Orb(Arc<OrbItem>),
    Run(Arc<OrbRunItem>),
    Text(Arc<str>),
    Canvas(Arc<canvas::CanvasItem>),
    /// A file of the Brain that Mercury wrote. It is not a note and is not searched.
    Mercurys,
}

/// `state` as this version of Mercury saw it. What it stands for is looked at again after an update.
fn unread(state: &str) -> String {
    format!("{} {state}", env!("CARGO_PKG_VERSION"))
}

#[derive(Default)]
pub(crate) struct Files {
    items: BTreeMap<String, (Stamp, Item)>,
    pub(crate) problems: Vec<Problem>,
    loaded: bool,
    /// Counts the times the files were found to differ from what was read before.
    revision: u64,
}

macro_rules! all {
    ($files:expr, $kind:ident) => {
        $files.items.values().filter_map(|(_, item)| match item {
            Item::$kind(it) => Some(it),
            _ => None,
        })
    };
}

// After the macro, which they use.
mod actions;
mod boxes;
pub use boxes::{LooseAction, NoteBox, without_day};
mod canvas;
mod folders;
pub(crate) mod header;
mod notes;
mod parsing;
mod pictures;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;
const MAX_CACHE_ENTRIES: usize = 8;

fn fnv1a_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SidecarFingerprint(u64);

impl SidecarFingerprint {
    fn compute(root: &Path, state_dir: &Path) -> Self {
        let paths = [
            root.join(".noura/workspace.yaml"),
            root.join(".rain/folders.json"),
            root.join(".rain/smart_folders.json"),
            root.join(".rain/closed.json"),
            root.join(".rain/ontology_labels.json"),
            state_dir.join("reflected.txt"),
            state_dir.join("locked.json"),
        ];
        let mut hash = FNV_OFFSET;
        for (idx, path) in paths.iter().enumerate() {
            hash = fnv1a_bytes(hash, &[idx as u8]);
            match fs::metadata(path) {
                Ok(meta) => {
                    let mtime_nanos = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0u128, |d| d.as_nanos());
                    hash = fnv1a_bytes(hash, &[1]);
                    hash = fnv1a_bytes(hash, &mtime_nanos.to_le_bytes());
                    hash = fnv1a_bytes(hash, &meta.len().to_le_bytes());
                    #[cfg(unix)]
                    {
                        let ino = std::os::unix::fs::MetadataExt::ino(&meta);
                        hash = fnv1a_bytes(hash, &ino.to_le_bytes());
                    }
                }
                Err(_) => {
                    hash = fnv1a_bytes(hash, &[0]);
                }
            }
        }
        Self(hash)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct CacheKey {
    pub(crate) cache_epoch: u64,
    pub(crate) today: chrono::NaiveDate,
    pub(crate) for_assistants: bool,
    pub(crate) agents: bool,
    pub(crate) only_hash: Option<u64>,
    pub(crate) sidecar: SidecarFingerprint,
}

fn only_hash(only: Option<&Arc<HashSet<String>>>) -> Option<u64> {
    let set = only?;
    let mut sorted: Vec<&str> = set.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    let mut hash = FNV_OFFSET;
    for item in sorted {
        hash = fnv1a_bytes(hash, item.as_bytes());
        hash = fnv1a_bytes(hash, &[0xff]);
    }
    Some(hash)
}

struct WarmGuard<'a>(&'a AtomicBool);

impl Drop for WarmGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct Shared {
    dir: PathBuf,
    index: Index,
    files: Mutex<Files>,
    /// The revision of the files the index was last made from.
    indexed: AtomicU64,
    /// Monotonic counter bumped on every in-memory mutation and external disk diff,
    /// leaving `Files::revision` semantics untouched.
    cache_epoch: AtomicU64,
    overview_cache: Mutex<HashMap<(CacheKey, bool), Arc<crate::VaultOverview>>>,
    hindsight_cache: Mutex<HashMap<CacheKey, Arc<crate::HindsightGraphPayload>>>,
    retrieval_graph_cache: Mutex<HashMap<CacheKey, Arc<crate::context_pack::RetrievalGraph>>>,
    recall_metrics: Mutex<crate::context_pack::RecallMetrics>,
    warming: AtomicBool,
}

#[derive(Clone)]
pub struct WorkspaceVault {
    root: PathBuf,
    shared: Arc<Shared>,
    for_assistants: bool,
    /// Notes that agents may not read do not exist either, see [`crate::Closed`].
    agents: bool,
    /// When set, no other note exists here, see [`WorkspaceVault::only`].
    only: Option<Arc<HashSet<String>>>,
    /// The day where the person says they are. `None` goes by this computer's clock.
    day: Option<chrono::NaiveDate>,
}

impl std::fmt::Debug for WorkspaceVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WorkspaceVault({})", self.root.display())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteMentionsView {
    pub note_id: String,
    pub title: String,
    pub backlinks: Vec<BacklinkEntry>,
    pub unlinked: Vec<crate::MentionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacklinkEntry {
    pub note_id: String,
    pub title: String,
    pub path: String,
    pub excerpt: String,
}

/// Changes to a note, or a new one when `id` is `None`. A field that is `None` stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct NoteEdit {
    pub id: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub category: Option<String>,
    pub department: Option<String>,
    pub tags: Option<Vec<String>>,
    pub folder: Option<String>,
    pub pinned: Option<bool>,
    #[serde(skip)]
    pub source_app: Option<String>,
    #[serde(skip)]
    pub source_ref: Option<String>,
    /// The title in the app, when `body` is the text from there.
    #[serde(skip)]
    pub source_title: Option<String>,
    #[serde(skip)]
    pub created: Option<String>,
    #[serde(skip)]
    pub updated: Option<String>,
    /// The version this edit was made from.
    pub version: Option<String>,
}

/// Changes to a task, or a new one when `id` is `None`. An empty text clears a field.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TaskEdit {
    pub id: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    #[serde(deserialize_with = "cleared")]
    pub assignee: Option<String>,
    #[serde(deserialize_with = "cleared")]
    pub due: Option<String>,
    pub source: Option<String>,
    #[serde(skip)]
    pub orb: Option<String>,
    /// The id of the meeting and the text of its action, for a task made of one.
    #[serde(skip)]
    pub action_of: Option<(String, String)>,
    pub tags: Option<Vec<String>>,
    pub version: Option<String>,
}

/// `null` clears the field. A field that is not there stays as it is.
fn cleared<'de, D: Deserializer<'de>>(field: D) -> std::result::Result<Option<String>, D::Error> {
    Ok(Some(Option::deserialize(field)?.unwrap_or_default()))
}

pub(crate) fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub(crate) fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", &Uuid::new_v4().simple().to_string()[..12])
}

fn invalid<T>(why: &str) -> Result<T> {
    Err(FormatError::Validation(why.into()))
}

fn missing(what: &str) -> FormatError {
    FormatError::NotFound(format!("This {what} no longer exists."))
}

fn changed(what: &str) -> FormatError {
    FormatError::Conflict(format!("This {what} was changed somewhere else after you opened it. Reload it to see the newer text."))
}

pub(crate) fn same_version(expected: Option<&str>, actual: &str, what: &str) -> Result<()> {
    match expected {
        Some(v) if !v.is_empty() && v != actual => Err(changed(what)),
        _ => Ok(()),
    }
}

/// `[[Title|shown]]`, `[[Title]]` and `Title` all name the same note.
pub(crate) fn link_name(link: &str) -> &str {
    let inner = link.trim().trim_start_matches("[[").trim_end_matches("]]");
    inner.split(['|', '#']).next().unwrap_or(inner).trim()
}

pub(crate) fn copy_mark(body: &str, title: &str) -> String {
    format!("{}:{}", version_of(body.trim().as_bytes()), version_of(title.as_bytes()))
}

impl NoteItem {
    /// True when a link with this text leads here.
    pub fn answers_to(&self, link: &str) -> bool {
        let link = link_name(link).to_lowercase();
        self.title.to_lowercase() == link || self.id.to_lowercase() == link || self.aliases.iter().any(|a| a.to_lowercase() == link)
    }
}

impl WorkspaceVault {
    /// Opens a vault and creates it when the folder is new.
    pub fn open_or_init(root: impl AsRef<Path>, name: &str) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        if !root.exists() && state::dir_for(&root).join("vault.txt").exists() {
            return Err(FormatError::Unavailable(format!(
                "The vault folder {} is not there. Connect the drive or sign in to the cloud service it is on. To start an empty vault there, create the folder again.",
                root.display()
            )));
        }
        fs::create_dir_all(&root)?;
        seed::prepare_vault(&root, name)?;
        static OPEN: OnceLock<Mutex<HashMap<PathBuf, Weak<Shared>>>> = OnceLock::new();
        let dir = state::prepare(&root).map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => FormatError::Conflict(error.to_string()),
            _ => error.into(),
        })?;
        let mut open = OPEN.get_or_init(Default::default).lock().expect("vault list");
        let shared = match open.get(&dir).and_then(Weak::upgrade) {
            // The folder may have been removed and made again since.
            Some(shared) if shared.index.file().exists() => shared,
            _ => {
                open.retain(|_, weak| weak.strong_count() > 0);
                let index = Index::open(&dir).map_err(|e| FormatError::Validation(format!("The search index could not be opened: {e}")))?;
                let shared = Arc::new(Shared {
                    dir: dir.clone(),
                    index,
                    files: Mutex::default(),
                    indexed: AtomicU64::new(0),
                    cache_epoch: AtomicU64::new(0),
                    overview_cache: Mutex::default(),
                    hindsight_cache: Mutex::default(),
                    retrieval_graph_cache: Mutex::default(),
                    recall_metrics: Mutex::default(),
                    warming: AtomicBool::new(false),
                });
                open.insert(dir, Arc::downgrade(&shared));
                shared
            }
        };
        drop(open);
        let vault = Self { root, shared, for_assistants: false, agents: false, only: None, day: None };
        vault.finish_locks();
        vault.drop_versions_of_locked();
        Ok(vault)
    }

    /// The same vault as agents and programs outside Mercury see it: locked notes and notes that
    /// agents may not read do not exist.
    pub fn for_assistants(&self) -> Self {
        Self { for_assistants: true, agents: true, ..self.clone() }
    }

    /// The same vault holding these notes and no other, for a key that was given some of them:
    /// lists, names, links and the search find nothing else.
    pub fn only(&self, ids: &[String]) -> Self {
        Self { only: Some(Arc::new(ids.iter().cloned().collect())), ..self.clone() }
    }

    /// What a key keeps to know a chosen note again. A note without an id of its own goes by its file
    /// name, which another file may have too, so the place of its file is kept with it.
    pub fn choice(note: &NoteItem) -> String {
        let name = note.path.rsplit('/').next().unwrap_or_default();
        let stem = name.rsplit_once('.').map_or(name, |parts| parts.0);
        if crate::slugify(stem) == note.id { format!("{}\n{}", note.id, note.path) } else { note.id.clone() }
    }

    fn chosen_here(&self, note: &NoteItem) -> bool {
        self.only.as_ref().is_none_or(|ids| ids.contains(&Self::choice(note)))
    }

    /// The same vault without locked notes, for what a person searches and sees. A vault that was
    /// made for agents stays one.
    pub fn without_locked(&self) -> Self {
        Self { for_assistants: true, ..self.clone() }
    }

    /// What is closed to whoever looks through this vault, if anything is.
    fn closed_here(&self) -> Option<crate::Closed> {
        self.agents.then(|| self.closed()).filter(crate::Closed::any)
    }

    /// The same vault, with the day of the time zone a person chose.
    pub fn on_day(&self, day: Option<chrono::NaiveDate>) -> Self {
        Self { day, ..self.clone() }
    }

    /// What "today" and "overdue" are measured from.
    pub fn today(&self) -> chrono::NaiveDate {
        self.day.unwrap_or_else(|| chrono::Local::now().date_naive())
    }

    pub(crate) fn is_for_assistants(&self) -> bool {
        self.for_assistants
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where this computer keeps the index, locks and connector progress for this vault.
    pub fn state_dir(&self) -> &Path {
        &self.shared.dir
    }

    /// Fails while the drive or cloud folder of the vault is away. A write would then start a
    /// second vault in its place.
    pub fn present(&self) -> Result<()> {
        if taken(&self.root.join(".noura/workspace.yaml")) {
            return Ok(());
        }
        Err(FormatError::Unavailable("The vault folder is not available right now, so nothing was changed.".into()))
    }

    /// Holds off other writers in this and every other Mercury process until it is dropped.
    pub(crate) fn lock(&self) -> Result<fs::File> {
        self.present()?;
        let file = fs::File::options().create(true).truncate(false).write(true).open(self.shared.dir.join("write.lock"))?;
        file.lock()?;
        Ok(file)
    }

    /// Bumps the internal cache epoch without touching `Files::revision`.
    pub(crate) fn bump_cache_epoch(&self) {
        self.shared.cache_epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// Composite cache key covering in-memory mutations, view isolation flags, date, and sidecar stats.
    pub(crate) fn cache_key(&self) -> CacheKey {
        CacheKey {
            cache_epoch: self.shared.cache_epoch.load(Ordering::Acquire),
            today: self.today(),
            for_assistants: self.for_assistants,
            agents: self.agents,
            only_hash: only_hash(self.only.as_ref()),
            sidecar: SidecarFingerprint::compute(&self.root, &self.shared.dir),
        }
    }

    /// Warms the search index and primary derived caches on a background thread.
    pub fn warm_background(&self) {
        if self.shared.warming.swap(true, Ordering::AcqRel) {
            return;
        }
        let vault = self.clone();
        let spawned = std::thread::Builder::new().name("mercury-vault-warm".into()).spawn(move || {
            let _guard = WarmGuard(&vault.shared.warming);
            let _ = vault.shared.index.alone(|| vault.sync_index());
            let _ = vault.overview_arc(false);
            let _ = vault.hindsight_graph_arc();
            let _ = vault.for_assistants().retrieval_graph_arc();
        });
        if spawned.is_err() {
            self.shared.warming.store(false, Ordering::Release);
        }
    }

    /// Forgets what was read, as when Mercury starts again.
    #[cfg(test)]
    pub(crate) fn restart(&self) {
        *self.shared.files.lock().expect("vault files") = Files::default();
        self.bump_cache_epoch();
    }

    // ---- Reading ----

    /// The parsed files, brought up to date with the disk.
    pub(crate) fn files(&self) -> MutexGuard<'_, Files> {
        let mut files = self.shared.files.lock().expect("vault files");
        let mut reader = Reader::default();
        let mut listing = list(&self.root, &[""], &[".md", ".canvas"], &mut reader);
        let ignored = canvas::ignored(&self.root, &mut reader);
        listing.files.retain(|(rel, _)| canvas::read_here(rel, &ignored));
        // The originals of the Brain are Mercury's, also those that are Markdown.
        if let Ok(text) = reader.text(&self.root.join(crate::brain_folder::FILE))
            && let Ok(brain) = serde_json::from_str::<crate::BrainFolder>(&text)
        {
            listing.files.retain(|(rel, _)| !brain.originals.contains(rel));
        }
        // A signed-out cloud folder looks empty. That is not a vault whose notes were deleted.
        if !self.root.join(".noura/workspace.yaml").exists() && listing.files.is_empty() {
            listing.problems.push(Problem { path: String::new(), reason: "The vault folder is empty or not available right now.".into() });
        }
        let seen: HashSet<&str> = listing.files.iter().map(|f| f.0.as_str()).collect();
        let held = files.items.len();
        files.items.retain(|rel, _| seen.contains(rel.as_str()) || !listing.deleted(rel));
        let mut changed = files.items.len() != held;
        for (rel, stamp) in &listing.files {
            if files.items.get(rel).is_some_and(|(old, _)| old == stamp) {
                continue;
            }
            match reader.text(&self.root.join(rel)) {
                Ok(raw) => {
                    if let Some(item) = self.parse(rel, &raw) {
                        files.items.insert(rel.clone(), (*stamp, item));
                        changed = true;
                    }
                }
                Err(ReadError::Gone) => changed |= files.items.remove(rel).is_some(),
                Err(ReadError::Skipped(reason)) => listing.problems.push(Problem { path: rel.clone(), reason }),
            }
        }
        let problems_changed = files.problems != listing.problems;
        files.problems = listing.problems;
        files.loaded = true;
        if changed {
            files.settle_ids();
            files.revision += 1;
        }
        if changed || problems_changed {
            self.bump_cache_epoch();
        }
        files
    }

    /// The number `look` last arrived at, without looking again.
    pub fn revision(&self) -> u64 {
        self.shared.files.lock().expect("vault files").revision
    }

    /// Looks at the names, times and sizes of the files, reads what another program changed and
    /// brings search up to date. The number is another one whenever something was found.
    pub fn look(&self) -> u64 {
        let revision = self.files().revision;
        if self.shared.indexed.swap(revision, Ordering::AcqRel) != revision && self.shared.index.alone(|| self.sync_index()).is_none() {
            // A sync is running already. It may have begun before the change.
            self.shared.indexed.store(0, Ordering::Release);
        }
        revision
    }

    /// Files that were skipped the last time the vault was read.
    pub fn problems(&self) -> Vec<Problem> {
        self.files().problems.clone()
    }

    pub(crate) fn read_file(&self, rel: &str, what: &str) -> Result<Vec<u8>> {
        Reader::default().read(&safe_join(&self.root, rel)?).map_err(|e| match e {
            ReadError::Gone if !self.root.is_dir() => FormatError::Unavailable("The vault folder is not available right now.".into()),
            ReadError::Gone => missing(what),
            ReadError::Skipped(reason) => FormatError::Unavailable(reason),
        })
    }

    pub(crate) fn read_text(&self, rel: &str) -> Result<String> {
        String::from_utf8(self.read_file(rel, "file")?).map_err(|_| FormatError::Unavailable("This file is not UTF-8 text.".into()))
    }

    /// Reads one file again, after a write or when it changed.
    fn reload(&self, rel: &str) -> Result<Item> {
        // Taken before reading, so a change made meanwhile is noticed.
        let stamp = Stamp::at(&self.root.join(rel)).unwrap_or_default();
        let item = self.parse(rel, &self.read_text(rel)?).ok_or_else(|| missing("file"))?;
        let mut files = self.shared.files.lock().expect("vault files");
        files.items.insert(rel.to_string(), (stamp, item));
        files.settle_ids();
        self.bump_cache_epoch();
        Ok(files.items[rel].1.clone())
    }

    /// Fails when the file on the disk is not the one that was read, so that a newer text is
    /// never replaced by one made from an older.
    pub(crate) fn unchanged(&self, rel: &str) -> Result<()> {
        let known = self.shared.files.lock().expect("vault files").items.get(rel).map(|f| f.0);
        if known.is_some() && known == Stamp::at(&self.root.join(rel)) {
            return Ok(());
        }
        match self.read_text(rel) {
            Err(FormatError::NotFound(_)) => Ok(()),
            Err(FormatError::Unavailable(reason)) => Err(FormatError::Unavailable(format!("Nothing was saved, because the file was changed somewhere else and cannot be read right now. {reason}"))),
            Ok(_) if known.is_some() => Err(changed("file")),
            read => read.map(drop),
        }
    }

    fn parse(&self, rel: &str, raw: &str) -> Option<Item> {
        let times = || {
            let meta = fs::metadata(self.root.join(rel)).ok();
            let text = |t: Option<std::time::SystemTime>| t.map(|t| DateTime::<Utc>::from(t).to_rfc3339_opts(SecondsFormat::Millis, true));
            let changed = text(meta.as_ref().and_then(|m| m.modified().ok())).unwrap_or_default();
            let created = text(meta.as_ref().and_then(|m| m.created().ok())).filter(|c| *c < changed);
            (created.unwrap_or_else(|| changed.clone()), changed)
        };
        let parts: Vec<&str> = rel.split('/').collect();
        let (stem, ending) = parts.last()?.rsplit_once('.')?;
        if ending.eq_ignore_ascii_case("canvas") {
            return canvas::parse(rel, stem, raw).map(|canvas| Item::Canvas(Arc::new(canvas)));
        }
        if crate::brain_folder::is_ours(raw) {
            return Some(Item::Mercurys);
        }
        let top = if parts.len() > 1 { places::own(parts[0]).unwrap_or(parts[0]) } else { "" };
        Some(match (top, parts.len()) {
            ("Tasks", _) => Item::Task(Arc::new(parse_task(rel, stem, raw, times))),
            ("Meetings", _) => {
                let (created, changed) = times();
                Item::Meeting(Arc::new(meetings::parse_meeting(rel, raw, &created, &changed)))
            }
            // Other files in a skill's folder are its references, not skills.
            ("Skills", 2) => Item::Skill(Arc::new(parse_skill(rel, stem, raw))),
            ("Skills", _) if stem.eq_ignore_ascii_case("SKILL") => Item::Skill(Arc::new(parse_skill(rel, parts[parts.len() - 2], raw))),
            ("Orbs", 3) if stem == parts[1] => Item::Orb(Arc::new(parse_orb(rel, stem, raw, times))),
            ("Orbs", 3) if stem == "Memory" || stem == "Heartbeat" => Item::Text(raw.into()),
            ("Orbs", n) if n > 3 && parts[2] == "Runs" => Item::Run(Arc::new(parse_run(rel, stem, raw, times))),
            (top, _) if places::own(top).is_some() => return None,
            _ => Item::Note(Arc::new(parse_note(rel, stem, raw, times))),
        })
    }

    /// The id in the manifest, which goes with the vault wherever it is.
    pub(crate) fn identity(&self) -> Result<String> {
        let raw = self.read_text(".noura/workspace.yaml")?;
        Ok(serde_yaml_ng::from_str::<WorkspaceManifest>(&raw).map(|m| m.id).unwrap_or_default())
    }

    pub fn load_manifest(&self) -> WorkspaceManifest {
        let read = self.read_text(".noura/workspace.yaml").ok();
        read.and_then(|raw| serde_yaml_ng::from_str(&raw).ok()).unwrap_or_else(|| WorkspaceManifest {
            id: String::new(),
            name: self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Mercury".into()),
            format_version: 1,
            created: String::new(),
            updated: String::new(),
            department: None,
            enabled_plugins: Vec::new(),
            ignore: Vec::new(),
        })
    }

    pub fn load_notes(&self) -> Vec<NoteItem> {
        self.notes_in(&self.files())
    }

    fn notes_in(&self, files: &Files) -> Vec<NoteItem> {
        let mut notes = files.notes();
        notes.retain(|n| self.chosen_here(n));
        if self.for_assistants {
            // A newer file that cannot be read may be a locked note.
            let unread = crate::files::Listing { files: Vec::new(), problems: files.problems.clone() };
            notes.retain(|n| !n.locked && unread.deleted(&n.path));
        }
        if let Some(closed) = self.closed_here() {
            notes.retain(|n| !closed.note(n));
        }
        notes
    }

    pub fn load_tasks(&self) -> Vec<TaskItem> {
        self.tasks_in(&self.files())
    }

    pub fn load_meetings(&self) -> Vec<MeetingRecord> {
        self.files().meetings()
    }

    pub fn load_orbs(&self) -> (Vec<OrbItem>, Vec<OrbRunItem>) {
        self.orbs_in(&self.files())
    }

    fn orbs_in(&self, files: &Files) -> (Vec<OrbItem>, Vec<OrbRunItem>) {
        let (mut orbs, mut runs) = files.orbs();
        if let Some(titles) = self.hidden_titles(files) {
            orbs.iter_mut().for_each(|o| titles.hide(&mut o.memory_md));
            for run in &mut runs {
                titles.hide(&mut run.summary);
                run.tool_calls.iter_mut().for_each(|c| titles.hide(&mut c.summary));
            }
        }
        (orbs, runs)
    }

    /// An automation's memory as it is written, for adding a line to it. Never to be handed out.
    pub fn orb_memory(&self, folder: &str) -> String {
        self.files().orbs().0.into_iter().find(|orb| orb.folder == folder).map(|orb| orb.memory_md).unwrap_or_default()
    }

    fn tasks_in(&self, files: &Files) -> Vec<TaskItem> {
        let mut tasks = files.tasks();
        if let Some(titles) = self.hidden_titles(files) {
            tasks.iter_mut().for_each(|t| titles.hide_in(t));
        }
        tasks
    }

    /// What was written down before a note was locked still names the note.
    fn hidden_titles(&self, files: &Files) -> Option<Titles> {
        if !self.for_assistants {
            return None;
        }
        let closed = self.closed_here();
        let closed = all!(files, Note).filter(|n| !n.locked && closed.as_ref().is_some_and(|closed| closed.note(n)));
        Titles::of(all!(files, Note).filter(|n| n.locked), &self.locked_here(), closed)
    }

    /// The text with the titles of locked notes taken out, for words that leave this computer.
    pub fn without_locked_titles(&self, text: &str) -> String {
        let mut out = text.to_string();
        if let Some(titles) = self.for_assistants().hidden_titles(&self.files()) {
            titles.hide(&mut out);
        }
        out
    }

    /// Whether a text, such as the name of a file, holds a title of this locked note.
    pub(crate) fn names_title(&self, note: &NoteItem, text: &str) -> bool {
        Titles::of(std::iter::once(&Arc::new(note.clone())), &self.locked_here(), std::iter::empty()).is_some_and(|titles| !titles.found(text).is_empty())
    }

    pub fn load_skills(&self) -> Vec<SkillItem> {
        self.files().skills()
    }

    pub fn load_saved_views(&self) -> Vec<SavedView> {
        let mut reader = Reader::default();
        let listing = list(&self.root, &["Views"], &[".yaml", ".yml"], &mut reader);
        let texts = listing.files.iter().filter_map(|(rel, _)| reader.text(&self.root.join(rel)).ok());
        let mut out: Vec<SavedView> = texts.filter_map(|raw| serde_yaml_ng::from_str(&raw).ok()).collect();
        out.sort_by(|a, b| a.title.cmp(&b.title));
        out
    }

    /// Finds one item without looking at the rest of the vault when its file is unchanged.
    fn find<T: Clone>(&self, pick: impl Fn(&Item) -> Option<&Arc<T>>, id: &str, id_of: impl Fn(&T) -> &str) -> Option<T> {
        let look = |files: &Files| {
            files.items.iter().find_map(|(rel, (stamp, item))| pick(item).filter(|it| id_of(it) == id).map(|it| (rel.clone(), *stamp, it.clone())))
        };
        let known = {
            let files = self.shared.files.lock().expect("vault files");
            files.loaded.then(|| look(&files)).flatten()
        };
        if let Some((rel, stamp, item)) = known
            && Stamp::at(&self.root.join(&rel)) == Some(stamp)
        {
            return Some((*item).clone());
        }
        look(&self.files()).map(|(.., item)| (*item).clone())
    }

    pub fn note(&self, id: &str) -> Result<NoteItem> {
        self.find(|i| if let Item::Note(n) = i { Some(n) } else { None }, id, |n: &NoteItem| &n.id)
            .filter(|n| !self.for_assistants || !n.locked && Stamp::at(&self.root.join(&n.path)).is_some_and(|now| self.shared.files.lock().expect("vault files").items.get(&n.path).is_some_and(|f| f.0 == now)))
            .filter(|n| self.closed_here().is_none_or(|closed| !closed.note(n)))
            .filter(|n| self.chosen_here(n))
            .ok_or_else(|| missing("note"))
    }

    pub fn task(&self, id: &str) -> Result<TaskItem> {
        let mut task = self.stored_task(id)?;
        if self.for_assistants && let Some(titles) = self.hidden_titles(&self.files()) {
            titles.hide_in(&mut task);
        }
        Ok(task)
    }

    fn stored_task(&self, id: &str) -> Result<TaskItem> {
        self.find(|i| if let Item::Task(t) = i { Some(t) } else { None }, id, |t: &TaskItem| &t.id).ok_or_else(|| missing("task"))
    }

    pub fn meeting(&self, id: &str) -> Result<MeetingRecord> {
        self.find(|i| if let Item::Meeting(m) = i { Some(m) } else { None }, id, |m: &MeetingRecord| &m.id).ok_or_else(|| missing("meeting"))
    }

    // ---- Search ----

    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        self.search_all(query, limit).results
    }

    pub fn search_timed(&self, query: &str, limit: usize) -> (Vec<SearchHit>, f64) {
        let found = self.search_all(query, limit);
        (found.results, found.elapsed_ms)
    }

    /// Searches the index. Changes made outside Mercury are picked up in the background, and
    /// a file that changed since it was indexed is read again before it is shown.
    pub fn search_all(&self, query: &str, limit: usize) -> SearchResults {
        let index = &self.shared.index;
        if !index.is_ready() {
            let _ = self.sync_index();
        } else if index.synced.lock().expect("index lock").is_none_or(|at| at.elapsed() > STALE) {
            let vault = self.clone();
            std::thread::spawn(move || vault.shared.index.alone(|| vault.sync_index()));
        }
        // Closed notes are in the index for the person, so more is asked for to make up for them.
        let closed = self.closed_here();
        let mut wanted = if closed.is_some() { limit.saturating_mul(4).saturating_add(50) } else { limit };
        // A few chosen notes may stand far down among all that fit.
        if self.only.is_some() {
            wanted = 100_000;
        }
        let mut found = index.search(query, wanted);
        let mut unread = HashSet::new();
        // Other hits take the place of one that is gone, and they are checked too.
        for _ in 0..20 {
            let mut stale = false;
            for hit in &found.results {
                let (known, skipped) = {
                    let files = self.shared.files.lock().expect("vault files");
                    (files.items.get(&hit.path).map(|f| f.0), files.problems.iter().any(|p| p.path == hit.path))
                };
                if known.is_some() && known == Stamp::at(&self.root.join(&hit.path)) {
                    continue;
                }
                match if skipped { Err(FormatError::Unavailable(String::new())) } else { self.reload(&hit.path) } {
                    Err(FormatError::Unavailable(reason)) => {
                        unread.insert(hit.path.clone());
                        if !skipped {
                            self.shared.files.lock().expect("vault files").problems.push(Problem { path: hit.path.clone(), reason });
                            self.bump_cache_epoch();
                        }
                    }
                    item => {
                        stale = true;
                        let _ = self.index_file(&hit.path, item.ok().as_ref());
                    }
                }
            }
            if !stale {
                break;
            }
            found = index.search(query, wanted);
        }
        if let Some(closed) = closed {
            let files = self.shared.files.lock().expect("vault files");
            found.results.retain(|hit| match files.items.get(&hit.path) {
                Some((_, Item::Note(note))) => !closed.note(note),
                _ => !matches!(hit.kind.as_str(), "note" | "canvas") || !closed.file(&hit.path),
            });
        }
        if self.only.is_some() {
            let files = self.shared.files.lock().expect("vault files");
            found.results.retain(|hit| matches!(files.items.get(&hit.path), Some((_, Item::Note(note))) if self.chosen_here(note)));
        }
        // Only now, so that what was left out takes nobody's place.
        if wanted > limit {
            found.results.truncate(limit);
        }
        if self.for_assistants {
            // The newer file may be a locked note.
            found.results.retain(|hit| !unread.contains(&hit.path));
            let files = self.shared.files.lock().expect("vault files");
            if let Some(titles) = self.hidden_titles(&files) {
                for hit in &mut found.results {
                    if hit.kind == "canvas" {
                        [&mut hit.title, &mut hit.snippet, &mut hit.path].into_iter().for_each(|text| titles.hide(text));
                    }
                    if let Some((_, Item::Task(task))) = files.items.get(&hit.path) && titles.are_in(task) {
                        let mut task = (**task).clone();
                        titles.hide_in(&mut task);
                        hit.snippet = task.body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
                        (hit.title, hit.path) = (task.title, task.path);
                    }
                }
            }
        }
        found
    }

    pub fn search_engine(&self) -> &'static str {
        self.shared.index.engine()
    }

    /// Brings the index up to date with the files and, when the model is installed, embeds
    /// what is new.
    pub fn sync_index(&self) -> Result<IndexStats> {
        // Also the notes closed to agents: the index is the person's, whoever brings it up to date.
        let (mut docs, skipped, notes) = {
            let files = self.files();
            (files.docs(), files.problems.clone(), files.notes())
        };
        let listing = crate::files::Listing { files: Vec::new(), problems: skipped };
        let attached: HashMap<&str, &NoteItem> = notes.iter().filter(|n| !n.locked && !n.attachments.is_empty()).map(|n| (n.path.as_str(), n)).collect();
        for doc in &mut docs {
            if let Some(note) = attached.get(doc.path.as_str()) {
                self.with_attached(doc, note, true);
            }
        }
        self.shared.index.sync(&docs, |path| !listing.deleted(path)).map_err(|e| FormatError::Validation(format!("The search index could not be updated: {e}")))
    }

    /// Deletes the search model and what it made. Search goes by words alone from then on.
    pub fn remove_search_model(&self) -> Result<()> {
        crate::embed::remove().map_err(FormatError::Validation)?;
        self.sync_index().map(drop)
    }

    fn index_file(&self, rel: &str, item: Option<&Item>) -> rusqlite::Result<()> {
        let index = &self.shared.index;
        if !index.is_ready() {
            return Ok(());
        }
        let doc = item.and_then(|item| {
            let mut doc = doc_of(item)?;
            if let Item::Note(note) = item {
                self.with_attached(&mut doc, note, false);
            }
            Some(doc)
        });
        match doc {
            Some(doc) => index.put(&doc),
            None => index.remove(rel),
        }
    }

    /// The words that were read out of a note's files, each under the name of its file.
    pub fn attached_words(&self, note: &NoteItem) -> String {
        let mut out = String::new();
        for file in note.attachments.iter().filter(|_| !note.locked) {
            let stamp = format!("{:?}", Stamp::at(&self.root.join(&file.path)));
            if let Some((words, _)) = self.shared.index.attached(&file.path, &stamp).filter(|(words, _)| !words.is_empty()) {
                out += &format!("\n\n{}\n{words}", crate::defense::scrub_secrets(&file.name).redacted_text);
            }
        }
        out
    }

    /// Adds the words of a note's attachments to what search knows about it. Each state of a file is
    /// read once: what was read is kept beside the index, where a program without a reader finds it
    /// too. With `lazy` nothing is read when the index already has this state of the note.
    fn with_attached(&self, doc: &mut Doc, note: &NoteItem, lazy: bool) {
        let index = &self.shared.index;
        let paths: Vec<&str> = note.attachments.iter().map(|a| a.path.as_str()).collect();
        let _ = index.prune_attached(&doc.path, &paths);
        if note.attachments.is_empty() {
            return;
        }
        let files: Vec<_> = note
            .attachments
            .iter()
            .map(|file| {
                let ending = file.name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
                let stamp = format!("{:?}", Stamp::at(&self.root.join(&file.path)));
                // Words that were read stay. A file that could not be read is tried again by a new
                // version of Mercury.
                let kept = [stamp.clone(), unread(&stamp)].into_iter().find_map(|at| index.attached(&file.path, &at).map(|(words, seen_with)| (words, seen_with, at)));
                let known = kept.is_some() || crate::words::can_read(&ending);
                (file, ending, stamp, kept, known)
            })
            .collect();
        // The state says which files have been read, so a reader that arrives later changes it.
        let version = |known: &[bool]| {
            let state: String = files.iter().zip(known).map(|((file, _, stamp, ..), known)| format!("{}:{stamp}:{known};", file.path)).collect();
            format!("{}+{}", doc.version, version_of(unread(&state).as_bytes()))
        };
        let mut known: Vec<bool> = files.iter().map(|f| f.4).collect();
        if lazy {
            let predicted = version(&known);
            if index.version_of(&doc.path).as_deref() == Some(&predicted) {
                // The index keeps what it has.
                doc.version = predicted;
                return;
            }
        }
        let mut body = String::new();
        for ((file, ending, stamp, kept, _), known) in files.iter().zip(&mut known) {
            let words = match kept {
                Some((words, seen_with, at)) => {
                    if *seen_with != doc.path {
                        let _ = index.keep_attached(&file.path, at, &doc.path, words);
                    }
                    words.clone()
                }
                None => {
                    let Ok(data) = self.read_unlinked(&file.path) else {
                        *known = false;
                        continue;
                    };
                    let words = match crate::words::read(&data, ending) {
                        // No reader here, now. A program that has one reads it later.
                        Ok(None) | Err(crate::reading::Why::Damaged) if !crate::words::can_read(ending) => continue,
                        Err(crate::reading::Why::Unavailable) => {
                            *known = false;
                            continue;
                        }
                        read => read,
                    };
                    // A file that cannot be read is kept as such, so that no search tries it again.
                    let stamp = if words.is_err() { unread(stamp) } else { stamp.clone() };
                    let words = words.ok().flatten().map(|words| crate::defense::scrub_secrets(&words).redacted_text).unwrap_or_default();
                    *known |= index.keep_attached(&file.path, &stamp, &doc.path, &words).is_ok();
                    words
                }
            };
            if !words.is_empty() {
                body += &format!("\n\n{}\n{words}", crate::defense::scrub_secrets(&file.name).redacted_text);
            }
        }
        doc.version = version(&known);
        doc.body += &body;
    }

    /// Makes one note findable now, so that a person can be told that it is.
    pub fn searchable(&self, id: &str) -> Result<()> {
        let note = self.note(id)?;
        if self.shared.index.is_ready() {
            let path = note.path.clone();
            self.index_file(&path, Some(&Item::Note(Arc::new(note)))).map_err(|e| FormatError::Validation(format!("The search index could not be updated: {e}")))
        } else {
            self.sync_index().map(drop)
        }
    }

    // ---- Views ----

    fn cached_overview(&self, key: &(CacheKey, bool)) -> Option<Arc<crate::VaultOverview>> {
        let mut cache = self.shared.overview_cache.lock().expect("overview cache");
        if self.shared.cache_epoch.load(Ordering::Acquire) != key.0.cache_epoch {
            return None;
        }
        cache.retain(|(k, _), _| k.cache_epoch == key.0.cache_epoch && k.sidecar == key.0.sidecar);
        cache.get(key).cloned()
    }

    fn store_overview(&self, key: (CacheKey, bool), value: Arc<crate::VaultOverview>) {
        let mut cache = self.shared.overview_cache.lock().expect("overview cache");
        if self.shared.cache_epoch.load(Ordering::Acquire) != key.0.cache_epoch {
            return;
        }
        cache.retain(|(k, _), _| k.cache_epoch == key.0.cache_epoch && k.sidecar == key.0.sidecar);
        if cache.len() >= MAX_CACHE_ENTRIES && !cache.contains_key(&key) {
            cache.clear();
        }
        cache.insert(key, value);
    }

    fn cached_hindsight(&self, key: &CacheKey) -> Option<Arc<crate::HindsightGraphPayload>> {
        let mut cache = self.shared.hindsight_cache.lock().expect("hindsight cache");
        if self.shared.cache_epoch.load(Ordering::Acquire) != key.cache_epoch {
            return None;
        }
        cache.retain(|k, _| k.cache_epoch == key.cache_epoch && k.sidecar == key.sidecar);
        cache.get(key).cloned()
    }

    fn store_hindsight(&self, key: CacheKey, value: Arc<crate::HindsightGraphPayload>) {
        let mut cache = self.shared.hindsight_cache.lock().expect("hindsight cache");
        if self.shared.cache_epoch.load(Ordering::Acquire) != key.cache_epoch {
            return;
        }
        cache.retain(|k, _| k.cache_epoch == key.cache_epoch && k.sidecar == key.sidecar);
        if cache.len() >= MAX_CACHE_ENTRIES && !cache.contains_key(&key) {
            cache.clear();
        }
        cache.insert(key, value);
    }

    fn cached_retrieval_graph(&self, key: &CacheKey) -> Option<Arc<crate::context_pack::RetrievalGraph>> {
        let mut cache = self.shared.retrieval_graph_cache.lock().expect("retrieval graph cache");
        if self.shared.cache_epoch.load(Ordering::Acquire) != key.cache_epoch {
            return None;
        }
        cache.retain(|k, _| k.cache_epoch == key.cache_epoch && k.sidecar == key.sidecar);
        cache.get(key).cloned()
    }

    fn store_retrieval_graph(&self, key: CacheKey, value: Arc<crate::context_pack::RetrievalGraph>) {
        let mut cache = self.shared.retrieval_graph_cache.lock().expect("retrieval graph cache");
        if self.shared.cache_epoch.load(Ordering::Acquire) != key.cache_epoch {
            return;
        }
        cache.retain(|k, _| k.cache_epoch == key.cache_epoch && k.sidecar == key.sidecar);
        if cache.len() >= MAX_CACHE_ENTRIES && !cache.contains_key(&key) {
            cache.clear();
        }
        cache.insert(key, value);
    }

    /// Cached `Arc`-backed uncapped `O(N)` `RetrievalGraph` plus cache-hit flag.
    pub(crate) fn retrieval_graph_arc(&self) -> (Arc<crate::context_pack::RetrievalGraph>, bool) {
        let key = self.cache_key();
        if let Some(hit) = self.cached_retrieval_graph(&key) {
            return (hit, true);
        }
        let (mut notes, tasks, mut meetings, mut skills, mut orbs, stamps, hidden, store_key) = {
            let files = self.files();
            let store_key = self.cache_key();
            let stamps: HashMap<String, Stamp> = files.items.iter().map(|(rel, (stamp, _))| (rel.clone(), *stamp)).collect();
            let hidden = self.hidden_titles(&files);
            let (tasks, meetings, skills, orbs) = if self.only.is_some() {
                (Vec::new(), Vec::new(), Vec::new(), Vec::new())
            } else {
                (self.tasks_in(&files), files.meetings(), files.skills(), self.orbs_in(&files).0)
            };
            (self.notes_in(&files), tasks, meetings, skills, orbs, stamps, hidden, store_key)
        };
        if let Some(titles) = &hidden {
            for note in &mut notes {
                titles.hide(&mut note.title);
                titles.hide(&mut note.body);
                for tag in &mut note.tags {
                    titles.hide(tag);
                }
                if let Some(dept) = &mut note.department {
                    titles.hide(dept);
                }
                for link in &mut note.outgoing_links {
                    titles.hide(link);
                }
            }
            for meeting in &mut meetings {
                titles.hide(&mut meeting.title);
                titles.hide(&mut meeting.summary);
                titles.hide(&mut meeting.transcript);
                for a in &mut meeting.attendees {
                    titles.hide(a);
                }
                for c in &mut meeting.ontology_candidates {
                    titles.hide(&mut c.title);
                    titles.hide(&mut c.snippet);
                }
                for d in &mut meeting.decisions {
                    titles.hide(d);
                }
                for r in &mut meeting.risks {
                    titles.hide(r);
                }
            }
            for skill in &mut skills {
                titles.hide(&mut skill.name);
                titles.hide(&mut skill.description);
                titles.hide(&mut skill.body);
            }
            for orb in &mut orbs {
                titles.hide(&mut orb.name);
                titles.hide(&mut orb.instructions);
                titles.hide(&mut orb.memory_md);
                titles.hide(&mut orb.heartbeat_md);
            }
        }
        let graph = Arc::new(crate::context_pack::RetrievalGraph::build(&notes, &meetings, &tasks, &orbs, &skills, &stamps, store_key.today));
        self.store_retrieval_graph(store_key, Arc::clone(&graph));
        (graph, false)
    }

    fn verify_live_path(&self, rel: &str, cached_stamp: Option<Stamp>) -> crate::context_pack::LivePathStatus {
        use crate::context_pack::LivePathStatus;
        let disk_stamp = Stamp::at(&self.root.join(rel));
        if cached_stamp.is_some() && disk_stamp == cached_stamp {
            return LivePathStatus::Fresh;
        }
        if disk_stamp.is_none() {
            {
                let mut files = self.shared.files.lock().expect("vault files");
                files.items.remove(rel);
            }
            let _ = self.shared.index.remove(rel);
            self.bump_cache_epoch();
            return LivePathStatus::Drop;
        }
        match self.reload(rel) {
            Ok(item) => {
                let _ = self.index_file(rel, Some(&item));
                match item {
                    Item::Note(n) => {
                        if !n.recallable()
                            || !self.chosen_here(&n)
                            || self.closed_here().is_some_and(|closed| closed.note(&n))
                        {
                            LivePathStatus::Drop
                        } else {
                            LivePathStatus::Updated {
                                title: n.title.clone(),
                                body: n.body.clone(),
                                updated_at: n.updated.clone(),
                            }
                        }
                    }
                    Item::Meeting(m) => {
                        let body = if m.summary.is_empty() {
                            m.transcript.clone()
                        } else if m.transcript.is_empty() {
                            m.summary.clone()
                        } else {
                            format!("{}\n{}", m.summary, m.transcript)
                        };
                        LivePathStatus::Updated { title: m.title.clone(), body, updated_at: m.updated.clone() }
                    }
                    Item::Task(t) => LivePathStatus::Updated { title: t.title.clone(), body: t.body.clone(), updated_at: t.updated.clone() },
                    Item::Skill(s) => LivePathStatus::Updated { title: s.name.clone(), body: format!("{}\n{}", s.description, s.body), updated_at: String::new() },
                    Item::Orb(o) => LivePathStatus::Updated { title: o.name.clone(), body: o.instructions.clone(), updated_at: o.updated.clone() },
                    _ => LivePathStatus::Drop,
                }
            }
            Err(FormatError::Unavailable(_)) if self.for_assistants => {
                self.bump_cache_epoch();
                LivePathStatus::Drop
            }
            Err(FormatError::NotFound(_)) => {
                {
                    let mut files = self.shared.files.lock().expect("vault files");
                    files.items.remove(rel);
                }
                let _ = self.shared.index.remove(rel);
                self.bump_cache_epoch();
                LivePathStatus::Drop
            }
            Err(_) => {
                if self.for_assistants { LivePathStatus::Drop } else { LivePathStatus::Fresh }
            }
        }
    }

    /// Runs 4-way Hindsight recall over the vault with no external repository overlay.
    pub fn context_pack(&self, req: crate::ContextPackRequest) -> crate::ContextPack {
        self.context_pack_with_repos(req, &[])
    }

    /// Runs 4-way Hindsight recall (BM25 + Model2Vec Vector + 1–2 hop Graph + Temporal/Authority),
    /// ephemeral `RepoSnapshot` fusion, per-hit `Stamp::at` freshness verification, MMR diversity
    /// reranking, prompt-injection quarantine, and secret scrubbing.
    pub fn context_pack_with_repos(&self, req: crate::ContextPackRequest, repos: &[crate::RepoSnapshot]) -> crate::ContextPack {
        let started = std::time::Instant::now();
        let index = &self.shared.index;
        if !index.is_ready() {
            let _ = self.sync_index();
        } else if index.synced.lock().expect("index lock").is_none_or(|at| at.elapsed() > STALE) {
            let vault = self.clone();
            std::thread::spawn(move || vault.shared.index.alone(|| vault.sync_index()));
        }

        let (graph, cache_hit) = self.retrieval_graph_arc();
        let today = self.today();
        let tw = crate::context_pack::parse_temporal_window(&req.query, today);
        let lexical_query = crate::context_pack::clean_lexical_query(&req.query, tw.as_ref());
        let base_limit = req.max_items.clamp(1, 40).saturating_mul(4).clamp(40, 120);
        let channel_limit = if self.only.is_some() {
            10_000
        } else if self.closed_here().is_some() {
            base_limit.saturating_mul(2).saturating_add(40)
        } else {
            base_limit
        };
        let channels = index.search_channels(&lexical_query, channel_limit);
        let hidden = std::cell::RefCell::new(if self.for_assistants {
            let files = self.shared.files.lock().expect("vault files");
            self.hidden_titles(&files)
        } else {
            None
        });
        let hidden_dirty = std::cell::Cell::new(false);

        let mut pack = crate::context_pack::build_context_pack(
            &graph,
            &channels,
            repos,
            &req,
            today,
            |rel, stamp| {
                let status = self.verify_live_path(rel, stamp);
                if !matches!(status, crate::context_pack::LivePathStatus::Fresh) {
                    hidden_dirty.set(true);
                }
                status
            },
            |text| {
                if self.for_assistants && hidden_dirty.replace(false) {
                    let files = self.shared.files.lock().expect("vault files");
                    *hidden.borrow_mut() = self.hidden_titles(&files);
                }
                if let Some(titles) = hidden.borrow().as_ref() {
                    titles.hide(text);
                }
            },
        );
        let total_ms = started.elapsed().as_secs_f64() * 1000.0;
        pack.elapsed_ms = total_ms;
        self.shared.recall_metrics.lock().expect("recall metrics").record(total_ms, cache_hit);
        pack
    }

    /// Synthesizes a grounded Hindsight `ReflectBrief` for a topic across World facts,
    /// Experiences, Observations, Mental Models, active decisions, open risks, and contradictions.
    pub fn reflect_context(&self, req: crate::ReflectRequest, repos: &[crate::RepoSnapshot]) -> crate::ReflectBrief {
        let pack = self.context_pack_with_repos(
            crate::ContextPackRequest {
                query: req.topic.clone(),
                token_budget: req.token_budget,
                domain: req.domain.clone(),
                max_items: 16,
                include_graph: true,
                format: req.format.clone(),
            },
            repos,
        );
        let (graph, _) = self.retrieval_graph_arc();
        let hidden = if self.for_assistants {
            let files = self.shared.files.lock().expect("vault files");
            self.hidden_titles(&files)
        } else {
            None
        };
        crate::context_pack::build_reflect_brief(&graph, pack, &req, |text| {
            if let Some(titles) = &hidden {
                titles.hide(text);
            }
        })
    }

    /// Returns Hindsight recall latency percentiles, cache hit/miss counts, and visible graph stats.
    /// Never discloses locked or agent-closed note counts.
    pub fn recall_metrics(&self) -> crate::RecallMetricsSnapshot {
        let safe = if self.for_assistants { self.clone() } else { self.for_assistants() };
        let (graph, _) = safe.retrieval_graph_arc();
        let indexed_docs = graph.node_count();
        let metrics = self.shared.recall_metrics.lock().expect("recall metrics");
        metrics.snapshot(self.search_engine(), indexed_docs, &graph)
    }

    /// Everything the main window needs, computed from what is in the vault now.
    pub fn overview(&self, connected: bool) -> crate::VaultOverview {
        (*self.overview_arc(connected)).clone()
    }

    /// Cached `Arc`-backed version of [`Self::overview`].
    pub fn overview_arc(&self, connected: bool) -> Arc<crate::VaultOverview> {
        let key = self.cache_key();
        if let Some(hit) = self.cached_overview(&(key, connected)) {
            return hit;
        }
        let (notes, tasks, meetings, skills, (orbs, runs), problems, store_key) = {
            let files = self.files();
            let store_key = self.cache_key();
            (self.notes_in(&files), self.tasks_in(&files), files.meetings(), files.skills(), self.orbs_in(&files), files.problems.clone(), store_key)
        };
        let manifest = self.load_manifest();
        let unlinked = crate::scan_all_unlinked_mentions(&notes, MOST_MENTIONS);
        let overview = Arc::new(crate::VaultOverview {
            workspace_path: self.root.display().to_string(),
            device_name: crate::detect_device_name(),
            manifest,
            folders: self.folders_with(&notes),
            smart_folders: crate::load_smart_folders(&self.root),
            insights: crate::insights::brief_on(store_key.today, &notes, &tasks, &meetings, &unlinked, connected),
            graph: crate::build_knowledge_graph(&notes, &tasks, &orbs, &skills, &unlinked),
            health: crate::compute_brain_health(&notes, &tasks, &orbs, &unlinked),
            unlinked_mentions: unlinked,
            saved_views: self.load_saved_views(),
            notes,
            meetings,
            tasks,
            orbs,
            runs,
            skills,
            problems,
        });
        self.store_overview((store_key, connected), Arc::clone(&overview));
        overview
    }

    pub fn hindsight_graph(&self) -> crate::HindsightGraphPayload {
        (*self.hindsight_graph_arc()).clone()
    }

    /// Cached `Arc`-backed version of [`Self::hindsight_graph`].
    pub fn hindsight_graph_arc(&self) -> Arc<crate::HindsightGraphPayload> {
        let key = self.cache_key();
        if let Some(hit) = self.cached_hindsight(&key) {
            return hit;
        }
        let (notes, tasks, meetings, skills, orbs, store_key) = {
            let files = self.files();
            let store_key = self.cache_key();
            (self.notes_in(&files), self.tasks_in(&files), files.meetings(), files.skills(), self.orbs_in(&files).0, store_key)
        };
        let payload = Arc::new(crate::build_hindsight_graph(&self.root, self.state_dir(), &notes, &meetings, &tasks, &orbs, &skills, store_key.today));
        self.store_hindsight(store_key, Arc::clone(&payload));
        payload
    }

    pub fn reflect_hindsight(&self) -> Result<crate::HindsightGraphPayload> {
        let (notes, tasks, meetings, skills, orbs) = self.everything();
        let payload = crate::run_hindsight_reflect(&self.root, self.state_dir(), &notes, &meetings, &tasks, &orbs, &skills, self.today())?;
        self.bump_cache_epoch();
        Ok(payload)
    }

    #[allow(clippy::type_complexity)]
    fn everything(&self) -> (Vec<NoteItem>, Vec<TaskItem>, Vec<MeetingRecord>, Vec<SkillItem>, Vec<OrbItem>) {
        let files = self.files();
        (self.notes_in(&files), self.tasks_in(&files), files.meetings(), files.skills(), self.orbs_in(&files).0)
    }

    /// A page of cards for a request. `summary` is what a model wrote about it, if one did.
    pub fn generate_genui(&self, prompt: &str, planner: &str, summary: Option<String>) -> crate::GenUiDocument {
        let hits = if prompt.trim().is_empty() { Vec::new() } else { self.search(prompt, crate::genui::MOST_HITS) };
        self.genui_from(prompt, planner, summary, hits)
    }

    /// The same page for a caller that has searched itself.
    pub fn genui_from(&self, prompt: &str, planner: &str, summary: Option<String>, hits: Vec<crate::search::SearchHit>) -> crate::GenUiDocument {
        let name = self.load_manifest().name;
        let (notes, tasks, skills, (orbs, runs)) = {
            let files = self.files();
            (self.notes_in(&files), self.tasks_in(&files), files.skills(), self.orbs_in(&files))
        };
        let unlinked = crate::scan_all_unlinked_mentions(&notes, MOST_MENTIONS);
        let graph = crate::build_knowledge_graph(&notes, &tasks, &orbs, &skills, &unlinked);
        let health = crate::compute_brain_health(&notes, &tasks, &orbs, &unlinked);
        let snapshot = crate::VaultSnapshot { workspace_name: &name, notes: &notes, tasks: &tasks, orbs: &orbs, runs: &runs, skills: &skills, graph: &graph, unlinked: &unlinked, health: &health, hits: &hits, today: self.today() };
        crate::compile_genui(prompt, &snapshot, planner, summary)
    }

    // ---- Writing ----

    /// Writes one vault file, then reads and indexes it. The caller holds the lock.
    pub(crate) fn put(&self, rel: &str, content: &str) -> Result<()> {
        self.put_through(rel, content, None)
    }

    fn put_through(&self, rel: &str, content: &str, temp: Option<&Path>) -> Result<()> {
        self.put_inner(rel, content, temp, true)
    }

    pub(crate) fn put_inner(&self, rel: &str, content: &str, temp: Option<&Path>, index: bool) -> Result<()> {
        self.unchanged(rel)?;
        let path = safe_join(&self.root, rel)?;
        // A new file never takes the place of one that arrived a moment ago.
        let new = path.symlink_metadata().is_err();
        match temp {
            Some(temp) => atomic_through(temp, &path, content.as_bytes(), new)?,
            None if new => atomic_create(&path, content.as_bytes())?,
            None => atomic_write(&path, content.as_bytes())?,
        }
        self.written_inner(rel, index)
    }

    /// Reads and optionally indexes a file that was just written.
    fn written_inner(&self, rel: &str, index: bool) -> Result<()> {
        let item = self.reload(rel).ok();
        self.bump_cache_epoch();
        if !index {
            return Ok(());
        }
        // A stale index entry repairs itself. A locked note's old words must be gone now.
        if let Err(e) = self.index_file(rel, item.as_ref())
            && matches!(&item, Some(Item::Note(n)) if n.locked)
        {
            return Err(FormatError::Validation(format!("The note is locked, but its old text could not be removed from the search index: {e}")));
        }
        Ok(())
    }

    /// Writes a file of an orb, skill or other plain vault file.
    pub fn put_file(&self, rel: &str, content: &str) -> Result<()> {
        let _lock = self.lock()?;
        if let Err(e @ FormatError::Unavailable(_)) = self.reload(rel) {
            return Err(e);
        }
        self.put(rel, content)
    }

    /// Forgets a file that has been moved away.
    pub(crate) fn forget(&self, rel: &str) {
        self.forget_inner(rel, true);
    }

    pub(crate) fn forget_inner(&self, rel: &str, index: bool) {
        self.shared.files.lock().expect("vault files").items.remove(rel);
        self.bump_cache_epoch();
        if index {
            let _ = self.index_file(rel, None);
        }
    }

    /// A path that no file has yet.
    pub(crate) fn free_path(&self, folder: &str, title: &str, fallback: &str) -> String {
        let name = safe_filename(title, fallback);
        let free = |rel: &String| !taken(&self.root.join(rel));
        std::iter::once(format!("{folder}/{name}.md")).chain((2..).map(|n| format!("{folder}/{name} {n}.md"))).find(free).expect("an endless range")
    }

    pub(crate) fn put_note(&self, note: &NoteItem) -> Result<NoteItem> {
        self.put_note_through(note, None)
    }

    /// `put_note` through a temporary file that was written down beforehand.
    pub(crate) fn put_note_through(&self, note: &NoteItem, temp: Option<&Path>) -> Result<NoteItem> {
        self.put_note_inner(note, temp, true)
    }

    pub(crate) fn put_note_inner(&self, note: &NoteItem, temp: Option<&Path>, index: bool) -> Result<NoteItem> {
        if note.locked && note.encrypted_blob.is_none() {
            return invalid("The encrypted text of this note is missing from its file. Mercury leaves the file as it is.");
        }
        let mut stored = note.clone();
        // Hashtags in the text are read from the text, so they must not outlive it.
        let inline = if note.locked { Vec::new() } else { extract_inline_tags(&note.body) };
        stored.tags.retain(|t| !inline.iter().any(|i| i.eq_ignore_ascii_case(t)));
        let content = render_note_markdown(&stored);
        // Compared with the file this note was read from, not with what was read last: anything
        // may have read the vault since, and an older text must never replace a newer one.
        self.unchanged(&note.path)?;
        match self.read_file(&note.path, "note") {
            Ok(found) if version_of(&found) == note.version => {
                let mut content = content;
                if !note.locked {
                    self.keep_version(&found, &stored)?;
                    content = header::keep(&found, content, &stored);
                }
                self.put_inner(&note.path, &content, temp, index)?
            }
            Err(FormatError::NotFound(_)) if note.version.is_empty() => {
                atomic_create(&safe_join(&self.root, &note.path)?, content.as_bytes())?;
                self.written_inner(&note.path, index)?;
            }
            Ok(_) | Err(FormatError::NotFound(_)) => return Err(changed("note")),
            Err(e) => return Err(e),
        }
        // By its file: a copy made by hand may hold the same id.
        self.reread(&note.path)
    }

    // ---- Links ----

    pub fn note_mentions(&self, id: &str) -> Option<NoteMentionsView> {
        let notes = self.load_notes();
        let target = notes.iter().find(|n| n.id == id)?;
        let names = crate::NoteNames::of(&notes);
        let leads_here = |link: &str, from: &NoteItem| names.find(link, &from.folder).is_some_and(|n| n.id == target.id);
        let linking = notes.iter().filter(|n| n.id != target.id && n.outgoing_links.iter().any(|l| leads_here(l, n)));
        let backlinks = linking.map(|other| {
            let line = other.body.lines().find(|l| extract_wikilinks(l).iter().any(|link| leads_here(link, other)));
            BacklinkEntry {
                note_id: other.id.clone(),
                title: other.title.clone(),
                path: other.path.clone(),
                excerpt: line.unwrap_or("").trim().chars().take(160).collect(),
            }
        });
        Some(NoteMentionsView {
            note_id: target.id.clone(),
            title: target.title.clone(),
            backlinks: backlinks.collect(),
            unlinked: crate::graph::mentions_of(&notes, target, 50),
        })
    }

    /// Turns the first plain mention of one note inside another into a link.
    pub fn link_mention(&self, source_id: &str, target_id: &str) -> Result<String> {
        let _lock = self.lock()?;
        let (mut source, target) = (self.note(source_id)?, self.note(target_id)?);
        let found = if source.locked { None } else { link_first_mention(&source.body, &target.title, &target.aliases) };
        let Some((body, matched)) = found else {
            return Err(FormatError::Conflict("This mention is no longer in the note, or it is already a link.".into()));
        };
        source.body = body;
        source.updated = now();
        self.put_note(&source)?;
        Ok(matched)
    }

    // ---- Tasks ----

    pub fn save_task(&self, edit: TaskEdit) -> Result<TaskItem> {
        let _lock = self.lock()?;
        self.save_task_held(edit)
    }

    fn save_task_held(&self, edit: TaskEdit) -> Result<TaskItem> {
        let mut task = match &edit.id {
            Some(id) => {
                let task = self.stored_task(id)?;
                same_version(edit.version.as_deref(), &task.version, "task")?;
                task
            }
            None => TaskItem {
                id: new_id("tsk"),
                path: String::new(),
                title: String::new(),
                status: "todo".into(),
                priority: "medium".into(),
                assignee: None,
                due: None,
                source: None,
                orb: None,
                tags: Vec::new(),
                created: now(),
                updated: String::new(),
                body: String::new(),
                version: String::new(),
                extra: Extra::new(),
            },
        };
        let was_done = task.status == "done";
        // Before the edit, which may change the title an older task is known by.
        self.remember_origin(&mut task);
        if let Some((meeting, action)) = edit.action_of {
            task.extra.insert("meeting".into(), meeting.into());
            task.extra.insert("action".into(), action.into());
        }
        if let Some(title) = edit.title {
            let title = scrub_keys(&title.split_whitespace().collect::<Vec<_>>().join(" ")).redacted_text;
            // The heading Mercury writes for an empty task follows its title.
            if task.body.trim() == format!("# {}", task.title) {
                task.body.clear();
            }
            task.title = title;
        }
        if task.title.is_empty() {
            return invalid("Give the task a title.");
        }
        if let Some(status) = edit.status {
            if !["todo", "in-progress", "done", "cancelled"].contains(&status.as_str()) {
                return invalid("A task is to do, in progress, done or cancelled.");
            }
            task.status = status;
        }
        if let Some(priority) = edit.priority {
            if !["low", "medium", "high", "urgent"].contains(&priority.as_str()) {
                return invalid("A priority is low, medium, high or urgent.");
            }
            task.priority = priority;
        }
        let set = |old: Option<String>, new: Option<String>| match new {
            Some(text) => Some(text.trim().to_string()).filter(|t| !t.is_empty()),
            None => old,
        };
        task.assignee = set(task.assignee, edit.assignee);
        task.due = set(task.due, edit.due);
        if task.due.as_ref().is_some_and(|d| due_date(d).is_none()) {
            return invalid("Write the due date as year-month-day, for example 2026-03-09.");
        }
        task.source = set(task.source, edit.source);
        task.orb = set(task.orb, edit.orb);
        task.tags = edit.tags.unwrap_or(task.tags);
        if let Some(body) = edit.body {
            task.body = scrub_keys(&with_passwords_of(&task.body, &body)).redacted_text;
        }
        task.updated = now();
        if task.path.is_empty() {
            task.path = self.free_path("Tasks", &task.title, "Task");
        }
        self.put(&task.path, &render_task_markdown(&task))?;
        if was_done != (task.status == "done") {
            self.tick_actions(&task, !was_done);
        }
        self.task(&task.id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_task(
        &self,
        id: Option<&str>,
        title: &str,
        body: &str,
        status: &str,
        priority: &str,
        assignee: Option<String>,
        due: Option<String>,
        source: Option<String>,
        orb: Option<String>,
        tags: Vec<String>,
    ) -> Result<TaskItem> {
        self.save_task(TaskEdit {
            id: id.filter(|id| self.task(id).is_ok()).map(String::from),
            title: Some(title.into()),
            body: Some(body.into()),
            status: Some(status.into()),
            priority: Some(priority.into()),
            assignee,
            due,
            source,
            orb,
            action_of: None,
            tags: Some(tags),
            version: None,
        })
    }

    pub fn duplicate_task(&self, id: &str) -> Result<TaskItem> {
        let task = self.task(id)?;
        self.save_task(TaskEdit {
            title: Some(format!("{} copy", task.title)),
            body: Some(if task.body.trim() == format!("# {}", task.title) { String::new() } else { task.body }),
            priority: Some(task.priority),
            assignee: task.assignee,
            due: task.due,
            source: task.source,
            tags: Some(task.tags),
            ..Default::default()
        })
    }

    // ---- Meetings ----

    pub(crate) fn put_meeting(&self, meeting: &MeetingRecord) -> Result<MeetingRecord> {
        self.put(&meeting.path, &meetings::render_meeting_markdown(meeting))?;
        self.meeting(&meeting.id)
    }

    pub fn create_meeting(&self, input: CreateMeetingInput) -> Result<MeetingRecord> {
        self.keep_meeting(input.clone(), Spoken::of(&input.transcript))
    }

    /// The note of a recording, with what was said beside it. `spoken` brings the exact times.
    pub fn create_recorded_meeting(&self, input: CreateMeetingInput, spoken: Spoken) -> Result<MeetingRecord> {
        self.keep_meeting(input, spoken)
    }

    /// The note that was made of a recording.
    pub fn meeting_of_recording(&self, recording: &str) -> Option<MeetingRecord> {
        self.load_meetings().into_iter().find(|m| fm_str(&m.extra, "recording").as_deref() == Some(recording))
    }

    /// What was said in a meeting, with its times.
    pub fn spoken(&self, id: &str) -> Option<Spoken> {
        let rel = transcript::file_of(id)?;
        Spoken::parse(&self.read_text(&rel).ok()?)
    }

    /// The caller holds the lock.
    fn put_spoken(&self, meeting: &MeetingRecord, mut spoken: Spoken) -> Result<()> {
        let Some(rel) = transcript::file_of(&meeting.id) else { return Ok(()) };
        spoken.follow(&meeting.transcript);
        atomic_write(&self.inside(&rel)?, spoken.render().as_bytes())?;
        Ok(())
    }

    fn keep_meeting(&self, mut input: CreateMeetingInput, spoken: Spoken) -> Result<MeetingRecord> {
        input.date = input.date.filter(|d| !d.trim().is_empty()).or_else(|| Some(self.today().to_string()));
        let recording = input.recording.take().filter(|r| !r.trim().is_empty());
        let mut meeting = meetings::new_meeting(input, &now())?;
        let _lock = self.lock()?;
        // A recording that is still there after its note was written makes no second one.
        if let Some(recording) = recording {
            if let Some(made) = self.meeting_of_recording(&recording) {
                // A crash can have come between the note and the file beside it.
                if self.spoken(&made.id).is_none() && Spoken::timed(&made.transcript) {
                    self.put_spoken(&made, spoken)?;
                }
                return Ok(made);
            }
            meeting.extra.insert("recording".into(), recording.into());
        }
        meeting.path = self.free_path("Meetings", &format!("{} {}", meeting.date, meeting.title), "Meeting");
        let saved = self.put_meeting(&meeting)?;
        // Without a single time there is nothing to keep beside the note.
        if Spoken::timed(&saved.transcript) {
            self.put_spoken(&saved, spoken)?;
        }
        Ok(saved)
    }

    pub fn update_meeting(&self, id: &str, edit: MeetingEdit) -> Result<MeetingRecord> {
        let _lock = self.lock()?;
        let mut meeting = self.meeting(id)?;
        same_version(edit.version.as_deref(), &meeting.version, "meeting")?;
        let before = meeting.clone();
        meeting.apply(edit)?;
        meeting.updated = now();
        let saved = self.put_meeting(&meeting)?;
        if saved.transcript != before.transcript
            && let Some(spoken) = self.spoken(&saved.id)
        {
            self.put_spoken(&saved, spoken)?;
        }
        self.follow_confirmed(&before, &saved);
        self.follow_edited(&before, &saved);
        if saved.title != before.title {
            self.follow_rename(&before, &saved.title);
        }
        Ok(saved)
    }

    /// The minutes that wait for the person, if a model wrote some.
    pub fn minutes_draft(&self, id: &str) -> Option<Draft> {
        self.spoken(id)?.meta.draft
    }

    /// Keeps them beside the note, or takes them away.
    pub fn set_minutes_draft(&self, id: &str, draft: Option<Draft>) -> Result<()> {
        let _lock = self.lock()?;
        let meeting = self.meeting(id)?;
        let mut spoken = match self.spoken(id) {
            Some(spoken) => spoken,
            // A note that was typed has no file beside it yet.
            None if draft.is_some() => Spoken::of(&meeting.transcript),
            None => return Ok(()),
        };
        spoken.meta.draft = draft;
        let Some(rel) = transcript::file_of(&meeting.id) else { return Ok(()) };
        atomic_write(&self.inside(&rel)?, spoken.render().as_bytes())?;
        Ok(())
    }

    /// Puts what the person accepted on the note, and makes tasks of its actions when asked.
    pub fn accept_minutes(&self, id: &str, reviewed: &Reviewed) -> Result<(MeetingRecord, usize)> {
        let draft = self.minutes_draft(id).ok_or_else(|| missing("draft"))?;
        let saved = {
            let _lock = self.lock()?;
            let mut meeting = self.meeting(id)?;
            same_version(reviewed.version.as_deref(), &meeting.version, "meeting")?;
            let before = meeting.clone();
            let reworded = meeting.accept(reviewed, &draft.model, &draft.template);
            meeting.updated = now();
            let saved = self.put_meeting(&meeting)?;
            // Before new tasks are made, so that an action that has one is not given a second.
            self.follow_accepted(&before, &reworded);
            saved
        };
        self.set_minutes_draft(id, None)?;
        let made = if reviewed.to_tasks && !reviewed.actions.is_empty() { self.tasks_from_actions(id)?.len() } else { 0 };
        Ok((saved, made))
    }

    /// The template the last meeting of this series was written up as.
    pub fn series_template(&self, meeting: &MeetingRecord) -> Option<String> {
        let series = crate::meetings::minutes::series(&meeting.title);
        if series.is_empty() {
            return None;
        }
        let mut before: Vec<MeetingRecord> = self.load_meetings();
        before.retain(|m| m.id != meeting.id && m.template.is_some() && crate::meetings::minutes::series(&m.title) == series);
        before.into_iter().max_by(|a, b| (&a.date, &a.created).cmp(&(&b.date, &b.created)))?.template
    }

    /// Records which department a note was sent to. The note itself did not change.
    pub fn mark_note_pushed(&self, id: &str, target: &str) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        note.pushed_to = Some(target.to_string());
        self.put_note(&note)
    }

    /// Records which department brain a meeting was sent to.
    pub fn mark_meeting_pushed(&self, id: &str, target: &str) -> Result<MeetingRecord> {
        let _lock = self.lock()?;
        let mut meeting = self.meeting(id)?;
        meeting.pushed_to = Some(target.to_string());
        self.put_meeting(&meeting)
    }

    // ---- Views and skills ----

    pub fn save_view(&self, title: &str, prompt: &str, lens: &str) -> Result<SavedView> {
        self.keep_view(title, prompt, lens, Default::default())
    }

    /// The same question may be kept separately for different sets of notes.
    pub fn keep_view(&self, title: &str, prompt: &str, lens: &str, filters: crate::genui::RecallFilters) -> Result<SavedView> {
        let title = title.trim();
        if title.is_empty() {
            return invalid("Give the view a title.");
        }
        let _lock = self.lock()?;
        let base = Some(crate::slugify(title)).filter(|s| !s.is_empty()).unwrap_or_else(|| "view".into());
        let free = |slug: &String| !self.root.join(format!("Views/{slug}.yaml")).exists();
        let same = self.load_saved_views().into_iter().find(|v| v.prompt == prompt.trim() && v.filters == filters && (v.lens == "brief") == (lens == "brief"));
        let next = || std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(free).expect("an endless range");
        let slug = same.as_ref().map_or_else(next, |v| v.slug.clone());
        let view = SavedView {
            id: same.map_or_else(|| new_id("view"), |v| v.id),
            filters,
            slug: slug.clone(),
            title: title.to_string(),
            prompt: prompt.trim().to_string(),
            lens: lens.to_string(),
            created: now(),
        };
        atomic_write(&self.root.join(format!("Views/{slug}.yaml")), serde_yaml_ng::to_string(&view)?.as_bytes())?;
        self.bump_cache_epoch();
        Ok(view)
    }

    /// Stores a skill pulled from a department under `Skills/ent-<slug>/SKILL.md`.
    #[allow(clippy::too_many_arguments)]
    pub fn save_enterprise_skill(&self, id: &str, slug: &str, name: &str, description: &str, department: &str, version: &str, body: &str) -> Result<SkillItem> {
        let slug = crate::slugify(&format!("ent-{slug}"));
        let rel = format!("Skills/{slug}/SKILL.md");
        let text = |s: &str| serde_json::Value::from(s.replace(['\r', '\n'], " ")).to_string();
        let fields = [("id", id), ("slug", &slug), ("name", name), ("description", description), ("department", department), ("version", version)];
        let fields: String = fields.iter().map(|(key, value)| format!("{key}: {}\n", text(value))).collect();
        self.put_file(&rel, &format!("---\n{fields}status: \"enterprise-synced\"\n---\n\n{}\n", body.trim()))?;
        self.load_skills().into_iter().find(|s| s.path == rel).ok_or_else(|| missing("skill"))
    }
}

/// True when a file is there or iCloud keeps one of that name.
pub(crate) fn taken(path: &Path) -> bool {
    path.exists() || away(path)
}

/// A due date, or the date part of a time.
pub(crate) fn due_date(due: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(due.get(..10)?, "%Y-%m-%d").ok()
}

/// The titles of locked notes, looked for as whole words. A note locked by an earlier version
/// still has its title to read. Of the others there are only marks, see [`crate::lock`].
struct Titles {
    /// As typed, and in the one spelling of [`crate::fold`].
    readable: [Option<aho_corasick::AhoCorasick>; 2],
    /// Those of notes that agents may not read.
    closed: [Option<aho_corasick::AhoCorasick>; 2],
    /// `(salt, length in characters, digest)`.
    marks: Vec<(String, usize, String)>,
}

impl Titles {
    fn of<'a>(notes: impl Iterator<Item = &'a Arc<NoteItem>>, here: &BTreeMap<String, Known>, closed: impl Iterator<Item = &'a Arc<NoteItem>>) -> Option<Self> {
        fn names(note: &NoteItem) -> impl Iterator<Item = &str> {
            std::iter::once(&note.title).chain(&note.aliases).map(|t| t.trim()).filter(|t| !t.is_empty())
        }
        let (mut titles, mut marks) = (Vec::new(), Vec::new());
        for note in notes {
            if note.sealed_meta.is_none() {
                titles.extend(names(note));
            }
            // A note of the first form carries its marks. Since then they stay on the computer
            // that locked it.
            let local = here.get(lock_id(note)).into_iter().flat_map(|known| &known.titles);
            marks.extend(note.title_marks.iter().chain(local).filter_map(|mark| {
                let mut parts = mark.splitn(3, ':');
                Some((parts.next()?.to_string(), parts.next()?.parse().ok().filter(|n| *n > 0)?, parts.next()?.to_string()))
            }));
        }
        let build = |titles: Vec<String>| {
            (!titles.is_empty())
                .then(|| aho_corasick::AhoCorasick::builder().ascii_case_insensitive(true).match_kind(aho_corasick::MatchKind::LeftmostLongest).build(titles).ok())
                .flatten()
        };
        let search = |titles: Vec<&str>| {
            let folded = titles.iter().map(|title| crate::fold::fold(title).0.trim().to_string()).filter(|title| !title.is_empty());
            let folded = folded.collect();
            [build(titles.into_iter().map(String::from).collect()), build(folded)]
        };
        let (readable, closed) = (search(titles), search(closed.flat_map(|note| names(note)).collect::<Vec<_>>()));
        let any = readable.iter().chain(&closed).any(Option::is_some);
        (any || !marks.is_empty()).then_some(Self { readable, closed, marks })
    }

    /// Where the titles are in a text, and what to say there: looked for as it is typed, and in the
    /// one spelling, which finds capitals, accents and what stands between the words.
    fn found(&self, text: &str) -> Vec<(usize, usize, &'static str)> {
        let mut found = self.within(text, &text.to_ascii_lowercase(), 0);
        let (folded, from) = crate::fold::fold(text);
        found.extend(self.within(&folded, &folded, 1).into_iter().map(|(start, end, word)| (from[start].0, from[end - 1].1, word)));
        found.sort_by_key(|&(start, end, _)| (start, std::cmp::Reverse(end)));
        found
    }

    /// `lower` is what marks are compared with, `spelling` which of the two searches is used.
    fn within(&self, text: &str, lower: &str, spelling: usize) -> Vec<(usize, usize, &'static str)> {
        let whole = |start: usize, end: usize| !text[..start].ends_with(char::is_alphanumeric) && !text[end..].starts_with(char::is_alphanumeric);
        let by_name = [(&self.readable[spelling], "a locked note"), (&self.closed[spelling], "a closed note")].into_iter();
        let by_name = by_name.flat_map(|(search, word)| search.iter().flat_map(|a| a.find_iter(text)).map(move |m| (m.start(), m.end(), word)));
        let mut found: Vec<(usize, usize, &'static str)> = by_name.filter(|&(s, e, _)| whole(s, e)).collect();
        if !self.marks.is_empty() {
            for (start, _) in text.char_indices().filter(|&(at, _)| !text[..at].ends_with(char::is_alphanumeric)) {
                for (salt, length, digest) in &self.marks {
                    let mut ends = lower[start..].char_indices().map(|(at, c)| start + at + c.len_utf8());
                    if let Some(end) = ends.nth(length - 1)
                        && whole(start, end)
                        && crate::lock::digest(salt, &lower[start..end]) == *digest
                    {
                        found.push((start, end, "a locked note"));
                    }
                }
            }
        }
        found
    }

    fn hidden(&self, text: &str) -> Option<String> {
        let (mut out, mut from) = (String::new(), 0);
        for (start, end, word) in self.found(text) {
            if start < from {
                // Of two that lie over each other nothing of the second is left readable.
                from = from.max(end);
                continue;
            }
            out += &text[from..start];
            out += word;
            from = end;
        }
        (from > 0).then(|| out + &text[from..])
    }

    fn hide(&self, text: &mut String) {
        if let Some(hidden) = self.hidden(text) {
            *text = hidden;
        }
    }

    fn are_in(&self, task: &TaskItem) -> bool {
        let texts = [&task.title, &task.body, &task.path].into_iter().chain(&task.source);
        texts.into_iter().any(|text| self.hidden(text).is_some())
    }

    /// In every task: one that a program wrote is not always marked, such as one an agent made
    /// with an earlier version.
    fn hide_in(&self, task: &mut TaskItem) {
        let texts = [&mut task.title, &mut task.body, &mut task.path].into_iter().chain(&mut task.source);
        texts.for_each(|text| self.hide(text));
    }
}

impl Files {
    /// A file copied in the Finder keeps its id. The copy, whose name is longer, gets its own.
    fn settle_ids(&mut self) {
        let mut first: HashMap<(u8, &str), &str> = HashMap::with_capacity(self.items.len());
        let mut copies: Vec<String> = Vec::new();
        for (rel, (_, item)) in &self.items {
            let key = match item {
                Item::Note(n) => (0, n.id.as_str()),
                Item::Task(t) => (1, t.id.as_str()),
                Item::Meeting(m) => (2, m.id.as_str()),
                _ => continue,
            };
            let kept = first.entry(key).or_insert(rel);
            if *kept != rel {
                // The paths come in order, so of two that are as long the first stays.
                let name = |rel: &str| rel.len() - rel.rfind('/').map_or(0, |at| at + 1);
                let copy = if name(rel) < name(kept) { std::mem::replace(kept, rel) } else { rel };
                copies.push(copy.into());
            }
        }
        for rel in copies {
            let own = |id: &str| format!("{id}-{}", &version_of(rel.as_bytes())[..6]);
            match self.items.get_mut(&rel).map(|f| &mut f.1) {
                Some(Item::Note(n)) => Arc::make_mut(n).id = own(&n.id),
                Some(Item::Task(t)) => Arc::make_mut(t).id = own(&t.id),
                Some(Item::Meeting(m)) => Arc::make_mut(m).id = own(&m.id),
                _ => {}
            }
        }
    }

    pub(crate) fn notes(&self) -> Vec<NoteItem> {
        let mut out: Vec<NoteItem> = all!(self, Note).map(|n| (**n).clone()).collect();
        out.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.updated.cmp(&a.updated)).then(a.title.cmp(&b.title)));
        out
    }

    pub(crate) fn tasks(&self) -> Vec<TaskItem> {
        let mut out: Vec<TaskItem> = all!(self, Task).map(|t| (**t).clone()).collect();
        out.sort_by(|a, b| b.updated.cmp(&a.updated).then(a.title.cmp(&b.title)));
        out
    }

    pub(crate) fn meetings(&self) -> Vec<MeetingRecord> {
        let mut out: Vec<MeetingRecord> = all!(self, Meeting).map(|m| (**m).clone()).collect();
        out.sort_by(|a, b| b.date.cmp(&a.date).then(b.created.cmp(&a.created)));
        // Every reader sees the same series: the overview, the list, the page and the search.
        meetings::series::mark(&mut out);
        out
    }

    pub(crate) fn skills(&self) -> Vec<SkillItem> {
        let mut out: Vec<SkillItem> = all!(self, Skill).map(|s| (**s).clone()).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub(crate) fn orbs(&self) -> (Vec<OrbItem>, Vec<OrbRunItem>) {
        let text = |folder: &str, name: &str| match self.items.get(&format!("Orbs/{folder}/{name}.md")) {
            Some((_, Item::Text(text))) => text.to_string(),
            _ => String::new(),
        };
        let mut orbs: Vec<OrbItem> = all!(self, Orb)
            .map(|orb| {
                let mut orb = (**orb).clone();
                orb.memory_md = text(&orb.folder, "Memory");
                orb.heartbeat_md = text(&orb.folder, "Heartbeat");
                orb
            })
            .collect();
        let mut runs: Vec<OrbRunItem> = all!(self, Run)
            .filter_map(|run| {
                let mut run = (**run).clone();
                let orb = orbs.iter().find(|o| run.path.strip_prefix("Orbs/").and_then(|p| p.strip_prefix(&o.folder)).is_some_and(|p| p.starts_with('/')))?;
                run.orb_name = orb.name.clone();
                if run.orb_id.is_empty() {
                    run.orb_id = orb.id.clone();
                }
                Some(run)
            })
            .collect();
        orbs.sort_by(|a, b| a.name.cmp(&b.name));
        runs.sort_by(|a, b| b.created.cmp(&a.created));
        (orbs, runs)
    }

    fn docs(&self) -> Vec<Doc> {
        self.items.values().filter_map(|(_, item)| doc_of(item)).collect()
    }
}

/// What search may know about a file. Nothing at all for a locked note.
fn doc_of(item: &Item) -> Option<Doc> {
    Some(match item {
        Item::Note(n) if !n.recallable() => return None,
        Item::Note(n) => Doc {
            kind: "note",
            id: n.id.clone(),
            path: n.path.clone(),
            title: n.title.clone(),
            tags: n.tags.iter().chain(&n.aliases).cloned().collect(),
            body: n.body.clone(),
            version: n.version.clone(),
        },
        Item::Task(t) => Doc {
            kind: "task",
            id: t.id.clone(),
            path: t.path.clone(),
            title: t.title.clone(),
            tags: t.tags.iter().chain(&t.assignee).cloned().collect(),
            body: t.body.clone(),
            version: t.version.clone(),
        },
        Item::Meeting(m) => Doc {
            kind: "meeting",
            id: m.id.clone(),
            path: m.path.clone(),
            title: m.title.clone(),
            tags: m.attendees.clone(),
            body: m.search_text(),
            version: m.version.clone(),
        },
        Item::Skill(s) => Doc {
            kind: "skill",
            id: s.id.clone(),
            path: s.path.clone(),
            title: s.name.clone(),
            tags: vec![s.slug.clone()],
            body: format!("{}\n{}", s.description, s.body),
            version: s.version_of.clone(),
        },
        Item::Orb(o) => Doc {
            kind: "orb",
            id: o.id.clone(),
            path: o.path.clone(),
            title: o.name.clone(),
            tags: Vec::new(),
            body: o.instructions.clone(),
            version: o.version.clone(),
        },
        Item::Canvas(c) => Doc { kind: "canvas", id: c.id.clone(), path: c.path.clone(), title: c.title.clone(), tags: Vec::new(), body: c.text.clone(), version: c.version.clone() },
        Item::Run(_) | Item::Text(_) | Item::Mercurys => return None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const DAY: &str = "2026-01-05T09:00:00Z";

    pub(crate) fn note(id: &str, title: &str, body: &str) -> NoteItem {
        let raw = format!("---\nid: {id:?}\ntitle: {title:?}\n---\n\n{body}");
        parse_note(&format!("Notes/{title}.md"), title, &raw, || (DAY.into(), DAY.into()))
    }

    pub(crate) fn task(id: &str, status: &str, due: Option<&str>) -> TaskItem {
        let due = due.map(|d| format!("due: \"{d}\"\n")).unwrap_or_default();
        let raw = format!("---\nid: {id:?}\ntitle: \"Task {id}\"\nstatus: {status}\n{due}---\n");
        parse_task(&format!("Tasks/{id}.md"), id, &raw, || (DAY.into(), DAY.into()))
    }

    pub(crate) fn meeting(id: &str, title: &str, transcript: &str) -> MeetingRecord {
        meetings::parse_meeting(&format!("Meetings/{id}.md"), &format!("---\nid: {id:?}\ntitle: {title:?}\n---\n{transcript}"), DAY, DAY)
    }

    fn open(dir: &tempfile::TempDir) -> WorkspaceVault {
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        vault.delete_note("note_welcome").unwrap();
        vault.empty_trash().unwrap();
        vault
    }

    #[test]
    fn a_text_changed_elsewhere_is_not_overwritten_by_an_older_copy_in_memory() {
        let (_dir, vault) = vault();
        let mut old = write(&vault, "Plan", "old text");
        let changed = text(&vault, &old.path).replace("old text", "newer text");
        fs::write(vault.root().join(&old.path), &changed).unwrap();
        // Anything may read the vault in between, a search or another window.
        vault.load_notes();
        old.pinned = true;
        assert!(vault.put_note(&old).is_err());
        assert_eq!(text(&vault, &old.path), changed);
    }

    #[test]
    fn a_lock_cut_short_by_a_crash_is_finished_without_losing_the_only_copy() {
        let dir = tempfile::tempdir().unwrap();
        let vault = open(&dir);
        let note = vault.save_note(NoteEdit { title: Some("Plan".into()), ..Default::default() }).unwrap();
        let (_, file) = vault.add_note_attachment(&note.id, "map.txt", "text/plain", b"the hidden cove").unwrap();
        let locked = vault.lock_note(&note.id, "a long passphrase").unwrap();
        let plain = vault.root().join(&file.path);
        let sealed = vault.root().join(&locked.attachments[0].path);
        let left_behind = |age: std::time::Duration, ahead: std::time::Duration| {
            fs::write(&plain, b"the hidden cove").unwrap();
            let at = std::time::SystemTime::now() - age + ahead;
            fs::File::options().write(true).open(&plain).unwrap().set_modified(at).unwrap();
            WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        };
        let (hour, none) = (std::time::Duration::from_secs(3600), std::time::Duration::ZERO);
        left_behind(none, hour);
        assert!(plain.exists(), "a newer file is an unlock on its way");
        left_behind(hour, none);
        assert!(!plain.exists() && sealed.exists());
        fs::remove_file(&sealed).unwrap();
        left_behind(hour, none);
        assert!(plain.exists(), "the only copy stays");
    }

    fn vault() -> (tempfile::TempDir, WorkspaceVault) {
        let dir = tempfile::tempdir().unwrap();
        let vault = open(&dir);
        (dir, vault)
    }

    fn write(vault: &WorkspaceVault, title: &str, body: &str) -> NoteItem {
        vault.upsert_note(None, title, body, None, None, vec![]).unwrap()
    }

    fn text(vault: &WorkspaceVault, rel: &str) -> String {
        fs::read_to_string(vault.root().join(rel)).unwrap()
    }

    #[test]
    fn recall_exclusion_round_trips_and_never_edits_a_lock() {
        let (dir, vault) = vault();
        let note = write(&vault, "Plan", "quinceplum");
        vault.sync_index().unwrap();
        let hidden = vault.exclude_from_recall(&note.id, true, Some(&note.version)).unwrap();
        assert!(!hidden.recallable());
        assert!(text(&vault, &note.path).contains("exclude_from_recall: true"));
        assert!(vault.search("quinceplum", 10).is_empty());
        drop(vault);
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        assert!(vault.load_notes().iter().any(|n| n.id == note.id && !n.recallable()));
        assert!(vault.exclude_from_recall(&note.id, false, Some(&note.version)).is_err());
        assert!(vault.exclude_from_recall(&note.id, false, Some(&hidden.version)).unwrap().recallable());
        assert_eq!(vault.search("quinceplum", 10).len(), 1);
        vault.lock_note(&note.id, "long passphrase").unwrap();
        let before = text(&vault, &note.path);
        assert!(vault.exclude_from_recall(&note.id, true, None).is_err());
        assert_eq!(text(&vault, &note.path), before);
    }

    #[test]
    fn live_brief_reads_old_questions_and_keeps_only_the_query() {
        let (_dir, vault) = vault();
        let view = vault.save_view("Plan", "What changed?", "brief").unwrap();
        let path = format!("Views/{}.yaml", view.slug);
        let legacy = format!("{}thread: chat_1\n", text(&vault, &path));
        fs::write(vault.root().join(&path), legacy).unwrap();
        let old = vault.load_saved_views().into_iter().find(|v| v.id == view.id).unwrap();
        assert_eq!(old.prompt, view.prompt);
        assert_eq!(vault.save_view(&old.title, &old.prompt, "brief").unwrap().id, old.id);
        let saved = text(&vault, &path);
        assert!(!saved.contains("thread:") && !saved.contains("answer:"));
        let filters = crate::genui::RecallFilters { tag: "review".into(), ..Default::default() };
        let other = vault.keep_view(&old.title, &old.prompt, "brief", filters.clone()).unwrap();
        assert_ne!(old.id, other.id);
        assert!(vault.load_saved_views().iter().any(|v| v.id == other.id && v.filters == filters));
    }

    #[test]
    fn two_notes_with_one_title_are_two_files() {
        let (_dir, vault) = vault();
        let (a, b) = (write(&vault, "Plan", "first"), write(&vault, "Plan", "second"));
        assert_eq!((a.path.as_str(), b.path.as_str()), ("Notes/Plan.md", "Notes/Plan 2.md"));
        assert_eq!(vault.note(&a.id).unwrap().body.trim(), "first");
        let task = |title: &str| vault.save_task(TaskEdit { title: Some(title.into()), ..Default::default() }).unwrap();
        assert_ne!(task("Call").path, task("Call").path);
        let input = || CreateMeetingInput { title: "Sync".into(), transcript: "hello".into(), attendees: vec![], department: None, duration_minutes: None, date: Some("2026-01-05".into()), recording: None };
        assert_ne!(vault.create_meeting(input()).unwrap().path, vault.create_meeting(input()).unwrap().path);
        assert_eq!(vault.load_meetings().len(), 2);
    }

    #[test]
    fn saving_twice_changes_nothing_but_the_time() {
        let (_dir, vault) = vault();
        fs::write(vault.root().join("Notes/Mine.md"), "---\ntitle: Mine\ncssclass: wide\nrating: 4\ntype: person\ntags: [a]\n---\nHello #inline\n").unwrap();
        let id = vault.load_notes()[0].id.clone();
        let strip = |raw: String| raw.lines().filter(|l| !l.starts_with("updated")).collect::<Vec<_>>().join("\n");
        vault.pin_note(&id, true).unwrap();
        let once = strip(text(&vault, "Notes/Mine.md"));
        vault.pin_note(&id, true).unwrap();
        assert_eq!(strip(text(&vault, "Notes/Mine.md")), once);
        assert!(once.contains("cssclass: wide") && once.contains("rating: 4") && once.contains("type: person"), "{once}");
        assert!(!once.contains("inline\"") && once.ends_with("Hello #inline"), "a hashtag stays in the text only");
        assert_eq!(vault.note(&id).unwrap().tags, ["a", "inline"]);
    }

    #[test]
    fn missing_dates_come_from_the_file() {
        let (_dir, vault) = vault();
        let path = vault.root().join("Notes/Old.md");
        fs::write(&path, "Old").unwrap();
        let then = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        fs::File::options().write(true).open(&path).unwrap().set_modified(then).unwrap();
        assert!(vault.load_notes()[0].updated.starts_with("2020-09-13T"));
    }

    #[test]
    fn a_second_window_cannot_overwrite_a_newer_edit() {
        let (_dir, vault) = vault();
        let first = write(&vault, "Plan", "one");
        let edit = |body: &str, version: &str| vault.save_note(NoteEdit { id: Some(first.id.clone()), body: Some(body.into()), version: Some(version.into()), ..Default::default() });
        let second = edit("two", &first.version).unwrap();
        assert_ne!(first.version, second.version);
        assert!(matches!(edit("three", &first.version), Err(FormatError::Conflict(_))));
        assert_eq!(vault.note(&first.id).unwrap().body.trim(), "two");
        // A change made by another program counts too.
        let path = vault.root().join(&second.path);
        fs::write(&path, text(&vault, &second.path).replace("two", "outside")).unwrap();
        assert!(matches!(edit("four", &second.version), Err(FormatError::Conflict(_))));
        assert!(edit("four", "").is_ok());

        let task = vault.save_task(TaskEdit { title: Some("T".into()), ..Default::default() }).unwrap();
        let done = |version: &str| vault.save_task(TaskEdit { id: Some(task.id.clone()), status: Some("done".into()), version: Some(version.into()), ..Default::default() });
        done(&task.version).unwrap();
        assert!(matches!(done(&task.version), Err(FormatError::Conflict(_))));
        assert!(matches!(vault.save_task(TaskEdit { id: Some("gone".into()), ..Default::default() }), Err(FormatError::NotFound(_))));
    }

    #[test]
    fn edits_from_many_threads_are_all_kept() {
        let (_dir, vault) = vault();
        let note = write(&vault, "List", &"- [ ] x\n".repeat(8));
        std::thread::scope(|scope| {
            for place in 0..8 {
                let (vault, id) = (vault.clone(), note.id.clone());
                scope.spawn(move || vault.toggle_note_checkbox(&id, place).unwrap());
            }
        });
        assert_eq!(vault.note(&note.id).unwrap().body.matches("- [x] x").count(), 8);
        assert!(matches!(vault.toggle_note_checkbox(&note.id, 8), Err(FormatError::Conflict(_))));
    }

    #[test]
    fn a_locked_note_is_nowhere_but_in_its_cipher_text() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Salary letter", "The figure is quinceplum #hushtag");
        let (note, file) = vault.add_note_attachment(&note.id, "table.txt", "text/plain", b"attached quinceplum").unwrap();
        vault.sync_index().unwrap();
        assert_eq!(vault.search("quinceplum", 5).len(), 1);
        let locked = vault.lock_note(&note.id, "long passphrase").unwrap();
        assert!(locked.locked && locked.raw_markdown.is_empty() && locked.tags.is_empty());

        assert!(vault.search("quinceplum", 5).is_empty() && vault.search("salary", 5).is_empty() && vault.search("hushtag", 5).is_empty());
        vault.sync_index().unwrap();
        assert!(vault.search("salary letter", 5).is_empty(), "a full sync does not bring it back");
        for folder in [vault.root(), vault.state_dir()] {
            let mut open = vec![folder.to_path_buf()];
            while let Some(path) = open.pop() {
                if path.is_dir() {
                    open.extend(fs::read_dir(path).unwrap().flatten().map(|e| e.path()));
                } else {
                    let content = String::from_utf8_lossy(&fs::read(&path).unwrap()).to_lowercase();
                    assert!(!content.contains("quinceplum") && !content.contains("hushtag"), "{}", path.display());
                }
            }
        }
        assert!(serde_json::to_string(&locked).unwrap().find("rain-lock").is_none(), "the cipher text is not sent out either");
        let outside = vault.for_assistants();
        assert!(outside.load_notes().iter().all(|n| !n.locked) && outside.note(&note.id).is_err());
        assert!(!serde_json::to_string(&outside.overview(true)).unwrap().contains("Salary letter"));
        assert!(!serde_json::to_string(&outside.hindsight_graph()).unwrap().contains("Salary letter"));

        assert!(vault.read_attachment(&note.id, &file.id, None).is_err());
        assert!(vault.read_attachment(&note.id, &file.id, Some("wrong")).is_err());
        assert_eq!(vault.read_attachment(&note.id, &file.id, Some("long passphrase")).unwrap().1, b"attached quinceplum");
        assert!(vault.unlock_note(&note.id, "wrong", false).is_err());
        assert!(vault.unlock_note(&note.id, "long passphrase", false).unwrap().body.contains("quinceplum"));
        assert!(vault.note(&note.id).unwrap().locked, "reading it does not unlock the file");
        vault.unlock_note(&note.id, "long passphrase", true).unwrap();
        assert_eq!(vault.read_attachment(&note.id, &file.id, None).unwrap().1, b"attached quinceplum");
        assert_eq!(vault.search("quinceplum", 5).len(), 1);
    }

    #[test]
    fn deleted_items_can_be_restored_or_removed_for_good() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Plan", "body words");
        let (note, file) = vault.add_note_attachment(&note.id, "a b.txt", "text/plain", b"file").unwrap();
        assert!(vault.delete_note(&note.id).unwrap());
        assert!(!vault.delete_note(&note.id).unwrap());
        assert!(vault.load_notes().is_empty() && !vault.root().join(&file.path).exists());
        assert!(vault.search("words", 5).is_empty());

        // The name was taken in the meantime.
        write(&vault, "Plan", "other");
        let item = vault.list_trash().remove(0);
        assert_eq!((item.kind.as_str(), item.title.as_str(), item.deleted_by.as_str()), ("note", "Plan", "you"));
        assert_eq!(vault.restore(&item.id).unwrap().path, "Notes/Plan 2.md");
        assert_eq!(vault.read_attachment(&note.id, &file.id, None).unwrap().1, b"file");
        assert_eq!(vault.search("words", 5).len(), 1);
        assert!(vault.list_trash().is_empty() && matches!(vault.restore(&item.id), Err(FormatError::NotFound(_))));

        let left = vault.delete_attachment(&note.id, &file.id).unwrap();
        assert!(left.attachments.is_empty());
        let item = vault.list_trash().remove(0);
        vault.restore(&item.id).unwrap();
        assert_eq!(vault.note(&note.id).unwrap().attachments.len(), 1);

        // A file that is only in the cloud cannot be moved, and must not look deleted.
        let (here, marker) = (vault.root().join("Notes/Plan 2.md"), vault.root().join("Notes/.Plan 2.md.icloud"));
        fs::rename(&here, &marker).unwrap();
        assert!(matches!(vault.delete_note(&note.id), Err(FormatError::Unavailable(_))));
        assert!(vault.list_trash().is_empty());
        fs::rename(&marker, &here).unwrap();

        let task = vault.save_task(TaskEdit { title: Some("Call".into()), ..Default::default() }).unwrap();
        vault.delete_task(&task.id).unwrap();
        vault.delete_note(&note.id).unwrap();
        assert_eq!(vault.empty_trash().unwrap(), 2);
        assert!(vault.load_tasks().is_empty() && vault.list_trash().is_empty());
    }

    #[test]
    fn folders_can_be_made_renamed_and_deleted() {
        let (_dir, vault) = vault();
        assert_eq!(vault.create_folder("Work/Bids").unwrap(), ["Notes", "Work/Bids"]);
        let note = write(&vault, "Plan", "x");
        let secret = write(&vault, "Secret", "y");
        vault.move_note_folder(&note.id, "Work/Bids").unwrap();
        vault.move_note_folder(&secret.id, "Work").unwrap();
        vault.lock_note(&secret.id, "a long passphrase").unwrap();
        assert_eq!(vault.rename_folder("Work", "Office").unwrap(), ["Notes", "Office", "Office/Bids"]);
        assert_eq!(vault.note(&note.id).unwrap().folder, "Office/Bids");
        assert!(matches!(vault.rename_folder("Office", "notes"), Err(FormatError::Conflict(_))));
        assert!(matches!(vault.rename_folder("Nowhere", "x"), Err(FormatError::NotFound(_))));
        assert!(vault.delete_folder("Notes").is_err() && vault.create_folder("../up").is_err());
        assert_eq!(vault.delete_folder("Office").unwrap(), ["Notes"]);
        assert_eq!((vault.note(&note.id).unwrap().folder.as_str(), vault.load_notes().len()), ("Notes", 2));
        assert!(vault.unlock_note(&secret.id, "a long passphrase", false).unwrap().body.contains('y'));
    }

    #[test]
    fn a_copy_is_independent() {
        let (_dir, vault) = vault();
        let note = vault.save_note(NoteEdit { title: Some("Plan".into()), body: Some("x".into()), source_app: Some("apple_notes".into()), source_ref: Some("1".into()), ..Default::default() }).unwrap();
        let (note, file) = vault.add_note_attachment(&note.id, "a.txt", "text/plain", b"file").unwrap();
        let copy = vault.duplicate_note(&note.id).unwrap();
        assert_eq!((copy.title.as_str(), copy.source_ref.as_deref()), ("Plan copy", None));
        assert_eq!(vault.duplicate_note(&note.id).unwrap().title, "Plan copy 2");
        vault.delete_note(&note.id).unwrap();
        assert_eq!(vault.read_attachment(&copy.id, &file.id, None).unwrap().1, b"file");
        // A file copied in the Finder has the same id inside.
        fs::copy(vault.root().join(&copy.path), vault.root().join("Notes/Zz.md")).unwrap();
        let ids: HashSet<String> = vault.load_notes().into_iter().map(|n| n.id).collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn links_survive_a_new_title() {
        let (_dir, vault) = vault();
        let target = write(&vault, "Harbour", "x");
        let source = write(&vault, "Log", "See [[Harbour|the port]]. Later harbour again.");
        let save = |id: &str, title: &str| vault.save_note(NoteEdit { id: Some(id.into()), title: Some(title.into()), ..Default::default() }).unwrap();
        assert!(save(&target.id, "Port plan").aliases.is_empty(), "the link itself is written anew");
        assert!(vault.note(&source.id).unwrap().body.contains("See [[Port plan|the port]]."));
        assert!(save(&source.id, "Diary").aliases.is_empty(), "nothing linked to the old title");
        assert_eq!(vault.note_mentions(&target.id).unwrap().backlinks[0].note_id, source.id);

        let other = write(&vault, "Other", "The port plan matters.");
        assert_eq!(vault.note_mentions(&target.id).unwrap().unlinked.len(), 1);
        assert_eq!(vault.link_mention(&other.id, &target.id).unwrap(), "port plan");
        assert!(vault.note(&other.id).unwrap().body.contains("[[Port plan]]"));
        assert!(matches!(vault.link_mention(&other.id, &target.id), Err(FormatError::Conflict(_))));
    }

    #[test]
    fn task_fields_can_be_cleared_and_are_checked() {
        let (_dir, vault) = vault();
        let task = vault.save_task(TaskEdit { title: Some("Call".into()), due: Some("2026-02-01".into()), tags: Some(vec!["a".into()]), ..Default::default() }).unwrap();
        let edit = |change: TaskEdit| vault.save_task(TaskEdit { id: Some(task.id.clone()), ..change });
        assert_eq!(edit(TaskEdit { status: Some("done".into()), ..Default::default() }).unwrap().due.as_deref(), Some("2026-02-01"));
        assert_eq!(edit(TaskEdit { due: Some("".into()), ..Default::default() }).unwrap().due, None);
        assert!(edit(TaskEdit { due: Some("friday".into()), ..Default::default() }).is_err());
        assert!(edit(TaskEdit { status: Some("later".into()), ..Default::default() }).is_err());
        assert_eq!(edit(TaskEdit { title: Some("Ring".into()), ..Default::default() }).unwrap().body, "# Ring");
    }

    #[cfg(unix)]
    #[test]
    fn a_vault_reached_through_a_link_is_not_started_again_while_it_is_away() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("drive")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("drive"), dir.path().join("link")).unwrap();
        let root = dir.path().join("link/Vault");
        WorkspaceVault::open_or_init(&root, "x").unwrap();
        fs::rename(&root, dir.path().join("away")).unwrap();
        assert!(matches!(WorkspaceVault::open_or_init(&root, "x"), Err(FormatError::Unavailable(_))));
        assert!(!root.exists());
    }

    #[test]
    fn files_that_cannot_be_read_are_reported_and_never_lost() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Plan", "walnutword");
        vault.sync_index().unwrap();
        // The cloud service took the content away and left its marker.
        let (path, stub) = (vault.root().join(&note.path), vault.root().join("Notes/.Plan.md.icloud"));
        fs::rename(&path, &stub).unwrap();
        fs::write(vault.root().join("Notes/Broken.md"), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(vault.load_notes().len(), 1, "the last known text is still there");
        let problems = vault.problems();
        assert_eq!(problems.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), ["Notes/Plan.md", "Notes/Broken.md"]);
        assert_eq!(vault.sync_index().unwrap().removed, 0);
        fs::rename(&stub, &path).unwrap();
        fs::remove_file(vault.root().join("Notes/Broken.md")).unwrap();
        assert!(vault.problems().is_empty());

        // The whole folder went away, as when a cloud account signs out.
        let away = vault.root().with_extension("away");
        fs::rename(vault.root(), &away).unwrap();
        assert_eq!(vault.sync_index().unwrap().removed, 0);
        assert!(matches!(WorkspaceVault::open_or_init(vault.root(), "x"), Err(FormatError::Unavailable(_))));
        fs::rename(&away, vault.root()).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(vault.sync_index().unwrap().removed, 1);
    }

    #[test]
    fn search_follows_changes_made_outside() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Plan", "walnutword");
        assert_eq!(vault.search("walnutword", 5).len(), 1);
        let path = vault.root().join(&note.path);
        fs::write(&path, text(&vault, &note.path).replace("walnutword", "cedarword")).unwrap();
        assert!(vault.search("walnutword", 5).is_empty(), "a hit is checked against its file");
        assert_eq!(vault.search("cedarword", 5).len(), 1);
        fs::remove_file(path).unwrap();
        assert!(vault.search("cedarword", 5).is_empty());
        assert!(!vault.root().join(".rain/index.db").exists() && !vault.state_dir().starts_with(vault.root()));
    }

    const UNREADABLE: [u8; 3] = [0xff, 0xfe, 0x00];

    #[test]
    fn a_newer_file_that_cannot_be_read_is_not_overwritten() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Plan", "one");
        let task = vault.save_task(TaskEdit { title: Some("Call".into()), ..Default::default() }).unwrap();
        let input = CreateMeetingInput { title: "Sync".into(), transcript: "hello".into(), attendees: vec![], department: None, duration_minutes: None, date: None, recording: None };
        let meeting = vault.create_meeting(input).unwrap();
        vault.put_file("Orbs/Watch/Memory.md", "# Watch memory").unwrap();
        for path in [&note.path, &task.path, &meeting.path, "Orbs/Watch/Memory.md"] {
            fs::write(vault.root().join(path), UNREADABLE).unwrap();
        }
        let away = |failed: bool, path: &str| {
            assert!(failed && fs::read(vault.root().join(path)).unwrap() == UNREADABLE, "{path}");
        };
        let edit = NoteEdit { id: Some(note.id.clone()), body: Some("two".into()), version: Some(note.version.clone()), ..Default::default() };
        away(matches!(vault.save_note(edit.clone()), Err(FormatError::Unavailable(_))), &note.path);
        away(matches!(vault.pin_note(&note.id, true), Err(FormatError::Unavailable(_))), &note.path);
        away(matches!(vault.lock_note(&note.id, "long passphrase"), Err(FormatError::Unavailable(_))), &note.path);
        let done = TaskEdit { id: Some(task.id.clone()), status: Some("done".into()), version: Some(task.version.clone()), ..Default::default() };
        away(matches!(vault.save_task(done), Err(FormatError::Unavailable(_))), &task.path);
        let shorter = MeetingEdit { summary: Some("x".into()), version: Some(meeting.version.clone()), ..Default::default() };
        away(matches!(vault.update_meeting(&meeting.id, shorter), Err(FormatError::Unavailable(_))), &meeting.path);
        away(matches!(vault.put_file("Orbs/Watch/Memory.md", "new"), Err(FormatError::Unavailable(_))), "Orbs/Watch/Memory.md");

        // iCloud keeps the newer text in the cloud and leaves only its marker here.
        fs::rename(vault.root().join(&note.path), vault.root().join("Notes/.Plan.md.icloud")).unwrap();
        assert!(matches!(vault.save_note(edit), Err(FormatError::Unavailable(_))));
        assert_eq!(write(&vault, "Plan", "another").path, "Notes/Plan 2.md", "the name is still taken");
    }

    #[test]
    fn settings_that_cannot_be_read_are_not_replaced() {
        let (_dir, vault) = vault();
        let path = vault.root().join(".rain/folders.json");
        vault.create_folder("Work").unwrap();
        for damaged in [&b"[\"Work\", \"Ho"[..], &UNREADABLE] {
            fs::write(&path, damaged).unwrap();
            assert!(vault.create_folder("Home").is_err() && vault.rename_folder("Work", "Office").is_err() && vault.delete_folder("Work").is_err());
            assert_eq!(fs::read(&path).unwrap(), damaged);
        }
        fs::remove_file(&path).unwrap();
        assert_eq!(vault.create_folder("Home").unwrap(), ["Home", "Notes"]);
    }

    #[test]
    fn a_file_that_cannot_be_read_stays_in_search_but_not_for_assistants() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Plan", "walnutword");
        assert_eq!(vault.search("walnutword", 5).len(), 1);
        fs::write(vault.root().join(&note.path), UNREADABLE).unwrap();
        assert_eq!(vault.search("walnutword", 5).len(), 1);
        assert!(vault.for_assistants().search("walnutword", 5).is_empty(), "it may be locked by now");
        assert_eq!(vault.search("walnutword", 5).len(), 1);
    }

    #[test]
    fn search_goes_by_words_as_soon_as_the_model_is_gone() {
        let (_dir, vault) = vault();
        vault.sync_index().unwrap();
        vault.shared.index.use_model(crate::embed::tests::tiny());
        write(&vault, "Gym", "gym");
        assert_eq!(vault.search_all("gym", 5).engine, "hybrid");
        vault.remove_search_model().unwrap();
        assert_eq!((vault.search_engine(), vault.search_all("gym", 5).engine.as_str()), ("keyword", "keyword"));
    }

    #[test]
    fn nothing_is_written_while_the_vault_is_away() {
        let dir = tempfile::tempdir().unwrap();
        let (here, away) = (dir.path().join("vault"), dir.path().join("away"));
        let vault = WorkspaceVault::open_or_init(&here, "Test").unwrap();
        let note = vault.save_note(NoteEdit { title: Some("Plan".into()), body: Some("one".into()), ..Default::default() }).unwrap();
        fs::rename(&here, &away).unwrap();
        for empty_folder in [false, true] {
            if empty_folder {
                fs::create_dir(&here).unwrap();
            }
            let saved = vault.save_note(NoteEdit { title: Some("New".into()), body: Some("two".into()), ..Default::default() });
            assert!(matches!(saved, Err(FormatError::Unavailable(_))), "{saved:?}");
            assert!(matches!(vault.create_folder("Work"), Err(FormatError::Unavailable(_))));
            assert!(matches!(vault.put_file("Skills/a.md", "a"), Err(FormatError::Unavailable(_))));
            assert!(!here.join("Notes").exists() && !here.join(".rain").exists());
        }
        fs::remove_dir(&here).unwrap();
        fs::rename(&away, &here).unwrap();
        assert_eq!(vault.note(&note.id).unwrap().body, "one\n");
    }

    #[test]
    fn assistants_do_not_get_the_old_text_of_a_file_that_cannot_be_read() {
        let (_dir, vault) = vault();
        let (plan, trip) = (write(&vault, "Plan", "walnutword"), write(&vault, "Trip", "x"));
        let outside = vault.for_assistants();
        assert_eq!(outside.load_notes().len(), 2);
        fs::write(vault.root().join(&plan.path), UNREADABLE).unwrap();
        assert_eq!(vault.note(&plan.id).unwrap().body.trim(), "walnutword");
        assert!(outside.note(&plan.id).is_err(), "it may be locked by now");
        assert_eq!(outside.load_notes().iter().map(|n| &n.id).collect::<Vec<_>>(), [&trip.id]);
        assert_eq!(vault.load_notes().len(), 2);
    }

    #[test]
    fn a_note_whose_attachment_is_gone_can_be_locked() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Salary letter", "quinceplum");
        let (_, gone) = vault.add_note_attachment(&note.id, "gone.txt", "text/plain", b"x").unwrap();
        let (_, kept) = vault.add_note_attachment(&note.id, "kept.txt", "text/plain", b"plumquince").unwrap();
        fs::remove_file(vault.root().join(&gone.path)).unwrap();
        assert!(vault.lock_note(&note.id, "long passphrase").is_err(), "a missing file is said, not skipped");
        vault.delete_attachment(&note.id, &gone.id).unwrap();
        let locked = vault.lock_note(&note.id, "long passphrase").unwrap();
        assert!(locked.locked && !text(&vault, &locked.path).contains("quinceplum") && !vault.root().join(&kept.path).exists());
        assert_eq!(vault.read_attachment(&note.id, &kept.id, Some("long passphrase")).unwrap().1, b"plumquince");
        assert_eq!(vault.unlock_note(&note.id, "long passphrase", true).unwrap().body.trim(), "quinceplum");
    }

    #[test]
    fn a_note_locked_elsewhere_is_not_found_by_a_fresh_start() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Salary letter", "quinceplum");
        assert_eq!(vault.search("quinceplum", 5).len(), 1);
        // Mercury starts again. Meanwhile the note was locked on another computer.
        vault.restart();
        *vault.shared.index.synced.lock().unwrap() = Some(std::time::Instant::now());
        fs::write(vault.root().join(&note.path), format!("---\nid: {:?}\ntitle: \"Salary letter\"\nlocked: true\nencrypted_blob: \"x\"\n---\n\n[Locked]\n", note.id)).unwrap();
        assert!(vault.for_assistants().search("quinceplum", 5).is_empty());
        assert!(vault.search("salary", 5).is_empty());
    }

    #[test]
    fn a_copy_made_outside_gets_the_new_id() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Plan", "mine");
        for copy in ["Notes/Plan 2.md", "Notes/Plan-DESKTOP.md", "Notes/Plan copy.md"] {
            fs::copy(vault.root().join(&note.path), vault.root().join(copy)).unwrap();
        }
        assert_eq!(vault.load_notes().len(), 4);
        assert_eq!(vault.note(&note.id).unwrap().path, "Notes/Plan.md");
        fs::write(vault.root().join("Notes/Plan 2.md"), text(&vault, "Notes/Plan 2.md").replace("mine", "copied")).unwrap();
        assert_eq!(vault.search("mine copied", 5).len(), 4);
        let edit = NoteEdit { id: Some(note.id.clone()), body: Some("edited".into()), version: Some(note.version.clone()), ..Default::default() };
        assert_eq!(vault.save_note(edit).unwrap().path, "Notes/Plan.md");
        assert!(text(&vault, "Notes/Plan 2.md").contains("copied"));
    }

    #[test]
    fn a_locked_note_without_its_cipher_text_is_left_alone() {
        let (_dir, vault) = vault();
        let raw = "---\nid: odd\nfolder: Work\nlocked: true\n---\nOnly here in plain text\n";
        fs::write(vault.root().join("Notes/Odd.md"), raw).unwrap();
        assert!(vault.pin_note("odd", true).is_err() && vault.move_note_folder("odd", "x").is_err() && vault.mark_note_pushed("odd", "x").is_err());
        assert!(vault.rename_folder("Work", "Office").is_err());
        assert_eq!(text(&vault, "Notes/Odd.md"), raw);
    }

    #[test]
    fn an_attachment_is_a_file_of_the_attachment_folder() {
        let (_dir, vault) = vault();
        let other = write(&vault, "Other", "keep me");
        let list = serde_json::json!([{ "id": "a", "name": "a", "path": other.path, "mime": "", "size_bytes": 1 }]).to_string();
        fs::write(vault.root().join("Notes/Odd.md"), format!("---\nid: odd\nattachments_json: {}\n---\nText\n", serde_json::Value::from(list))).unwrap();
        vault.lock_note("odd", "long passphrase").unwrap();
        vault.delete_note("odd").unwrap();
        assert_eq!(vault.note(&other.id).unwrap().body.trim(), "keep me");
    }

    #[test]
    fn locking_a_note_also_seals_its_files_in_the_trash() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Salary letter", "x");
        let (_, file) = vault.add_note_attachment(&note.id, "table.txt", "text/plain", b"quinceplum").unwrap();
        vault.delete_attachment(&note.id, &file.id).unwrap();
        vault.lock_note(&note.id, "long passphrase").unwrap();
        let item = vault.list_trash().remove(0);
        let kept = fs::read(vault.root().join(".rain/trash").join(&item.id).join("0")).unwrap();
        assert!(!String::from_utf8_lossy(&kept).contains("quinceplum"));
        vault.restore(&item.id).unwrap();
        assert_eq!(vault.read_attachment(&note.id, &file.id, Some("long passphrase")).unwrap().1, b"quinceplum");
    }

    #[test]
    fn trash_only_touches_its_own_folders() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Plan", "x");
        let folder = vault.root().join(".rain/trash/odd");
        fs::create_dir_all(&folder).unwrap();
        let item = serde_json::json!({ "id": "../../Notes", "kind": "note", "title": "Odd", "path": "Notes/Odd.md", "deletedAt": "", "deletedBy": "you", "files": [] });
        fs::write(folder.join("item.json"), item.to_string()).unwrap();
        assert!(vault.purge("../../Notes").is_err() && vault.restore("../../Notes").is_err());
        vault.empty_trash().unwrap();
        assert!(vault.note(&note.id).is_ok());
    }

    #[test]
    fn automations_do_not_tell_assistants_about_locked_notes() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Salary letter", "x");
        vault.put_file("Orbs/Watch/Watch.md", "---\nid: orb_w\nname: Watch\n---\nLook").unwrap();
        vault.put_file("Orbs/Watch/Memory.md", "# Watch memory\n\n- Changed: [[Salary letter]].\n").unwrap();
        vault.put_file("Orbs/Watch/Runs/2026-01-05/run_1.md", "---\nid: run_1\norb_id: orb_w\n---\n\nChanged: [[Salary letter]].\n").unwrap();
        let seen = |vault: &WorkspaceVault| serde_json::to_string(&vault.load_orbs()).unwrap().matches("Salary letter").count();
        assert_eq!(seen(&vault.for_assistants()), 2);
        vault.lock_note(&note.id, "long passphrase").unwrap();
        assert_eq!((seen(&vault), seen(&vault.for_assistants())), (2, 0));
    }

    #[test]
    fn tasks_do_not_name_locked_notes_to_assistants() {
        let (_dir, vault) = vault();
        let note = write(&vault, "Salary letter", "x");
        let task = TaskEdit {
            title: Some("Link \"plan\" in Salary letter to Plan".into()),
            body: Some("The title [[Plan]] is in the text of [[Salary letter]] without a link.".into()),
            source: Some("[[Salary letter]]".into()),
            orb: Some("orb_w".into()),
            ..Default::default()
        };
        let made = vault.save_task(task).unwrap();
        vault.save_task(TaskEdit { title: Some("My words about the salary letters".into()), ..Default::default() }).unwrap();
        vault.lock_note(&note.id, "long passphrase").unwrap();
        let outside = vault.for_assistants();
        let done = |vault: &WorkspaceVault| vault.save_task(TaskEdit { id: Some(made.id.clone()), status: Some("done".into()), ..Default::default() }).unwrap();
        let named = |vault: &WorkspaceVault| {
            let seen = serde_json::json!([done(vault), vault.load_tasks(), vault.task(&made.id).unwrap(), vault.search("link plan", 5), vault.generate_genui("link plan", "test", None), vault.overview(false)]);
            // The plural in the other task is not the title.
            seen.to_string().to_lowercase().replace("salary letters", "").matches("salary letter").count()
        };
        assert!(named(&vault) > 10);
        assert_eq!(named(&outside), 0);
        // So in every task: one that an agent made before it was marked looks like one typed here.
        for (source, tag) in [(Some("Ask"), None), (None, Some("mcp")), (None, None)] {
            let made = TaskEdit { title: Some("Answer the Salary letter".into()), source: source.map(Into::into), tags: tag.map(|t| vec![t.into()]), ..Default::default() };
            let id = vault.save_task(made).unwrap().id;
            assert_eq!(outside.task(&id).unwrap().title, "Answer the a locked note", "{source:?} {tag:?}");
            vault.delete_task(&id).unwrap();
        }
        assert!(vault.task(&made.id).unwrap().title.contains("Salary letter"), "the file keeps its words");
    }

    #[test]
    fn obsidian_frontmatter_properties_show_unlocked_and_hide_when_locked() {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        fs::write(
            dir.path().join("Notes/Client Brief.md"),
            "---\ntitle: Client Brief\nclient: Maison Horizon\nstatus: review\nreviewers:\n  - Alice\n  - Bob\n---\n\nBody text.\n",
        )
        .unwrap();
        let loaded = vault.load_notes();
        let brief = loaded.iter().find(|n| n.title == "Client Brief").expect("brief note");
        assert_eq!(brief.properties.get("client").map(String::as_str), Some("Maison Horizon"));
        assert_eq!(brief.properties.get("status").map(String::as_str), Some("review"));
        assert_eq!(brief.properties.get("reviewers").map(String::as_str), Some("Alice, Bob"));
        let locked = vault.lock_note(&brief.id, "strong-passphrase-2026").unwrap();
        assert!(locked.properties.is_empty(), "locked note must never expose frontmatter properties");
        let reloaded = vault.note(&locked.id).unwrap();
        assert!(reloaded.properties.is_empty(), "reloaded locked note must keep properties empty");
        let unlocked = vault.unlock_note(&locked.id, "strong-passphrase-2026", false).unwrap();
        assert_eq!(unlocked.properties.get("client").map(String::as_str), Some("Maison Horizon"));
    }

    #[test]
    fn stale_epoch_cache_store_never_evicts_newer_epoch_entry() {
        let (_dir, vault) = vault();
        write(&vault, "Plan", "initial");
        let stale_ov = vault.overview_arc(false);
        let stale_hg = vault.hindsight_graph_arc();
        let (stale_rg, hit_cold) = vault.retrieval_graph_arc();
        assert!(!hit_cold);
        let stale_key = vault.cache_key();

        // Advance epoch and cache fresh entries under the newer epoch.
        write(&vault, "Second", "newer");
        let fresh_ov = vault.overview_arc(false);
        let fresh_hg = vault.hindsight_graph_arc();
        let (fresh_rg, hit_after_write) = vault.retrieval_graph_arc();
        assert!(!hit_after_write);
        assert!(!Arc::ptr_eq(&stale_ov, &fresh_ov));
        assert!(!Arc::ptr_eq(&stale_hg, &fresh_hg));
        assert!(!Arc::ptr_eq(&stale_rg, &fresh_rg));

        // A late-arriving lookup or store from the older epoch must not evict the newer epoch entries.
        assert!(vault.cached_overview(&(stale_key, false)).is_none());
        assert!(vault.cached_hindsight(&stale_key).is_none());
        assert!(vault.cached_retrieval_graph(&stale_key).is_none());
        vault.store_overview((stale_key, false), Arc::clone(&stale_ov));
        vault.store_hindsight(stale_key, Arc::clone(&stale_hg));
        vault.store_retrieval_graph(stale_key, Arc::clone(&stale_rg));

        assert!(Arc::ptr_eq(&fresh_ov, &vault.overview_arc(false)));
        assert!(Arc::ptr_eq(&fresh_hg, &vault.hindsight_graph_arc()));
        let (again_rg, hit_warm) = vault.retrieval_graph_arc();
        assert!(hit_warm && Arc::ptr_eq(&fresh_rg, &again_rg));

        // A sidecar change without an epoch bump evicts prior sidecar entries on the next store.
        let mut sf = crate::load_smart_folders(vault.root()).remove(0);
        sf.id = "sf_sidecar_evict".into();
        crate::save_smart_folder(vault.root(), sf).unwrap();
        let updated_ov = vault.overview_arc(false);
        assert!(!Arc::ptr_eq(&fresh_ov, &updated_ov));
        assert_eq!(vault.shared.overview_cache.lock().unwrap().len(), 1);
    }
}

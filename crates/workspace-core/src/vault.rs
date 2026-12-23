//! One vault on disk. Files are parsed once and read again only when they change. Every
//! write holds a lock that other Mercury processes respect, checks the version the edit was
//! made from, and updates the search index before it returns.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::files::{Problem, ReadError, Reader, Stamp, away, list, settings};
use crate::format::*;
use crate::graph::MOST_MENTIONS;
use crate::links::{extract_inline_tags, extract_wikilinks, link_first_mention};
use crate::meetings::{self, CreateMeetingInput, MeetingEdit, MeetingRecord};
use crate::search::{Doc, Index, IndexStats, SearchHit, SearchResults};
use crate::{SavedView, crypto, scrub_secrets, seed, state};

const FOLDERS: &[&str] = &["Notes", "Memory", "Tasks", "Meetings", "Skills", "Orbs"];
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
}

#[derive(Default)]
pub(crate) struct Files {
    items: BTreeMap<String, (Stamp, Item)>,
    pub(crate) problems: Vec<Problem>,
    loaded: bool,
}

macro_rules! all {
    ($files:expr, $kind:ident) => {
        $files.items.values().filter_map(|(_, item)| match item {
            Item::$kind(it) => Some(it),
            _ => None,
        })
    };
}

struct Shared {
    dir: PathBuf,
    index: Index,
    files: Mutex<Files>,
}

#[derive(Clone)]
pub struct WorkspaceVault {
    root: PathBuf,
    shared: Arc<Shared>,
    for_assistants: bool,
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

fn same_version(expected: Option<&str>, actual: &str, what: &str) -> Result<()> {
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
        static OPEN: OnceLock<Mutex<HashMap<PathBuf, Arc<Shared>>>> = OnceLock::new();
        let dir = state::prepare(&root)?;
        let mut open = OPEN.get_or_init(Default::default).lock().expect("vault list");
        let shared = match open.get(&dir) {
            // The folder may have been removed and made again since.
            Some(shared) if shared.index.file().exists() => shared.clone(),
            _ => {
                let index = Index::open(&dir).map_err(|e| FormatError::Validation(format!("The search index could not be opened: {e}")))?;
                let shared = Arc::new(Shared { dir: dir.clone(), index, files: Mutex::default() });
                open.insert(dir, shared.clone());
                shared
            }
        };
        Ok(Self { root, shared, for_assistants: false })
    }

    /// The same vault as programs outside Mercury see it: locked notes do not exist.
    pub fn for_assistants(&self) -> Self {
        Self { for_assistants: true, ..self.clone() }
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

    /// Forgets what was read, as when Mercury starts again.
    #[cfg(test)]
    pub(crate) fn restart(&self) {
        *self.shared.files.lock().expect("vault files") = Files::default();
    }

    // ---- Reading ----

    /// The parsed files, brought up to date with the disk.
    pub(crate) fn files(&self) -> MutexGuard<'_, Files> {
        let mut files = self.shared.files.lock().expect("vault files");
        let mut reader = Reader::default();
        let mut listing = list(&self.root, FOLDERS, &[".md"], &mut reader);
        // A signed-out cloud folder looks empty. That is not a vault whose notes were deleted.
        if !self.root.join(".noura/workspace.yaml").exists() && listing.files.is_empty() {
            listing.problems.push(Problem { path: String::new(), reason: "The vault folder is empty or not available right now.".into() });
        }
        let seen: HashSet<&str> = listing.files.iter().map(|f| f.0.as_str()).collect();
        files.items.retain(|rel, _| seen.contains(rel.as_str()) || !listing.deleted(rel));
        for (rel, stamp) in &listing.files {
            if files.items.get(rel).is_some_and(|(old, _)| old == stamp) {
                continue;
            }
            match reader.text(&self.root.join(rel)) {
                Ok(raw) => {
                    if let Some(item) = self.parse(rel, &raw) {
                        files.items.insert(rel.clone(), (*stamp, item));
                    }
                }
                Err(ReadError::Gone) => drop(files.items.remove(rel)),
                Err(ReadError::Skipped(reason)) => listing.problems.push(Problem { path: rel.clone(), reason }),
            }
        }
        files.problems = listing.problems;
        files.loaded = true;
        files.settle_ids();
        files
    }

    /// Files that were skipped the last time the vault was read.
    pub fn problems(&self) -> Vec<Problem> {
        self.files().problems.clone()
    }

    fn read_file(&self, rel: &str, what: &str) -> Result<Vec<u8>> {
        Reader::default().read(&safe_join(&self.root, rel)?).map_err(|e| match e {
            ReadError::Gone if !self.root.is_dir() => FormatError::Unavailable("The vault folder is not available right now.".into()),
            ReadError::Gone => missing(what),
            ReadError::Skipped(reason) => FormatError::Unavailable(reason),
        })
    }

    fn read_text(&self, rel: &str) -> Result<String> {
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
        let stem = parts.last()?.strip_suffix(".md").or_else(|| parts.last()?.strip_suffix(".MD"))?;
        Some(match (parts[0], parts.len()) {
            ("Notes" | "Memory", _) => Item::Note(Arc::new(parse_note(rel, stem, raw, times))),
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
            _ => return None,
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
        if self.for_assistants {
            // A newer file that cannot be read may be a locked note.
            let unread = crate::files::Listing { files: Vec::new(), problems: files.problems.clone() };
            notes.retain(|n| !n.locked && unread.deleted(&n.path));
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

    fn tasks_in(&self, files: &Files) -> Vec<TaskItem> {
        let mut tasks = files.tasks();
        if let Some(titles) = self.hidden_titles(files) {
            tasks.iter_mut().for_each(|t| titles.hide_in(t));
        }
        tasks
    }

    /// What an automation wrote down before a note was locked still names the note.
    fn hidden_titles(&self, files: &Files) -> Option<Titles> {
        let locked = |n: &&Arc<NoteItem>| self.for_assistants && n.locked;
        Titles::of(all!(files, Note).filter(locked).flat_map(|n| std::iter::once(&n.title).chain(&n.aliases)))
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
        let mut found = index.search(query, limit);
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
            found = index.search(query, limit);
        }
        if self.for_assistants {
            // The newer file may be a locked note.
            found.results.retain(|hit| !unread.contains(&hit.path));
            let files = self.shared.files.lock().expect("vault files");
            if let Some(titles) = self.hidden_titles(&files) {
                for hit in &mut found.results {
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
        let (docs, skipped) = {
            let files = self.files();
            (files.docs(), files.problems.clone())
        };
        let listing = crate::files::Listing { files: Vec::new(), problems: skipped };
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
        match item.and_then(doc_of) {
            Some(doc) => index.put(&doc),
            None => index.remove(rel),
        }
    }

    // ---- Views ----

    /// Everything the main window needs, computed from what is in the vault now.
    pub fn overview(&self, connected: bool) -> crate::VaultOverview {
        let manifest = self.load_manifest();
        let (notes, tasks, meetings, skills, (orbs, runs), problems) = {
            let files = self.files();
            (self.notes_in(&files), self.tasks_in(&files), files.meetings(), files.skills(), self.orbs_in(&files), files.problems.clone())
        };
        let unlinked = crate::scan_all_unlinked_mentions(&notes, MOST_MENTIONS);
        crate::VaultOverview {
            workspace_path: self.root.display().to_string(),
            device_name: crate::detect_device_name(),
            manifest,
            folders: self.folders_with(&notes),
            smart_folders: crate::load_smart_folders(&self.root),
            insights: crate::generate_proactive_insights(&notes, &tasks, &meetings, &unlinked, connected),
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
        }
    }

    pub fn hindsight_graph(&self) -> crate::HindsightGraphPayload {
        let (notes, tasks, meetings, skills, orbs) = self.everything();
        crate::build_hindsight_graph(&self.root, self.state_dir(), &notes, &meetings, &tasks, &orbs, &skills)
    }

    pub fn reflect_hindsight(&self) -> Result<crate::HindsightGraphPayload> {
        let (notes, tasks, meetings, skills, orbs) = self.everything();
        crate::run_hindsight_reflect(&self.root, self.state_dir(), &notes, &meetings, &tasks, &orbs, &skills)
    }

    #[allow(clippy::type_complexity)]
    fn everything(&self) -> (Vec<NoteItem>, Vec<TaskItem>, Vec<MeetingRecord>, Vec<SkillItem>, Vec<OrbItem>) {
        let files = self.files();
        (self.notes_in(&files), self.tasks_in(&files), files.meetings(), files.skills(), self.orbs_in(&files).0)
    }

    /// A page of cards for a request. `summary` is what a model wrote about it, if one did.
    pub fn generate_genui(&self, prompt: &str, planner: &str, summary: Option<String>) -> crate::GenUiDocument {
        let hits = if prompt.trim().is_empty() { Vec::new() } else { self.search(prompt, crate::genui::MOST_HITS) };
        let name = self.load_manifest().name;
        let (notes, tasks, skills, (orbs, runs)) = {
            let files = self.files();
            (self.notes_in(&files), self.tasks_in(&files), files.skills(), self.orbs_in(&files))
        };
        let unlinked = crate::scan_all_unlinked_mentions(&notes, MOST_MENTIONS);
        let graph = crate::build_knowledge_graph(&notes, &tasks, &orbs, &skills, &unlinked);
        let health = crate::compute_brain_health(&notes, &tasks, &orbs, &unlinked);
        let snapshot = crate::VaultSnapshot { workspace_name: &name, notes: &notes, tasks: &tasks, orbs: &orbs, runs: &runs, skills: &skills, graph: &graph, unlinked: &unlinked, health: &health, hits: &hits };
        crate::compile_genui(prompt, &snapshot, planner, summary)
    }

    // ---- Writing ----

    /// Writes one vault file, then reads and indexes it. The caller holds the lock.
    pub(crate) fn put(&self, rel: &str, content: &str) -> Result<()> {
        self.unchanged(rel)?;
        atomic_write(&safe_join(&self.root, rel)?, content.as_bytes())?;
        let item = self.reload(rel).ok();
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
        self.shared.files.lock().expect("vault files").items.remove(rel);
        let _ = self.index_file(rel, None);
    }

    /// A path that no file has yet.
    pub(crate) fn free_path(&self, folder: &str, title: &str, fallback: &str) -> String {
        let name = safe_filename(title, fallback);
        let free = |rel: &String| !taken(&self.root.join(rel));
        std::iter::once(format!("{folder}/{name}.md")).chain((2..).map(|n| format!("{folder}/{name} {n}.md"))).find(free).expect("an endless range")
    }

    pub(crate) fn put_note(&self, note: &NoteItem) -> Result<NoteItem> {
        if note.locked && note.encrypted_blob.is_none() {
            return invalid("The encrypted text of this note is missing from its file. Mercury leaves the file as it is.");
        }
        let mut stored = note.clone();
        // Hashtags in the text are read from the text, so they must not outlive it.
        let inline = if note.locked { Vec::new() } else { extract_inline_tags(&note.body) };
        stored.tags.retain(|t| !inline.iter().any(|i| i.eq_ignore_ascii_case(t)));
        self.put(&note.path, &render_note_markdown(&stored))?;
        self.note(&note.id)
    }

    pub fn save_note(&self, edit: NoteEdit) -> Result<NoteItem> {
        let _lock = self.lock()?;
        self.save_note_held(edit)
    }

    pub(crate) fn save_note_held(&self, edit: NoteEdit) -> Result<NoteItem> {
        let clean = |s: String| Some(s.trim().to_string()).filter(|s| !s.is_empty());
        let stamp = now();
        let mut note = match &edit.id {
            Some(id) => {
                let note = self.note(id)?;
                if note.locked {
                    return invalid("This note is locked. Unlock it before you edit it.");
                }
                same_version(edit.version.as_deref(), &note.version, "note")?;
                note
            }
            None => NoteItem {
                id: new_id("note"),
                path: String::new(),
                title: String::new(),
                folder: "Notes".into(),
                category: "note".into(),
                tags: Vec::new(),
                aliases: Vec::new(),
                department: None,
                author: None,
                pinned: false,
                locked: false,
                encrypted_blob: None,
                source_app: None,
                source_ref: None,
                source_copy: None,
                attachments: Vec::new(),
                pushed_to: None,
                created: edit.created.clone().unwrap_or_else(|| stamp.clone()),
                updated: String::new(),
                body: String::new(),
                raw_markdown: String::new(),
                word_count: 0,
                outgoing_links: Vec::new(),
                findings: Default::default(),
                version: String::new(),
                extra: Extra::new(),
            },
        };
        let old_title = note.title.clone();
        let old_folder = note.folder.clone();
        if let Some(title) = edit.title {
            note.title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        if note.title.is_empty() {
            return invalid("Give the note a title.");
        }
        if let Some(body) = edit.body {
            note.body = scrub_secrets(&body).redacted_text;
        }
        let target_folder = match edit.folder.and_then(clean) {
            Some(folder) => Some(folder_name(&folder)?),
            None => None,
        };
        if let Some(ref folder) = target_folder {
            note.folder = folder.clone();
        }
        note.category = edit.category.and_then(clean).unwrap_or(note.category);
        note.department = edit.department.map_or(note.department, clean);
        note.tags = edit.tags.unwrap_or(note.tags);
        note.pinned = edit.pinned.unwrap_or(note.pinned);
        note.source_app = edit.source_app.and_then(clean).or(note.source_app);
        note.source_ref = edit.source_ref.and_then(clean).or(note.source_ref);
        note.source_copy = edit.source_title.map(|title| copy_mark(&note.body, &title)).or(note.source_copy);
        note.updated = edit.updated.unwrap_or(stamp);
        if note.path.is_empty() {
            note.path = crate::places::note_place(&self.root, &note.folder, &note.title, "Untitled", None)?;
        } else {
            if let Some(ref folder) = target_folder
                && *folder != old_folder
            {
                // Move the file on disk first (Rule 5), then write updated frontmatter below.
                self.relocate_note_held(&mut note, folder)?;
            }
            if !old_title.is_empty() && old_title != note.title {
                // Links to the old title keep working.
                let linked = |n: &&Arc<NoteItem>| n.outgoing_links.iter().any(|l| link_name(l).eq_ignore_ascii_case(&old_title));
                let used = all!(self.shared.files.lock().expect("vault files"), Note).find(linked).is_some();
                let title = note.title.clone();
                note.aliases.retain(|a| !a.eq_ignore_ascii_case(&title));
                if used && !note.aliases.iter().any(|a| a.eq_ignore_ascii_case(&old_title)) {
                    note.aliases.push(old_title);
                }
            }
        }
        self.put_note(&note)
    }

    /// Moves a note's file into `target_folder` FIRST, forgets its old index/cache entry, and
    /// updates `note.path` and `note.folder`. Caller holds `self.lock()`.
    fn relocate_note_held(&self, note: &mut NoteItem, target_folder: &str) -> Result<()> {
        if note.locked && note.encrypted_blob.is_none() {
            return invalid("The encrypted text of this note is missing from its file. Mercury leaves the file as it is.");
        }
        self.unchanged(&note.path)?;
        let dest = crate::places::note_place(&self.root, target_folder, &note.title, "Untitled", Some(&note.path))?;
        if dest != note.path {
            let old_path = note.path.clone();
            crate::places::move_note_file(&self.root, &old_path, &dest)?;
            self.forget(&old_path);
            note.path = dest;
        }
        note.folder = target_folder.to_string();
        Ok(())
    }

    /// Creates or replaces a note's title, text and tags.
    pub fn upsert_note(&self, id: Option<&str>, title: &str, body: &str, category: Option<&str>, department: Option<&str>, tags: Vec<String>) -> Result<NoteItem> {
        self.upsert_note_full(id, title, body, category, department, tags, None, None, None, None)
    }

    /// Like [`Self::save_note`]. An `id` that no longer exists makes a new note.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_note_full(
        &self,
        id: Option<&str>,
        title: &str,
        body: &str,
        category: Option<&str>,
        department: Option<&str>,
        tags: Vec<String>,
        folder: Option<&str>,
        pinned: Option<bool>,
        source_app: Option<&str>,
        source_ref: Option<&str>,
    ) -> Result<NoteItem> {
        self.save_note(NoteEdit {
            id: id.filter(|id| self.note(id).is_ok()).map(String::from),
            title: Some(title.into()),
            body: Some(body.into()),
            category: category.map(String::from),
            department: department.map(String::from).filter(|d| !d.trim().is_empty()),
            tags: Some(tags),
            folder: folder.map(String::from),
            pinned,
            source_app: source_app.map(String::from),
            source_ref: source_ref.map(String::from),
            ..Default::default()
        })
    }

    /// Changes something other than a locked note's text.
    fn change_note(&self, id: &str, version: Option<&str>, change: impl FnOnce(&mut NoteItem) -> Result<()>) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        same_version(version, &note.version, "note")?;
        self.unchanged(&note.path)?;
        change(&mut note)?;
        note.updated = now();
        self.put_note(&note)
    }

    pub fn pin_note(&self, id: &str, pinned: bool) -> Result<NoteItem> {
        self.change_note(id, None, |note| {
            note.pinned = pinned;
            Ok(())
        })
    }

    pub fn move_note_folder(&self, id: &str, folder: &str) -> Result<NoteItem> {
        let folder = folder_name(folder)?;
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        // Move the file on disk first (Rule 2 & Rule 5), then write updated frontmatter.
        self.relocate_note_held(&mut note, &folder)?;
        note.updated = now();
        self.put_note(&note)
    }

    /// Ticks or unticks the checkbox at `place`, counted from the top of the note.
    pub fn toggle_note_checkbox(&self, id: &str, place: usize) -> Result<NoteItem> {
        self.toggle_checkbox_at(id, place, None)
    }

    pub fn toggle_checkbox_at(&self, id: &str, place: usize, version: Option<&str>) -> Result<NoteItem> {
        self.change_note(id, version, |note| {
            if note.locked {
                return invalid("This note is locked. Unlock it before you edit it.");
            }
            let mut seen = 0;
            let mut body = String::with_capacity(note.body.len());
            for line in note.body.split_inclusive('\n') {
                let at = line.len() - line.trim_start().len();
                let mark = ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] "].iter().find(|m| line[at..].starts_with(*m));
                match mark {
                    Some(mark) => {
                        let ticked = if &mark[3..4] == " " { "x" } else { " " };
                        if seen == place {
                            body.extend([&line[..at + 3], ticked, &line[at + 4..]]);
                        } else {
                            body.push_str(line);
                        }
                        seen += 1;
                    }
                    None => body.push_str(line),
                }
            }
            if place >= seen {
                return Err(FormatError::Conflict("This checkbox is no longer in the note. Reload the note.".into()));
            }
            note.body = body;
            Ok(())
        })
    }

    /// Encrypts a note and its attachments with a passphrase.
    pub fn lock_note(&self, id: &str, passphrase: &str) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        if note.locked {
            return invalid("This note is already locked.");
        }
        self.unchanged(&note.path)?;
        let blob = crypto::encrypt_note_body(&note.body, passphrase).map_err(FormatError::Validation)?;
        let plain = note.attachments.clone();
        for file in &mut note.attachments {
            let content = match self.read_file(&file.path, "attachment") {
                // There is nothing left to encrypt.
                Err(FormatError::NotFound(_)) => continue,
                content => content?,
            };
            let sealed = crypto::encrypt_bytes(&content, passphrase).map_err(FormatError::Validation)?;
            file.path = format!("{}.locked", file.path);
            atomic_write(&safe_join(&self.root, &file.path)?, sealed.as_bytes())?;
        }
        let inline = extract_inline_tags(&note.body);
        note.tags.retain(|t| !inline.iter().any(|i| i.eq_ignore_ascii_case(t)));
        self.seal_trashed(id, passphrase)?;
        note.locked = true;
        // It would tell whether a guess at the text is right.
        note.source_copy = None;
        note.encrypted_blob = Some(blob);
        note.body = LOCKED_BODY.into();
        note.updated = now();
        let saved = self.put_note(&note)?;
        for file in plain.iter().filter(|f| note.attachments.iter().all(|sealed| sealed.path != f.path)) {
            fs::remove_file(safe_join(&self.root, &file.path)?)?;
        }
        Ok(saved)
    }

    /// Decrypts a locked note. With `keep` it is stored unlocked again, otherwise the text
    /// is only returned.
    pub fn unlock_note(&self, id: &str, passphrase: &str, keep: bool) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        if !note.locked {
            return Ok(note);
        }
        let Some(blob) = note.encrypted_blob.clone() else {
            return invalid("The encrypted text of this note is missing from its file.");
        };
        note.body = crypto::decrypt_note_body(&blob, passphrase).map_err(FormatError::Validation)?;
        note.word_count = note.body.split_whitespace().count();
        note.outgoing_links = extract_wikilinks(&note.body);
        if !keep {
            return Ok(note);
        }
        self.unchanged(&note.path)?;
        let sealed: Vec<NoteAttachment> = note.attachments.iter().filter(|f| f.path.ends_with(".locked")).cloned().collect();
        for file in note.attachments.iter_mut().filter(|f| f.path.ends_with(".locked")) {
            let content = self.unseal(file, passphrase)?;
            file.path = file.path.trim_end_matches(".locked").to_string();
            atomic_write(&safe_join(&self.root, &file.path)?, &content)?;
        }
        note.locked = false;
        // What the app sent is not known any more, so a sync must keep this text.
        note.source_copy = note.source_ref.as_ref().map(|_| "unlocked".into());
        note.encrypted_blob = None;
        note.updated = now();
        let saved = self.put_note(&note)?;
        for file in sealed {
            fs::remove_file(safe_join(&self.root, &file.path)?)?;
        }
        Ok(saved)
    }

    fn unseal(&self, file: &NoteAttachment, passphrase: &str) -> Result<Vec<u8>> {
        let sealed = self.read_text(&file.path)?;
        crypto::decrypt_bytes(&sealed, passphrase).map_err(FormatError::Validation)
    }

    /// A copy with its own attachments. It is not tied to the app the original came from.
    pub fn duplicate_note(&self, id: &str) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        let titles: HashSet<String> = all!(self.shared.files.lock().expect("vault files"), Note).map(|n| n.title.to_lowercase()).collect();
        let base = format!("{} copy", note.title);
        let title = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} {n}"))).find(|t| !titles.contains(&t.to_lowercase()));
        note.id = new_id("note");
        note.title = title.expect("an endless range");
        note.aliases.clear();
        note.pinned = false;
        note.source_app = None;
        note.source_ref = None;
        note.source_copy = None;
        note.pushed_to = None;
        note.created = now();
        note.updated = note.created.clone();
        note.path = crate::places::note_place(&self.root, &note.folder, &note.title, "Untitled", None)?;
        for file in &mut note.attachments {
            let from = safe_join(&self.root, &file.path)?;
            let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            file.path = format!("Attachments/{}/{name}", safe_filename(&note.id, "note"));
            let to = safe_join(&self.root, &file.path)?;
            fs::create_dir_all(to.parent().expect("a file in a folder"))?;
            fs::copy(from, to)?;
        }
        self.put_note(&note)
    }

    // ---- Attachments ----

    /// Stores a file next to a note.
    pub fn add_note_attachment(&self, id: &str, filename: &str, mime: &str, content: &[u8]) -> Result<(NoteItem, NoteAttachment)> {
        if content.is_empty() || content.len() > 10 * 1024 * 1024 {
            return invalid("An attachment must be between 1 byte and 10 MB.");
        }
        let given = Path::new(filename);
        let ending = given.extension().and_then(|e| e.to_str()).filter(|e| e.len() <= 10 && e.chars().all(|c| c.is_ascii_alphanumeric()));
        let stem = given.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = match ending {
            Some(ending) => format!("{}.{ending}", safe_filename(&stem, "attachment")),
            None => safe_filename(filename, "attachment"),
        };
        let file_id = new_id("att");
        let file = NoteAttachment {
            path: format!("Attachments/{}/{file_id}-{name}", safe_filename(id, "note")),
            id: file_id,
            name,
            mime: mime.to_string(),
            size_bytes: content.len() as u64,
        };
        let added = file.clone();
        let note = self.change_note(id, None, move |note| {
            if note.locked {
                return invalid("This note is locked. Unlock it before you attach files.");
            }
            atomic_write(&safe_join(&self.root, &file.path)?, content)?;
            note.attachments.push(file);
            Ok(())
        })?;
        Ok((note, added))
    }

    /// The content of an attachment. A locked note needs its passphrase.
    pub fn read_attachment(&self, id: &str, file_id: &str, passphrase: Option<&str>) -> Result<(NoteAttachment, Vec<u8>)> {
        let note = self.note(id)?;
        let file = note.attachments.iter().find(|f| f.id == file_id).ok_or_else(|| missing("attachment"))?;
        if note.locked {
            let Some(passphrase) = passphrase else {
                return invalid("This note is locked. Unlock it to open its files.");
            };
            // An older version left attachments of locked notes unencrypted. The passphrase
            // still has to be right.
            let blob = note.encrypted_blob.as_deref().unwrap_or_default();
            crypto::decrypt_note_body(blob, passphrase).map_err(FormatError::Validation)?;
            if file.path.ends_with(".locked") {
                return Ok((file.clone(), self.unseal(file, passphrase)?));
            }
        }
        Ok((file.clone(), self.read_file(&file.path, "attachment")?))
    }

    // ---- Folders ----

    pub fn list_folders(&self) -> Vec<String> {
        self.folders_with(&self.load_notes())
    }

    fn folders_with(&self, notes: &[NoteItem]) -> Vec<String> {
        let mut out = self.extra_folders().unwrap_or_default();
        out.insert("Notes".into());
        out.extend(notes.iter().map(|n| n.folder.clone()));
        out.into_iter().collect()
    }

    /// Folders that a person made. They stay when they are empty.
    fn extra_folders(&self) -> Result<BTreeSet<String>> {
        let saved: Option<Vec<String>> = settings(&self.root.join(".rain/folders.json")).map_err(FormatError::Unavailable)?;
        Ok(saved.unwrap_or_default().into_iter().filter(|f| !f.trim().is_empty()).collect())
    }

    fn save_folders(&self, folders: &BTreeSet<String>) -> Result<()> {
        let text = serde_json::to_vec_pretty(folders).map_err(|e| FormatError::Validation(e.to_string()))?;
        atomic_write(&self.root.join(".rain/folders.json"), &text)
    }

    pub fn create_folder(&self, name: &str) -> Result<Vec<String>> {
        let name = folder_name(name)?;
        let _lock = self.lock()?;
        if !self.list_folders().iter().any(|f| f.eq_ignore_ascii_case(&name)) {
            let mut folders = self.extra_folders()?;
            folders.insert(name);
            self.save_folders(&folders)?;
        }
        Ok(self.list_folders())
    }

    /// Renames a folder and the folders inside it. Every note in them moves along.
    pub fn rename_folder(&self, from: &str, to: &str) -> Result<Vec<String>> {
        let to = folder_name(to)?;
        let _lock = self.lock()?;
        let same = from.eq_ignore_ascii_case(&to);
        if !same && self.list_folders().iter().any(|f| f.eq_ignore_ascii_case(&to)) {
            return Err(FormatError::Conflict(format!("There is already a folder called {to}.")));
        }
        self.move_folder(from, |rest| format!("{to}{rest}"), true)
    }

    /// Deletes a folder. Its notes, and those of the folders inside it, move to Notes.
    pub fn delete_folder(&self, name: &str) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        self.move_folder(name, |_| "Notes".into(), false)
    }

    fn move_folder(&self, from: &str, target: impl Fn(&str) -> String, keep: bool) -> Result<Vec<String>> {
        let from = from.trim();
        if from.eq_ignore_ascii_case("Notes") {
            return invalid("The Notes folder cannot be renamed or deleted.");
        }
        let inside = |folder: &str| folder.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with('/')).map(&target);
        let folders = self.extra_folders()?;
        if !self.list_folders().iter().any(|f| inside(f).is_some()) {
            return Err(missing("folder"));
        }
        let mut to_move: Vec<(NoteItem, String)> = Vec::new();
        for note in self.load_notes() {
            if let Some(folder) = inside(&note.folder) {
                let normalized = folder_name(&folder)?;
                if note.locked && note.encrypted_blob.is_none() {
                    return invalid("The encrypted text of this note is missing from its file. Mercury leaves the file as it is.");
                }
                self.unchanged(&note.path)?;
                let abs = crate::places::ensure_no_symlink_escape(&self.root, &note.path)?;
                if away(&abs) {
                    return Err(FormatError::Unavailable(
                        "A note in this folder is still in the cloud, not on this computer. Download it first before moving the folder.".into(),
                    ));
                }
                to_move.push((note, normalized));
            }
        }
        for (mut note, target_folder) in to_move {
            self.relocate_note_held(&mut note, &target_folder)?;
            self.put_note(&note)?;
        }
        if let Ok(old_dir_rel) = crate::places::dir_rel(from) {
            let _ = crate::places::prune_empty_dirs(&self.root, &old_dir_rel);
        }
        let mut left: BTreeSet<String> = folders.iter().filter(|f| inside(f).is_none()).cloned().collect();
        if keep {
            left.insert(target(""));
            left.extend(folders.iter().filter_map(|f| inside(f)));
        }
        self.save_folders(&left)?;
        Ok(self.list_folders())
    }

    // ---- Tidy folders ----

    /// Previews which existing notes under `Notes/` are not yet in their folder on disk.
    /// Performs zero writes.
    pub fn preview_tidy_folders(&self) -> crate::places::TidyPlan {
        let locations: Vec<crate::places::NoteLocation> = self
            .load_notes()
            .into_iter()
            .filter(|n| n.path.starts_with("Notes/"))
            .map(|n| crate::places::NoteLocation {
                id: n.id,
                path: n.path,
                folder: n.folder,
                title: n.title,
            })
            .collect();
        crate::places::plan_tidy(&self.root, &locations)
    }

    /// Moves all previewed notes into their `Notes/<folder>/<Title>.md` subdirectories without
    /// overwriting existing files, and updates the in-memory cache and search index.
    pub fn apply_tidy_folders(&self) -> Result<crate::places::TidyReport> {
        let _lock = self.lock()?;
        let plan = self.preview_tidy_folders();
        let report = crate::places::apply_tidy(&self.root, &plan);
        for mv in &report.moved {
            self.forget(&mv.from);
            let item = self.reload(&mv.to).ok();
            let _ = self.index_file(&mv.to, item.as_ref());
        }
        Ok(report)
    }

    /// Restores files moved by a previous tidy run that are still where Mercury put them.
    pub fn undo_tidy_folders(&self, moved: &[crate::places::TidyMove]) -> Result<crate::places::TidyReport> {
        let _lock = self.lock()?;
        let report = crate::places::undo_tidy(&self.root, moved);
        for mv in &report.moved {
            self.forget(&mv.from);
            let item = self.reload(&mv.to).ok();
            let _ = self.index_file(&mv.to, item.as_ref());
        }
        Ok(report)
    }

    // ---- Links ----

    pub fn note_mentions(&self, id: &str) -> Option<NoteMentionsView> {
        let notes = self.load_notes();
        let target = notes.iter().find(|n| n.id == id)?;
        let linking = notes.iter().filter(|n| n.id != target.id && n.outgoing_links.iter().any(|l| target.answers_to(l)));
        let backlinks = linking.map(|other| {
            let line = other.body.lines().find(|l| extract_wikilinks(l).iter().any(|link| target.answers_to(link)));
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
        if let Some(title) = edit.title {
            let title = scrub_secrets(&title.split_whitespace().collect::<Vec<_>>().join(" ")).redacted_text;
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
            task.body = scrub_secrets(&body).redacted_text;
        }
        task.updated = now();
        if task.path.is_empty() {
            task.path = self.free_path("Tasks", &task.title, "Task");
        }
        self.put(&task.path, &render_task_markdown(&task))?;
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

    fn put_meeting(&self, meeting: &MeetingRecord) -> Result<MeetingRecord> {
        self.put(&meeting.path, &meetings::render_meeting_markdown(meeting))?;
        self.meeting(&meeting.id)
    }

    pub fn create_meeting(&self, input: CreateMeetingInput) -> Result<MeetingRecord> {
        let mut meeting = meetings::new_meeting(input, &now())?;
        let _lock = self.lock()?;
        meeting.path = self.free_path("Meetings", &format!("{} {}", meeting.date, meeting.title), "Meeting");
        self.put_meeting(&meeting)
    }

    pub fn update_meeting(&self, id: &str, edit: MeetingEdit) -> Result<MeetingRecord> {
        let _lock = self.lock()?;
        let mut meeting = self.meeting(id)?;
        same_version(edit.version.as_deref(), &meeting.version, "meeting")?;
        meeting.apply(edit)?;
        meeting.updated = now();
        self.put_meeting(&meeting)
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
        let title = title.trim();
        if title.is_empty() {
            return invalid("Give the view a title.");
        }
        let _lock = self.lock()?;
        let base = Some(crate::slugify(title)).filter(|s| !s.is_empty()).unwrap_or_else(|| "view".into());
        let free = |slug: &String| !self.root.join(format!("Views/{slug}.yaml")).exists();
        let slug = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(free).expect("an endless range");
        let view = SavedView {
            id: new_id("view"),
            slug: slug.clone(),
            title: title.to_string(),
            prompt: prompt.trim().to_string(),
            lens: lens.to_string(),
            created: now(),
        };
        atomic_write(&self.root.join(format!("Views/{slug}.yaml")), serde_yaml_ng::to_string(&view)?.as_bytes())?;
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

fn folder_name(name: &str) -> Result<String> {
    if name.trim().is_empty() {
        return invalid("Choose a folder name without a leading dot or a backslash.");
    }
    crate::places::normalize_folder(name)
}

/// The titles of locked notes, looked for as whole words.
struct Titles(aho_corasick::AhoCorasick);

impl Titles {
    fn of<'a>(titles: impl Iterator<Item = &'a String>) -> Option<Self> {
        let titles: Vec<&str> = titles.map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
        if titles.is_empty() {
            return None;
        }
        aho_corasick::AhoCorasick::builder().ascii_case_insensitive(true).match_kind(aho_corasick::MatchKind::LeftmostLongest).build(titles).ok().map(Self)
    }

    fn hidden(&self, text: &str) -> Option<String> {
        let (mut out, mut from) = (String::new(), 0);
        for found in self.0.find_iter(text) {
            let (before, after) = (&text[..found.start()], &text[found.end()..]);
            if before.ends_with(char::is_alphanumeric) || after.starts_with(char::is_alphanumeric) {
                continue;
            }
            out += &text[from..found.start()];
            out += "a locked note";
            from = found.end();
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
        task.orb.is_some() && texts.into_iter().any(|text| self.hidden(text).is_some())
    }

    fn hide_in(&self, task: &mut TaskItem) {
        if task.orb.is_some() {
            let texts = [&mut task.title, &mut task.body, &mut task.path].into_iter().chain(&mut task.source);
            texts.for_each(|text| self.hide(text));
        }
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
                let copy = if rel.len() < kept.len() { std::mem::replace(kept, rel) } else { rel };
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
        Item::Note(n) if n.locked => return None,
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
        Item::Meeting(m) => {
            let actions = m.action_items.iter().map(|a| a.text.as_str());
            let lines = m.decisions.iter().chain(&m.risks).map(String::as_str);
            let parts = [m.intro.as_str(), &m.summary].into_iter().chain(lines).chain(actions).chain([m.other.as_str(), &m.transcript]);
            Doc {
                kind: "meeting",
                id: m.id.clone(),
                path: m.path.clone(),
                title: m.title.clone(),
                tags: m.attendees.clone(),
                body: parts.collect::<Vec<_>>().join("\n"),
                version: m.version.clone(),
            }
        }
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
        Item::Run(_) | Item::Text(_) => return None,
    })
}

type Times<'a> = &'a dyn Fn() -> (String, String);

fn dates(fm: &Extra, times: Times) -> (String, String) {
    match (fm_str(fm, "created"), fm_str(fm, "updated")) {
        (Some(created), Some(updated)) => (created, updated),
        (created, updated) => {
            let (first, last) = times();
            (created.unwrap_or(first), updated.unwrap_or(last))
        }
    }
}

/// Locking and deleting a note acts on its attachments, so no other file may pose as one.
fn own_files(mut files: Vec<NoteAttachment>) -> Vec<NoteAttachment> {
    files.retain(|f| f.path.starts_with("Attachments/") && safe_join(Path::new(""), &f.path).is_ok());
    files
}

const NOTE_KEYS: &[&str] = &[
    "id", "title", "folder", "category", "tags", "aliases", "department", "author", "pinned", "locked", "encrypted_blob",
    "source_app", "source_ref", "source_copy", "attachments_json", "pushed_to", "created", "updated",
];

fn parse_note(rel: &str, stem: &str, raw: &str, times: impl Fn() -> (String, String)) -> NoteItem {
    let (fm, body) = split_frontmatter(raw);
    let (created, updated) = dates(&fm, &times);
    let locked = fm_bool(&fm, "locked").unwrap_or(false);
    let mut tags = fm_str_list(&fm, "tags");
    if !locked {
        for tag in extract_inline_tags(&body) {
            if !tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                tags.push(tag);
            }
        }
    }
    let mut extra = fm_extra(&fm, NOTE_KEYS);
    if fm_str(&fm, "type").as_deref() == Some("note") {
        extra.remove("type");
    }
    let place = rel.rsplit_once('/').map_or("Notes", |p| p.0);
    let memory = place == "Memory" || place.starts_with("Memory/");
    let folder = if memory {
        fm_str(&fm, "folder").unwrap_or_else(|| place.into())
    } else {
        crate::places::folder_from_disk(rel, fm_str(&fm, "folder").as_deref())
    };
    NoteItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| Some(crate::slugify(stem)).filter(|s| !s.is_empty()).unwrap_or_else(|| version_of(rel.as_bytes()))),
        path: rel.into(),
        title: fm_str(&fm, "title").unwrap_or_else(|| stem.into()),
        folder,
        category: fm_str(&fm, "category").or_else(|| fm_str(&fm, "type")).unwrap_or_else(|| if memory { "memory" } else { "note" }.into()),
        tags,
        aliases: fm_str_list(&fm, "aliases"),
        department: fm_str(&fm, "department"),
        author: fm_str(&fm, "author"),
        pinned: fm_bool(&fm, "pinned").unwrap_or(false),
        locked,
        encrypted_blob: fm_str(&fm, "encrypted_blob"),
        source_app: fm_str(&fm, "source_app"),
        source_ref: fm_str(&fm, "source_ref"),
        source_copy: fm_str(&fm, "source_copy"),
        attachments: fm_str(&fm, "attachments_json").and_then(|s| serde_json::from_str(&s).ok()).map(own_files).unwrap_or_default(),
        pushed_to: fm_str(&fm, "pushed_to"),
        created,
        updated,
        findings: if locked { Default::default() } else { crate::defense::findings(&body) },
        word_count: if locked { 0 } else { body.split_whitespace().count() },
        outgoing_links: if locked { Vec::new() } else { extract_wikilinks(&body) },
        raw_markdown: if locked { String::new() } else { raw.into() },
        body: if locked { LOCKED_BODY.into() } else { body },
        version: version_of(raw.as_bytes()),
        extra,
    }
}

const TASK_KEYS: &[&str] = &["id", "type", "title", "status", "priority", "assignee", "due", "source", "orb", "tags", "created", "updated"];

fn parse_task(rel: &str, stem: &str, raw: &str, times: impl Fn() -> (String, String)) -> TaskItem {
    let (fm, body) = split_frontmatter(raw);
    let (created, updated) = dates(&fm, &times);
    let heading = || body.lines().find_map(|l| l.trim().strip_prefix("# ").map(String::from));
    TaskItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| format!("tsk_{}", crate::slugify(stem))),
        path: rel.into(),
        title: fm_str(&fm, "title").or_else(heading).unwrap_or_else(|| stem.into()),
        status: fm_str(&fm, "status").unwrap_or_else(|| "todo".into()),
        priority: fm_str(&fm, "priority").unwrap_or_else(|| "medium".into()),
        assignee: fm_str(&fm, "assignee"),
        due: fm_str(&fm, "due"),
        source: fm_str(&fm, "source"),
        orb: fm_str(&fm, "orb"),
        tags: fm_str_list(&fm, "tags"),
        created,
        updated,
        body: body.trim().to_string(),
        version: version_of(raw.as_bytes()),
        extra: fm_extra(&fm, TASK_KEYS),
    }
}

fn parse_skill(rel: &str, slug: &str, raw: &str) -> SkillItem {
    let (fm, body) = split_frontmatter(raw);
    let slug = fm_str(&fm, "slug").unwrap_or_else(|| slug.into());
    let first = || body.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_string();
    SkillItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| format!("skill_{}", crate::slugify(&slug))),
        path: rel.into(),
        name: fm_str(&fm, "name").unwrap_or_else(|| slug.clone()),
        description: fm_str(&fm, "description").unwrap_or_else(first),
        department: fm_str(&fm, "department"),
        rainmaker: fm_str(&fm, "rainmaker"),
        version: fm_str(&fm, "version").unwrap_or_default(),
        status: fm_str(&fm, "status").unwrap_or_default(),
        body: body.trim().to_string(),
        slug,
        version_of: version_of(raw.as_bytes()),
    }
}

const ORB_KEYS: &[&str] = &["id", "type", "name", "avatar", "color", "effort", "tools", "reads", "memory", "triggers", "paused", "created", "updated"];

fn parse_orb(rel: &str, folder: &str, raw: &str, times: impl Fn() -> (String, String)) -> OrbItem {
    let (fm, body) = split_frontmatter(raw);
    let (created, updated) = dates(&fm, &times);
    OrbItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| format!("orb_{}", crate::slugify(folder))),
        folder: folder.into(),
        path: rel.into(),
        name: fm_str(&fm, "name").unwrap_or_else(|| folder.into()),
        avatar: fm_str(&fm, "avatar").unwrap_or_else(|| "compass".into()),
        color: fm_str(&fm, "color").unwrap_or_else(|| "#16232A".into()),
        effort: fm_str(&fm, "effort").unwrap_or_else(|| "medium".into()),
        // Older vaults use another name for this tool.
        tools: fm_str_list(&fm, "tools").into_iter().map(|t| if t.ends_with("__remember") { "mercury__remember".into() } else { t }).collect(),
        reads: fm_str_list(&fm, "reads"),
        triggers: fm_str_list(&fm, "triggers"),
        paused: fm_bool(&fm, "paused").unwrap_or(false),
        instructions: body.trim().to_string(),
        memory_md: String::new(),
        heartbeat_md: String::new(),
        created,
        updated,
        version: version_of(raw.as_bytes()),
        extra: fm_extra(&fm, ORB_KEYS),
    }
}

fn parse_run(rel: &str, stem: &str, raw: &str, times: impl Fn() -> (String, String)) -> OrbRunItem {
    let (fm, body) = split_frontmatter(raw);
    let status = fm_str(&fm, "status").unwrap_or_else(|| "completed".into());
    let number = |key: &str| fm_str(&fm, key).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let text = |l: &&str| !l.is_empty() && !l.starts_with('#') && !l.starts_with("- `");
    let tool_calls = body.lines().filter_map(|line| {
        let (tool, after) = line.trim().strip_prefix("- `")?.split_once('`')?;
        let summary = after.split_once(':').map(|(_, s)| s.trim().to_string()).unwrap_or_default();
        Some(OrbToolCall { tool: tool.into(), summary, ok: !after.trim_start().starts_with("(error)") })
    });
    OrbRunItem {
        id: fm_str(&fm, "id").unwrap_or_else(|| stem.into()),
        path: rel.into(),
        orb_id: fm_str(&fm, "orb_id").unwrap_or_default(),
        orb_name: String::new(),
        started_by: fm_str(&fm, "started_by").unwrap_or_default(),
        trigger: fm_str(&fm, "trigger").unwrap_or_default(),
        trigger_key: fm_str(&fm, "trigger_key"),
        quiet: fm_bool(&fm, "quiet").unwrap_or(status == "quiet"),
        status,
        tool_calls: tool_calls.collect(),
        summary: body.lines().map(str::trim).find(text).unwrap_or("").to_string(),
        tasks_created: number("tasks_created") as usize,
        latency_ms: number("latency_ms"),
        created: dates(&fm, &times).0,
    }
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
    fn two_notes_with_one_title_are_two_files() {
        let (_dir, vault) = vault();
        let (a, b) = (write(&vault, "Plan", "first"), write(&vault, "Plan", "second"));
        assert_eq!((a.path.as_str(), b.path.as_str()), ("Notes/Plan.md", "Notes/Plan 2.md"));
        assert_eq!(vault.note(&a.id).unwrap().body.trim(), "first");
        let task = |title: &str| vault.save_task(TaskEdit { title: Some(title.into()), ..Default::default() }).unwrap();
        assert_ne!(task("Call").path, task("Call").path);
        let input = || CreateMeetingInput { title: "Sync".into(), transcript: "hello".into(), attendees: vec![], department: None, duration_minutes: None, date: Some("2026-01-05".into()) };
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
        vault.lock_note(&secret.id, "passphrase").unwrap();
        assert_eq!(vault.rename_folder("Work", "Office").unwrap(), ["Notes", "Office", "Office/Bids"]);
        assert_eq!(vault.note(&note.id).unwrap().folder, "Office/Bids");
        assert!(matches!(vault.rename_folder("Office", "notes"), Err(FormatError::Conflict(_))));
        assert!(matches!(vault.rename_folder("Nowhere", "x"), Err(FormatError::NotFound(_))));
        assert!(vault.delete_folder("Notes").is_err() && vault.create_folder("../up").is_err());
        assert_eq!(vault.delete_folder("Office").unwrap(), ["Notes"]);
        assert_eq!((vault.note(&note.id).unwrap().folder.as_str(), vault.load_notes().len()), ("Notes", 2));
        assert!(vault.unlock_note(&secret.id, "passphrase", false).unwrap().body.contains('y'));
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
        assert_eq!(save(&target.id, "Port plan").aliases, ["Harbour"]);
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
        let input = CreateMeetingInput { title: "Sync".into(), transcript: "hello".into(), attendees: vec![], department: None, duration_minutes: None, date: None };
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
        let locked = vault.lock_note(&note.id, "long passphrase").unwrap();
        assert!(locked.locked && !text(&vault, &note.path).contains("quinceplum") && !vault.root().join(&kept.path).exists());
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
    fn tasks_made_by_automations_do_not_name_locked_notes_to_assistants() {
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
            // The task a person wrote is theirs to tell.
            seen.to_string().to_lowercase().replace("salary letters", "").matches("salary letter").count()
        };
        assert!(named(&vault) > 10);
        assert_eq!(named(&outside), 0);
        assert!(vault.task(&made.id).unwrap().title.contains("Salary letter"), "the file keeps its words");
    }
}

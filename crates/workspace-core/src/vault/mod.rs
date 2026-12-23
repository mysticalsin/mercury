//! One vault on disk. Files are parsed once and read again only when they change. Every
//! write holds a lock that other Mercury processes respect, checks the version the edit was
//! made from, and updates the search index before it returns.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::files::{Problem, ReadError, Reader, Stamp, away, list};
use crate::format::*;
use crate::graph::MOST_MENTIONS;
use crate::meetings::{self, CreateMeetingInput, MeetingEdit, MeetingRecord};
use crate::search::{Index, IndexStats, SearchHit, SearchResults};
use crate::{SavedView, scrub_secrets, seed, state};

macro_rules! all {
    ($files:expr, $kind:ident) => {
        $files.items.values().filter_map(|(_, item)| match item {
            Item::$kind(it) => Some(it),
            _ => None,
        })
    };
}

mod folders;
mod notes;
mod parse;
#[cfg(test)]
pub(crate) mod tests;

use parse::{doc_of, parse_note, parse_orb, parse_run, parse_skill, parse_task};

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

    fn docs(&self) -> Vec<crate::search::Doc> {
        self.items.values().filter_map(|(_, item)| doc_of(item)).collect()
    }
}

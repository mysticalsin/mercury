//! What agents may not read, and who read what. The choice is a file of Mercury's own in the folder,
//! never a line in a note, so it travels with the folder and is in its backup. A choice that cannot be
//! read closes everything. The list of readers is kept by this computer, beside the search index.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::files::settings;
use crate::format::{FormatError, NoteItem, atomic_write};
use crate::places::{self, key};
use crate::vault::WorkspaceVault;

const FILE: &str = ".rain/closed.json";
/// The most readers shown for one thing, newest first.
const SHOWN: i64 = 200;

#[derive(Default, Serialize, Deserialize)]
struct Chosen {
    #[serde(default)]
    folders: BTreeSet<String>,
    /// Notes closed one by one: id and where the file is, as either may change.
    #[serde(default)]
    notes: BTreeMap<String, String>,
    /// The directories of each chosen folder and the numbers the disk knows them by, so that the
    /// choice follows a folder that another program renames.
    #[serde(default)]
    dirs: BTreeMap<String, BTreeMap<String, u64>>,
}

/// The choice as it stands now.
#[derive(Default)]
pub struct Closed {
    all: bool,
    folders: Vec<String>,
    ids: HashSet<String>,
    paths: HashSet<String>,
}

/// The number the disk knows a directory by, which a new name does not change.
#[cfg(unix)]
fn disk_id(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().filter(|m| m.is_dir()).map(|m| m.ino())
}
#[cfg(not(unix))]
fn disk_id(_: &Path) -> Option<u64> {
    None
}

/// Every directory of the folder by its number.
fn directories(root: &Path) -> HashMap<u64, String> {
    let mut found = HashMap::new();
    let mut left = vec![PathBuf::new()];
    while let Some(dir) = left.pop() {
        let Ok(entries) = std::fs::read_dir(root.join(&dir)) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let rel = dir.join(name);
            if let (Some(id), Some(text)) = (disk_id(&root.join(&rel)), rel.to_str()) {
                found.insert(id, text.to_string());
            }
            left.push(rel);
        }
    }
    found
}

/// Whether `name` is the folder or lies inside it.
fn within(name: &str, folder: &str) -> bool {
    let (name, folder) = (key(&places::folder(name)), key(folder));
    name.strip_prefix(&folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Closed {
    pub fn any(&self) -> bool {
        self.all || !self.folders.is_empty() || !self.ids.is_empty()
    }

    /// The closed folder that `name` is or lies in.
    pub fn folder_of(&self, name: &str) -> Option<&str> {
        self.folders.iter().find(|folder| within(name, folder)).map(String::as_str)
    }

    pub fn folder(&self, name: &str) -> bool {
        self.all || self.folder_of(name).is_some()
    }

    /// Closed by itself, not by its folder.
    pub fn marked(&self, note: &NoteItem) -> bool {
        self.ids.contains(&note.id) || self.paths.contains(&note.path)
    }

    pub fn note(&self, note: &NoteItem) -> bool {
        self.folder(&note.folder) || self.marked(note)
    }

    /// A file that is not a note, such as a canvas: by the folder it lies in.
    pub fn file(&self, path: &str) -> bool {
        self.paths.contains(path) || self.folder(&places::folder_of(path, None))
    }
}

/// One reading of a note or a Brain item by an agent, an outside tool or a key.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Read {
    pub reader: String,
    /// `agent` or `tool`.
    pub via: String,
    pub at: i64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Readers {
    /// Since when the list is kept, in milliseconds.
    pub since: i64,
    pub readers: Vec<Read>,
}

impl WorkspaceVault {
    fn chosen(&self) -> Result<Chosen, FormatError> {
        let read = settings(&self.root().join(FILE)).map_err(FormatError::Unavailable)?;
        let mut chosen: Chosen = read.unwrap_or_default();
        self.follow(&mut chosen);
        Ok(chosen)
    }

    /// Gives a chosen folder that another program renamed or moved its new name.
    fn follow(&self, chosen: &mut Chosen) {
        let root = self.root();
        let gone: Vec<(String, String, u64)> = chosen
            .dirs
            .iter()
            .flat_map(|(folder, dirs)| dirs.iter().map(move |(rel, id)| (folder.clone(), rel.clone(), *id)))
            .filter(|(_, rel, id)| disk_id(&root.join(rel)) != Some(*id))
            .collect();
        if gone.is_empty() {
            return;
        }
        let found = directories(root);
        for (folder, rel, id) in gone {
            let Some(now) = found.get(&id) else { continue };
            let name = places::folder_of(&format!("{now}/x.md"), None);
            chosen.folders.remove(&folder);
            chosen.dirs.remove(&folder);
            chosen.folders.insert(name.clone());
            chosen.dirs.entry(name).or_default().insert(now.clone(), id);
            // Another folder under the old name is closed too.
            if let Some(new) = disk_id(&root.join(&rel)) {
                chosen.folders.insert(folder.clone());
                chosen.dirs.entry(folder).or_default().insert(rel, new);
            }
        }
    }

    fn keep_chosen(&self, chosen: &mut Chosen) -> Result<(), FormatError> {
        let mut dirs = BTreeMap::new();
        for folder in &chosen.folders {
            let places = [folder.clone(), format!("Notes/{folder}")];
            let here: BTreeMap<String, u64> = places.into_iter().filter_map(|rel| disk_id(&self.root().join(&rel)).map(|id| (rel, id))).collect();
            // One that is not on the disk just now keeps what was known of it.
            if let Some(here) = Some(here).filter(|here| !here.is_empty()).or_else(|| chosen.dirs.remove(folder)) {
                dirs.insert(folder.clone(), here);
            }
        }
        chosen.dirs = dirs;
        let text = serde_json::to_vec_pretty(chosen).map_err(|e| FormatError::Validation(e.to_string()))?;
        atomic_write(&self.root().join(FILE), &text)?;
        self.bump_cache_epoch();
        Ok(())
    }

    pub fn closed(&self) -> Closed {
        let Ok(chosen) = self.chosen() else { return Closed { all: true, ..Closed::default() } };
        let paths = chosen.notes.values().cloned().collect();
        let ids = chosen.notes.into_keys().collect();
        Closed { all: false, folders: chosen.folders.into_iter().collect(), ids, paths }
    }

    /// The folders chosen, as they are named. Fails when the choice cannot be read, so that
    /// nothing is shown as open while it counts as closed.
    pub fn closed_folders(&self) -> Result<Vec<String>, FormatError> {
        Ok(self.chosen()?.folders.into_iter().collect())
    }

    /// Says for a folder, and all inside it, whether agents may read it.
    pub fn set_folder_closed(&self, name: &str, closed: bool) -> Result<Vec<String>, FormatError> {
        let name = crate::vault::folder_name(name)?;
        let _lock = self.lock()?;
        let mut chosen = self.chosen()?;
        chosen.folders.retain(|folder| key(folder) != key(&name));
        if closed {
            chosen.folders.insert(name);
        }
        self.keep_chosen(&mut chosen)?;
        Ok(chosen.folders.into_iter().collect())
    }

    /// Adds what an archive says is closed. Nothing that is closed here opens, and a choice made here
    /// that cannot be read is not written over. The caller holds the lock.
    pub(crate) fn merge_closed(&self, found: &[u8]) -> Result<(), FormatError> {
        let theirs: Chosen = serde_json::from_slice(found).map_err(|e| FormatError::Validation(e.to_string()))?;
        let mut chosen = self.chosen()?;
        for folder in theirs.folders {
            if !chosen.folders.iter().any(|known| key(known) == key(&folder)) {
                chosen.folders.insert(places::folder(&folder));
            }
        }
        for (id, path) in theirs.notes {
            chosen.notes.entry(id).or_insert(path);
        }
        self.keep_chosen(&mut chosen)
    }

    pub fn set_note_closed(&self, id: &str, closed: bool) -> Result<(), FormatError> {
        let mut note = self.note(id)?;
        let _lock = self.lock()?;
        let mut chosen = self.chosen()?;
        // The note keeps its id in its own file, so that it is known after another program renames it.
        if closed && !note.locked {
            self.keep_ids(&mut note)?;
        }
        chosen.notes.retain(|own, path| *own != note.id && *path != note.path);
        if closed {
            chosen.notes.insert(note.id, note.path);
        }
        self.keep_chosen(&mut chosen)
    }

    /// Keeps a note's own choice with its file, under the id the note has now. The caller holds
    /// the lock.
    ///
    /// A choice that cannot be read closes everything as it is, and is no reason to stop a change.
    pub(crate) fn closed_moved(&self, id: &str, from: &str, to: &str) -> Result<(), FormatError> {
        let Ok(mut chosen) = self.chosen() else { return Ok(()) };
        let before = chosen.notes.len();
        chosen.notes.retain(|own, path| *path != from && own != id);
        if chosen.notes.len() == before {
            return Ok(());
        }
        chosen.notes.insert(id.into(), to.into());
        self.keep_chosen(&mut chosen)
    }

    /// A copy of a note that is closed by itself is closed too. The caller holds the lock.
    pub(crate) fn closed_copy(&self, of: &str, copy: &NoteItem) -> Result<(), FormatError> {
        let Ok(mut chosen) = self.chosen() else { return Ok(()) };
        if !chosen.notes.contains_key(of) {
            return Ok(());
        }
        chosen.notes.insert(copy.id.clone(), copy.path.clone());
        self.keep_chosen(&mut chosen)
    }

    /// Before the notes of a folder move. A renamed folder is closed under both names while they
    /// move; the notes of a deleted one stay closed one by one. Returns the old names, which
    /// [`WorkspaceVault::closed_after_move`] takes away. The caller holds the lock.
    pub(crate) fn closed_before_move(&self, from: &str, target: impl Fn(&str) -> String, keep: bool, moving: &[NoteItem]) -> Result<Vec<String>, FormatError> {
        let closed = self.closed();
        let mut chosen = match self.chosen() {
            Ok(chosen) => chosen,
            Err(_) if keep => return Ok(Vec::new()),
            // Deleting would lose which of these notes are closed.
            Err(why) => return Err(why),
        };
        let old: Vec<String> = chosen.folders.iter().filter(|folder| within(folder, from)).cloned().collect();
        let inside = closed.folder_of(from).is_some();
        if old.is_empty() && !inside {
            return Ok(old);
        }
        if keep {
            let parts = from.split('/').count();
            for folder in &old {
                let rest: Vec<&str> = folder.split('/').skip(parts).collect();
                let rest = rest.iter().map(|part| format!("/{part}")).collect::<String>();
                chosen.folders.insert(target(&rest));
            }
            // Renamed out of a closed folder above it: it stays closed under its new name.
            if inside && old.iter().all(|folder| key(folder) != key(from)) {
                chosen.folders.insert(target(""));
            }
        } else {
            for note in moving.iter().filter(|note| closed.folder(&note.folder)) {
                chosen.notes.insert(note.id.clone(), note.path.clone());
            }
        }
        self.keep_chosen(&mut chosen)?;
        Ok(old.into_iter().filter(|folder| !keep || *folder != target("")).collect())
    }

    /// The old names go, but not one under which a note or a canvas still lies: what did not move
    /// stays closed.
    pub(crate) fn closed_after_move(&self, old: &[String]) -> Result<(), FormatError> {
        let Ok(mut chosen) = self.chosen() else { return Ok(()) };
        if chosen.folders.is_empty() {
            return Ok(());
        }
        let gone: Vec<&String> = old
            .iter()
            // A new spelling of the same name takes the place of the old one.
            .filter(|folder| chosen.folders.iter().any(|other| !old.contains(other) && key(other) == key(folder)) || !self.still_holds(folder))
            .collect();
        chosen.folders.retain(|folder| !gone.contains(&folder));
        self.keep_chosen(&mut chosen)
    }

    /// Whether a note or a canvas lies on the disk under the folder's name.
    fn still_holds(&self, folder: &str) -> bool {
        let mut left = vec![self.root().join(folder), self.root().join("Notes").join(folder)];
        while let Some(dir) = left.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() && !name.starts_with('.') => left.push(entry.path()),
                    Ok(_) if !name.starts_with('.') && (name.ends_with(".md") || name.ends_with(".canvas")) => return true,
                    _ => {}
                }
            }
        }
        false
    }

    /// A copy that an import made of a note closed by itself is closed too. `imported` are the ids
    /// the new files say and where they are. The caller holds the lock.
    pub(crate) fn close_imported(&self, imported: &[(String, String)]) -> Result<(), FormatError> {
        // A choice that cannot be read closes everything as it is.
        let Ok(mut chosen) = self.chosen() else { return Ok(()) };
        let shut: Vec<&String> = imported.iter().filter(|(id, _)| chosen.notes.contains_key(id)).map(|(_, path)| path).collect();
        if shut.is_empty() {
            return Ok(());
        }
        for mut note in self.load_notes().into_iter().filter(|note| shut.contains(&&note.path)) {
            // One that kept the id is closed by it already.
            if chosen.notes.contains_key(&note.id) {
                continue;
            }
            if !note.locked {
                self.keep_ids(&mut note)?;
            }
            chosen.notes.insert(note.id, note.path);
        }
        self.keep_chosen(&mut chosen)
    }

    /// The ids of the notes that are closed now, or `None` when all are. It reads the whole folder,
    /// so one who asks about many things keeps the answer.
    pub fn closed_ids(&self) -> Option<HashSet<String>> {
        let closed = self.closed();
        if closed.all {
            return None;
        }
        let mut ids = closed.ids.clone();
        if closed.any() {
            ids.extend(self.load_notes().into_iter().filter(|note| closed.note(note)).map(|note| note.id));
        }
        Some(ids)
    }

    fn reads_db(&self) -> rusqlite::Result<Connection> {
        let db = Connection::open(self.state_dir().join("readers.db"))?;
        db.busy_timeout(Duration::from_secs(2))?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS since (at INTEGER NOT NULL);\
             CREATE TABLE IF NOT EXISTS reads (kind TEXT, thing TEXT, via TEXT, reader TEXT, run TEXT, at INTEGER,\
             PRIMARY KEY (kind, thing, via, reader, run));",
        )?;
        db.execute("INSERT INTO since SELECT ? WHERE NOT EXISTS (SELECT 1 FROM since)", [now()])?;
        Ok(db)
    }

    /// Writes down that `reader` was given these things, once for each run and thing. `run` is `None`
    /// for a single call, such as one of an outside tool.
    pub fn record_reads(&self, reader: &str, via: &str, run: Option<&str>, kind: &str, things: &[impl AsRef<str>]) -> Result<(), String> {
        if things.is_empty() {
            return Ok(());
        }
        let run = run.map_or_else(|| uuid::Uuid::new_v4().simple().to_string(), str::to_string);
        let write = || -> rusqlite::Result<()> {
            let db = self.reads_db()?;
            for thing in things {
                db.execute("INSERT OR IGNORE INTO reads VALUES (?,?,?,?,?,?)", params![kind, thing.as_ref(), via, reader, run, now()])?;
            }
            Ok(())
        };
        write().map_err(|e| format!("The list of readers could not be written: {e}"))
    }

    pub fn readers(&self, kind: &str, thing: &str) -> Result<Readers, String> {
        let read = || -> rusqlite::Result<Readers> {
            let db = self.reads_db()?;
            let since = db.query_row("SELECT at FROM since", [], |r| r.get(0))?;
            let mut statement = db.prepare("SELECT reader, via, at FROM reads WHERE kind=? AND thing=? ORDER BY at DESC, rowid DESC LIMIT ?")?;
            let rows = statement.query_map(params![kind, thing, SHOWN], |r| Ok(Read { reader: r.get(0)?, via: r.get(1)?, at: r.get(2)? }))?;
            Ok(Readers { since, readers: rows.collect::<rusqlite::Result<_>>()? })
        };
        read().map_err(|e| format!("The list of readers could not be read: {e}"))
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NoteEdit;

    fn vault() -> (tempfile::TempDir, WorkspaceVault) {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
        for note in vault.load_notes() {
            vault.delete_note(&note.id).unwrap();
        }
        (dir, vault)
    }

    fn note(vault: &WorkspaceVault, folder: &str, title: &str, body: &str) -> NoteItem {
        let edit = NoteEdit { title: Some(title.into()), body: Some(body.into()), folder: Some(folder.into()), ..Default::default() };
        vault.save_note(edit).unwrap()
    }

    /// Everything a program can list, as text.
    fn seen(vault: &WorkspaceVault) -> String {
        let outside = vault.for_assistants();
        outside.sync_index().unwrap();
        let found = outside.search("quinceplum", 10);
        format!("{}{}{}", serde_json::to_string(&outside.overview(false)).unwrap().replace(&vault.root().display().to_string(), ""), serde_json::to_string(&found).unwrap(), outside.list_folders().join(" "))
    }

    #[test]
    fn a_closed_folder_is_not_there_for_a_program_and_stays_for_the_person() {
        let (_dir, vault) = vault();
        let secret = note(&vault, "Private/Plans", "Quiet cove", "The word is quinceplum");
        let open = note(&vault, "Notes", "Map", "quinceplum grows here");
        vault.save_task(crate::TaskEdit { title: Some("Sail to the Quiet cove".into()), ..Default::default() }).unwrap();
        assert!(seen(&vault).contains("The word is quinceplum"));

        vault.set_folder_closed("Private", true).unwrap();
        let listed = seen(&vault);
        for hidden in ["Quiet cove", "The word is", "Private", &secret.id] {
            assert!(!listed.contains(hidden), "{hidden}: {listed}");
        }
        assert!(listed.contains("Sail to the a closed note") && listed.contains(&open.id), "{listed}");
        assert!(vault.for_assistants().note(&secret.id).is_err());
        // The person sees and finds all of it.
        assert_eq!(vault.note(&secret.id).unwrap().title, "Quiet cove");
        assert!(vault.search("quinceplum", 10).iter().any(|hit| hit.id == secret.id));
        assert_eq!(vault.load_tasks()[0].title, "Sail to the Quiet cove");
        // Nothing is written where agents may not read.
        let edit = NoteEdit { title: Some("Probe".into()), body: Some("x".into()), folder: Some("private".into()), ..Default::default() };
        assert!(vault.for_assistants().save_note(edit).is_err());

        vault.set_folder_closed("private", false).unwrap();
        assert!(vault.for_assistants().note(&secret.id).is_ok());
    }

    #[test]
    fn the_choice_moves_with_a_renamed_folder_and_stays_with_the_notes_of_a_deleted_one() {
        let (_dir, vault) = vault();
        let deep = note(&vault, "Private/Plans", "Deep", "quinceplum");
        let top = note(&vault, "Private", "Top", "x");
        vault.set_folder_closed("Private", true).unwrap();
        vault.rename_folder("Private", "Mine").unwrap();
        assert_eq!(vault.closed_folders().unwrap(), ["Mine"]);
        assert!(vault.for_assistants().load_notes().is_empty());

        // A folder inside a closed one stays closed when it moves out of it.
        vault.rename_folder("Mine/Plans", "Elsewhere").unwrap();
        assert!(vault.for_assistants().note(&deep.id).is_err());

        vault.delete_folder("Mine").unwrap();
        assert_eq!(vault.closed_folders().unwrap(), ["Elsewhere"]);
        assert_eq!(vault.note(&top.id).unwrap().folder, "Notes");
        assert!(vault.for_assistants().note(&top.id).is_err());
        assert!(vault.for_assistants().search("quinceplum", 5).is_empty());
    }

    #[test]
    fn a_closed_note_stays_closed_when_it_gets_a_new_title_is_copied_or_locked() {
        let (_dir, vault) = vault();
        let secret = note(&vault, "Notes", "Quiet cove", "quinceplum");
        vault.set_note_closed(&secret.id, true).unwrap();
        assert!(vault.closed().marked(&vault.note(&secret.id).unwrap()));
        let edit = NoteEdit { id: Some(secret.id.clone()), title: Some("Loud bay".into()), ..Default::default() };
        let renamed = vault.save_note(edit).unwrap();
        vault.move_note_folder(&renamed.id, "Work").unwrap();
        let copy = vault.duplicate_note(&renamed.id).unwrap();
        for id in [&renamed.id, &copy.id] {
            assert!(vault.for_assistants().note(id).is_err(), "{id}");
        }
        vault.lock_note(&renamed.id, "a long passphrase").unwrap();
        let kept = std::fs::read_to_string(vault.root().join(FILE)).unwrap();
        // The copy is not locked, so its file is still named there.
        assert!(!kept.contains("Loud bay.md"), "a locked note's title is not kept here: {kept}");
    }

    #[test]
    fn a_folder_or_note_renamed_outside_mercury_stays_closed() {
        let (_dir, vault) = vault();
        let deep = note(&vault, "Private/Plans", "Deep", "quinceplum");
        let alone = vault.root().join("Notes/Alone.md");
        std::fs::write(&alone, "quinceplum too").unwrap();
        let alone_id = vault.load_notes().into_iter().find(|n| n.path == "Notes/Alone.md").unwrap().id;
        vault.set_folder_closed("Private", true).unwrap();
        vault.set_note_closed(&alone_id, true).unwrap();
        let from = vault.root().join(&deep.path);
        let from = from.parent().unwrap().parent().unwrap();
        std::fs::rename(from, from.with_file_name("Personal")).unwrap();
        std::fs::rename(&alone, alone.with_file_name("Elsewhere.md")).unwrap();

        let outside = vault.for_assistants();
        assert!(outside.load_notes().is_empty(), "{:?}", outside.load_notes().iter().map(|n| &n.path).collect::<Vec<_>>());
        assert_eq!(vault.closed_folders().unwrap(), ["Personal"]);
        // And the person can still open it under its new name.
        vault.set_folder_closed("Personal", false).unwrap();
        assert_eq!(outside.load_notes().len(), 1);
    }

    #[test]
    fn a_choice_that_cannot_be_read_does_not_stand_in_the_way_of_writing() {
        let (_dir, vault) = vault();
        let map = note(&vault, "Work", "Map", "old words");
        std::fs::create_dir_all(vault.root().join(".rain")).unwrap();
        std::fs::write(vault.root().join(FILE), "{half").unwrap();
        let edit = NoteEdit { id: Some(map.id.clone()), title: Some("Chart".into()), body: Some("new words".into()), ..Default::default() };
        let saved = vault.save_note(edit).unwrap();
        assert!(saved.path.ends_with("Chart.md") && saved.body.contains("new words"), "{saved:?}");
        vault.duplicate_note(&saved.id).unwrap();
        vault.rename_folder("Work", "Job").unwrap();
        // Deleting a folder would lose which of its notes are closed.
        assert!(vault.delete_folder("Job").is_err());
        assert_eq!(vault.note(&saved.id).unwrap().folder, "Job");
    }

    #[test]
    fn a_program_that_searches_leaves_the_persons_index_whole() {
        let (_dir, vault) = vault();
        let map = note(&vault, "Notes", "Map", "nothing here");
        vault.add_note_attachment(&map.id, "list.txt", "text/plain", b"quinceplum").unwrap();
        vault.sync_index().unwrap();
        vault.set_note_closed(&map.id, true).unwrap();
        vault.for_assistants().sync_index().unwrap();
        assert!(!vault.search("quinceplum", 5).is_empty());
    }

    #[test]
    fn choices_that_cannot_be_read_close_everything() {
        let (_dir, vault) = vault();
        note(&vault, "Notes", "Map", "quinceplum");
        std::fs::create_dir_all(vault.root().join(".rain")).unwrap();
        std::fs::write(vault.root().join(FILE), "{half").unwrap();
        assert!(vault.for_assistants().load_notes().is_empty());
        assert_eq!(vault.load_notes().len(), 1);
        assert!(vault.set_folder_closed("Work", true).is_err(), "and are not written over");
        assert!(vault.closed_folders().is_err());
    }

    #[test]
    fn a_reader_is_listed_once_for_each_run_with_the_time() {
        let (_dir, vault) = vault();
        let before = now();
        assert!(vault.readers("note", "n1").unwrap().readers.is_empty());
        for run in [Some("r1"), Some("r1"), Some("r2")] {
            vault.record_reads("Scout", "agent", run, "note", &["n1"]).unwrap();
        }
        vault.record_reads("Editor key", "tool", None, "note", &["n1", "n2"]).unwrap();
        let kept = vault.readers("note", "n1").unwrap();
        assert!(kept.since >= before && kept.readers.iter().all(|read| read.at >= kept.since));
        let names: Vec<(&str, &str)> = kept.readers.iter().map(|read| (read.reader.as_str(), read.via.as_str())).collect();
        assert_eq!(names, [("Editor key", "tool"), ("Scout", "agent"), ("Scout", "agent")]);
        assert_eq!(vault.readers("note", "n2").unwrap().readers.len(), 1);
        assert!(vault.readers("item", "n1").unwrap().readers.is_empty());
    }
}

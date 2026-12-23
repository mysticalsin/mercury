//! The rules of locking and unlocking.
//!
//! 1. Before the first change, one record in the state folder names every file the operation
//!    creates, replaces or removes, with the hash of its content, and every temporary file it
//!    writes through. A stop is repaired from that record alone: forward when the note was
//!    written, back when it was not. Only named files with that content are touched, and the
//!    temporary files, whose names nobody else can have.
//! 2. A file is removed only while the file that takes its place holds what was read back.
//! 3. What stays readable or sealed is read from the disk, by one function for the error, the
//!    alert and the window.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{FILE, Result, STILL_LOCKED, copies::{LOCKED_HERE, lock_id}, digest, folder_of_file, invalid, is_neutral, neutral, sha, stem};
use crate::crypto::{is_bound, is_sealed};
use crate::files::{Reader, list, settings};
use crate::format::*;
use crate::trash::{Swap, TrashItem, new_form};
use crate::vault::WorkspaceVault;
use crate::{connectors, places, versions};

/// `locking-<id>.json`, one lock or unlock under way.
const PENDING: &str = "locking-";
/// The same as an earlier version wrote it: only the id of the note.
const PENDING_BEFORE: &str = "locking.txt";
/// The files this computer has sealed, so that one that comes back is known again.
const SEALED: &str = "sealed.json";
/// Summaries that an earlier version kept in the vault. They may quote a note.
const OLD_SUMMARIES: &str = ".rain/hindsight_models.json";

/// The names in it are the reason it goes as soon as nothing is left to do.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Record {
    pub unlock: bool,
    /// The id of the note before and after.
    #[serde(alias = "was")]
    pub before: String,
    #[serde(alias = "id")]
    pub after: String,
    /// Written before the note is. Taken away again when the note stays as it was.
    pub made: Vec<Made>,
    /// Removed once the note is written.
    #[serde(alias = "remove")]
    pub gone: Vec<Plain>,
    /// Trashed files that change once the note is written.
    pub swaps: Vec<Swap>,
    /// Deleted files in the record of an earlier version, which kept no hash of them. They are
    /// reported while their encrypted form waits beside them, and never changed.
    #[serde(rename = "trash", skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<TrashItem>,
    /// The temporary file of the note.
    pub note_temp: String,
    /// The name an unlocked note's file gets back, and where the file is until then.
    pub stem: Option<String>,
    pub from: String,
    /// The app's own name for a note that is locked, which its sync forgets.
    pub reference: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Made {
    pub path: String,
    pub sha: String,
    pub temp: String,
}

impl Made {
    pub fn new(path: &str, content: &[u8]) -> Self {
        Self { path: path.into(), sha: sha(content), temp: temp_beside(path) }
    }
}

impl Record {
    fn temps(&self) -> impl Iterator<Item = &String> {
        self.made.iter().map(|m| &m.temp).chain(self.swaps.iter().map(|s| &s.temp)).chain(Some(&self.note_temp)).filter(|t| !t.is_empty())
    }
}

/// A file that goes because another has taken its place.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Plain {
    /// Where it is. Not kept once the lock is done, as it may name what the note hides.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// What recognises that place after it: `salt:digest`.
    pub at: String,
    /// The file that takes its place. Empty for a temporary file that was left lying.
    pub sealed: String,
    pub size: u64,
    pub sha: String,
    pub sealed_sha: String,
    pub modified: u64,
}

impl Plain {
    /// Without its path, which is only recognised from then on.
    fn kept(mut self) -> Self {
        let salt = &Uuid::new_v4().simple().to_string()[..16];
        self.at = format!("{salt}:{}", digest(salt, &self.path));
        self.path.clear();
        self
    }

    fn was_at(&self, rel: &str) -> bool {
        self.at.split_once(':').is_some_and(|(salt, of)| digest(salt, rel) == of)
    }
}

/// What the disk holds beside the notes themselves.
struct Around {
    notes: Vec<NoteItem>,
    trash: Vec<TrashItem>,
    attachments: Vec<String>,
    known: Vec<Plain>,
}

impl WorkspaceVault {
    pub(super) fn write_record(&self, record: &Record) -> Result<PathBuf> {
        let at = self.state_dir().join(format!("{PENDING}{}.json", safe_filename(&record.after, "note")));
        write_private(&at, &serde_json::to_vec(record).map_err(|e| FormatError::Validation(e.to_string()))?)?;
        Ok(at)
    }

    /// Writes a file the record names. An attachment never takes the place of another.
    pub(super) fn make(&self, made: &Made, content: &[u8]) -> Result<()> {
        let new = made.path.starts_with("Attachments/");
        atomic_through(&self.inside(&made.temp)?, &self.inside(&made.path)?, content, new)
    }

    /// A place below the vault that no link leads out of, so that nothing is read, written or
    /// moved outside it.
    pub(crate) fn inside(&self, rel: &str) -> Result<PathBuf> {
        let path = safe_join(self.root(), rel)?;
        let root = self.root().canonicalize()?;
        let mut folder = path.parent();
        // What is not there yet is made below the nearest folder that is.
        while let Some(at) = folder.filter(|at| at.symlink_metadata().is_err()) {
            folder = at.parent();
        }
        match folder.map(Path::canonicalize) {
            Some(Ok(real)) if real.starts_with(&root) => Ok(path),
            _ => invalid(&format!("{rel} leads through a link to a place outside the vault, so it was left alone.")),
        }
    }

    /// The content of a file of a note, never through a link, which could lead out of the vault.
    pub(crate) fn read_unlinked(&self, rel: &str) -> Result<Vec<u8>> {
        if self.inside(rel)?.symlink_metadata().is_ok_and(|found| found.is_symlink()) {
            return invalid("This file is a link to a file elsewhere, so Mercury does not read it.");
        }
        self.read_file(rel, "attachment")
    }

    /// Makes sure the folder of a file is on the disk before something that file replaces goes.
    pub(crate) fn sync_folder(&self, rel: &str) -> Result<()> {
        let path = self.inside(rel)?;
        #[cfg(unix)]
        if let Some(folder) = path.parent() {
            fs::File::open(folder)?.sync_all()?;
        }
        Ok(())
    }

    /// The temporary files that saves of `rel` which were cut short left beside it.
    pub(super) fn lying(&self, rel: &str) -> Vec<Plain> {
        let folder = folder_of_file(rel);
        let start = temp_prefix(rel.rsplit_once('/').map_or(rel, |p| p.1));
        let entries = fs::read_dir(self.root().join(folder)).into_iter().flatten().flatten();
        // Only a name that Mercury gives: the file's, then 32 hex digits.
        let ours = |name: &str| {
            let id = name.strip_prefix(&start).and_then(|rest| rest.strip_suffix(".tmp"));
            id.is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        };
        let names = entries.map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| ours(n));
        let found = names.filter_map(|name| {
            let path = format!("{folder}/{name}");
            let content = self.read_file(&path, "file").ok()?;
            Some(Plain { sha: sha(&content), path, ..Plain::default() })
        });
        found.collect()
    }

    /// Removes a file when it holds what was recorded and what takes its place is whole. False
    /// when either holds something else.
    fn take(&self, plain: &Plain) -> Result<bool> {
        let holds = |rel: &str| match self.read_file(rel, "file") {
            Err(FormatError::NotFound(_)) => Ok(None),
            content => content.map(|c| Some(sha(&c))),
        };
        match holds(&plain.path)? {
            None => return Ok(true),
            Some(found) if found != plain.sha => return Ok(false),
            _ => {}
        }
        if !plain.sealed.is_empty() {
            if holds(&plain.sealed)?.as_ref() != Some(&plain.sealed_sha) {
                return Ok(false);
            }
            self.sync_folder(&plain.sealed)?;
        }
        step();
        self.remove(&plain.path)?;
        Ok(true)
    }

    fn remove(&self, rel: &str) -> Result<()> {
        let path = self.inside(rel)?;
        match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        if rel.starts_with("Attachments/") {
            // Refused while it holds something.
            let _ = path.parent().map(fs::remove_dir);
        }
        Ok(())
    }

    fn there(&self, rel: &str) -> bool {
        safe_join(self.root(), rel).is_ok_and(|path| path.symlink_metadata().is_ok())
    }

    /// Carries a record to its end, forward or back by what the disk says happened. The record
    /// stays while anything is left that only it can find.
    pub(super) fn settle(&self, at: &Path, record: &Record) {
        let done = match self.landed(record) {
            Some(note) => self.forward(note, record),
            None if self.stayed(record) => self.back(record),
            None => false,
        };
        if done {
            step();
            let _ = fs::remove_file(at);
        }
    }

    /// The note as the record wants it, once written. A locked one is known by the id it was
    /// locked under, as a copy made by hand may hold its id in memory.
    pub(super) fn landed(&self, record: &Record) -> Option<NoteItem> {
        let (notes, locked) = (self.load_notes(), !record.unlock);
        let under = notes.iter().find(|n| locked && n.locked && lock_id(n) == record.after);
        under.or_else(|| notes.iter().find(|n| n.id == record.after && n.locked == locked)).cloned()
    }

    /// Whether the note is still as it was before the operation.
    fn stayed(&self, record: &Record) -> bool {
        self.load_notes().iter().any(|n| n.locked == record.unlock && (n.id == record.before || record.unlock && lock_id(n) == record.before))
    }

    /// The note is written: what it no longer needs goes.
    fn forward(&self, mut note: NoteItem, record: &Record) -> bool {
        // First, so that a write which stopped half way can be made again.
        let mut done = self.drop_temps(record);
        // The record of an earlier version also has a `stem` for a lock: it is not read for one.
        let to = match (record.unlock, &record.stem) {
            (false, _) if !is_neutral(&note.path, &note.id) => Some(neutral(&note.id)),
            (true, Some(wanted)) if note.path == record.from => Some(safe_filename(wanted, "Untitled")).filter(|wanted| wanted != stem(&note.path)),
            _ => None,
        };
        if let Some(to) = to {
            let to = places::free(self.root(), folder_of_file(&note.path), &to, &HashSet::new());
            step();
            done &= self.rename_file(&mut note, to).is_ok();
        }
        for swap in &record.swaps {
            done &= self.swap(record.unlock, swap).is_ok();
        }
        done &= !record.earlier.iter().any(|item| self.there(&new_form(item, false)));
        done &= self.sync_folder(&note.path).is_ok();
        let others = self.files_of_others(&note.path);
        for plain in record.gone.iter().filter(|p| !others.contains(&p.path)) {
            // A readable file that stays is found again by the list below. Anything else only here.
            let gone = matches!(self.take(plain), Ok(true));
            done &= gone || (!record.unlock && !plain.sealed.is_empty());
        }
        if !record.unlock {
            for id in [&record.before, &note.id] {
                step();
                let _ = self.drop_versions(id);
            }
            self.forget_tidy(&[&record.before, &note.id]);
            if let Some(reference) = &record.reference {
                done &= connectors::forget_reference(self, reference);
            }
            let _ = fs::remove_file(self.root().join(OLD_SUMMARIES));
        }
        let mut known = self.sealed();
        let replaced = |k: &Plain| record.gone.iter().any(|p| k.sealed == if record.unlock { &p.path[..] } else { &p.sealed[..] });
        known.retain(|k| !replaced(k));
        if !record.unlock {
            known.extend(record.gone.iter().filter(|p| !p.sealed.is_empty()).cloned().map(Plain::kept));
        }
        done & serde_json::to_vec(&known).is_ok_and(|text| atomic_write(&self.state_dir().join(SEALED), &text).is_ok())
    }

    /// The note was not written: what was made for it goes.
    fn back(&self, record: &Record) -> bool {
        let mut done = true;
        let used = self.files_of_others("");
        for made in record.made.iter().filter(|m| !used.contains(&m.path)) {
            if self.read_file(&made.path, "file").is_ok_and(|content| sha(&content) == made.sha) {
                step();
                done &= self.remove(&made.path).is_ok();
            } else {
                done &= !self.there(&made.path);
            }
        }
        done & self.drop_temps(record)
    }

    fn drop_temps(&self, record: &Record) -> bool {
        record.temps().fold(true, |done, temp| {
            step();
            self.remove(temp).is_ok() && done
        })
    }

    fn sealed(&self) -> Vec<Plain> {
        settings(&self.state_dir().join(SEALED)).ok().flatten().unwrap_or_default()
    }

    fn records(&self) -> Vec<(PathBuf, Option<Record>)> {
        let entries = fs::read_dir(self.state_dir()).into_iter().flatten().flatten();
        let named = entries.filter(|e| e.file_name().to_string_lossy().starts_with(PENDING));
        named.map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).map(|p| {
            let record = settings(&p).ok().flatten();
            (p, record)
        }).collect()
    }

    /// Finishes or undoes what a stop cut short, and removes a sealed file that has come back
    /// readable: only the very file that was sealed here, not newer, while its encrypted form
    /// still holds what was read back. What stays is reported by [`Self::unfinished_locks`].
    pub(crate) fn finish_locks(&self) {
        let entries = fs::read_dir(self.state_dir()).into_iter().flatten().flatten();
        // Records and lists that were not fully written. They hold names.
        let halves: Vec<PathBuf> = entries.filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with(".tmp") && (name.starts_with(&format!(".{PENDING}")) || name.starts_with(&temp_prefix(SEALED)) || name.starts_with(&temp_prefix(LOCKED_HERE)))
        }).map(|e| e.path()).collect();
        let records = self.records();
        let before = self.state_dir().join(PENDING_BEFORE);
        if halves.is_empty() && records.is_empty() && !before.exists() && self.sealed().is_empty() {
            return;
        }
        let Ok(_lock) = self.lock() else { return };
        halves.iter().for_each(|half| drop(fs::remove_file(half)));
        let repairing = !records.is_empty();
        if let Ok(id) = fs::read_to_string(&before) {
            match self.note(id.trim()) {
                Ok(mut note) if note.locked && !is_neutral(&note.path, &note.id) => {
                    let to = places::free(self.root(), folder_of_file(&note.path), &neutral(&note.id), &HashSet::new());
                    if self.rename_file(&mut note, to).is_ok() {
                        let _ = fs::remove_file(&before);
                    }
                }
                Ok(_) => drop(fs::remove_file(&before)),
                Err(_) => {}
            }
        }
        for (at, record) in records {
            match record {
                Some(record) => self.settle(&at, &record),
                // Nothing was changed before its record was whole.
                None if fs::metadata(&at).is_ok_and(|m| m.len() == 0) => drop(fs::remove_file(at)),
                None => {}
            }
        }
        // The stop may have come before the search index dropped the old words.
        if repairing {
            let _ = self.sync_index();
        }
        let known = self.sealed();
        if known.is_empty() {
            return;
        }
        let mut used = None;
        for (rel, _) in list(self.root(), &["Attachments"], &[""], &mut Reader::default()).files {
            let Ok(found) = fs::symlink_metadata(self.root().join(&rel)) else { continue };
            if !found.is_file() {
                continue;
            }
            let same = |plain: &&Plain| found.len() == plain.size && super::modified(&found) <= plain.modified;
            for plain in known.iter().filter(same).filter(|plain| plain.was_at(&rel)) {
                if !used.get_or_insert_with(|| self.files_of_others("")).contains(&rel) {
                    let _ = self.take(&Plain { path: rel.clone(), ..plain.clone() });
                }
            }
        }
    }

    fn around(&self) -> Around {
        let known = self.sealed();
        let attachments = match known.is_empty() {
            true => Vec::new(),
            false => list(self.root(), &["Attachments"], &[""], &mut Reader::default()).files.into_iter().map(|f| f.0).collect(),
        };
        Around { notes: self.load_notes(), trash: self.list_trash(), attachments, known }
    }

    /// What of a locked note is readable, or of an unlocked one still sealed, by the disk.
    fn exposed(&self, note: &NoteItem, around: &Around) -> Vec<String> {
        let own = |item: &&TrashItem| item.attached_to() == Some(note.id.as_str());
        let deleted = |item: &TrashItem| format!("a deleted file in .rain/trash/{}", item.id);
        if !note.locked {
            let mut left: Vec<String> = note.attachments.iter().filter(|f| f.name.ends_with(STILL_LOCKED)).map(|f| f.path.clone()).collect();
            // Not those a locked note of this id keeps, as of which this is a copy made by hand.
            if !around.notes.iter().any(|n| n.locked && lock_id(n) == note.id) {
                left.extend(around.trash.iter().filter(own).filter(|item| self.trash_sealed(item)).map(deleted));
            }
            return left;
        }
        let mut left = Vec::new();
        if note.sealed_meta.is_none() && note.encrypted_blob.as_deref().is_some_and(is_bound) {
            left.push("part of its encrypted record was removed from its file".to_string());
        } else if note.sealed_meta.is_none() {
            left.push("its title, which an earlier version left in its file (open it with its passphrase to seal it)".to_string());
        } else if !is_neutral(&note.path, lock_id(note)) && self.names_title(note, stem(&note.path)) {
            left.push(format!("the name of its file, {}", note.path));
        }
        left.extend(note.attachments.iter().filter(|f| self.there(&f.path) && !self.sealed_file(&f.path)).map(|f| f.path.clone()));
        // Readable files that were sealed, and are there again or could not be removed.
        let folder = format!("Attachments/{}/", safe_filename(&note.id, "note"));
        for plain in around.known.iter().filter(|k| k.sealed.starts_with(&folder) || note.attachments.iter().any(|f| f.path == k.sealed)) {
            for rel in around.attachments.iter().filter(|rel| plain.was_at(rel)) {
                let shared = around.notes.iter().any(|n| n.attachments.iter().any(|f| f.path == *rel));
                left.push(if shared { format!("{rel} (another note uses it)") } else { rel.clone() });
            }
        }
        let unsealed = |item: &&TrashItem| {
            let content = item.content();
            let there = self.there(&content) || places::is_away(&self.root().join(&content));
            there && (item.title != FILE || !item.kept_sealed() && !self.sealed_file(&content)) || self.there(&new_form(item, false)) || self.there(&new_form(item, true))
        };
        left.extend(around.trash.iter().filter(own).filter(unsealed).map(deleted));
        left.extend(self.old_texts(note, around).into_iter().map(|dir| format!("older versions in {}/{dir}", versions::FOLDER)));
        left
    }

    /// Whether a file holds something encrypted. One that cannot be read now goes by its name.
    fn sealed_file(&self, rel: &str) -> bool {
        self.read_file(rel, "file").map_or_else(|_| rel.ends_with(".locked"), |content| is_sealed(&content))
    }

    /// Version folders of a locked note: under its id, or under an id no note has any more whose
    /// title is one of its titles, as may arrive late through a cloud service.
    fn old_texts(&self, note: &NoteItem, around: &Around) -> Vec<String> {
        let folders = fs::read_dir(self.root().join(versions::FOLDER)).into_iter().flatten().flatten();
        let used = |dir: &str| {
            around.notes.iter().any(|n| safe_filename(&n.id, "note") == dir) || around.trash.iter().any(|item| item.deleted_note().is_some_and(|id| safe_filename(id, "note") == dir))
        };
        let of_this = |folder: &fs::DirEntry| {
            let dir = folder.file_name().to_string_lossy().into_owned();
            let titled = || {
                let mut versions = fs::read_dir(folder.path()).into_iter().flatten().flatten();
                versions.any(|v| {
                    let text = Reader::default().text(&v.path()).unwrap_or_default();
                    fm_str(&split_frontmatter(&text).0, "title").is_some_and(|title| self.names_title(note, &title))
                })
            };
            (dir == safe_filename(&note.id, "note") || !used(&dir) && titled()).then_some(dir)
        };
        folders.filter_map(|folder| of_this(&folder)).collect()
    }

    /// What a record still has to take away, by the disk.
    pub(super) fn leftovers(&self, record: &Record) -> Vec<String> {
        let note = self.landed(record);
        let stayed = note.is_none() && self.stayed(record);
        // A lock that did not happen leaves the note as readable as it was.
        if stayed && !record.unlock {
            return Vec::new();
        }
        // While the note cannot be read: what an unlock made, or what a lock has to remove.
        let undo = stayed || note.is_none() && record.unlock;
        let shared = note.as_ref().filter(|_| record.unlock).map(|n| self.files_of_others(&n.path)).unwrap_or_default();
        let mut left: Vec<String> = match undo {
            true => record.made.iter().map(|m| m.path.clone()).filter(|p| self.there(p)).collect(),
            false => record.gone.iter().map(|p| p.path.clone()).filter(|p| self.there(p) && !shared.contains(p)).collect(),
        };
        left.extend(record.temps().filter(|t| self.there(t)).cloned());
        if !undo {
            let waiting = |s: &&Swap| self.there(&new_form(&s.item, record.unlock));
            left.extend(record.swaps.iter().filter(waiting).map(|s| format!("a deleted file in .rain/trash/{}", s.item.id)));
            let earlier = record.earlier.iter().filter(|item| self.there(&new_form(item, false)));
            left.extend(earlier.map(|item| format!("a deleted file in .rain/trash/{}", item.id)));
            if record.reference.as_ref().is_some_and(|r| !record.unlock && connectors::references_left(self, r)) {
                left.push("the name the connected app has for it, in the sync progress on this computer".into());
            }
            if let Some(note) = note.filter(|n| !record.unlock && !is_neutral(&n.path, &n.id)) {
                left.push(format!("the name of its file, {}", note.path));
            }
        }
        left
    }

    fn listed(&self, note: &NoteItem, around: &Around, records: &[(PathBuf, Option<Record>)]) -> Vec<String> {
        let mut left = self.exposed(note, around);
        for record in records.iter().filter_map(|r| r.1.as_ref()).filter(|r| [&r.after, &r.before].iter().any(|id| **id == note.id || note.locked && **id == lock_id(note))) {
            left.extend(self.leftovers(record));
        }
        let mut seen = HashSet::new();
        left.retain(|item| seen.insert(item.clone()));
        left
    }

    /// What of one note is readable although it is locked, or sealed although it is not.
    pub(super) fn still_open(&self, id: &str) -> Vec<String> {
        let around = self.around();
        around.notes.iter().find(|n| n.id == id).map(|note| self.listed(note, &around, &self.records())).unwrap_or_default()
    }

    /// The same as a sentence for a person, as the alert and the lock window show it.
    pub fn lock_warning(&self, id: &str) -> Option<String> {
        let locked = self.note(id).ok()?.locked;
        sentence(locked, &self.still_open(id))
    }

    /// Notes that are not fully locked or unlocked, with what of them is readable or sealed.
    pub fn unfinished_locks(&self) -> Vec<crate::Problem> {
        let (around, records) = (self.around(), self.records());
        let mut found: Vec<crate::Problem> = around.notes.iter().filter_map(|note| {
            Some(crate::Problem { reason: sentence(note.locked, &self.listed(note, &around, &records))?, path: note.path.clone() })
        }).collect();
        for (at, record) in &records {
            let Some(record) = record else {
                found.push(crate::Problem { path: String::new(), reason: format!("The record of a lock cannot be read: {}.", at.display()) });
                continue;
            };
            // Its note cannot be read, so only the record can say.
            if !around.notes.iter().any(|n| n.id == record.after || n.id == record.before) {
                found.extend(sentence(!record.unlock, &self.leftovers(record)).map(|reason| crate::Problem { path: String::new(), reason }));
            }
        }
        found
    }
}

fn sentence(locked: bool, left: &[String]) -> Option<String> {
    let start = if locked { "This note is locked, but these are still readable" } else { "This note is unlocked, but these are still sealed" };
    (!left.is_empty()).then(|| format!("{start}: {}.", left.join(", ")))
}

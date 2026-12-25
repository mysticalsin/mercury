//! Deleting moves files to `.rain/trash` inside the vault, where they stay until a person
//! restores or empties them. Nothing else in Mercury removes a person's file.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::crypto::{Keys, is_bound, is_sealed};
use crate::files::{ReadError, Reader, away, settings};
use crate::places;
use crate::format::*;
use crate::lock::sha;
use crate::vault::{WorkspaceVault, new_id, now, taken};

const TRASH: &str = ".rain/trash";
/// The ids of notes that were deleted for good.
const PURGED: &str = ".rain/purged";

type Result<T> = std::result::Result<T, FormatError>;

/// An attachment as it was, under the id it has while its note is locked.
pub(crate) type Was = (String, NoteAttachment);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashItem {
    pub id: String,
    /// note, task, meeting, orb, view, template or attachment. A record that cannot be read is
    /// "damaged", or "away" while it is only in the cloud.
    pub kind: String,
    pub title: String,
    /// Where it was, relative to the vault.
    pub path: String,
    pub deleted_at: String,
    /// "you", or the name of the app whose sync removed it.
    pub deleted_by: String,
    /// Original paths. Each is stored in the item's folder under its position in this list.
    files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attachment: Option<(String, NoteAttachment)>,
    /// The id of a deleted note, whose older versions go when it is deleted for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    /// What a sealed attachment was, encrypted with the passphrase that sealed it, so that its
    /// name stays with it however often its note is locked and unlocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    was: Option<String>,
    /// The note id that a sealed attachment and its `was` are bound to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bound: Option<String>,
    /// Why the record of this item cannot be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

impl TrashItem {
    /// Names every file the item takes along.
    pub(crate) fn hold(&mut self, files: Vec<String>) {
        self.files = files;
    }

    /// The note a deleted attachment belonged to.
    pub(crate) fn attached_to(&self) -> Option<&str> {
        self.attachment.as_ref().map(|(note, _)| note.as_str())
    }

    /// Whether this is that attachment of that note, with its file here in the trash.
    pub(crate) fn holds(&self, note: &str, file: &str) -> bool {
        !self.files.is_empty() && self.attachment.as_ref().is_some_and(|(of, attachment)| of == note && attachment.id == file)
    }

    pub(crate) fn attached_file(&self) -> Option<&str> {
        self.attachment.as_ref().map(|(_, file)| file.id.as_str())
    }

    /// Whether a lock sealed this, told by the name the lock gave it, so that one whose content
    /// is damaged is still known.
    pub(crate) fn sealed_by_lock(&self) -> bool {
        self.title == crate::lock::FILE && self.attached_file().is_some_and(|file| self.path.ends_with(&format!("/{file}.locked")))
    }

    /// The same, sealed since its name has been kept with it: what it holds is not readable text,
    /// whatever has happened to it.
    pub(crate) fn kept_sealed(&self) -> bool {
        self.sealed_by_lock() && self.was.is_some()
    }

    /// Where the content of a deleted attachment is.
    pub(crate) fn content(&self) -> String {
        format!("{TRASH}/{}/0", self.id)
    }

    pub(crate) fn deleted_note(&self) -> Option<&str> {
        self.note.as_deref()
    }
}

/// A new form of a trashed file is written beside the old one and takes its place in one step.
const SEALED: &str = "0.sealed";
const OPENED: &str = "0.open";

/// A trashed file that a lock or an unlock changes: its record as it will be, and the hash of its
/// content before and after. The new content is written beside the old one first.
#[derive(Serialize, Deserialize)]
pub(crate) struct Swap {
    pub item: TrashItem,
    pub was: String,
    pub now: String,
    /// The temporary file of the record.
    pub temp: String,
}

/// A change to make, and the new content when it has one.
pub(crate) type Turn = (Swap, Option<Vec<u8>>);

/// A change a lock makes, and what its new content holds, to be checked against.
type Sealing = (Turn, Vec<u8>);

fn turn(item: TrashItem, was: &[u8], new: Option<Vec<u8>>) -> Turn {
    let temp = temp_beside(&format!("{TRASH}/{}/item.json", item.id));
    let (was, now) = (sha(was), sha(new.as_deref().unwrap_or(was)));
    (Swap { item, was, now, temp }, new)
}

/// Where the new content of a trashed file waits for its note to be written.
pub(crate) fn new_form(item: &TrashItem, unlock: bool) -> String {
    format!("{TRASH}/{}/{}", item.id, if unlock { OPENED } else { SEALED })
}

impl WorkspaceVault {
    /// Moves the files of an item into the trash. A file in `shared` belongs to another note
    /// as well, so the trash gets a copy of it.
    pub(crate) fn discard(&self, mut item: TrashItem, shared: &HashSet<String>) -> Result<TrashItem> {
        if item.files.iter().any(|rel| away(&self.root().join(rel))) {
            return Err(FormatError::Unavailable("This item is still in the cloud, not on this computer. Download it in Finder, then delete it.".into()));
        }
        let there = |rel: &String| safe_join(self.root(), rel).is_ok_and(|p| p.exists());
        // An attachment that is gone already can still be taken off its note.
        if item.kind != "attachment" && !item.files.first().is_some_and(there) {
            return Err(FormatError::Unavailable("This file could not be moved to the trash. Nothing was deleted.".into()));
        }
        item.files.retain(there);
        // Checked before anything is written: a link must not take the move outside the vault.
        for rel in &item.files {
            self.inside(rel)?;
        }
        let folder = self.root().join(TRASH).join(&item.id);
        let text = serde_json::to_vec_pretty(&item).map_err(|e| FormatError::Validation(e.to_string()))?;
        atomic_write(&folder.join("item.json"), &text)?;
        for (place, rel) in item.files.iter().enumerate() {
            let from = self.inside(rel)?;
            if shared.contains(rel) {
                fs::copy(&from, folder.join(place.to_string()))?;
                continue;
            }
            crate::format::step();
            fs::rename(&from, folder.join(place.to_string()))?;
            // An empty attachment folder has no further use. A folder in use is refused.
            if rel.starts_with("Attachments/") {
                let _ = from.parent().map(fs::remove_dir);
            }
            self.forget(rel);
            places::prune(self.root(), rel.rsplit_once('/').map_or("", |p| p.0));
        }
        Ok(item)
    }

    pub(crate) fn entry(&self, kind: &str, title: &str, path: &str, by: &str) -> TrashItem {
        TrashItem {
            id: new_id("trash"),
            kind: kind.into(),
            title: title.into(),
            path: path.into(),
            deleted_at: now(),
            deleted_by: by.into(),
            files: vec![path.to_string()],
            attachment: None,
            note: None,
            was: None,
            bound: None,
            problem: None,
        }
    }

    /// Moves one file that was deleted on another computer into the trash. The caller holds the
    /// lock. It names no note, since the same note may live on under another file name.
    pub(crate) fn trash_file(&self, rel: &str) -> Result<()> {
        let title = Path::new(rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.discard(self.entry("file", &title, rel, "another of your computers"), &HashSet::new()).map(drop)
    }

    /// Keeps a copy of a file that is about to be replaced by another computer's. The caller holds
    /// the lock.
    pub(crate) fn trash_copy(&self, rel: &str) -> Result<()> {
        let title = Path::new(rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.discard(self.entry("file", &title, rel, "another of your computers"), &HashSet::from([rel.to_string()])).map(drop)
    }

    /// The ids of the notes that are deleted: in the trash, or removed from it for good.
    pub fn deleted_notes(&self) -> Vec<String> {
        let purged = fs::read_to_string(self.root().join(PURGED)).unwrap_or_default();
        let trashed = self.list_trash().into_iter().filter(|item| item.kind == "note").filter_map(|item| item.note);
        purged.lines().map(str::to_string).chain(trashed).collect()
    }

    pub fn delete_note(&self, id: &str) -> Result<bool> {
        self.trash_note(id, "you")
    }

    pub(crate) fn trash_note(&self, id: &str, by: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let note = match self.note(id) {
            Err(FormatError::NotFound(_)) => return Ok(false),
            note => note?,
        };
        let mut item = self.entry("note", &note.title, &note.path, by);
        item.files.extend(note.attachments.iter().map(|f| f.path.clone()));
        item.note = Some(note.id.clone());
        self.discard(item, &self.files_of_others(&note.path)).map(|_| true)
    }

    pub fn delete_task(&self, id: &str) -> Result<bool> {
        self.trash_task(id, "you")
    }

    pub(crate) fn trash_task(&self, id: &str, by: &str) -> Result<bool> {
        let _lock = self.lock()?;
        match self.task(id) {
            Err(FormatError::NotFound(_)) => Ok(false),
            task => {
                let task = task?;
                self.discard(self.entry("task", &task.title, &task.path, by), &HashSet::new()).map(|_| true)
            }
        }
    }

    pub fn delete_meeting(&self, id: &str) -> Result<bool> {
        let _lock = self.lock()?;
        match self.meeting(id) {
            Err(FormatError::NotFound(_)) => Ok(false),
            meeting => {
                let meeting = meeting?;
                let mut item = self.entry("meeting", &meeting.title, &meeting.path, "you");
                // What was said, with its times, goes where the note goes.
                item.files.extend(crate::transcript::file_of(&meeting.id));
                self.discard(item, &HashSet::new()).map(|_| true)
            }
        }
    }

    pub fn delete_locked_meeting(&self, id: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let Some(path) = crate::meetings::lock::file_of(id).filter(|path| self.root().join(path).is_file()) else { return Ok(false) };
        self.discard(self.entry("meeting", "Locked meeting", &path, "you"), &HashSet::new()).map(|_| true)
    }

    /// Moves an orb with its memory and run receipts to the trash.
    pub fn delete_orb(&self, id: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let Some(orb) = self.load_orbs().0.into_iter().find(|o| o.id == id) else { return Ok(false) };
        self.discard(self.entry("orb", &orb.name, &format!("Orbs/{}", orb.folder), "you"), &HashSet::new()).map(|_| true)
    }

    pub fn delete_view(&self, id: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let Some(view) = self.load_saved_views().into_iter().find(|v| v.id == id) else { return Ok(false) };
        self.discard(self.entry("view", &view.title, &format!("Views/{}.yaml", view.slug), "you"), &HashSet::new()).map(|_| true)
    }

    pub fn delete_template(&self, name: &str) -> Result<bool> {
        let _lock = self.lock()?;
        if !self.templates()?.iter().any(|known| known == name) {
            return Ok(false);
        }
        let path = format!("{}/{name}.md", crate::templates::FOLDER);
        self.discard(self.entry("template", name, &path, "you"), &HashSet::new()).map(|_| true)
    }

    pub fn delete_attachment(&self, note_id: &str, file_id: &str) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(note_id)?;
        let Some(place) = note.attachments.iter().position(|f| f.id == file_id) else {
            return Err(FormatError::NotFound("This attachment no longer exists.".into()));
        };
        // It could not be moved to the trash, so it is not taken off the note either.
        if places::is_away(&safe_join(self.root(), &note.attachments[place].path)?) {
            return Err(FormatError::Unavailable("This file is still in the cloud, not on this computer. Download it in Finder, then delete it.".into()));
        }
        self.unchanged(&note.path)?;
        let file = note.attachments.remove(place);
        note.updated = now();
        let mut item = self.entry("attachment", &file.name, &file.path, "you");
        item.attachment = Some((note.id.clone(), file));
        // Into the trash first: a stop in between leaves the file named on its note and in the
        // trash, never on neither.
        self.discard(item, &self.files_of_others(&note.path))?;
        crate::format::step();
        self.put_note(&note)
    }

    /// Every item of the trash, or an error when one cannot be read: it may hold a file of the
    /// note that is about to be locked or unlocked.
    pub(crate) fn readable_trash(&self) -> Result<Vec<TrashItem>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.root().join(TRASH)).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let item = settings::<TrashItem>(&entry.path().join("item.json"))
                .map_err(|why| FormatError::Unavailable(format!("An item in the trash cannot be read (.rain/trash/{name}), so nothing was changed. {why}")));
            if entry.path().is_dir() {
                out.extend(item?.filter(|item| item.id == name));
            }
        }
        Ok(out)
    }

    /// Every item, newest first. A record that cannot be read is listed too, so that a person
    /// can see it and remove it: it stops every note from being locked.
    pub fn list_trash(&self) -> Vec<TrashItem> {
        let folders = fs::read_dir(self.root().join(TRASH)).into_iter().flatten().flatten();
        let mut out: Vec<TrashItem> = folders.filter(|f| f.path().is_dir()).filter_map(|f| self.record(&f.path())).collect();
        out.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        out
    }

    fn record(&self, folder: &Path) -> Option<TrashItem> {
        let name = folder.file_name()?.to_string_lossy().into_owned();
        let (kind, why) = match Reader::default().read(&folder.join("item.json")) {
            Ok(content) => match serde_json::from_slice::<TrashItem>(&content) {
                // The id is used as a path, and a vault can come from somewhere else.
                Ok(item) => return Some(item).filter(|item| item.id == name),
                Err(_) => ("damaged", "The record of this item is damaged. While it is here, no note can be locked.".to_string()),
            },
            Err(ReadError::Gone) => return None,
            Err(ReadError::Skipped(reason)) => ("away", reason),
        };
        let mut item = self.entry(kind, "An item that cannot be read", &format!("{TRASH}/{name}"), "");
        let changed = fs::metadata(folder).and_then(|m| m.modified()).ok();
        item.deleted_at = changed.map(|at| chrono::DateTime::<chrono::Utc>::from(at).to_rfc3339()).unwrap_or_default();
        item.id = name;
        item.files.clear();
        item.problem = Some(why);
        Some(item)
    }

    fn trashed(&self, id: &str) -> Result<TrashItem> {
        self.list_trash().into_iter().find(|t| t.id == id).ok_or_else(|| FormatError::NotFound("This item is no longer in the trash.".into()))
    }

    /// Whether a deleted attachment is sealed: by a lock of this version, or by an earlier one,
    /// which kept it under its own name.
    pub(crate) fn trash_sealed(&self, item: &TrashItem) -> bool {
        item.sealed_by_lock() || item.path.ends_with(".locked") && fs::read(self.root().join(item.content())).is_ok_and(|content| is_sealed(&content))
    }

    /// Puts an item back where it was, beside anything that has taken its name since.
    pub fn restore(&self, id: &str) -> Result<TrashItem> {
        let _lock = self.lock()?;
        let mut item = self.trashed(id)?;
        if let Some(why) = &item.problem {
            return Err(FormatError::Unavailable(why.clone()));
        }
        let owner = match &item.attachment {
            Some((note, _)) => {
                let note = self.note(note).map_err(|_| FormatError::Conflict("The note this file belonged to is gone. Restore the note first.".into()))?;
                if note.locked != self.trash_sealed(&item) {
                    return Err(FormatError::Conflict("The note this file belonged to was locked or unlocked since. Change it back first.".into()));
                }
                Some(note)
            }
            None => None,
        };
        let folder = self.root().join(TRASH).join(&item.id);
        if (0..item.files.len()).any(|place| away(&folder.join(place.to_string()))) {
            return Err(FormatError::Unavailable("This item is still in the cloud, not on this computer. Download the vault folder in Finder, then restore it.".into()));
        }
        let there = |place: usize| folder.join(place.to_string()).exists();
        if !item.files.is_empty() && !(0..item.files.len()).any(there) {
            return Err(FormatError::Unavailable("The file of this item is not in the trash, so nothing was restored.".into()));
        }
        let complete = (0..item.files.len()).all(there);
        // What an unlock that stopped had written beside the sealed file.
        remove_if_there(&folder.join(OPENED))?;
        for (place, rel) in item.files.clone().iter().enumerate() {
            let kept = folder.join(place.to_string());
            if !kept.exists() {
                continue;
            }
            let mut rel = rel.clone();
            // A folder that has become a link could lead out of the vault.
            if let Some((dir, name)) = rel.rsplit_once('/')
                && let Some(below) = dir.strip_prefix("Notes/")
                && places::spelled(self.root(), "Notes".into(), &below.split('/').collect::<Vec<_>>()).is_none()
            {
                rel = format!("Notes/{name}");
            }
            if taken(&self.root().join(&rel)) {
                rel = beside(self.root(), &rel);
            }
            // Never through a link that leads out of the vault.
            let target = self.inside(&rel)?;
            fs::create_dir_all(target.parent().expect("a file in a folder"))?;
            places::rename_new(&kept, &target)?;
            if place == 0 {
                item.path = rel;
            }
        }
        if let (Some(mut note), Some((_, mut file))) = (owner, item.attachment.clone()) {
            file.path = item.path.clone();
            note.attachments.retain(|f| f.id != file.id);
            note.attachments.push(file);
            note.updated = now();
            self.put_note(&note)?;
        }
        // What was not here may still arrive.
        if complete {
            fs::remove_dir_all(&folder)?;
        }
        self.sync_index()?;
        Ok(item)
    }

    /// The files of a note that are in the trash, encrypted, for when the note is locked. Nothing
    /// is changed here. Returns each file as it was, under the id it gets, and what to change.
    pub(crate) fn seal_trashed(&self, note: &str, new_owner: &str, keys: &Keys, earlier: bool) -> Result<(Vec<Was>, Vec<Sealing>)> {
        let (mut were, mut turns) = (Vec::new(), Vec::new());
        for mut item in self.readable_trash()? {
            let (title, kept) = (item.title.clone(), item.kept_sealed());
            let Some((owner, file)) = &mut item.attachment else { continue };
            if owner != note {
                continue;
            }
            let content = match Reader::default().read(&self.root().join(TRASH).join(&item.id).join("0")) {
                Ok(content) => content,
                Err(ReadError::Gone) => continue,
                Err(ReadError::Skipped(reason)) => return Err(FormatError::Unavailable(format!("A deleted file of this note is in the trash and cannot be encrypted. {reason}"))),
            };
            // One that stayed sealed only follows its note to a new id.
            if kept || title == crate::lock::FILE && is_sealed(&content) {
                // Not from a twin of this note that is locked and keeps them.
                if owner != new_owner && !self.load_notes().iter().any(|n| n.locked && n.sealed_meta.is_some() && crate::lock::lock_id(n) == note) {
                    *owner = new_owner.to_string();
                    turns.push((turn(item, &content, None), Vec::new()));
                }
                continue;
            }
            let mut was = file.clone();
            // An item under its own name was left sealed by an earlier version: that layer is
            // taken off here, so that a second one is not put around it.
            let own_name = title != crate::lock::FILE && item.path.ends_with(".locked");
            let inner = crate::lock::unwrapped(keys, new_owner, &was.id, earlier || own_name, &content);
            if inner.is_some() {
                was.path = was.path.trim_end_matches(".locked").to_string();
            }
            let neutral = crate::lock::hide(file, new_owner) + ".locked";
            file.path = neutral.clone();
            *owner = new_owner.to_string();
            let id = file.id.clone();
            were.push((id.clone(), was.clone()));
            (item.title, item.path, item.files) = (crate::lock::FILE.into(), neutral.clone(), vec![neutral]);
            let seal = |field: String, content: &[u8]| keys.seal(new_owner, &field, content).map_err(FormatError::Validation);
            item.was = Some(seal(format!("was/{id}"), serde_yaml_ng::to_string(&was)?.as_bytes())?);
            item.bound = Some(new_owner.to_string());
            let holds = inner.unwrap_or_else(|| content.clone());
            let sealed = seal(format!("file/{id}"), &holds)?.into_bytes();
            turns.push((turn(item, &content, Some(sealed)), holds));
        }
        Ok((were, turns))
    }

    /// The deleted files of a note that is being unlocked, as they will be. Nothing is changed.
    /// One that does not decrypt stays sealed, and one that cannot be read is an error.
    pub(crate) fn open_trashed(&self, owners: &[String], open_id: &str, were: &[Was], keys: &Keys, bound: &str) -> Result<Vec<Turn>> {
        let mut turns = Vec::new();
        for mut item in self.readable_trash()? {
            let Some((owner, file)) = item.attachment.clone().filter(|(owner, _)| owners.contains(owner)) else { continue };
            let sealed = match Reader::default().read(&self.root().join(TRASH).join(&item.id).join("0")) {
                Ok(sealed) => sealed,
                Err(ReadError::Gone) => continue,
                Err(ReadError::Skipped(reason)) => return Err(FormatError::Unavailable(format!("A deleted file of this note cannot be read. {reason}"))),
            };
            let text = std::str::from_utf8(&sealed).ok().filter(|_| is_sealed(&sealed));
            let first = text.is_some_and(|text| !is_bound(text));
            // An earlier version kept a deleted file sealed under its own name.
            let own_name = item.title != crate::lock::FILE;
            if own_name && !(first && item.path.ends_with(".locked")) {
                continue;
            }
            let at = item.bound.clone().unwrap_or_else(|| bound.to_string());
            let open = |field: String, sealed: &str| keys.open(&at, &field, sealed).ok();
            let kept = item.was.as_deref().and_then(|was| open(format!("was/{}", file.id), was)).and_then(|text| serde_yaml_ng::from_slice::<NoteAttachment>(&text).ok());
            let recorded = || were.iter().find(|(own, _)| *own == file.id).map(|(_, was)| was.clone());
            let was = kept.or_else(recorded).or_else(|| own_name.then(|| file.clone()));
            let plain = item.was.is_none() && text.is_none() && was.as_ref().is_some_and(|was| crate::lock::moved_in_clear(was, &sealed));
            let content = if plain { Some(sealed.clone()) } else { text.and_then(|text| open(format!("file/{}", file.id), text)) };
            match (was, content) {
                (Some(mut was), Some(content)) => {
                    if first {
                        was.path = was.path.trim_end_matches(".locked").to_string();
                    }
                    // What the encrypted record names can only be a place of this note.
                    let folder = format!("Attachments/{}/", safe_filename(open_id, "note"));
                    let allowed = safe_join(self.root(), &was.path).is_ok() && (was.path.starts_with("Notes/") || was.path.starts_with(&folder));
                    if !allowed {
                        was.path = format!("{folder}{}-{}", safe_filename(&was.id, "att"), safe_filename(&was.name, "attachment"));
                    }
                    (item.title, item.path, item.files) = (was.name.clone(), was.path.clone(), vec![was.path.clone()]);
                    (item.was, item.bound) = (None, None);
                    item.attachment = Some((open_id.to_string(), was));
                    let new = (content != sealed).then_some(content);
                    turns.push(turn(item, &sealed, new));
                }
                // It follows its note, so that it is reported and keeps its name for later.
                (was, _) if owner != open_id || (item.was.is_none() && was.is_some()) => {
                    if let (None, Some(was)) = (&item.was, was) {
                        let text = serde_yaml_ng::to_string(&was)?;
                        item.was = Some(keys.seal(&at, &format!("was/{}", file.id), text.as_bytes()).map_err(FormatError::Validation)?);
                    }
                    item.bound = Some(at.clone());
                    item.attachment = Some((open_id.to_string(), file));
                    turns.push(turn(item, &sealed, None));
                }
                _ => {}
            }
        }
        Ok(turns)
    }

    /// Puts the new content of a trashed file in its place, after its note was written. Doing it
    /// twice is harmless.
    pub(crate) fn swap(&self, unlock: bool, swap: &Swap) -> Result<()> {
        let folder = self.root().join(TRASH).join(&swap.item.id);
        if !folder.is_dir() {
            return Ok(());
        }
        let holds = |path: &Path| fs::read(path).ok().map(|c| sha(&c));
        let (old, new) = (folder.join("0"), self.root().join(new_form(&swap.item, unlock)));
        if swap.was != swap.now && holds(&new).as_ref() == Some(&swap.now) && holds(&old).is_none_or(|of| of == swap.was) {
            self.sync_folder(&swap.item.content())?;
            crate::format::step();
            fs::rename(&new, &old)?;
        }
        if holds(&old).as_ref() != Some(&swap.now) {
            return Err(FormatError::Unavailable("it changed meanwhile".into()));
        }
        let text = serde_json::to_vec_pretty(&swap.item).map_err(|e| FormatError::Validation(e.to_string()))?;
        atomic_through(&safe_join(self.root(), &swap.temp)?, &folder.join("item.json"), &text, false)
    }

    /// Removes for good what the trash holds of a note that is locked now, in the open: earlier
    /// forms of its file and the open files that were attached to it. `ids` are what the note is
    /// or was known by, `path` is where its file was. The caller holds the lock or is alone here.
    pub(crate) fn drop_open_copies(&self, ids: &[&str], path: &str) {
        let folder_of = |path: &str| places::key(path.rsplit_once('/').map_or("", |p| p.0));
        let own: Vec<String> = ids.iter().map(|id| places::key(&format!("Attachments/{}/", safe_filename(id, "note")))).collect();
        for item in self.list_trash() {
            if item.kind == "away" || item.problem.is_some() {
                continue;
            }
            // The first file says whose an item is: a note takes its attachments with it.
            let dir = self.root().join(TRASH).join(&item.id);
            let (Some(rel), Ok(content)) = (item.files.first(), fs::read(dir.join("0"))) else { continue };
            let open = if own.iter().any(|one| places::key(rel).starts_with(one.as_str())) {
                !is_sealed(&content) && !rel.ends_with(".locked")
            } else if let (Ok(text), true) = (std::str::from_utf8(&content), rel.to_ascii_lowercase().ends_with(".md")) {
                let stem = Path::new(rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let note = crate::vault::parse_note(rel, &stem, text, Default::default);
                let id = crate::lock::lock_id(&note);
                // An id made from the name says which note this is only in the same folder.
                !note.locked && ids.contains(&id) && (id != crate::slugify(&stem) || folder_of(rel) == folder_of(path))
            } else {
                false
            };
            if open {
                let _ = fs::remove_dir_all(dir);
            }
        }
    }

    /// Deletes one item for good.
    pub fn purge(&self, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        let item = self.trashed(id)?;
        if item.kind == "away" {
            return Err(FormatError::Unavailable("This item is still in the cloud, not on this computer, so it was not deleted.".into()));
        }
        fs::remove_dir_all(self.root().join(TRASH).join(&item.id))?;
        if let Some(note) = &item.note {
            // Kept, so that putting back an older backup does not bring the note back.
            let list = self.root().join(PURGED);
            let mut lines = fs::read_to_string(&list).unwrap_or_default();
            lines.push_str(note);
            lines.push('\n');
            atomic_write(&list, lines.as_bytes())?;
        }
        // Its older versions go too, unless the note is also somewhere else.
        if let Some(note) = item.note
            && self.note(&note).is_err()
            && !self.list_trash().iter().any(|other| other.note.as_ref() == Some(&note))
        {
            self.drop_versions(&note)?;
        }
        Ok(())
    }

    /// Deletes everything that is on this computer.
    pub fn empty_trash(&self) -> Result<usize> {
        let mut items = self.list_trash();
        items.retain(|item| item.kind != "away");
        items.iter().try_for_each(|item| self.purge(&item.id))?;
        Ok(items.len())
    }
}

fn remove_if_there(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// A free path next to one that is taken: `Plan 2.md` for `Plan.md`.
fn beside(root: &Path, rel: &str) -> String {
    let (stem, ending) = match rel.rsplit_once('.') {
        Some((stem, ending)) if !ending.contains('/') => (stem, format!(".{ending}")),
        _ => (rel, String::new()),
    };
    (2..).map(|n| format!("{stem} {n}{ending}")).find(|rel| !taken(&root.join(rel))).expect("an endless range")
}

//! Deleting moves files to `.rain/trash` inside the vault, where they stay until a person
//! restores or empties them. Nothing else in Mercury removes a person's file.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::crypto;
use crate::files::{ReadError, Reader, away, settings};
use crate::places;
use crate::format::*;
use crate::vault::{WorkspaceVault, new_id, now, taken};

const TRASH: &str = ".rain/trash";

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
    /// Why the record of this item cannot be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// A new form of a trashed file is written beside the old one and takes its place in one step.
const SEALED: &str = "0.sealed";
const OPENED: &str = "0.open";

fn settle(folder: &Path, new: &str) -> std::io::Result<()> {
    match fs::rename(folder.join(new), folder.join("0")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

impl WorkspaceVault {
    /// Moves the files of an item into the trash. A file in `shared` belongs to another note
    /// as well, so the trash gets a copy of it.
    fn discard(&self, mut item: TrashItem, shared: &HashSet<String>) -> Result<TrashItem> {
        if item.files.iter().any(|rel| away(&self.root().join(rel))) {
            return Err(FormatError::Unavailable("This item is still in the cloud, not on this computer. Download it in Finder, then delete it.".into()));
        }
        let there = |rel: &String| safe_join(self.root(), rel).is_ok_and(|p| p.exists());
        // An attachment that is gone already can still be taken off its note.
        if item.kind != "attachment" && !item.files.first().is_some_and(there) {
            return Err(FormatError::Unavailable("This file could not be moved to the trash. Nothing was deleted.".into()));
        }
        item.files.retain(there);
        let folder = self.root().join(TRASH).join(&item.id);
        let text = serde_json::to_vec_pretty(&item).map_err(|e| FormatError::Validation(e.to_string()))?;
        atomic_write(&folder.join("item.json"), &text)?;
        for (place, rel) in item.files.iter().enumerate() {
            let from = safe_join(self.root(), rel)?;
            if shared.contains(rel) {
                fs::copy(&from, folder.join(place.to_string()))?;
                continue;
            }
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

    fn entry(&self, kind: &str, title: &str, path: &str, by: &str) -> TrashItem {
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
            problem: None,
        }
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
                self.discard(self.entry("meeting", &meeting.title, &meeting.path, "you"), &HashSet::new()).map(|_| true)
            }
        }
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
        let file = note.attachments.remove(place);
        note.updated = now();
        let saved = self.put_note(&note)?;
        let mut item = self.entry("attachment", &file.name, &file.path, "you");
        item.attachment = Some((note.id, file));
        self.discard(item, &self.files_of_others(""))?;
        Ok(saved)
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
                if note.locked != item.path.ends_with(".locked") {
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
            let target = safe_join(self.root(), &rel)?;
            fs::create_dir_all(target.parent().expect("a file in a folder"))?;
            places::rename_new(&kept, &target)?;
            if place == 0 {
                item.path = rel;
            }
        }
        if let (Some(mut note), Some((_, mut file))) = (owner, item.attachment.clone()) {
            file.path = item.path.clone();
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

    /// Encrypts the files of a note that are in the trash, for when the note itself is locked.
    /// Nothing is replaced yet: the encrypted form is written beside the readable one, and
    /// [`Self::commit_sealed_trash`] takes its place once the note is locked. Returns each file as
    /// it was, under the id it gets, and the items as they are to be.
    pub(crate) fn seal_trashed(&self, note: &str, new_owner: &str, passphrase: &str) -> Result<(Vec<Was>, Vec<TrashItem>)> {
        let (mut were, mut items) = (Vec::new(), Vec::new());
        for mut item in self.readable_trash()? {
            let Some((owner, file)) = &mut item.attachment else { continue };
            // One that is sealed already keeps the record of what it was.
            if owner == note && item.title == crate::lock::FILE {
                remove_if_there(&self.root().join(TRASH).join(&item.id).join(OPENED))?;
            }
            if owner != note || item.title == crate::lock::FILE {
                continue;
            }
            let folder = self.root().join(TRASH).join(&item.id);
            let content = match Reader::default().read(&folder.join("0")) {
                Ok(content) => content,
                Err(ReadError::Gone) => continue,
                Err(ReadError::Skipped(reason)) => return Err(FormatError::Unavailable(format!("A deleted file of this note is in the trash and cannot be encrypted. {reason}"))),
            };
            let was = file.clone();
            let neutral = crate::lock::hide(file, new_owner) + ".locked";
            file.path = neutral.clone();
            *owner = new_owner.to_string();
            were.push((file.id.clone(), was.clone()));
            (item.title, item.path, item.files) = (crate::lock::FILE.into(), neutral.clone(), vec![neutral]);
            let sealed = if was.path.ends_with(".locked") { content } else { crypto::encrypt_bytes(&content, passphrase).map_err(FormatError::Validation)?.into_bytes() };
            atomic_write(&folder.join(SEALED), &sealed)?;
            items.push(item);
        }
        Ok((were, items))
    }

    /// Puts the encrypted form of trashed files in the place of the readable one.
    pub(crate) fn commit_sealed_trash(&self, items: &[TrashItem]) -> Result<()> {
        for item in items {
            let folder = self.root().join(TRASH).join(&item.id);
            if !folder.join(SEALED).exists() {
                continue;
            }
            // The record first, which still holds the name, then the readable content goes.
            self.save_item(&folder, item)?;
            settle(&folder, SEALED)?;
            for entry in fs::read_dir(&folder)?.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".tmp") || name == OPENED {
                    fs::remove_file(entry.path())?;
                }
            }
        }
        Ok(())
    }

    fn save_item(&self, folder: &Path, item: &TrashItem) -> Result<()> {
        atomic_write(&folder.join("item.json"), &serde_json::to_vec_pretty(item).map_err(|e| FormatError::Validation(e.to_string()))?)
    }

    /// The deleted files of a note that is being unlocked, as they will be: each item with its
    /// readable content. Nothing is changed. One that does not decrypt is left out and stays
    /// sealed, and one that cannot be read is an error.
    pub(crate) fn open_trashed(&self, owners: &[String], open_id: &str, were: &[(String, NoteAttachment)], passphrase: &str) -> Result<Vec<(TrashItem, Vec<u8>)>> {
        let mut found = Vec::new();
        for mut item in self.readable_trash()? {
            let Some((owner, file)) = &item.attachment else { continue };
            let Some((_, was)) = were.iter().find(|(own, _)| owners.contains(owner) && *own == file.id) else { continue };
            let sealed = match Reader::default().read(&self.root().join(TRASH).join(&item.id).join("0")) {
                Ok(sealed) => sealed,
                Err(ReadError::Gone) => continue,
                Err(ReadError::Skipped(reason)) => return Err(FormatError::Unavailable(format!("A deleted file of this note cannot be read. {reason}"))),
            };
            let Some(content) = std::str::from_utf8(&sealed).ok().and_then(|sealed| crypto::decrypt_bytes(sealed, passphrase).ok()) else { continue };
            let mut was = was.clone();
            was.path = was.path.trim_end_matches(".locked").to_string();
            (item.title, item.path, item.files) = (was.name.clone(), was.path.clone(), vec![was.path.clone()]);
            item.attachment = Some((open_id.to_string(), was));
            found.push((item, content));
        }
        Ok(found)
    }

    /// Writes the readable content beside the sealed one, which stays.
    pub(crate) fn open_beside(&self, items: &[(TrashItem, Vec<u8>)]) -> Result<()> {
        for (item, content) in items {
            atomic_write(&self.root().join(TRASH).join(&item.id).join(OPENED), content)?;
        }
        Ok(())
    }

    /// The readable content takes the place of the sealed one, once the note is unlocked.
    pub(crate) fn keep_opened(&self, item: &TrashItem) -> Result<()> {
        let folder = self.root().join(TRASH).join(&item.id);
        if folder.is_dir() {
            settle(&folder, OPENED)?;
            self.save_item(&folder, item)?;
        }
        Ok(())
    }

    /// Removes it again, when the note stayed locked.
    pub(crate) fn drop_opened(&self, item: &TrashItem) -> Result<()> {
        let folder = self.root().join(TRASH).join(&item.id);
        remove_if_there(&folder.join(OPENED))?;
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().ends_with(".tmp") {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Deletes one item for good.
    pub fn purge(&self, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        let item = self.trashed(id)?;
        if item.kind == "away" {
            return Err(FormatError::Unavailable("This item is still in the cloud, not on this computer, so it was not deleted.".into()));
        }
        fs::remove_dir_all(self.root().join(TRASH).join(&item.id))?;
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

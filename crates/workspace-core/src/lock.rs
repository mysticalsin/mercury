//! Locking a note. Its text, title, typed tags, other properties and attachment names are
//! encrypted and its files get names that say nothing, so the disk tells only that a locked
//! note is there.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::files::{Reader, list};
use crate::trash::TrashItem;
use crate::format::*;
use crate::links::{extract_inline_tags, extract_wikilinks};
use crate::vault::{LOCKED_BODY, WorkspaceVault, new_id, now, taken};
use crate::{connectors, crypto, places};

mod edit;
pub use edit::LockedEdit;

const TITLE: &str = "Locked note";
pub(crate) const FILE: &str = "Locked file";
/// What a lock that is under way still has to do, kept on this computer: `locking-<id>.json`.
const PENDING: &str = "locking-";
/// The same as the version before wrote it: only the id of the note.
const PENDING_BEFORE: &str = "locking.txt";
/// The files this computer has sealed, so that one that comes back is known again.
const SEALED: &str = "sealed.json";
/// What an unlock that is under way has made, kept on this computer: `unlocking-<id>.json`.
const OPENING: &str = "unlocking-";
const STILL_LOCKED: &str = " (still locked)";

type Result<T> = std::result::Result<T, FormatError>;

/// Everything besides the text that a locked note keeps to itself.
#[derive(Default, Serialize, Deserialize)]
struct Hidden {
    id: String,
    /// The name of the note's file, without its ending.
    stem: String,
    title: String,
    aliases: Vec<String>,
    tags: Vec<String>,
    extra: Extra,
    source_ref: Option<String>,
    /// Each attachment as it was, under the id it has while locked.
    files: Vec<(String, NoteAttachment)>,
}

/// Everything of a lock that follows the writing of the note.
#[derive(Serialize, Deserialize)]
struct Pending {
    /// The ids of the note, locked and before.
    id: String,
    was: String,
    /// The note's file before, without its ending, and its directory.
    stem: String,
    folder: String,
    reference: Option<String>,
    /// The readable attachments.
    remove: Vec<Plain>,
    trash: Vec<TrashItem>,
}

/// What an unlock makes, written down before it makes any of it. Until the note is written
/// unlocked, the encrypted files stay and all of this can be taken away again.
#[derive(Serialize, Deserialize)]
struct Opening {
    /// The ids of the note, locked and open.
    locked: String,
    id: String,
    /// The readable attachments it creates.
    created: Vec<Plain>,
    /// The encrypted attachments that go once the note is open.
    sealed: Vec<String>,
    /// The deleted files as they will be, each written beside its encrypted form first.
    trash: Vec<TrashItem>,
}

/// A readable file that was sealed: only exactly this one is ever removed.
#[derive(Clone, Serialize, Deserialize)]
struct Plain {
    /// Where it was. Not kept once it is gone, as it may name what the note hides.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    path: String,
    /// What recognises that place after it: `salt:digest`.
    #[serde(default)]
    at: String,
    /// Where its encrypted form is.
    sealed: String,
    size: u64,
    sha: String,
    modified: u64,
}

fn modified(found: &fs::Metadata) -> u64 {
    found.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

fn sha(content: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, content).as_ref().iter().map(|b| format!("{b:02x}")).collect()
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

fn invalid<T>(why: &str) -> Result<T> {
    Err(FormatError::Validation(why.into()))
}

/// The name of a locked note's file says nothing but the end of its id.
fn neutral(id: &str) -> String {
    let end = id.chars().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<String>();
    format!("Locked {}", safe_filename(&end, "note"))
}

/// Exactly that name, or that with a number. A title may well start with "Locked".
fn is_neutral(rel: &str, id: &str) -> bool {
    stem(rel).strip_prefix(&neutral(id)).is_some_and(|rest| rest.is_empty() || rest.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok()))
}

/// Only letters, digits and `_`, so that it cannot carry a name.
fn plain_id(id: &str) -> bool {
    id.starts_with("att_") && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub(crate) fn hide(file: &mut NoteAttachment, note_id: &str) -> String {
    if !plain_id(&file.id) {
        file.id = new_id("att");
    }
    file.name = FILE.into();
    file.mime = "application/octet-stream".into();
    format!("Attachments/{}/{}", safe_filename(note_id, "note"), file.id)
}

fn stem(rel: &str) -> &str {
    let name = rel.rsplit_once('/').map_or(rel, |p| p.1);
    name.rsplit_once('.').map_or(name, |p| p.0)
}

fn folder_of_file(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |p| p.0)
}

/// Lets a title be recognised in a text without keeping it: `salt:length:digest`.
fn mark(title: &str) -> Option<String> {
    let title = title.trim().to_ascii_lowercase();
    let salt = &Uuid::new_v4().simple().to_string()[..16];
    (!title.is_empty()).then(|| format!("{salt}:{}:{}", title.chars().count(), digest(salt, &title)))
}

pub(crate) fn digest(salt: &str, text: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, format!("{salt}{text}").as_bytes());
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// What tmp files a write that was cut short left behind. Their names start with the file's name.
fn remove_leftovers(folder: &Path, of: &str) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(of) && name.ends_with(".tmp") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

impl WorkspaceVault {
    /// Encrypts a note and its attachments with a passphrase.
    pub fn lock_note(&self, id: &str, passphrase: &str) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let note = self.note(id)?;
        if note.locked {
            return invalid("This note is already locked.");
        }
        self.unchanged(&note.path)?;
        let (locked, left) = self.seal(note, passphrase)?;
        if left.is_empty() {
            return Ok(locked);
        }
        Err(FormatError::Conflict(format!("The note is locked, but this is still readable: {}.", left.join("; "))))
    }

    /// A file that must be sealed: really a file of this vault, not a link, and here.
    fn lockable(&self, rel: &str, what: &str) -> Result<fs::Metadata> {
        let path = safe_join(self.root(), rel)?;
        let found = match fs::symlink_metadata(&path) {
            Ok(found) => found,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return invalid(&format!("{what} is missing, so the note cannot be locked. Bring it back or remove it from the note first."));
            }
            Err(e) => return Err(e.into()),
        };
        let inside = || Some(path.parent()?.canonicalize().ok()?.starts_with(self.root().canonicalize().ok()?));
        if found.is_symlink() || inside() != Some(true) {
            return invalid(&format!("{what} is a link to a file elsewhere, which locking would leave readable. Put the file itself in the vault first."));
        }
        if places::is_away(&path) {
            return Err(FormatError::Unavailable(format!("{what} is still in the cloud, not on this computer.")));
        }
        Ok(found)
    }

    /// Writes the locked form of `plain`, which holds the readable one, and names what of it is
    /// still readable. The caller holds the lock.
    fn seal(&self, plain: NoteItem, passphrase: &str) -> Result<(NoteItem, Vec<String>)> {
        self.readable_trash()?;
        self.lockable(&plain.path, "The file of this note")?;
        let found = plain.attachments.iter().map(|f| self.lockable(&f.path, &format!("The attachment \"{}\"", f.name))).collect::<Result<Vec<_>>>()?;
        let blob = crypto::encrypt_note_body(&plain.body, passphrase).map_err(FormatError::Validation)?;
        let seal = |content: &[u8]| crypto::encrypt_bytes(content, passphrase).map_err(FormatError::Validation);

        // An id that another program left out is made from the title, so it cannot stay.
        let (written, _) = split_frontmatter(&self.read_text(&plain.path)?);
        let says = |name: &str| Some(crate::slugify(name)).is_some_and(|s| s.len() > 2 && crate::slugify(&plain.id).contains(&s));
        let id = match fm_str(&written, "id") {
            Some(_) if !says(&plain.title) && !says(stem(&plain.path)) => plain.id.clone(),
            _ => new_id("note"),
        };

        let inline = extract_inline_tags(&plain.body);
        let mut hidden = Hidden {
            id: plain.id.clone(),
            stem: stem(&plain.path).into(),
            title: plain.title.clone(),
            aliases: plain.aliases.clone(),
            tags: plain.tags.iter().filter(|t| !inline.iter().any(|i| i.eq_ignore_ascii_case(t))).cloned().collect(),
            extra: plain.extra.clone(),
            source_ref: plain.source_ref.clone(),
            files: Vec::new(),
        };
        let mut note = plain.clone();
        note.id = id;
        let mut remove = Vec::new();
        for (file, found) in note.attachments.iter_mut().zip(found) {
            let was = file.clone();
            let neutral = hide(file, &note.id);
            let content = self.read_file(&was.path, "attachment")?;
            file.path = neutral + ".locked";
            // An earlier version may have sealed it already, under its own name.
            let sealed = if was.path.ends_with(".locked") { content.clone() } else { seal(&content)?.into_bytes() };
            atomic_write(&safe_join(self.root(), &file.path)?, &sealed)?;
            if file.path != was.path {
                remove.push(Plain { path: was.path.clone(), at: String::new(), sealed: file.path.clone(), size: content.len() as u64, sha: sha(&content), modified: modified(&found) });
            }
            hidden.files.push((file.id.clone(), was));
        }
        let (trashed, trash) = self.seal_trashed(&plain.id, &note.id, passphrase)?;
        hidden.files.extend(trashed);

        note.title_marks = std::iter::once(&plain.title).chain(&plain.aliases).filter_map(|t| mark(t)).collect();
        note.title = TITLE.into();
        note.aliases.clear();
        note.tags.clear();
        note.extra.clear();
        note.source_ref = plain.source_ref.as_deref().map(connectors::hidden_ref);
        // It would tell whether a guess at the text is right.
        note.source_copy = None;
        note.sealed_meta = Some(seal(serde_yaml_ng::to_string(&hidden)?.as_bytes())?);
        note.locked = true;
        note.encrypted_blob = Some(blob);
        note.body = LOCKED_BODY.into();
        note.updated = now();

        // What is left to do once the text is replaced is written down first, so that a crash
        // is finished at the next start.
        let pending = Pending {
            id: note.id.clone(),
            was: plain.id.clone(),
            stem: hidden.stem.clone(),
            folder: folder_of_file(&plain.path).into(),
            reference: plain.source_ref.clone(),
            remove,
            trash,
        };
        let record = self.pending_path(&pending.id);
        atomic_write(&record, &serde_json::to_vec(&pending).map_err(|e| FormatError::Validation(e.to_string()))?)?;
        // The record stays unless the note is known to be as readable as before: the locked text
        // may be on disk although a later step failed.
        let saved = match self.put_note(&note) {
            Ok(saved) => saved,
            Err(error) if self.note(&plain.id).is_ok_and(|n| !n.locked) => {
                let _ = fs::remove_file(&record);
                return Err(error);
            }
            Err(error) => {
                let readable = pending.remove.iter().map(|p| p.path.as_str()).collect::<Vec<_>>().join(", ");
                return Err(FormatError::Conflict(format!("The note is locked, but Mercury could not finish: {error}. Until it can, these stay readable: {readable}.")));
            }
        };
        Ok(self.finish(saved, pending))
    }

    fn pending_path(&self, id: &str) -> std::path::PathBuf {
        self.state_dir().join(format!("{PENDING}{}.json", safe_filename(id, "note")))
    }

    /// Takes away what is readable of a note that has just been written locked, and names what
    /// stays. The record is kept, and tried again at the next start, while anything can still go.
    fn finish(&self, mut note: NoteItem, pending: Pending) -> (NoteItem, Vec<String>) {
        let mut left = Vec::new();
        let mut again = false;
        if !is_neutral(&note.path, &note.id) {
            match self.neutral_name(note.clone()) {
                Ok(renamed) => note = renamed,
                Err(e) => {
                    left.push(format!("the name of its file, {} ({e})", note.path));
                    again = true;
                }
            }
        }
        for item in &pending.trash {
            if let Err(e) = self.commit_sealed_trash(std::slice::from_ref(item)) {
                left.push(format!("a deleted file in .rain/trash/{} ({e})", item.id));
                again = true;
            }
        }
        let others = self.files_of_others(&note.path);
        let mut removed = Vec::new();
        for plain in pending.remove {
            if others.contains(&plain.path) {
                left.push(format!("{} (another note uses it)", plain.path));
                continue;
            }
            match self.remove_sealed(&plain) {
                Ok(true) => removed.push(plain),
                Ok(false) => {
                    left.push(format!("{} (it changed while the note was locked)", plain.path));
                    again = true;
                }
                Err(e) => {
                    left.push(format!("{} ({e})", plain.path));
                    again = true;
                }
            }
        }
        if let Ok(folder) = safe_join(self.root(), &pending.folder) {
            remove_leftovers(&folder, &temp_prefix(&format!("{}.md", pending.stem)));
        }
        for id in [&pending.was, &note.id] {
            if let Err(e) = self.drop_versions(id) {
                left.push(format!("older versions of this note in .rain/versions ({e})"));
                again = true;
            }
        }
        self.forget_tidy(&[&pending.was, &note.id]);
        if let Some(reference) = &pending.reference {
            connectors::forget_reference(self, reference);
        }
        let mut known = self.sealed();
        known.retain(|k| removed.iter().all(|plain| plain.sealed != k.sealed));
        known.extend(removed.into_iter().map(Plain::kept));
        if let Err(e) = self.save_sealed(&known) {
            left.push(format!("the list of what was sealed ({e})"));
            again = true;
        }
        if !again {
            let _ = fs::remove_file(self.pending_path(&pending.id));
        }
        (note, left)
    }

    /// Removes a readable file when it holds what was sealed, and nothing else. False when the
    /// file there holds something else.
    fn remove_sealed(&self, plain: &Plain) -> Result<bool> {
        let path = safe_join(self.root(), &plain.path)?;
        let content = match self.read_file(&plain.path, "attachment") {
            Err(FormatError::NotFound(_)) => return Ok(true),
            content => content?,
        };
        if content.len() as u64 != plain.size || sha(&content) != plain.sha {
            return Ok(false);
        }
        fs::remove_file(&path)?;
        if let Some(folder) = path.parent() {
            remove_leftovers(folder, ".");
            // Refused while it holds something.
            let _ = fs::remove_dir(folder);
        }
        Ok(true)
    }

    fn sealed(&self) -> Vec<Plain> {
        crate::files::settings(&self.state_dir().join(SEALED)).ok().flatten().unwrap_or_default()
    }

    fn save_sealed(&self, known: &[Plain]) -> Result<()> {
        atomic_write(&self.state_dir().join(SEALED), &serde_json::to_vec(known).map_err(|e| FormatError::Validation(e.to_string()))?)
    }

    /// Gives a locked note's file a name that says nothing.
    fn neutral_name(&self, mut note: NoteItem) -> Result<NoteItem> {
        let to = places::free(self.root(), folder_of_file(&note.path), &neutral(&note.id), &HashSet::new());
        self.rename_file(&mut note, to)?;
        Ok(note)
    }

    /// Decrypts a locked note. With `keep` it is stored unlocked again, otherwise it stays locked
    /// and is only returned.
    pub fn unlock_note(&self, id: &str, passphrase: &str, keep: bool) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        if !note.locked {
            return Ok(note);
        }
        let Some(blob) = note.encrypted_blob.clone() else {
            return invalid("The encrypted text of this note is missing from its file.");
        };
        let body = crypto::decrypt_note_body(&blob, passphrase).map_err(FormatError::Validation)?;
        let hidden = self.hidden(&note, passphrase)?;

        let mut open = note.clone();
        open.word_count = body.split_whitespace().count();
        open.outgoing_links = extract_wikilinks(&body);
        open.body = body;
        if let Some(hidden) = &hidden {
            open.title = hidden.title.clone();
            open.aliases = hidden.aliases.clone();
            open.tags = hidden.tags.clone();
            open.tags.extend(extract_inline_tags(&open.body).into_iter().filter(|t| !hidden.tags.iter().any(|h| h.eq_ignore_ascii_case(t))));
            open.extra = hidden.extra.clone();
            open.source_ref = hidden.source_ref.clone();
            for file in &mut open.attachments {
                if let Some((_, was)) = hidden.files.iter().find(|(own, _)| *own == file.id) {
                    (file.name, file.mime) = (was.name.clone(), was.mime.clone());
                }
            }
        }
        if !keep {
            // A note locked by an earlier version still shows its title on disk. It does not from now on.
            if hidden.is_none() {
                self.unchanged(&note.path)?;
                let mut plain = open.clone();
                (plain.locked, plain.encrypted_blob) = (false, None);
                // When it cannot be sealed, the text is still shown.
                if let Ok((sealed, _)) = self.seal(plain, passphrase) {
                    (open.id, open.path, open.version) = (sealed.id, sealed.path, sealed.version);
                    for (file, sealed) in open.attachments.iter_mut().zip(sealed.attachments) {
                        (file.id, file.path) = (sealed.id, sealed.path);
                    }
                }
            }
            return Ok(open);
        }

        self.unchanged(&note.path)?;
        // A note copied in the Finder or Obsidian holds the same id and the same files. The
        // copy gets its own of both.
        let (written, _) = split_frontmatter(&self.read_text(&note.path)?);
        let taken_by_another = |id: &str| self.load_notes().iter().any(|n| n.path != note.path && n.id == id);
        let copy = fm_str(&written, "id").is_some_and(|id| id != note.id) || hidden.as_ref().is_some_and(|h| taken_by_another(&h.id));
        let open_id = match &hidden {
            _ if copy => new_id("note"),
            Some(hidden) => hidden.id.clone(),
            None => note.id.clone(),
        };
        let locked_id = note.id.clone();
        // Every file is read before anything is written: one that is away or missing stops the
        // unlock, and only one that does not decrypt stays behind as it is.
        let mut contents = Vec::new();
        for file in &note.attachments {
            contents.push(match file.path.ends_with(".locked") {
                true => String::from_utf8(self.read_file(&file.path, "attachment")?).ok().and_then(|sealed| crypto::decrypt_bytes(&sealed, passphrase).ok()),
                false => None,
            });
        }
        // Deleted files are opened too, unless another note is still locked with the same record
        // of them: then they stay sealed for that one.
        let kept_by_another = self.load_notes().iter().any(|n| n.path != note.path && n.locked && n.sealed_meta == note.sealed_meta);
        let owners = [locked_id.clone(), fm_str(&written, "id").unwrap_or_default()];
        let trash = match &hidden {
            Some(hidden) if !kept_by_another => self.open_trashed(&owners, &open_id, &hidden.files, passphrase)?,
            _ => Vec::new(),
        };
        let mut opening = Opening { locked: locked_id, id: open_id.clone(), created: Vec::new(), sealed: Vec::new(), trash: trash.iter().map(|(item, _)| item.clone()).collect() };
        let mut new_files: Vec<(std::path::PathBuf, Vec<u8>)> = Vec::new();
        for ((file, shown), content) in note.attachments.iter_mut().zip(&open.attachments).zip(contents) {
            let was = hidden.as_ref().and_then(|h| h.files.iter().find(|(own, _)| *own == file.id)).map(|(_, was)| was);
            let current = file.path.clone();
            *file = was.unwrap_or(shown).clone();
            let Some(plain) = current.strip_suffix(".locked") else { continue };
            file.path = was.map_or(plain, |was| was.path.trim_end_matches(".locked")).to_string();
            let Some(content) = content else {
                // One damaged file does not keep the note locked.
                file.name += STILL_LOCKED;
                file.path = current;
                continue;
            };
            let own = |id: &str, name: &str| format!("Attachments/{}/{}-{}", safe_filename(&open_id, "note"), id, safe_filename(name, "attachment"));
            if copy {
                file.path = own(&file.id, &file.name);
            }
            let mut target = safe_join(self.root(), &file.path)?;
            // Never over a file that holds something else.
            let holds_another = |target: &std::path::PathBuf| {
                taken(target) && fs::read(target).ok().as_deref() != Some(&content) || new_files.iter().any(|(planned, other)| planned == target && *other != content)
            };
            if holds_another(&target) {
                file.path = own(&new_id("att"), &file.name);
                target = safe_join(self.root(), &file.path)?;
            }
            if !taken(&target) && new_files.iter().all(|(planned, _)| *planned != target) {
                opening.created.push(Plain { path: file.path.clone(), at: String::new(), sealed: current.clone(), size: content.len() as u64, sha: sha(&content), modified: 0 });
                new_files.push((target, content));
            }
            opening.sealed.push(current);
        }
        if let Some(hidden) = &hidden {
            note.title = hidden.title.clone();
            note.aliases = hidden.aliases.clone();
            note.tags = hidden.tags.clone();
            note.extra = hidden.extra.clone();
            note.source_ref = hidden.source_ref.clone().filter(|_| !copy);
        }
        note.id = open_id.clone();
        note.body = open.body.clone();
        note.locked = false;
        note.encrypted_blob = None;
        note.sealed_meta = None;
        note.title_marks.clear();
        // What the app sent is not known any more, so a sync must keep this text.
        note.source_copy = note.source_ref.as_ref().map(|_| "unlocked".into());
        note.updated = now();

        atomic_write(&self.opening_path(&opening.locked), &serde_json::to_vec(&opening).map_err(|e| FormatError::Validation(e.to_string()))?)?;
        let written = (|| {
            self.open_beside(&trash)?;
            for (target, content) in &new_files {
                atomic_create(target, content)?;
            }
            #[cfg(test)]
            tests::crash("before the note is written");
            let saved = self.put_note(&note)?;
            #[cfg(test)]
            tests::crash("after the note is written");
            Ok::<_, FormatError>(saved)
        })();
        let mut saved = match written {
            Ok(saved) => saved,
            Err(error) => {
                let left = self.settle_unlock(&opening);
                if left.is_empty() {
                    return Err(error);
                }
                return Err(FormatError::Conflict(format!("The note is still locked ({error}), but this is readable: {}.", left.join("; "))));
            }
        };
        let left = self.settle_unlock(&opening);
        if let Some(hidden) = &hidden {
            let to = places::free(self.root(), folder_of_file(&saved.path), &safe_filename(&hidden.stem, "Untitled"), &HashSet::new());
            self.rename_file(&mut saved, to)?;
        }
        if !left.is_empty() {
            return Err(FormatError::Conflict(format!("The note is unlocked, but this is still sealed: {}.", left.join("; "))));
        }
        self.note(&saved.id)
    }

    fn opening_path(&self, id: &str) -> std::path::PathBuf {
        self.state_dir().join(format!("{OPENING}{}.json", safe_filename(id, "note")))
    }

    /// Finishes an unlock whose note was written, or takes away what one made whose note is
    /// still locked. Names what could not be done, and keeps the record while there is any.
    fn settle_unlock(&self, opening: &Opening) -> Vec<String> {
        let mut left = Vec::new();
        match self.note(&opening.id) {
            Ok(note) if !note.locked => {
                for item in &opening.trash {
                    if let Err(e) = self.keep_opened(item) {
                        left.push(format!("a deleted file in .rain/trash/{} ({e})", item.id));
                    }
                }
                let shared = self.files_of_others(&note.path);
                for rel in opening.sealed.iter().filter(|rel| !shared.contains(*rel)) {
                    let gone = safe_join(self.root(), rel).and_then(|path| {
                        match fs::remove_file(&path) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                            _ => {}
                        }
                        let _ = path.parent().map(fs::remove_dir);
                        Ok(())
                    });
                    if let Err(e) = gone {
                        left.push(format!("{rel} ({e})"));
                    }
                }
                let mut known = self.sealed();
                known.retain(|plain| !opening.sealed.contains(&plain.sealed));
                if let Err(e) = self.save_sealed(&known) {
                    left.push(format!("the list of what was sealed ({e})"));
                }
            }
            _ if self.note(&opening.locked).is_ok_and(|n| n.locked) => {
                for item in &opening.trash {
                    if let Err(e) = self.drop_opened(item) {
                        left.push(format!("a deleted file in .rain/trash/{} ({e})", item.id));
                    }
                }
                for plain in &opening.created {
                    match self.remove_sealed(plain) {
                        Ok(true) => {}
                        Ok(false) => left.push(format!("{} (it changed since)", plain.path)),
                        Err(e) => left.push(format!("{} ({e})", plain.path)),
                    }
                    let parts = plain.path.rsplit_once('/').and_then(|(folder, name)| Some((safe_join(self.root(), folder).ok()?, name)));
                    if let Some((folder, name)) = parts {
                        remove_leftovers(&folder, &temp_prefix(name));
                        let _ = fs::remove_dir(folder);
                    }
                }
            }
            _ => left.push("what an unlock made, as its note cannot be read".into()),
        }
        if left.is_empty() {
            let _ = fs::remove_file(self.opening_path(&opening.locked));
        }
        left
    }

    fn hidden(&self, note: &NoteItem, passphrase: &str) -> Result<Option<Hidden>> {
        let Some(sealed) = &note.sealed_meta else { return Ok(None) };
        let text = crypto::decrypt_bytes(sealed, passphrase).map_err(FormatError::Validation)?;
        Ok(Some(serde_yaml_ng::from_slice(&text)?))
    }

    fn unseal(&self, rel: &str, passphrase: &str) -> Result<Vec<u8>> {
        let sealed = self.read_text(rel)?;
        crypto::decrypt_bytes(&sealed, passphrase).map_err(FormatError::Validation)
    }

    /// The content of an attachment. A locked note needs its passphrase.
    pub fn read_attachment(&self, id: &str, file_id: &str, passphrase: Option<&str>) -> Result<(NoteAttachment, Vec<u8>)> {
        let note = self.note(id)?;
        let mut file = note.attachments.iter().find(|f| f.id == file_id).cloned().ok_or_else(|| FormatError::NotFound("This attachment no longer exists.".into()))?;
        if note.locked {
            let Some(passphrase) = passphrase else {
                return invalid("This note is locked. Unlock it to open its files.");
            };
            // An older version left attachments of locked notes unencrypted. The passphrase
            // still has to be right.
            let blob = note.encrypted_blob.as_deref().unwrap_or_default();
            crypto::decrypt_note_body(blob, passphrase).map_err(FormatError::Validation)?;
            if let Some(hidden) = self.hidden(&note, passphrase)?
                && let Some((_, was)) = hidden.files.into_iter().find(|(own, _)| *own == file.id)
            {
                (file.name, file.mime) = (was.name, was.mime);
            }
            if file.path.ends_with(".locked") {
                let content = self.unseal(&file.path, passphrase)?;
                return Ok((file, content));
            }
        } else if file.name.ends_with(STILL_LOCKED) && file.path.ends_with(".locked") {
            return Err(FormatError::Unavailable("This file could not be unlocked with the passphrase of the note. It is damaged or incomplete.".into()));
        }
        let content = self.read_file(&file.path, "attachment")?;
        Ok((file, content))
    }

    /// The records of locks or unlocks under way, by the start of their names.
    fn records(&self, start: &str) -> Vec<std::path::PathBuf> {
        let entries = fs::read_dir(self.state_dir()).into_iter().flatten().flatten();
        let named = entries.filter(|e| e.file_name().to_string_lossy().starts_with(start));
        named.map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect()
    }

    /// Locks and unlocks that did not finish, with what is still readable or sealed.
    pub fn unfinished_locks(&self) -> Vec<crate::Problem> {
        let mut found = Vec::new();
        for record in self.records(PENDING) {
            let Ok(Some(pending)) = crate::files::settings::<Pending>(&record) else {
                found.push(crate::Problem { path: String::new(), reason: format!("The record of a lock cannot be read: {}.", record.display()) });
                continue;
            };
            let note = self.note(&pending.id);
            if note.as_ref().is_ok_and(|n| !n.locked) || (note.is_err() && self.note(&pending.was).is_ok_and(|n| !n.locked)) {
                continue;
            }
            let there = |rel: &str| safe_join(self.root(), rel).is_ok_and(|path| path.symlink_metadata().is_ok());
            let mut left: Vec<String> = pending.remove.iter().filter(|p| there(&p.path)).map(|p| p.path.clone()).collect();
            left.extend(pending.trash.iter().filter(|item| there(&format!(".rain/trash/{}/0.sealed", item.id))).map(|item| format!("a deleted file in .rain/trash/{}", item.id)));
            if self.has_versions(&pending.was) || self.has_versions(&pending.id) {
                left.push("older versions in .rain/versions".into());
            }
            let path = note.map_or_else(|_| pending.folder.clone(), |n| n.path);
            if !left.is_empty() {
                found.push(crate::Problem { reason: format!("This note is locked, but these are still readable: {}.", left.join(", ")), path });
            }
        }
        for record in self.records(OPENING) {
            let path = crate::files::settings::<Opening>(&record).ok().flatten().and_then(|o| self.note(&o.locked).or_else(|_| self.note(&o.id)).ok()).map(|n| n.path);
            found.push(crate::Problem { path: path.unwrap_or_default(), reason: "Unlocking this note did not finish. Restart Mercury, and check the files of the note.".into() });
        }
        found
    }

    /// Finishes a lock that a crash cut short, and removes a sealed file that has come back
    /// readable. Only the very file that was sealed here is removed: the same content, not newer,
    /// with its encrypted form still in place. Anything else may be another computer's only copy.
    /// What stays unfinished is reported by [`Self::unfinished_locks`].
    pub(crate) fn finish_locks(&self) {
        let (records, openings) = (self.records(PENDING), self.records(OPENING));
        let before = self.state_dir().join(PENDING_BEFORE);
        if records.is_empty() && openings.is_empty() && !before.exists() && self.sealed().is_empty() {
            return;
        }
        let Ok(_lock) = self.lock() else { return };
        for record in openings {
            if let Ok(Some(opening)) = crate::files::settings::<Opening>(&record) {
                self.settle_unlock(&opening);
            }
        }
        if let Ok(id) = fs::read_to_string(&before) {
            match self.note(id.trim()) {
                Ok(note) if note.locked && !is_neutral(&note.path, &note.id) => {
                    if self.neutral_name(note).is_ok() {
                        let _ = fs::remove_file(&before);
                    }
                }
                Ok(_) => drop(fs::remove_file(&before)),
                Err(_) => {}
            }
        }
        for record in records {
            let Ok(Some(pending)) = crate::files::settings::<Pending>(&record) else { continue };
            // Dropped only once the note was read and is not locked.
            match self.note(&pending.id) {
                Ok(note) if note.locked => drop(self.finish(note, pending)),
                Ok(_) => drop(fs::remove_file(record)),
                Err(_) if self.note(&pending.was).is_ok_and(|n| !n.locked) => drop(fs::remove_file(record)),
                Err(_) => {}
            }
        }
        let known = self.sealed();
        if known.is_empty() {
            return;
        }
        let mut referenced = None;
        for (rel, _) in list(self.root(), &["Attachments"], &[""], &mut Reader::default()).files {
            let Ok(path) = safe_join(self.root(), &rel) else { continue };
            let Ok(found) = fs::symlink_metadata(&path) else { continue };
            if rel.ends_with(".locked") || !found.is_file() {
                continue;
            }
            let same = |plain: &&Plain| found.len() == plain.size && modified(&found) <= plain.modified;
            for plain in known.iter().filter(same).filter(|plain| plain.was_at(&rel)) {
                // The sealed form is always longer than what it holds.
                let whole = self.read_file(&plain.sealed, "attachment").is_ok_and(|sealed| sealed.len() as u64 > plain.size);
                if whole && !referenced.get_or_insert_with(|| self.files_of_others("")).contains(&rel) {
                    let _ = self.remove_sealed(&Plain { path: rel.clone(), ..plain.clone() });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use crate::{NoteEdit, WorkspaceVault};

    const PASS: &str = "a long passphrase";

    thread_local! {
        static CRASH: Cell<&'static str> = const { Cell::new("") };
    }

    /// Stops an unlock dead at `place`, as a power cut would, when a test asked for it.
    pub(super) fn crash(place: &str) {
        if CRASH.get() == place {
            CRASH.set("");
            panic!("the power went out {place}");
        }
    }

    /// Readable attachments, and trashed files that hold the readable content.
    fn readable(vault: &WorkspaceVault) -> Vec<String> {
        let mut found = Vec::new();
        for (top, file) in [("Attachments", ""), (".rain/trash", "item.json")] {
            for folder in fs::read_dir(vault.root().join(top)).into_iter().flatten().flatten() {
                for entry in fs::read_dir(folder.path()).unwrap().flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let content = fs::read_to_string(entry.path()).unwrap_or_default();
                    if name != file && (content.contains("rope") || content.contains("sail")) {
                        found.push(name);
                    }
                }
            }
        }
        found
    }

    #[test]
    fn a_crash_during_an_unlock_is_cleaned_up_or_finished_at_the_next_start() {
        for (place, locked) in [("before the note is written", true), ("after the note is written", false)] {
            let dir = tempfile::tempdir().unwrap();
            let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
            let id = vault.save_note(NoteEdit { title: Some("Plan".into()), body: Some("x".into()), ..NoteEdit::default() }).unwrap().id;
            vault.add_note_attachment(&id, "a.txt", "text/plain", b"rope").unwrap();
            let gone = vault.add_note_attachment(&id, "b.txt", "text/plain", b"sail").unwrap().1.id;
            vault.delete_attachment(&id, &gone).unwrap();
            vault.lock_note(&id, PASS).unwrap();
            let item = vault.list_trash().remove(0);
            CRASH.set(place);
            assert!(catch_unwind(AssertUnwindSafe(|| vault.unlock_note(&id, PASS, true))).is_err(), "{place}");
            vault.restart();
            let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
            assert_eq!(vault.note(&id).unwrap().locked, locked, "{place}");
            if locked {
                assert_eq!(readable(&vault), Vec::<String>::new(), "{place}");
                vault.unlock_note(&id, PASS, true).unwrap();
            }
            vault.restore(&item.id).unwrap_or_else(|e| panic!("{place}: {e}"));
            let note = vault.note(&id).unwrap();
            let mut all: Vec<Vec<u8>> = note.attachments.iter().map(|f| vault.read_attachment(&id, &f.id, None).unwrap().1).collect();
            all.sort();
            assert_eq!(all, [b"rope".to_vec(), b"sail".to_vec()], "{place}");
            assert!(vault.unfinished_locks().is_empty(), "{place}");
        }
    }
}

//! Locking a note. Its text, title, typed tags, other properties and attachment names are
//! encrypted and its files get names that say nothing, so the disk tells only that a locked
//! note is there.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::files::{Reader, list};
use crate::format::*;
use crate::links::{extract_inline_tags, extract_wikilinks};
use crate::vault::{LOCKED_BODY, WorkspaceVault, new_id, now, taken};
use crate::{connectors, crypto, places};

const TITLE: &str = "Locked note";
pub(crate) const FILE: &str = "Locked file";
/// The notes of this computer whose lock has not been finished.
const PENDING: &str = "locking.txt";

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

fn invalid<T>(why: &str) -> Result<T> {
    Err(FormatError::Validation(why.into()))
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
        if name.starts_with(&format!(".{of}")) && name.ends_with(".tmp") {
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
        self.seal(note, passphrase)
    }

    /// Writes the locked form of `plain`, which holds the readable one. The caller holds the lock.
    fn seal(&self, plain: NoteItem, passphrase: &str) -> Result<NoteItem> {
        let source = safe_join(self.root(), &plain.path)?;
        if places::is_away(&source) {
            return Err(FormatError::Unavailable("This note is still in the cloud, not on this computer.".into()));
        }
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
        for file in &mut note.attachments {
            let was = file.clone();
            let neutral = hide(file, &note.id);
            let content = match self.read_file(&was.path, "attachment") {
                // There is nothing left to encrypt.
                Err(FormatError::NotFound(_)) => None,
                content => Some(content?),
            };
            file.path = neutral;
            if let Some(content) = content {
                file.path += ".locked";
                // An earlier version may have sealed it already, under its own name.
                let sealed = if was.path.ends_with(".locked") { content } else { seal(&content)?.into_bytes() };
                atomic_write(&safe_join(self.root(), &file.path)?, &sealed)?;
            }
            hidden.files.push((file.id.clone(), was));
        }
        hidden.files.extend(self.seal_trashed(&plain.id, &note.id, passphrase)?);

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

        // The text is replaced first and the name after. A crash between is finished at the next start.
        let pending = self.state_dir().join(PENDING);
        atomic_write(&pending, note.id.as_bytes())?;
        let saved = self.put_note(&note)?;
        let saved = self.neutral_name(saved)?;
        let _ = fs::remove_file(pending);

        for (_, was) in &hidden.files {
            if note.attachments.iter().all(|sealed| sealed.path != was.path)
                && let Ok(path) = safe_join(self.root(), &was.path)
            {
                match fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
                if let Some(folder) = path.parent() {
                    remove_leftovers(folder, "");
                    // Refused while it holds something.
                    let _ = fs::remove_dir(folder);
                }
            }
        }
        remove_leftovers(source.parent().expect("a file in a folder"), &format!("{}.md.", hidden.stem));
        self.forget_tidy(&[&plain.id, &saved.id]);
        if let Some(reference) = &plain.source_ref {
            connectors::forget_reference(self, reference);
        }
        Ok(saved)
    }

    /// Gives a locked note's file a name that says nothing.
    fn neutral_name(&self, mut note: NoteItem) -> Result<NoteItem> {
        let id = note.id.chars().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<String>();
        let to = places::free(self.root(), folder_of_file(&note.path), &format!("Locked {}", safe_filename(&id, "note")), &HashSet::new());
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
                let sealed = self.seal(plain, passphrase)?;
                (open.id, open.path, open.version) = (sealed.id, sealed.path, sealed.version);
                for (file, sealed) in open.attachments.iter_mut().zip(sealed.attachments) {
                    (file.id, file.path) = (sealed.id, sealed.path);
                }
            }
            return Ok(open);
        }

        self.unchanged(&note.path)?;
        let mut sealed_files = Vec::new();
        for (file, shown) in note.attachments.iter_mut().zip(&open.attachments) {
            let was = hidden.as_ref().and_then(|h| h.files.iter().find(|(own, _)| *own == file.id)).map(|(_, was)| was);
            let current = file.path.clone();
            *file = was.unwrap_or(shown).clone();
            let Some(plain) = current.strip_suffix(".locked") else { continue };
            file.path = was.map_or(plain, |was| was.path.trim_end_matches(".locked")).to_string();
            let content = self.unseal(&current, passphrase)?;
            let mut target = safe_join(self.root(), &file.path)?;
            // Never over a file that holds something else.
            if taken(&target) && fs::read(&target).ok().as_deref() != Some(&content) {
                file.path = format!("{}/{}-{}", folder_of_file(&file.path), new_id("att"), safe_filename(&file.name, "attachment"));
                target = safe_join(self.root(), &file.path)?;
            }
            atomic_write(&target, &content)?;
            sealed_files.push(current);
        }
        if let Some(hidden) = &hidden {
            note.id = hidden.id.clone();
            note.title = hidden.title.clone();
            note.aliases = hidden.aliases.clone();
            note.tags = hidden.tags.clone();
            note.extra = hidden.extra.clone();
            note.source_ref = hidden.source_ref.clone();
        }
        note.body = open.body.clone();
        note.locked = false;
        note.encrypted_blob = None;
        note.sealed_meta = None;
        note.title_marks.clear();
        // What the app sent is not known any more, so a sync must keep this text.
        note.source_copy = note.source_ref.as_ref().map(|_| "unlocked".into());
        note.updated = now();
        let mut saved = self.put_note(&note)?;
        if let Some(hidden) = &hidden {
            let to = places::free(self.root(), folder_of_file(&saved.path), &safe_filename(&hidden.stem, "Untitled"), &HashSet::new());
            self.rename_file(&mut saved, to)?;
        }
        for rel in sealed_files {
            let path = safe_join(self.root(), &rel)?;
            fs::remove_file(&path)?;
            let _ = path.parent().map(fs::remove_dir);
        }
        self.note(&saved.id)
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
        }
        let content = self.read_file(&file.path, "attachment")?;
        Ok((file, content))
    }

    /// Finishes a lock that a crash cut short. A readable file beside its sealed copy is removed,
    /// and only when the sealed copy is here and whole. A readable file newer than the note is an
    /// unlock arriving from another computer, and stays.
    pub(crate) fn finish_locks(&self) {
        let pending = self.state_dir().join(PENDING);
        if let Ok(id) = fs::read_to_string(&pending)
            && let Ok(_lock) = self.lock()
        {
            match self.note(&id) {
                Ok(note) if note.locked && !stem(&note.path).starts_with("Locked ") => {
                    if self.neutral_name(note).is_ok() {
                        let _ = fs::remove_file(&pending);
                    }
                }
                _ => drop(fs::remove_file(&pending)),
            }
        }
        let files = list(self.root(), &["Attachments"], &[""], &mut Reader::default()).files;
        let sealed: Vec<&str> = files.iter().filter_map(|(rel, _)| rel.strip_suffix(".locked")).collect();
        // `att_1` and `att_1-map.txt` are both the readable form of `att_1.locked`.
        let readable = |sealed: &str, rel: &str| {
            !rel.ends_with(".locked") && rel.strip_prefix(sealed).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        };
        if !sealed.iter().any(|sealed| files.iter().any(|(rel, _)| readable(sealed, rel))) {
            return;
        }
        let Ok(_lock) = self.lock() else { return };
        for note in self.load_notes().into_iter().filter(|n| n.locked) {
            let Ok(locked_at) = DateTime::parse_from_rfc3339(&note.updated) else { continue };
            for file in &note.attachments {
                let Some(base) = file.path.strip_suffix(".locked") else { continue };
                let Ok(sealed) = self.read_file(&file.path, "attachment") else { continue };
                for (rel, _) in files.iter().filter(|(rel, _)| readable(base, rel)) {
                    let Ok(plain) = safe_join(self.root(), rel) else { continue };
                    let Ok(found) = fs::symlink_metadata(&plain) else { continue };
                    let older = found.modified().is_ok_and(|at| DateTime::<Utc>::from(at) <= locked_at);
                    // The sealed form is always longer than what it holds.
                    if found.is_file() && older && sealed.len() as u64 > found.len() {
                        let _ = fs::remove_file(plain);
                    }
                }
            }
        }
    }
}

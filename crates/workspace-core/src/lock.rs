//! Locking a note. Its text, title, typed tags, other properties and attachment names are
//! encrypted and its files get names that say nothing, so the disk tells only that a locked
//! note is there.

use std::fs;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::trash::new_form;
use crate::format::*;
use crate::links::{extract_inline_tags, extract_wikilinks};
use crate::vault::{LOCKED_BODY, WorkspaceVault, new_id, now, taken};
use crate::{connectors, crypto, places};

mod edit;
mod journal;
pub use edit::LockedEdit;
use journal::{Made, Plain, Record};

const TITLE: &str = "Locked note";
pub(crate) const FILE: &str = "Locked file";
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

fn modified(found: &fs::Metadata) -> u64 {
    found.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

pub(crate) fn sha(content: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, content).as_ref().iter().map(|b| format!("{b:02x}")).collect()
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

impl WorkspaceVault {
    /// Encrypts a note and its attachments with a passphrase.
    pub fn lock_note(&self, id: &str, passphrase: &str) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        self.finish_deletions(&mut note);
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

    /// A deletion that stopped half way has moved the file to the trash and left it named on
    /// the note: it is not on the note any more.
    fn finish_deletions(&self, note: &mut NoteItem) {
        let trash = self.list_trash();
        note.attachments.retain(|file| {
            let there = safe_join(self.root(), &file.path).is_ok_and(|path| path.symlink_metadata().is_ok() || places::is_away(&path));
            there || !trash.iter().any(|item| item.holds(&note.id, &file.id))
        });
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

        // An id that another program left out is made from the title, so it cannot stay. Nor can
        // one that another locked note has, as of a file copied by hand.
        let (written, _) = split_frontmatter(&self.read_text(&plain.path)?);
        let says = |name: &str| Some(crate::slugify(name)).is_some_and(|s| s.len() > 2 && crate::slugify(&plain.id).contains(&s));
        let id = match fm_str(&written, "id") {
            Some(_) if !says(&plain.title) && !says(stem(&plain.path)) && !self.load_notes().iter().any(|n| n.locked && n.id == plain.id) => plain.id.clone(),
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
        let mut record = Record { before: plain.id.clone(), after: note.id.clone(), reference: plain.source_ref.clone(), note_temp: temp_beside(&plain.path), ..Record::default() };
        // What a save that was cut short left beside these files holds their readable text.
        record.gone.extend(self.lying(&plain.path));
        let mut sealed_files = Vec::new();
        for (file, found) in note.attachments.iter_mut().zip(found) {
            let was = file.clone();
            let mut path = hide(file, &note.id) + ".locked";
            // A file that is there is never written over: it may be all another note has.
            while path != was.path && self.root().join(&path).symlink_metadata().is_ok() {
                file.id = new_id("att");
                path = hide(file, &note.id) + ".locked";
            }
            file.path = path;
            let content = self.read_file(&was.path, "attachment")?;
            if file.path != was.path {
                // An earlier version may have sealed it already, under its own name.
                let sealed = if was.path.ends_with(".locked") { content.clone() } else { seal(&content)?.into_bytes() };
                record.gone.extend(self.lying(&was.path));
                record.gone.push(Plain { path: was.path.clone(), sealed: file.path.clone(), size: content.len() as u64, sha: sha(&content), sealed_sha: sha(&sealed), modified: modified(&found), ..Plain::default() });
                sealed_files.push((file.path.clone(), sealed, content));
            }
            hidden.files.push((file.id.clone(), was));
        }
        let (trashed, turns) = self.seal_trashed(&plain.id, &note.id, passphrase)?;
        hidden.files.extend(trashed);
        for (swap, new) in turns {
            record.gone.extend(self.lying(&format!(".rain/trash/{}/item.json", swap.item.id)));
            if let Some(new) = new {
                let content = self.read_file(&format!(".rain/trash/{}/0", swap.item.id), "attachment")?;
                sealed_files.push((new_form(&swap.item, false), new, content));
            }
            record.swaps.push(swap);
        }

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
        record.made = sealed_files.iter().map(|(path, sealed, ..)| Made::new(path, sealed)).collect();

        // Written down before the first change, so that a stop anywhere is undone or finished.
        let at = self.write_record(&record)?;
        let written = (|| {
            for (made, (_, sealed, content)) in record.made.iter().zip(&sealed_files) {
                self.make(made, sealed)?;
                // Read back and opened before anything readable may go.
                let back = self.read_file(&made.path, "attachment")?;
                // What an earlier version had sealed already is only copied.
                let opens = match sealed == content {
                    false => String::from_utf8(back).ok().and_then(|text| crypto::decrypt_bytes(&text, passphrase).ok()),
                    true => Some(back),
                };
                if opens.as_ref() != Some(content) {
                    return Err(FormatError::Unavailable("An encrypted file could not be read back, so the note was not locked.".into()));
                }
            }
            self.put_note_through(&note, Some(&safe_join(self.root(), &record.note_temp)?))
        })();
        match written {
            Ok(saved) => {
                self.settle(&at, &record);
                Ok((self.note(&saved.id)?, self.still_open(&saved.id)))
            }
            // The locked text may be on disk although a later step failed: then the record stays
            // for the next start.
            Err(error) if self.note(&record.after).is_ok_and(|n| n.locked) => {
                let readable = self.still_open(&record.after).join(", ");
                Err(FormatError::Conflict(format!("The note is locked, but Mercury could not finish: {error}. Until it can, these stay readable: {readable}.")))
            }
            Err(error) => {
                self.settle(&at, &record);
                Err(error)
            }
        }
    }

    /// Decrypts a locked note. With `keep` it is stored unlocked again, otherwise it stays locked
    /// and is only returned.
    pub fn unlock_note(&self, id: &str, passphrase: &str, keep: bool) -> Result<NoteItem> {
        self.unlock_saying(id, passphrase, keep).map(|opened| opened.0)
    }

    /// [`Self::unlock_note`], with what a person has to be told: what stays readable or sealed,
    /// and why a note of an earlier version could not be sealed.
    pub fn unlock_saying(&self, id: &str, passphrase: &str, keep: bool) -> Result<(NoteItem, Option<String>)> {
        let mut why = None;
        let note = self.opened(id, passphrase, keep, &mut why)?;
        let warning = [self.lock_warning(&note.id), why].into_iter().flatten().collect::<Vec<_>>().join(" ");
        Ok((note, Some(warning).filter(|w| !w.is_empty())))
    }

    fn opened(&self, id: &str, passphrase: &str, keep: bool, why: &mut Option<String>) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        if !note.locked {
            return Ok(note);
        }
        self.finish_deletions(&mut note);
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
                match self.seal(plain, passphrase) {
                    Ok((sealed, _)) => {
                        (open.id, open.path, open.version) = (sealed.id, sealed.path, sealed.version);
                        for (file, sealed) in open.attachments.iter_mut().zip(sealed.attachments) {
                            (file.id, file.path) = (sealed.id, sealed.path);
                        }
                    }
                    Err(error) => *why = Some(format!("It could not be sealed now. {error}")),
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
                true => {
                    let sealed = self.read_file(&file.path, "attachment")?;
                    let text = std::str::from_utf8(&sealed).ok().and_then(|sealed| crypto::decrypt_bytes(sealed, passphrase).ok());
                    text.map(|content| (sha(&sealed), content))
                }
                false => None,
            });
        }
        // Deleted files are opened too, unless another note is still locked with the same record
        // of them: then they stay sealed for that one.
        let kept_by_another = self.load_notes().iter().any(|n| n.path != note.path && n.locked && n.sealed_meta == note.sealed_meta);
        let owners = [locked_id.clone(), fm_str(&written, "id").unwrap_or_default()];
        let turns = match &hidden {
            Some(hidden) if !kept_by_another => self.open_trashed(&owners, &open_id, &hidden.files, passphrase)?,
            _ => Vec::new(),
        };
        let mut record = Record {
            unlock: true,
            before: locked_id,
            after: open_id.clone(),
            note_temp: temp_beside(&note.path),
            stem: hidden.as_ref().map(|h| h.stem.clone()),
            ..Record::default()
        };
        let mut new_files: Vec<(String, Vec<u8>)> = Vec::new();
        for ((file, shown), content) in note.attachments.iter_mut().zip(&open.attachments).zip(contents) {
            let was = hidden.as_ref().and_then(|h| h.files.iter().find(|(own, _)| *own == file.id)).map(|(_, was)| was);
            let current = file.path.clone();
            *file = was.unwrap_or(shown).clone();
            let Some(plain) = current.strip_suffix(".locked") else { continue };
            file.path = was.map_or(plain, |was| was.path.trim_end_matches(".locked")).to_string();
            let Some((sealed_sha, content)) = content else {
                // One damaged file does not keep the note locked.
                file.name += STILL_LOCKED;
                file.path = current;
                continue;
            };
            let own = |id: &str, name: &str| format!("Attachments/{}/{}-{}", safe_filename(&open_id, "note"), id, safe_filename(name, "attachment"));
            if copy {
                file.path = own(&file.id, &file.name);
            }
            // Never over a file that holds something else.
            let holds_another = |rel: &str| {
                let target = safe_join(self.root(), rel)?;
                Ok::<_, FormatError>(taken(&target) && fs::read(target).ok().as_deref() != Some(&content) || new_files.iter().any(|(planned, other)| planned == rel && *other != content))
            };
            if holds_another(&file.path)? {
                file.path = own(&new_id("att"), &file.name);
            }
            record.gone.push(Plain { path: current, sealed: file.path.clone(), sha: sealed_sha, sealed_sha: sha(&content), ..Plain::default() });
            if !taken(&safe_join(self.root(), &file.path)?) && new_files.iter().all(|(planned, _)| *planned != file.path) {
                new_files.push((file.path.clone(), content));
            }
        }
        for (swap, new) in turns {
            if let Some(new) = new {
                new_files.push((new_form(&swap.item, true), new));
            }
            record.swaps.push(swap);
        }
        record.made = new_files.iter().map(|(path, content)| Made::new(path, content)).collect();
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

        let at = self.write_record(&record)?;
        let written = (|| {
            for (made, (_, content)) in record.made.iter().zip(&new_files) {
                self.make(made, content)?;
            }
            self.put_note_through(&note, Some(&safe_join(self.root(), &record.note_temp)?))
        })();
        let saved_id = open_id;
        self.settle(&at, &record);
        let left = self.leftovers(&record);
        match written {
            Err(error) if left.is_empty() => Err(error),
            Err(error) => Err(FormatError::Conflict(format!("The note is still locked ({error}), but this is readable: {}.", left.join("; ")))),
            Ok(_) if !left.is_empty() => Err(FormatError::Conflict(format!("The note is unlocked, but this is still sealed: {}.", left.join("; ")))),
            Ok(_) => self.note(&saved_id),
        }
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
}

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::format::*;
use crate::links::{extract_inline_tags, extract_wikilinks, link_first_mention};
use crate::{crypto, scrub_secrets};

use super::folders::folder_name;
use super::{
    BacklinkEntry, Item, LOCKED_BODY, NoteEdit, NoteMentionsView, Result, WorkspaceVault, copy_mark, invalid, link_name, missing, new_id, now, same_version,
};

impl WorkspaceVault {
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
    pub(super) fn relocate_note_held(&self, note: &mut NoteItem, target_folder: &str) -> Result<()> {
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

    /// Records which department a note was sent to. The note itself did not change.
    pub fn mark_note_pushed(&self, id: &str, target: &str) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        note.pushed_to = Some(target.to_string());
        self.put_note(&note)
    }
}

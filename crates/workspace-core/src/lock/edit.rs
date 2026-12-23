//! Changing a locked note with its passphrase. The new text is encrypted in memory and only
//! that is written, so nothing readable reaches the disk.

use serde::Deserialize;

use super::{LOCK_ID, Result, invalid, moved_in_clear};
use crate::format::*;
use crate::links::{extract_inline_tags, extract_wikilinks};
use crate::vault::{WorkspaceVault, link_name, now, same_version};
use crate::crypto::{Keys, is_bound, is_sealed};

#[derive(Debug, Clone, Deserialize)]
pub struct LockedEdit {
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// The version this edit was made from.
    pub version: Option<String>,
}

impl WorkspaceVault {
    /// Saves a change to a locked note, which stays locked. Returns it as it reads.
    pub fn save_locked(&self, id: &str, passphrase: &str, edit: LockedEdit) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let mut note = self.note(id)?;
        let Some(blob) = note.encrypted_blob.clone().filter(|_| note.locked) else {
            return invalid("This note is not locked. Open it again.");
        };
        same_version(edit.version.as_deref(), &note.version, "note")?;
        self.unchanged(&note.path)?;
        // Only the passphrase of this note may write it.
        let keys = Keys::like(passphrase, &blob).map_err(FormatError::Validation)?;
        let bound = self.bound(&note)?;
        keys.open(&bound, "body", &blob).map_err(FormatError::Validation)?;
        let Some(mut hidden) = self.hidden(&note, &keys, &bound)? else {
            return invalid("Close this note and open it with its passphrase again before you change it.");
        };
        let title = edit.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return invalid("Give the note a title.");
        }
        // Kept as written: it is encrypted, and a key that was taken out could not be got back.
        let body = edit.body;
        let inline = extract_inline_tags(&body);
        if title != hidden.title {
            // Links to the old title keep working once the lock is taken off.
            let named = |l: &str| link_name(l).eq_ignore_ascii_case(&hidden.title);
            let used = self.load_notes().iter().any(|n| n.outgoing_links.iter().any(|l| named(l)))
                || self.load_tasks().iter().any(|t| t.source.as_deref().is_some_and(named));
            hidden.aliases.retain(|a| !a.eq_ignore_ascii_case(&title));
            if used && !hidden.aliases.iter().any(|a| a.eq_ignore_ascii_case(&hidden.title)) {
                hidden.aliases.push(hidden.title.clone());
            }
            hidden.stem = safe_filename(&title, "Untitled");
            hidden.title = title;
        }
        hidden.tags = edit.tags.into_iter().filter(|t| !inline.iter().any(|i| i.eq_ignore_ascii_case(t))).collect();

        // A file whose name ends as a sealed one does was sealed under that name by an earlier
        // version, or taken for sealed and moved in clear. Looked at on every save: one that could
        // not be read before may be here now.
        for file in &note.attachments {
            let Some((_, was)) = hidden.files.iter_mut().find(|(own, was)| *own == file.id && was.path.ends_with(".locked")) else { continue };
            let Ok(raw) = self.read_unlinked(&file.path) else { continue };
            if is_sealed(&raw) {
                // Only the first form kept the ending on what it had sealed.
                if std::str::from_utf8(&raw).is_ok_and(|text| !is_bound(text)) {
                    was.path = was.path.trim_end_matches(".locked").to_string();
                }
            } else if moved_in_clear(was, &raw) {
                let sealed = keys.seal(&bound, &format!("file/{}", file.id), &raw).map_err(FormatError::Validation)?;
                atomic_write(&self.inside(&file.path)?, sealed.as_bytes())?;
            }
        }
        let seal = |field: &str, content: &[u8]| keys.seal(&bound, field, content).map_err(FormatError::Validation);
        note.encrypted_blob = Some(seal("body", body.as_bytes())?);
        note.sealed_meta = Some(seal("meta", serde_yaml_ng::to_string(&hidden)?.as_bytes())?);
        note.title_marks.clear();
        note.extra.insert(LOCK_ID.into(), serde_yaml_ng::Value::String(bound.clone()));
        self.remember_locked(&bound, std::iter::once(&hidden.title).chain(&hidden.aliases), &hidden.id)?;
        note.updated = now();

        let mut open = self.put_note(&note)?;
        for file in &mut open.attachments {
            if let Some((_, was)) = hidden.files.iter().find(|(own, _)| *own == file.id) {
                (file.name, file.mime) = (was.name.clone(), was.mime.clone());
            }
        }
        open.word_count = body.split_whitespace().count();
        open.outgoing_links = extract_wikilinks(&body);
        open.tags = hidden.tags;
        open.tags.extend(inline);
        (open.title, open.aliases, open.extra, open.source_ref, open.body) = (hidden.title, hidden.aliases, hidden.extra, hidden.source_ref, body);
        Ok(open)
    }
}

//! Changing a locked note with its passphrase. The new text is encrypted in memory and only
//! that is written, so nothing readable reaches the disk.

use serde::Deserialize;

use super::{Result, invalid, mark};
use crate::defense::scrub_secrets;
use crate::format::*;
use crate::links::{extract_inline_tags, extract_wikilinks};
use crate::vault::{WorkspaceVault, link_name, now, same_version};
use crate::crypto;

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
        crypto::decrypt_note_body(&blob, passphrase).map_err(FormatError::Validation)?;
        let Some(mut hidden) = self.hidden(&note, passphrase)? else {
            return invalid("Close this note and open it with its passphrase again before you change it.");
        };
        let title = edit.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return invalid("Give the note a title.");
        }
        let body = scrub_secrets(&edit.body).redacted_text;
        let inline = extract_inline_tags(&body);
        if title != hidden.title {
            // Links to the old title keep working once the lock is taken off.
            let used = self.load_notes().iter().any(|n| n.outgoing_links.iter().any(|l| link_name(l).eq_ignore_ascii_case(&hidden.title)));
            hidden.aliases.retain(|a| !a.eq_ignore_ascii_case(&title));
            if used && !hidden.aliases.iter().any(|a| a.eq_ignore_ascii_case(&hidden.title)) {
                hidden.aliases.push(hidden.title.clone());
            }
            hidden.stem = safe_filename(&title, "Untitled");
            hidden.title = title;
        }
        hidden.tags = edit.tags.into_iter().filter(|t| !inline.iter().any(|i| i.eq_ignore_ascii_case(t))).collect();

        let seal = |content: &[u8]| crypto::encrypt_bytes(content, passphrase).map_err(FormatError::Validation);
        note.encrypted_blob = Some(crypto::encrypt_note_body(&body, passphrase).map_err(FormatError::Validation)?);
        note.sealed_meta = Some(seal(serde_yaml_ng::to_string(&hidden)?.as_bytes())?);
        note.title_marks = std::iter::once(&hidden.title).chain(&hidden.aliases).filter_map(|t| mark(t)).collect();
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

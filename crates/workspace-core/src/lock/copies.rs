//! What this computer remembers of the notes it locked, and the readable copies of a note that
//! are still in the vault when it is locked. Mercury names those and changes none of them.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{LOCK_ID, digest, mark, title_mark};
use crate::files::Reader;
use crate::format::*;
use crate::vault::WorkspaceVault;

pub(super) const LOCKED_HERE: &str = "locked.json";
/// A line this long is taken to be the note's own words wherever it is found.
const PASSAGE: usize = 40;
const MOST_BYTES: u64 = 2 * 1024 * 1024;
const MOST_NAMED: usize = 20;

/// Kept in the private state folder and never in the vault, which is synced: a mark tells the
/// length of a title and whether a guess at it is right.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Known {
    /// Marks of the titles, see [`mark`].
    pub titles: Vec<String>,
    /// Marks of the ids the note had before it was locked under another.
    pub was: Vec<String>,
}

fn matches(marked: &str, text: &str) -> bool {
    let mut parts = marked.splitn(3, ':');
    let (Some(salt), Some(_), Some(of)) = (parts.next(), parts.next(), parts.next()) else { return false };
    digest(salt, &text.trim().to_ascii_lowercase()) == of
}

/// The id a note was locked under.
pub(crate) fn lock_id(note: &NoteItem) -> &str {
    note.extra.get(LOCK_ID).and_then(|id| id.as_str()).unwrap_or(&note.id)
}

/// Whether `text` holds `word` on its own, both in lower case.
fn says(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric) && !text[at + word.len()..].starts_with(char::is_alphanumeric))
}

impl WorkspaceVault {
    pub(crate) fn locked_here(&self) -> BTreeMap<String, Known> {
        crate::files::settings(&self.state_dir().join(LOCKED_HERE)).ok().flatten().unwrap_or_default()
    }

    pub(super) fn remember_locked<'a>(&self, id: &str, titles: impl Iterator<Item = &'a String>, was: &str) -> Result<(), FormatError> {
        let mut known = self.locked_here();
        let entry = known.entry(id.into()).or_default();
        entry.titles = titles.filter_map(|title| title_mark(title)).collect();
        if was != id && !entry.was.iter().any(|marked| matches(marked, was)) {
            entry.was.extend(mark(was));
        }
        let text = serde_json::to_vec(&known).map_err(|e| FormatError::Validation(e.to_string()))?;
        write_private(&self.state_dir().join(LOCKED_HERE), &text)
    }

    /// Notes that the locked note `id` was the open note `was`, for a lock made on another
    /// computer.
    pub(crate) fn remember_was(&self, id: &str, was: &str) -> Result<(), FormatError> {
        let mut known = self.locked_here();
        let entry = known.entry(id.into()).or_default();
        if entry.was.iter().any(|marked| matches(marked, was)) {
            return Ok(());
        }
        entry.was.extend(mark(was));
        let text = serde_json::to_vec(&known).map_err(|e| FormatError::Validation(e.to_string()))?;
        write_private(&self.state_dir().join(LOCKED_HERE), &text)
    }

    /// Whether the locked `note` had the id `id` before it was locked.
    pub fn was_locked_as(&self, note: &NoteItem, id: &str) -> bool {
        self.locked_here().get(lock_id(note)).is_some_and(|known| known.was.iter().any(|marked| matches(marked, id)))
    }

    /// [`Self::was_locked_as`] for any of the locked `notes`, read once for many ids.
    pub fn formerly<'a>(&self, notes: impl Iterator<Item = &'a NoteItem>) -> Box<dyn Fn(&str) -> bool + Send> {
        let mut here = self.locked_here();
        let marks: Vec<String> = notes.filter_map(|note| here.remove(lock_id(note))).flat_map(|known| known.was).collect();
        Box::new(move |id| marks.iter().any(|marked| matches(marked, id)))
    }

    /// Names the files that still hold the title of `before`, a passage of its text or a copy
    /// under its id, for the person who locks it to see to.
    pub fn copies_left(&self, before: &NoteItem) -> Option<String> {
        let titles = std::iter::once(&before.title).chain(&before.aliases).map(|t| t.trim().to_lowercase()).filter(|t| t.chars().count() >= 4);
        let titles: Vec<String> = titles.collect();
        let passages: Vec<String> = before.body.lines().map(str::trim).filter(|l| l.chars().count() >= PASSAGE).map(str::to_lowercase).collect();
        let mut found = Vec::new();
        let mut open = vec![self.root().to_path_buf()];
        while let Some(folder) = open.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
                let rel = path.strip_prefix(self.root()).map(Path::to_string_lossy).unwrap_or_default().into_owned();
                if kind.is_dir() {
                    // Attachments are sealed with the note, and its versions are removed.
                    if !matches!(rel.as_str(), "Attachments" | ".rain/versions") {
                        open.push(path);
                    }
                    continue;
                }
                if !kind.is_file() || entry.metadata().is_ok_and(|m| m.len() > MOST_BYTES) {
                    continue;
                }
                let Ok(text) = Reader::default().text(&path) else { continue };
                let fields = split_frontmatter(&text).0;
                if fm_bool(&fields, "locked") == Some(true) {
                    continue;
                }
                let lower = text.to_lowercase();
                let named = rel.to_lowercase();
                if fm_str(&fields, "id").is_some_and(|id| id == before.id)
                    || passages.iter().any(|line| lower.contains(line))
                    || titles.iter().any(|title| says(&lower, title) || says(&named, title))
                {
                    found.push(rel);
                }
            }
        }
        found.sort();
        let more = found.len().saturating_sub(MOST_NAMED);
        found.truncate(MOST_NAMED);
        if more > 0 {
            found.push(format!("and {more} more"));
        }
        (!found.is_empty()).then(|| format!("Readable copies remain in the vault, which Mercury does not change: {}.", found.join(", ")))
    }
}

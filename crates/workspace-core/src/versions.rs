//! Older forms of a note. Each time its title or text changes, the form it had is written as a
//! small Markdown file in `.rain/versions/<note id>/`, which search, exports, agents and MCP
//! never read. A locked note keeps none.

use std::fs;
use std::path::PathBuf;

use serde::Serialize;

use crate::defense::scrub_secrets;
use crate::files::{ReadError, Reader, away};
use crate::format::*;
use crate::vault::{NoteEdit, WorkspaceVault, parse_note, taken};

pub(crate) const FOLDER: &str = ".rain/versions";
const MOST: usize = 30;
const MOST_BYTES: u64 = 2 * 1024 * 1024;
/// A form that another computer's text replaced stays this long, past both bounds: the server
/// decides how often and how much it replaces, and could push the person's own text out.
const SPARED_DAYS: i64 = 30;
const REPLACED: &str = "from: another computer\n";

type Result<T> = std::result::Result<T, FormatError>;

#[derive(Debug, Clone, Serialize)]
pub struct NoteVersion {
    pub id: String,
    /// When it stopped being the text of the note.
    pub saved: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub body: String,
}

fn gone() -> FormatError {
    FormatError::NotFound("This version is no longer kept.".into())
}

impl WorkspaceVault {
    fn versions_dir(&self, note: &str) -> PathBuf {
        self.root().join(FOLDER).join(safe_filename(note, "note"))
    }

    /// The ids of the kept versions, newest first. One that is only in the cloud counts too.
    fn version_ids(&self, note: &str) -> Vec<String> {
        let entries = fs::read_dir(self.versions_dir(note)).into_iter().flatten().flatten();
        let id = |name: String| {
            let real = name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")).unwrap_or(&name);
            real.strip_suffix(".md").filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric())).map(String::from)
        };
        let mut ids: Vec<String> = entries.filter_map(|e| id(e.file_name().to_string_lossy().into_owned())).collect();
        ids.sort_by(|a, b| b.cmp(a));
        ids
    }

    fn read_version(&self, note: &str, id: &str) -> Result<NoteVersion> {
        let path = self.versions_dir(note).join(format!("{id}.md"));
        let raw = Reader::default().text(&path).map_err(|why| match why {
            ReadError::Gone => gone(),
            ReadError::Skipped(reason) => FormatError::Unavailable(reason),
        })?;
        let (fields, body) = split_frontmatter(&raw);
        Ok(NoteVersion {
            id: id.into(),
            saved: fm_str(&fields, "saved").unwrap_or_default(),
            title: fm_str(&fields, "title").unwrap_or_default(),
            body: body.strip_suffix('\n').unwrap_or(&body).to_string(),
        })
    }

    /// Whether the person may see older versions of this note. Programs outside Mercury never.
    fn has_history(&self, note: &str) -> Result<bool> {
        if self.is_for_assistants() {
            return Err(FormatError::NotFound("Older versions are only shown in Mercury.".into()));
        }
        Ok(!self.note(note)?.locked)
    }

    /// The older versions of a note, newest first, without their text.
    pub fn versions(&self, note: &str) -> Result<Vec<NoteVersion>> {
        if !self.has_history(note)? {
            return Ok(Vec::new());
        }
        let listed = self.version_ids(note).into_iter().map(|id| {
            let unread = || NoteVersion { id: id.clone(), saved: String::new(), title: "This version cannot be read right now".into(), body: String::new() };
            let mut version = self.read_version(note, &id).unwrap_or_else(|_| unread());
            version.body.clear();
            version
        });
        Ok(listed.collect())
    }

    pub fn version(&self, note: &str, id: &str) -> Result<NoteVersion> {
        // The id is part of a path, so only one that is listed is opened.
        if !self.has_history(note)? || !self.version_ids(note).iter().any(|known| known == id) {
            return Err(gone());
        }
        self.read_version(note, id)
    }

    /// Gives a note the title and text of an older version. What it holds now is kept first.
    pub fn restore_version(&self, note: &str, id: &str, expected: Option<&str>) -> Result<NoteItem> {
        let _lock = self.lock()?;
        let old = self.version(note, id)?;
        self.save_note_held(NoteEdit {
            id: Some(note.into()),
            title: Some(old.title),
            body: Some(old.body),
            version: expected.map(String::from),
            ..Default::default()
        })
    }

    /// Keeps the form `found` of a note's file, when `next` changes its title or text, and says
    /// whether it did. The caller holds the lock and has not written yet, so a failure here changes
    /// nothing.
    pub(crate) fn keep_version(&self, found: &[u8], next: &NoteItem) -> Result<bool> {
        self.keep_form(found, next, "")
    }

    /// [`Self::keep_version`] for text that another computer's replaces.
    pub(crate) fn keep_replaced(&self, found: &[u8], next: &NoteItem) -> Result<bool> {
        self.keep_form(found, next, REPLACED)
    }

    fn keep_form(&self, found: &[u8], next: &NoteItem, from: &str) -> Result<bool> {
        let Ok(raw) = std::str::from_utf8(found) else { return Ok(false) };
        let before = parse_note(&next.path, "", raw, Default::default);
        let same_title = before.title.is_empty() || before.title == next.title;
        if before.locked || (same_title && before.body.trim_end() == next.body.trim_end()) {
            return Ok(false);
        }
        let title = if before.title.is_empty() { &next.title } else { &before.title };
        let now = chrono::Utc::now();
        let dir = self.versions_dir(&next.id);
        let mut stamp: u128 = now.format("%Y%m%d%H%M%S%6f").to_string().parse().expect("only digits");
        while taken(&dir.join(format!("{stamp}.md"))) {
            stamp += 1;
        }
        let text = format!(
            "---\ntitle: {}\nsaved: {}\n{from}---\n\n{}\n",
            serde_json::Value::String(title.clone()),
            serde_json::Value::String(now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
            scrub_secrets(&before.body).redacted_text.trim_end(),
        );
        atomic_create(&dir.join(format!("{stamp}.md")), text.as_bytes())?;
        self.prune_versions(&next.id);
        Ok(true)
    }

    /// Removes the oldest past the bounds. The newest one stays however large it is.
    fn prune_versions(&self, note: &str) {
        let dir = self.versions_dir(note);
        let (mut bytes, mut full) = (0, false);
        let since = (chrono::Utc::now() - chrono::Duration::days(SPARED_DAYS)).format("%Y%m%d%H%M%S%6f").to_string();
        let spared = |id: &str, path: &PathBuf| {
            let replaced = || fs::read_to_string(path).is_ok_and(|text| text.split("\n---\n").next().is_some_and(|head| format!("{head}\n").contains(REPLACED)));
            *id >= *since.as_str() && replaced()
        };
        for (place, id) in self.version_ids(note).iter().enumerate() {
            let path = dir.join(format!("{id}.md"));
            // One in the cloud takes no room here and is not removed there.
            if away(&path) {
                continue;
            }
            bytes += fs::metadata(&path).map_or(0, |m| m.len());
            full |= place > 0 && (place >= MOST || bytes > MOST_BYTES);
            if full && !spared(id, &path) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// Removes every version of a note, for a lock or a deletion for good.
    pub(crate) fn drop_versions(&self, note: &str) -> std::io::Result<()> {
        match fs::remove_dir_all(self.versions_dir(note)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Versions of a note that was locked on another computer may arrive here afterwards.
    pub(crate) fn drop_versions_of_locked(&self) {
        if fs::read_dir(self.root().join(FOLDER)).is_ok_and(|mut entries| entries.next().is_some()) {
            let notes = self.load_notes();
            // A locked file may only say it is a note that is still open here, which keeps them. Of two
            // files with one id the list gives the second a suffix, so that counts too.
            let open = |id: &str| {
                let same = |rest: &str| rest.is_empty() || rest.len() == 7 && rest.starts_with('-');
                notes.iter().any(|n| !n.locked && n.id.strip_prefix(id).is_some_and(same))
            };
            for note in notes.iter().filter(|n| n.locked && !open(&n.id)) {
                let _ = self.drop_versions(&note.id);
            }
        }
    }
}

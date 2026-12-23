use std::collections::BTreeSet;

use crate::files::{away, settings};
use crate::format::*;

use super::{Result, WorkspaceVault, invalid, missing};

impl WorkspaceVault {
    // ---- Folders ----

    pub fn list_folders(&self) -> Vec<String> {
        self.folders_with(&self.load_notes())
    }

    pub(super) fn folders_with(&self, notes: &[NoteItem]) -> Vec<String> {
        let mut out = self.extra_folders().unwrap_or_default();
        out.insert("Notes".into());
        out.extend(notes.iter().map(|n| n.folder.clone()));
        out.into_iter().collect()
    }

    /// Folders that a person made. They stay when they are empty.
    fn extra_folders(&self) -> Result<BTreeSet<String>> {
        let saved: Option<Vec<String>> = settings(&self.root.join(".rain/folders.json")).map_err(FormatError::Unavailable)?;
        Ok(saved.unwrap_or_default().into_iter().filter(|f| !f.trim().is_empty()).collect())
    }

    fn save_folders(&self, folders: &BTreeSet<String>) -> Result<()> {
        let text = serde_json::to_vec_pretty(folders).map_err(|e| FormatError::Validation(e.to_string()))?;
        atomic_write(&self.root.join(".rain/folders.json"), &text)
    }

    pub fn create_folder(&self, name: &str) -> Result<Vec<String>> {
        let name = folder_name(name)?;
        let _lock = self.lock()?;
        if !self.list_folders().iter().any(|f| f.eq_ignore_ascii_case(&name)) {
            let mut folders = self.extra_folders()?;
            folders.insert(name);
            self.save_folders(&folders)?;
        }
        Ok(self.list_folders())
    }

    /// Renames a folder and the folders inside it. Every note in them moves along.
    pub fn rename_folder(&self, from: &str, to: &str) -> Result<Vec<String>> {
        let to = folder_name(to)?;
        let _lock = self.lock()?;
        let same = from.eq_ignore_ascii_case(&to);
        if !same && self.list_folders().iter().any(|f| f.eq_ignore_ascii_case(&to)) {
            return Err(FormatError::Conflict(format!("There is already a folder called {to}.")));
        }
        self.move_folder(from, |rest| format!("{to}{rest}"), true)
    }

    /// Deletes a folder. Its notes, and those of the folders inside it, move to Notes.
    pub fn delete_folder(&self, name: &str) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        self.move_folder(name, |_| "Notes".into(), false)
    }

    fn move_folder(&self, from: &str, target: impl Fn(&str) -> String, keep: bool) -> Result<Vec<String>> {
        let from = from.trim();
        if from.eq_ignore_ascii_case("Notes") {
            return invalid("The Notes folder cannot be renamed or deleted.");
        }
        let inside = |folder: &str| folder.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with('/')).map(&target);
        let folders = self.extra_folders()?;
        if !self.list_folders().iter().any(|f| inside(f).is_some()) {
            return Err(missing("folder"));
        }
        let mut to_move: Vec<(NoteItem, String)> = Vec::new();
        for note in self.load_notes() {
            if let Some(folder) = inside(&note.folder) {
                let normalized = folder_name(&folder)?;
                if note.locked && note.encrypted_blob.is_none() {
                    return invalid("The encrypted text of this note is missing from its file. Mercury leaves the file as it is.");
                }
                self.unchanged(&note.path)?;
                let abs = crate::places::ensure_no_symlink_escape(&self.root, &note.path)?;
                if away(&abs) {
                    return Err(FormatError::Unavailable(
                        "A note in this folder is still in the cloud, not on this computer. Download it first before moving the folder.".into(),
                    ));
                }
                to_move.push((note, normalized));
            }
        }
        for (mut note, target_folder) in to_move {
            self.relocate_note_held(&mut note, &target_folder)?;
            self.put_note(&note)?;
        }
        if let Ok(old_dir_rel) = crate::places::dir_rel(from) {
            let _ = crate::places::prune_empty_dirs(&self.root, &old_dir_rel);
        }
        let mut left: BTreeSet<String> = folders.iter().filter(|f| inside(f).is_none()).cloned().collect();
        if keep {
            left.insert(target(""));
            left.extend(folders.iter().filter_map(|f| inside(f)));
        }
        self.save_folders(&left)?;
        Ok(self.list_folders())
    }

    // ---- Tidy folders ----

    /// Previews which existing notes under `Notes/` are not yet in their folder on disk.
    /// Performs zero writes.
    pub fn preview_tidy_folders(&self) -> crate::places::TidyPlan {
        let locations: Vec<crate::places::NoteLocation> = self
            .load_notes()
            .into_iter()
            .filter(|n| n.path.starts_with("Notes/"))
            .map(|n| crate::places::NoteLocation {
                id: n.id,
                path: n.path,
                folder: n.folder,
                title: n.title,
            })
            .collect();
        crate::places::plan_tidy(&self.root, &locations)
    }

    /// Moves all previewed notes into their `Notes/<folder>/<Title>.md` subdirectories without
    /// overwriting existing files, and updates the in-memory cache and search index.
    pub fn apply_tidy_folders(&self) -> Result<crate::places::TidyReport> {
        let _lock = self.lock()?;
        let plan = self.preview_tidy_folders();
        let report = crate::places::apply_tidy(&self.root, &plan);
        for mv in &report.moved {
            self.forget(&mv.from);
            let item = self.reload(&mv.to).ok();
            let _ = self.index_file(&mv.to, item.as_ref());
        }
        Ok(report)
    }

    /// Restores files moved by a previous tidy run that are still where Mercury put them.
    pub fn undo_tidy_folders(&self, moved: &[crate::places::TidyMove]) -> Result<crate::places::TidyReport> {
        let _lock = self.lock()?;
        let report = crate::places::undo_tidy(&self.root, moved);
        for mv in &report.moved {
            self.forget(&mv.from);
            let item = self.reload(&mv.to).ok();
            let _ = self.index_file(&mv.to, item.as_ref());
        }
        Ok(report)
    }
}

pub(super) fn folder_name(name: &str) -> Result<String> {
    if name.trim().is_empty() {
        return invalid("Choose a folder name without a leading dot or a backslash.");
    }
    crate::places::normalize_folder(name)
}

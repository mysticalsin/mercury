//! The folders of notes.

use super::*;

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
    pub(super) fn extra_folders(&self) -> Result<BTreeSet<String>> {
        let saved: Option<Vec<String>> = settings(&self.root.join(".rain/folders.json")).map_err(FormatError::Unavailable)?;
        Ok(saved.unwrap_or_default().into_iter().filter(|f| !f.trim().is_empty()).map(|f| places::folder(&f)).collect())
    }

    pub(super) fn save_folders(&self, folders: &BTreeSet<String>) -> Result<()> {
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
        // A Mac takes `work` and `Work` for one directory, so only its spelling changes.
        if same
            && let Some(dir) = places::directory(&self.root, from.trim())
            && let Some((above, old)) = dir.rsplit_once('/')
        {
            let new = safe_filename(to.rsplit('/').next().unwrap_or(&to), "Folder");
            if new != old && self.root.join(&dir).is_dir() {
                fs::rename(self.root.join(&dir), self.root.join(format!("{above}/{new}")))?;
            }
        }
        self.move_folder(from, |rest| format!("{to}{rest}"), true)
    }

    /// Deletes a folder. Its notes, and those of the folders inside it, move to Notes.
    pub fn delete_folder(&self, name: &str) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        self.move_folder(name, |_| "Notes".into(), false)
    }

    pub(super) fn move_folder(&self, from: &str, target: impl Fn(&str) -> String, keep: bool) -> Result<Vec<String>> {
        let from = from.trim();
        if from.eq_ignore_ascii_case("Notes") {
            return invalid("The Notes folder cannot be renamed or deleted.");
        }
        let inside = |folder: &str| folder.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with('/')).map(&target);
        let folders = self.extra_folders()?;
        if !self.list_folders().iter().any(|f| inside(f).is_some()) {
            return Err(missing("folder"));
        }
        let moving: Vec<NoteItem> = self.load_notes().into_iter().filter(|n| inside(&n.folder).is_some()).collect();
        // All or nothing: a folder is not left half moved.
        if moving.iter().any(|n| places::is_away(&self.root.join(&n.path))) {
            return Err(FormatError::Unavailable("Some notes in this folder are still in the cloud, not on this computer. Download them first.".into()));
        }
        for mut note in moving {
            note.folder = inside(&note.folder).expect("chosen by it");
            self.relocate(&mut note)?;
            self.put_note(&note)?;
        }
        let mut left: BTreeSet<String> = folders.iter().filter(|f| inside(f).is_none()).cloned().collect();
        if keep {
            left.insert(target(""));
            left.extend(folders.iter().filter_map(|f| inside(f)));
        }
        self.save_folders(&left)?;
        Ok(self.list_folders())
    }
}

pub(super) fn folder_name(name: &str) -> Result<String> {
    let parts: Vec<&str> = name.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    let clean = parts.join("/");
    if clean.is_empty() || clean.len() > 120 || parts.iter().any(|p| p.starts_with('.')) || clean.contains(['\\', '\n', '\r', '\t']) {
        return invalid("Choose a folder name without a leading dot or a backslash.");
    }
    Ok(places::folder(&clean))
}

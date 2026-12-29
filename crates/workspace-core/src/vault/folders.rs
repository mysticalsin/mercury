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
        if let Some(closed) = self.closed_here() {
            out.retain(|folder| !closed.folder(folder));
        }
        out.into_iter().collect()
    }

    /// Folders that a person made. They stay when they are empty.
    pub(super) fn extra_folders(&self) -> Result<BTreeSet<String>> {
        let saved: Option<Vec<String>> = settings(&self.root.join(".rain/folders.json")).map_err(FormatError::Unavailable)?;
        Ok(saved.unwrap_or_default().into_iter().filter(|f| !f.trim().is_empty()).map(|f| places::folder(&f)).collect())
    }

    pub(super) fn save_folders(&self, folders: &BTreeSet<String>) -> Result<()> {
        let text = serde_json::to_vec_pretty(folders).map_err(|e| FormatError::Validation(e.to_string()))?;
        atomic_write(&self.root.join(".rain/folders.json"), &text)?;
        self.bump_cache_epoch();
        Ok(())
    }

    /// Adds the folders an archive says a person made, so that the empty ones are there too.
    pub(crate) fn merge_folders(&self, found: &[u8]) -> Result<()> {
        let theirs: Vec<String> = serde_json::from_slice(found).map_err(|e| FormatError::Validation(e.to_string()))?;
        let mut folders = self.extra_folders()?;
        folders.extend(theirs.iter().filter_map(|name| folder_name(name).ok()));
        self.save_folders(&folders)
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
        let all_notes = self.load_notes();
        if !same && self.folders_with(&all_notes).iter().any(|f| f.eq_ignore_ascii_case(&to)) {
            return Err(FormatError::Conflict(format!("There is already a folder called {to}.")));
        }
        self.check_movable_in(from, &all_notes)?;
        let mut dir_renamed = false;
        // A Mac takes `work` and `Work` for one directory, so only its spelling changes.
        if same
            && let Some(dir) = places::directory(&self.root, from.trim())
        {
            let (above, old) = dir.rsplit_once('/').unwrap_or(("", &dir));
            let new = safe_filename(to.rsplit('/').next().unwrap_or(&to), "Folder");
            if new != old && self.root.join(&dir).is_dir() {
                fs::rename(self.root.join(&dir), self.root.join(places::join(above, &new)))?;
                dir_renamed = true;
            }
        }
        let before = if dir_renamed { self.load_notes() } else { all_notes };
        let (left, moved_any) = self.move_folder_with(from, |rest| format!("{to}{rest}"), true, false, &before)?;
        let relinked = self.relink_moved_batched(&before);
        let smart = crate::gateway::move_smart_folders(&self.root, from.trim(), &to).map_err(FormatError::Unavailable);
        self.bump_cache_epoch();
        if moved_any || relinked || dir_renamed {
            // Single vault refresh + single search index sync for the entire batch.
            let _ = self.sync_index();
        }
        smart?;
        Ok(left)
    }

    /// Deletes a folder and the folders inside it: their notes go to the Trash, and every other file
    /// stays where it is. A note that only its folder closed to agents stays closed. Says how many
    /// notes went.
    pub fn trash_folder(&self, name: &str) -> Result<usize> {
        let name = name.trim();
        if name.eq_ignore_ascii_case("Notes") {
            return invalid("The Notes folder cannot be renamed or deleted.");
        }
        // By the very spelling: the list, and with it what the window counted, tells `work` from `Work`.
        let inside = |folder: &str| folder.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        let (going, closed): (Vec<NoteItem>, Vec<String>) = {
            let _lock = self.lock()?;
            if !self.list_folders().iter().any(|f| inside(f)) {
                return Err(missing("folder"));
            }
            self.check_movable(name)?;
            let going: Vec<NoteItem> = self.load_notes().into_iter().filter(|n| inside(&n.folder)).collect();
            // Closed one by one before the folder is forgotten, so a restored note stays closed.
            let closed = self.closed_before_move(name, |_| "Notes".into(), false, &going)?;
            (going, closed)
        };
        for note in &going {
            self.delete_note(&note.id)?;
        }
        let _lock = self.lock()?;
        let mut folders = self.extra_folders()?;
        folders.retain(|f| !inside(f));
        self.save_folders(&folders)?;
        let mut left: Vec<String> = going.iter().filter_map(|n| n.path.rsplit_once('/').map(|p| p.0.to_string())).collect();
        left.extend(places::directory(&self.root, name));
        left.sort_by_key(|dir| std::cmp::Reverse(dir.len()));
        left.iter().for_each(|dir| places::prune(&self.root, dir));
        // Once the folders are cleared away: one that still holds a canvas stays closed.
        self.closed_after_move(&closed)?;
        Ok(going.len())
    }

    /// Deletes a folder. Its notes, and those of the folders inside it, move to Notes.
    pub fn delete_folder(&self, name: &str) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        self.move_folder(name, |_| "Notes".into(), false)
    }

    /// Fails before anything moves when a note of the folder cannot move, and names them all.
    pub(super) fn check_movable(&self, from: &str) -> Result<()> {
        self.check_movable_in(from, &self.load_notes())
    }

    fn check_movable_in(&self, from: &str, notes: &[NoteItem]) -> Result<()> {
        let from = from.trim();
        let inside = |folder: &str| folder.strip_prefix(from).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        let stuck: Vec<String> = notes.iter().filter(|n| inside(&n.folder)).filter_map(|n| self.stuck(n).map(|why| format!("{} ({why})", n.path))).collect();
        if stuck.is_empty() {
            return Ok(());
        }
        Err(FormatError::Conflict(format!("Nothing was changed, because these notes cannot be moved: {}.", stuck.join(", "))))
    }

    fn stuck(&self, note: &NoteItem) -> Option<String> {
        let path = self.root.join(&note.path);
        if places::is_away(&path) {
            return Some("in the cloud, not on this computer".into());
        }
        if note.locked && note.encrypted_blob.is_none() {
            return Some("its encrypted text is missing".into());
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::MetadataExt;
            // The "Locked" box of the Finder, and the flags that only allow adding.
            if fs::symlink_metadata(&path).is_ok_and(|m| m.st_flags() & 0x0006_0006 != 0) {
                return Some("locked in Finder".into());
            }
        }
        self.read_file(&note.path, "note").err().map(|e| e.to_string())
    }

    pub(super) fn move_folder(&self, from: &str, target: impl Fn(&str) -> String, keep: bool) -> Result<Vec<String>> {
        let all_notes = self.load_notes();
        let (folders, _) = self.move_folder_with(from, target, keep, true, &all_notes)?;
        Ok(folders)
    }

    fn move_folder_with(&self, from: &str, target: impl Fn(&str) -> String, keep: bool, sync: bool, all_notes: &[NoteItem]) -> Result<(Vec<String>, bool)> {
        let from = from.trim();
        if from.eq_ignore_ascii_case("Notes") {
            return invalid("The Notes folder cannot be renamed or deleted.");
        }
        // Without regard to case: after a change of spelling only, the disk already says the new one.
        let inside = |folder: &str| {
            let (head, rest) = folder.split_at_checked(from.len())?;
            (head.eq_ignore_ascii_case(from) && (rest.is_empty() || rest.starts_with('/'))).then(|| target(rest))
        };
        let folders = self.extra_folders()?;
        if !self.folders_with(all_notes).iter().any(|f| inside(f).is_some()) {
            return Err(missing("folder"));
        }
        self.check_movable_in(from, all_notes)?;
        let moving: Vec<NoteItem> = all_notes.iter().filter(|n| inside(&n.folder).is_some()).cloned().collect();
        // One may still fail, when something changes while this runs. The others go on, and the
        // list of folders is saved either way.
        let mut failed = Vec::new();
        let mut moved_any = false;
        let closed_before = self.closed_before_move(from, |rest| target(rest), keep, &moving)?;
        for note in moving {
            let path = note.path.clone();
            let done = self.note(&note.id).and_then(|note| match inside(&note.folder) {
                Some(folder) => {
                    self.set_folder_batched(note, folder)?;
                    moved_any = true;
                    Ok(())
                }
                None => Ok(()),
            });
            if let Err(e) = done {
                failed.push(format!("{path} ({e})"));
            }
        }
        if failed.is_empty() {
            self.closed_after_move(&closed_before)?;
        }
        let mut left: BTreeSet<String> = folders.iter().filter(|f| !failed.is_empty() || inside(f).is_none()).cloned().collect();
        if keep {
            left.insert(target(""));
            left.extend(folders.iter().filter_map(|f| inside(f)));
        }
        self.save_folders(&left)?;
        if (moved_any && sync) || !failed.is_empty() {
            self.bump_cache_epoch();
            let _ = self.sync_index();
        }
        if !failed.is_empty() {
            return Err(FormatError::Conflict(format!("These notes could not be moved and are still in {from}: {}.", failed.join(", "))));
        }
        let current_notes = self.notes_in(&self.shared.files.lock().expect("vault files"));
        Ok((self.folders_with(&current_notes), moved_any))
    }
}

pub(crate) fn folder_name(name: &str) -> Result<String> {
    let parts: Vec<&str> = name.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    let clean = parts.join("/");
    if clean.is_empty() || clean.len() > 120 || parts.iter().any(|p| p.starts_with('.')) || clean.contains(['\\', '\n', '\r', '\t']) {
        return invalid("Choose a folder name without a leading dot or a backslash.");
    }
    Ok(places::folder(&clean))
}

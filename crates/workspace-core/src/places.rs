//! Tidy folders: one place decides where every note file lives on disk (`Notes/<folder>/<Title>.md`).
//!
//! Rules (`docs/rebuild/FOLDERS.md`):
//! 1. One function (`note_place`) decides the file path for every way context enters the vault.
//! 2. Existing names are never overwritten; collisions (including case-only and iCloud placeholders)
//!    receive a numbered suffix (`Title 2.md`, `Title 3.md`, ...).
//! 3. Folders Mercury empties are pruned when only Finder's `.DS_Store` remains.
//! 4. The disk wins for any note in a subfolder under `Notes/`; a note directly in `Notes/` keeps
//!    its frontmatter folder until tidied or moved.
//! 5. A crash between rename and frontmatter rewrite never loses a note because rule 4 resolves the
//!    right folder from the renamed path.
//! 6. Files that are away in iCloud (`.Name.md.icloud`) are never moved and count as taken.
//! 7. Existing notes stay where they are until the user previews and confirms "Tidy folders".

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::files::away;
use crate::format::{FormatError, safe_filename, safe_join};

const NOTES_ROOT: &str = "Notes";
const MAX_FOLDER_DEPTH: usize = 12;
const MAX_FOLDER_LEN: usize = 240;

/// Normalizes a logical folder path (such as `"Work/Plans"` or `"Notes"`).
/// Rejects path traversal, backslashes, control characters, and hidden segments.
pub fn normalize_folder(raw: &str) -> Result<String, FormatError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(NOTES_ROOT) {
        return Ok(NOTES_ROOT.into());
    }
    if trimmed.contains('\\') || trimmed.chars().any(|c| c.is_control()) {
        return Err(FormatError::Validation("Folder names cannot contain backslashes or control characters.".into()));
    }

    let mut segments: Vec<String> = Vec::new();
    for piece in trimmed.split('/') {
        let seg = piece.trim();
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." || seg.starts_with('.') {
            return Err(FormatError::UnsafePath(raw.into()));
        }
        let cleaned = safe_filename(seg, "Folder");
        if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
            return Err(FormatError::UnsafePath(raw.into()));
        }
        segments.push(cleaned);
    }

    // Strip a leading "Notes/" prefix so Notes/Work/Plans never nests as Notes/Notes/Work/Plans.
    if segments.first().is_some_and(|s| s.eq_ignore_ascii_case(NOTES_ROOT)) {
        segments.remove(0);
    }

    if segments.is_empty() {
        return Ok(NOTES_ROOT.into());
    }
    if segments.len() > MAX_FOLDER_DEPTH {
        return Err(FormatError::Validation(format!(
            "Folders can be nested at most {MAX_FOLDER_DEPTH} levels deep."
        )));
    }
    let joined = segments.join("/");
    if joined.len() > MAX_FOLDER_LEN {
        return Err(FormatError::Validation("Folder path is too long.".into()));
    }
    Ok(joined)
}

/// Computes the logical folder for a note copied from an external app or created locally:
/// - App copy: `<App>/<remote folder>` (leading to `Notes/<App>/<remote folder>/Title.md`)
/// - Local note: normalized explicit folder (or `"Notes"`).
pub fn folder_for_source(
    source_app: Option<&str>,
    remote_folder: Option<&str>,
    explicit_folder: Option<&str>,
) -> Result<String, FormatError> {
    if let Some(app) = source_app.map(str::trim).filter(|s| !s.is_empty()) {
        let app_seg = safe_filename(app, "Imported");
        let sub = remote_folder
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(NOTES_ROOT));
        return match sub {
            Some(remote) => normalize_folder(&format!("{app_seg}/{remote}")),
            None => normalize_folder(&app_seg),
        };
    }
    normalize_folder(explicit_folder.unwrap_or(NOTES_ROOT))
}

/// Returns the vault-relative directory containing notes for `folder`:
/// `"Notes"` for root notes, or `"Notes/<folder>"` for nested folders.
pub fn dir_rel(folder: &str) -> Result<String, FormatError> {
    let norm = normalize_folder(folder)?;
    if norm == NOTES_ROOT {
        Ok(NOTES_ROOT.into())
    } else {
        Ok(format!("{NOTES_ROOT}/{norm}"))
    }
}

/// Rule 4 ("The disk wins"):
/// - A file inside a subfolder `Notes/<sub...>/<file>.md` belongs to `<sub...>`.
/// - A file directly in `Notes/<file>.md` is an untidied legacy note and keeps its frontmatter
///   folder if valid, otherwise `"Notes"`.
pub fn folder_from_disk(rel: &str, frontmatter_folder: Option<&str>) -> String {
    let clean = rel.trim().replace('\\', "/");
    let under_notes = clean.strip_prefix("Notes/").unwrap_or(&clean);
    if let Some((parent, _file)) = under_notes.rsplit_once('/') {
        let parent = parent.trim_matches('/');
        if !parent.is_empty()
            && let Ok(norm) = normalize_folder(parent)
        {
            return norm;
        }
    }
    frontmatter_folder
        .and_then(|f| normalize_folder(f).ok())
        .unwrap_or_else(|| NOTES_ROOT.into())
}

/// Verifies that no existing component along `root/<rel>` is a symbolic link and that the
/// relative path stays strictly inside `root`.
pub fn ensure_no_symlink_escape(root: &Path, rel: &str) -> Result<PathBuf, FormatError> {
    let joined = safe_join(root, rel)?;
    let mut cur = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(part) => {
                cur.push(part);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        return Err(FormatError::UnsafePath(format!(
                            "Mercury does not follow symbolic links inside the vault ({rel})."
                        )));
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == ErrorKind::NotFound => break,
                    Err(e) => return Err(FormatError::Io(e)),
                }
            }
            Component::CurDir => {}
            _ => return Err(FormatError::UnsafePath(rel.into())),
        }
    }
    Ok(joined)
}

/// Collects lowercase filenames already occupied inside `dir`, including iCloud placeholder markers
/// (`.Name.md.icloud` reserves `name.md` so nothing overwrites a cloud-evicted file).
fn taken_names_in_dir(dir: &Path) -> Result<HashSet<String>, FormatError> {
    let mut taken = HashSet::new();
    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(taken),
        Err(e) => return Err(FormatError::Io(e)),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix('.').and_then(|s| s.strip_suffix(".icloud")) {
            taken.insert(rest.to_lowercase());
        } else {
            taken.insert(name.to_lowercase());
        }
    }
    Ok(taken)
}

/// True when `rel` is already in the directory for `folder`.
pub fn is_in_folder(rel: &str, folder: &str) -> Result<bool, FormatError> {
    let want_dir = dir_rel(folder)?;
    let clean = rel.trim().replace('\\', "/");
    let parent = clean.rsplit_once('/').map_or("", |(p, _)| p);
    Ok(parent.eq_ignore_ascii_case(&want_dir))
}

/// One function decides where a note goes: `Notes/<folder>/<Title>.md`.
///
/// - Handles unsafe characters and reserved OS filenames via `safe_filename`.
/// - Avoids case-only collisions (`Plan.md` vs `plan.md`) and iCloud placeholders (`.Plan.md.icloud`).
/// - If `current_rel` already occupies a candidate slot in the target directory, reuses it cleanly.
/// - Rejects any symlink along the path.
pub fn note_place(
    root: &Path,
    folder: &str,
    title: &str,
    fallback: &str,
    current_rel: Option<&str>,
) -> Result<String, FormatError> {
    note_place_with_reserved(root, folder, title, fallback, current_rel, &HashSet::new())
}

fn note_place_with_reserved(
    root: &Path,
    folder: &str,
    title: &str,
    fallback: &str,
    current_rel: Option<&str>,
    extra_reserved: &HashSet<String>,
) -> Result<String, FormatError> {
    let target_dir_rel = dir_rel(folder)?;
    let target_dir = ensure_no_symlink_escape(root, &target_dir_rel)?;
    let mut taken = taken_names_in_dir(&target_dir)?;

    let current_in_same_dir: Option<String> = current_rel.and_then(|rel| {
        let clean = rel.trim().replace('\\', "/");
        let (parent, file) = clean.rsplit_once('/')?;
        parent.eq_ignore_ascii_case(&target_dir_rel).then(|| file.to_lowercase())
    });

    // Exclude the note's own current filename so saving/updating in place keeps its path.
    if let Some(ref own) = current_in_same_dir {
        taken.remove(own);
    }

    let base = safe_filename(title, fallback);
    for n in 1usize.. {
        let file = if n == 1 { format!("{base}.md") } else { format!("{base} {n}.md") };
        let candidate_rel = format!("{target_dir_rel}/{file}");
        let lower_file = file.to_lowercase();
        let lower_rel = candidate_rel.to_lowercase();
        let abs = ensure_no_symlink_escape(root, &candidate_rel)?;
        let cloud_away = away(&abs);
        if !taken.contains(&lower_file) && !extra_reserved.contains(&lower_rel) && !cloud_away {
            return Ok(candidate_rel);
        }
    }
    unreachable!("an endless numbering range always finds a free filename")
}

/// Result of moving one note file on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveOutcome {
    pub from: String,
    pub to: String,
    pub pruned_dirs: Vec<String>,
}

/// Safely moves a note file from `from_rel` to `to_rel` without overwriting an existing destination.
/// Refuses symlinks, vault escapes, and cloud-evicted `.icloud` placeholders.
/// Prunes emptied folders under `Notes/` when only `.DS_Store` remains.
pub fn move_note_file(root: &Path, from_rel: &str, to_rel: &str) -> Result<MoveOutcome, FormatError> {
    let from_abs = ensure_no_symlink_escape(root, from_rel)?;
    let to_abs = ensure_no_symlink_escape(root, to_rel)?;
    if away(&from_abs) {
        return Err(FormatError::Unavailable(
            "This note is still in the cloud, not on this computer. Download it first before moving.".into(),
        ));
    }
    if !from_abs.exists() {
        return Err(FormatError::NotFound(format!("Source file no longer exists: {from_rel}")));
    }
    if from_rel == to_rel {
        return Ok(MoveOutcome { from: from_rel.into(), to: to_rel.into(), pruned_dirs: Vec::new() });
    }
    let case_only = from_rel.eq_ignore_ascii_case(to_rel);
    if !case_only && (away(&to_abs) || to_abs.exists()) {
        return Err(FormatError::Conflict(format!("Destination already exists: {to_rel}")));
    }
    if let Some(parent) = to_abs.parent() {
        fs::create_dir_all(parent)?;
    }
    // Re-check symlinks after creating parent directories.
    let to_abs = ensure_no_symlink_escape(root, to_rel)?;

    if case_only {
        // Two-step rename handles case-insensitive filesystems (macOS APFS) cleanly without clobbering.
        let staging = from_abs.with_extension(format!("mercury-case-{}.tmp", uuid::Uuid::new_v4().simple()));
        fs::rename(&from_abs, &staging)?;
        if let Err(err) = fs::rename(&staging, &to_abs) {
            let _ = fs::rename(&staging, &from_abs);
            return Err(FormatError::Io(err));
        }
    } else {
        // Prefer non-clobbering hard_link + remove_file so concurrent writers can never overwrite `to_abs`.
        match fs::hard_link(&from_abs, &to_abs) {
            Ok(()) => {
                fs::remove_file(&from_abs)?;
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                return Err(FormatError::Conflict(format!("Destination already exists: {to_rel}")));
            }
            Err(_) => {
                // Fallback for filesystems that do not support hard links: verify target absent then rename.
                if to_abs.exists() || away(&to_abs) {
                    return Err(FormatError::Conflict(format!("Destination already exists: {to_rel}")));
                }
                fs::rename(&from_abs, &to_abs)?;
            }
        }
    }

    let pruned_dirs = match from_rel.rsplit_once('/') {
        Some((parent_rel, _)) => prune_empty_dirs(root, parent_rel)?,
        None => Vec::new(),
    };
    Ok(MoveOutcome { from: from_rel.into(), to: to_rel.into(), pruned_dirs })
}

/// Rule 3: Removes empty subdirectories under `Notes/` walking upward from `start_rel_dir` when
/// nothing except Finder's `.DS_Store` remains. Never removes `Notes` itself.
pub fn prune_empty_dirs(root: &Path, start_rel_dir: &str) -> Result<Vec<String>, FormatError> {
    let mut pruned = Vec::new();
    let mut current = start_rel_dir.trim().replace('\\', "/").trim_matches('/').to_string();

    while current.starts_with("Notes/") {
        let abs = match ensure_no_symlink_escape(root, &current) {
            Ok(p) => p,
            Err(_) => break,
        };
        let entries: Vec<PathBuf> = match fs::read_dir(&abs) {
            Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).collect(),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                current = current.rsplit_once('/').map_or(String::new(), |(p, _)| p.into());
                continue;
            }
            Err(_) => break,
        };
        let has_other = entries.iter().any(|p| p.file_name().and_then(|n| n.to_str()) != Some(".DS_Store"));
        if has_other {
            break;
        }
        for ds in entries {
            if ds.file_name().and_then(|n| n.to_str()) == Some(".DS_Store") {
                let _ = fs::remove_file(ds);
            }
        }
        if fs::remove_dir(&abs).is_ok() {
            pruned.push(current.clone());
            current = current.rsplit_once('/').map_or(String::new(), |(p, _)| p.into());
        } else {
            break;
        }
    }
    Ok(pruned)
}

/// Summary of one note needed to plan "Tidy folders".
#[derive(Debug, Clone)]
pub struct NoteLocation {
    pub id: String,
    pub path: String,
    pub folder: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyMove {
    pub note_id: String,
    pub title: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidySkip {
    pub note_id: String,
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyPlan {
    pub moves: Vec<TidyMove>,
    pub skipped: Vec<TidySkip>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyReport {
    pub moved: Vec<TidyMove>,
    pub skipped: Vec<TidySkip>,
    pub pruned_dirs: Vec<String>,
}

/// Previews which existing notes are not yet in their folder (`Notes/<folder>/<Title>.md`).
/// Performs zero writes.
pub fn plan_tidy(root: &Path, notes: &[NoteLocation]) -> TidyPlan {
    let mut plan = TidyPlan::default();
    let mut reserved: HashSet<String> = HashSet::new();

    for note in notes {
        if !note.path.replace('\\', "/").starts_with("Notes/") {
            continue;
        }
        let Ok(in_place) = is_in_folder(&note.path, &note.folder) else {
            plan.skipped.push(TidySkip {
                note_id: note.id.clone(),
                path: note.path.clone(),
                reason: "Invalid folder name.".into(),
            });
            continue;
        };
        if in_place {
            continue;
        }
        let abs = match ensure_no_symlink_escape(root, &note.path) {
            Ok(p) => p,
            Err(e) => {
                plan.skipped.push(TidySkip {
                    note_id: note.id.clone(),
                    path: note.path.clone(),
                    reason: e.to_string(),
                });
                continue;
            }
        };
        if away(&abs) {
            plan.skipped.push(TidySkip {
                note_id: note.id.clone(),
                path: note.path.clone(),
                reason: "File is still in the cloud (.icloud placeholder).".into(),
            });
            continue;
        }
        if !abs.exists() {
            plan.skipped.push(TidySkip {
                note_id: note.id.clone(),
                path: note.path.clone(),
                reason: "File is missing on disk.".into(),
            });
            continue;
        }
        match note_place_with_reserved(root, &note.folder, &note.title, "Untitled", Some(&note.path), &reserved) {
            Ok(dest) => {
                reserved.insert(dest.to_lowercase());
                plan.moves.push(TidyMove {
                    note_id: note.id.clone(),
                    title: note.title.clone(),
                    from: note.path.clone(),
                    to: dest,
                });
            }
            Err(e) => {
                plan.skipped.push(TidySkip {
                    note_id: note.id.clone(),
                    path: note.path.clone(),
                    reason: e.to_string(),
                });
            }
        }
    }
    plan
}

/// Applies a previewed `TidyPlan`, moving each file without overwriting and pruning empty folders.
pub fn apply_tidy(root: &Path, plan: &TidyPlan) -> TidyReport {
    let mut report = TidyReport { moved: Vec::new(), skipped: plan.skipped.clone(), pruned_dirs: Vec::new() };
    for mv in &plan.moves {
        match move_note_file(root, &mv.from, &mv.to) {
            Ok(outcome) => {
                report.moved.push(mv.clone());
                report.pruned_dirs.extend(outcome.pruned_dirs);
            }
            Err(e) => {
                report.skipped.push(TidySkip {
                    note_id: mv.note_id.clone(),
                    path: mv.from.clone(),
                    reason: e.to_string(),
                });
            }
        }
    }
    report
}

/// Undoes a previous tidy run: restores only files that are still at `mv.to` and whose original
/// `mv.from` slot is still free.
pub fn undo_tidy(root: &Path, moved: &[TidyMove]) -> TidyReport {
    let mut report = TidyReport::default();
    for mv in moved.iter().rev() {
        let current = match ensure_no_symlink_escape(root, &mv.to) {
            Ok(p) => p,
            Err(e) => {
                report.skipped.push(TidySkip { note_id: mv.note_id.clone(), path: mv.to.clone(), reason: e.to_string() });
                continue;
            }
        };
        if !current.exists() {
            report.skipped.push(TidySkip {
                note_id: mv.note_id.clone(),
                path: mv.to.clone(),
                reason: "File was moved or deleted since tidying.".into(),
            });
            continue;
        }
        match move_note_file(root, &mv.to, &mv.from) {
            Ok(outcome) => {
                report.moved.push(TidyMove {
                    note_id: mv.note_id.clone(),
                    title: mv.title.clone(),
                    from: mv.to.clone(),
                    to: mv.from.clone(),
                });
                report.pruned_dirs.extend(outcome.pruned_dirs);
            }
            Err(e) => {
                report.skipped.push(TidySkip {
                    note_id: mv.note_id.clone(),
                    path: mv.to.clone(),
                    reason: e.to_string(),
                });
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Notes")).unwrap();
        dir
    }

    #[test]
    fn normalizes_folders_and_builds_source_app_paths() {
        assert_eq!(normalize_folder("").unwrap(), "Notes");
        assert_eq!(normalize_folder("Notes").unwrap(), "Notes");
        assert_eq!(normalize_folder("Notes/Work/Plans").unwrap(), "Work/Plans");
        assert_eq!(normalize_folder("  Work / Q4: <Plans>? ").unwrap(), "Work/Q4 Plans");
        assert!(normalize_folder("../etc").is_err());
        assert!(normalize_folder("Work/.hidden").is_err());
        assert!(normalize_folder("Work\\Plans").is_err());

        assert_eq!(
            folder_for_source(Some("Apple Notes"), Some("Work/Specs"), None).unwrap(),
            "Apple Notes/Work/Specs"
        );
        assert_eq!(folder_for_source(Some("Obsidian"), Some("Notes"), None).unwrap(), "Obsidian");
        assert_eq!(folder_for_source(None, None, Some("Finance")).unwrap(), "Finance");
    }

    #[test]
    fn note_place_handles_unsafe_names_case_collisions_numbering_and_icloud_placeholders() {
        let dir = temp_vault();
        let root = dir.path();

        // Root note with Windows reserved name
        assert_eq!(note_place(root, "Notes", "CON", "Untitled", None).unwrap(), "Notes/CON_note.md");

        // Subfolder placement
        let work = root.join("Notes/Work/Plans");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("Launch.md"), "first").unwrap();
        // iCloud placeholder counts as taken
        fs::write(work.join(".Launch 2.md.icloud"), "placeholder").unwrap();

        // Case-only collision (`launch`) + iCloud placeholder (`Launch 2`) -> picks `launch 3.md`
        let placed = note_place(root, "Work/Plans", "launch", "Untitled", None).unwrap();
        assert_eq!(placed, "Notes/Work/Plans/launch 3.md");

        // Updating an existing note in place keeps its own slot
        let kept = note_place(root, "Work/Plans", "Launch", "Untitled", Some("Notes/Work/Plans/Launch.md")).unwrap();
        assert_eq!(kept, "Notes/Work/Plans/Launch.md");
    }

    #[test]
    fn disk_wins_for_subfolders_and_root_notes_keep_frontmatter_folder() {
        // Crash between rename (`Notes/Work/Plans/Plan.md`) and frontmatter rewrite (`folder: "Inbox"`):
        // Rule 4 gives `Work/Plans` from disk!
        assert_eq!(folder_from_disk("Notes/Work/Plans/Plan.md", Some("Inbox")), "Work/Plans");
        // Untidied legacy note directly under `Notes/` keeps its frontmatter folder.
        assert_eq!(folder_from_disk("Notes/Plan.md", Some("Work/Plans")), "Work/Plans");
        assert_eq!(folder_from_disk("Notes/Plan.md", None), "Notes");
    }

    #[test]
    fn prune_empty_dirs_removes_ds_store_only_folders_and_preserves_notes_root() {
        let dir = temp_vault();
        let root = dir.path();
        let leaf = root.join("Notes/Alpha/Beta");
        fs::create_dir_all(&leaf).unwrap();
        fs::write(leaf.join(".DS_Store"), b"finder").unwrap();
        fs::write(root.join("Notes/Alpha/.DS_Store"), b"finder").unwrap();

        let pruned = prune_empty_dirs(root, "Notes/Alpha/Beta").unwrap();
        assert_eq!(pruned, vec!["Notes/Alpha/Beta", "Notes/Alpha"]);
        assert!(!root.join("Notes/Alpha").exists());
        assert!(root.join("Notes").is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_escape_the_vault() {
        use std::os::unix::fs::symlink;
        let dir = temp_vault();
        let outside = tempfile::tempdir().unwrap();
        symlink(outside.path(), dir.path().join("Notes/Escape")).unwrap();

        assert!(note_place(dir.path(), "Escape", "Secret", "Untitled", None).is_err());
        assert!(move_note_file(dir.path(), "Notes/Escape/a.md", "Notes/a.md").is_err());
    }

    #[test]
    fn tidy_plan_apply_and_undo_handle_duplicates_icloud_and_external_moves() {
        let dir = temp_vault();
        let root = dir.path();
        fs::write(root.join("Notes/Spec.md"), "spec one").unwrap();
        fs::write(root.join("Notes/Spec old.md"), "spec two").unwrap();
        fs::write(root.join("Notes/.CloudOnly.md.icloud"), "evicted").unwrap();

        let notes = vec![
            NoteLocation {
                id: "n1".into(),
                path: "Notes/Spec.md".into(),
                folder: "Work/Specs".into(),
                title: "Spec".into(),
            },
            NoteLocation {
                id: "n2".into(),
                path: "Notes/Spec old.md".into(),
                folder: "Work/Specs".into(),
                title: "Spec".into(),
            },
            NoteLocation {
                id: "n3".into(),
                path: "Notes/CloudOnly.md".into(),
                folder: "Work/Specs".into(),
                title: "CloudOnly".into(),
            },
        ];

        // Preview writes nothing
        let plan = plan_tidy(root, &notes);
        assert_eq!(plan.moves.len(), 2);
        assert_eq!(plan.moves[0].to, "Notes/Work/Specs/Spec.md");
        assert_eq!(plan.moves[1].to, "Notes/Work/Specs/Spec 2.md");
        assert_eq!(plan.skipped.len(), 1);
        assert!(plan.skipped[0].reason.contains("cloud"));
        assert!(root.join("Notes/Spec.md").exists());

        // Apply moves both safely without overwriting
        let applied = apply_tidy(root, &plan);
        assert_eq!(applied.moved.len(), 2);
        assert_eq!(fs::read_to_string(root.join("Notes/Work/Specs/Spec.md")).unwrap(), "spec one");
        assert_eq!(fs::read_to_string(root.join("Notes/Work/Specs/Spec 2.md")).unwrap(), "spec two");
        assert!(!root.join("Notes/Spec.md").exists());

        // Simulate user moving `Spec 2.md` elsewhere before clicking Undo
        fs::rename(root.join("Notes/Work/Specs/Spec 2.md"), root.join("Notes/UserMoved.md")).unwrap();

        let undone = undo_tidy(root, &applied.moved);
        assert_eq!(undone.moved.len(), 1);
        assert_eq!(undone.moved[0].to, "Notes/Spec.md");
        assert_eq!(fs::read_to_string(root.join("Notes/Spec.md")).unwrap(), "spec one");
        assert_eq!(undone.skipped.len(), 1);
        assert!(undone.skipped[0].reason.contains("moved or deleted"));
        assert!(!root.join("Notes/Work").exists(), "emptied directory pruned on undo");
    }
}

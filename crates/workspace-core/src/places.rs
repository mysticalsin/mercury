//! Where a note's file goes. The folders on disk are the folders in Mercury, and nothing here
//! overwrites a file, leaves the vault through `..` or a link, or moves a file that is away.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use crate::files::away;
use crate::format::safe_filename;

/// The folder of a note that has none.
pub(crate) const ROOT: &str = "Notes";

/// The folders Mercury uses itself. What is in them is not a note.
const NOT_NOTES: [&str; 6] = ["Tasks", "Meetings", "Skills", "Orbs", "Templates", "Attachments"];
/// The folder an agent's memory is kept in. Its notes stay where they are.
const MEMORY: &str = "Memory";

/// The name of the folder of Mercury's own that `top` is, however the disk lets it be spelled.
pub(crate) fn own(top: &str) -> Option<&'static str> {
    NOT_NOTES.into_iter().find(|name| names_folder(top, name))
}

/// Whether a disk takes `top` for the folder `name`.
pub(crate) fn names_folder(top: &str, name: &str) -> bool {
    key(&seen(top)) == key(name)
}

/// A name without the marks that nobody sees and that an HFS disk passes over.
pub(crate) fn seen(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}')).collect()
}

/// What two names that a Mac takes for one have in common: capitals as Unicode folds them (the
/// long `ſ` is an `s`, `ß` is `ss`), and the way an accent is written.
pub(crate) fn key(name: &str) -> String {
    // The dotless i of Turkish is a letter of its own, although its capital is that of `i`.
    let fold = |c: char| {
        let both = c.to_lowercase().flat_map(char::to_uppercase).flat_map(char::to_lowercase);
        if c == '\u{131}' { vec![c] } else { both.collect() }
    };
    name.nfc().flat_map(fold).nfc().collect()
}

/// A folder as Mercury names it: `Work/Plans`, or `Notes` for none. The name may come from a
/// file written elsewhere, so `..` and hidden parts are dropped.
pub(crate) fn folder(name: &str) -> String {
    let mut parts: Vec<&str> = name.split(['/', '\\']).map(|p| p.trim().trim_start_matches('.').trim()).filter(|p| !p.is_empty()).collect();
    // `Notes/Notes` is a folder that is really called `Notes`, so it keeps both.
    if parts.first().is_some_and(|p| p.eq_ignore_ascii_case(ROOT)) && !parts.get(1).is_some_and(|p| p.eq_ignore_ascii_case(ROOT)) {
        parts.remove(0);
    }
    if parts.is_empty() { ROOT.into() } else { parts.join("/") }
}

/// The parts of a folder's name, below `Notes`.
fn names(folder_name: &str) -> Vec<String> {
    let name = folder(folder_name);
    if name == ROOT {
        return Vec::new();
    }
    let mut parts: Vec<String> = name.split('/').map(String::from).collect();
    if parts[0].eq_ignore_ascii_case(ROOT) {
        parts.remove(0);
    }
    parts
}

/// The folder that the directories `dirs` below `Notes` are.
fn of_directories(dirs: &[&str]) -> String {
    let under = dirs.first().is_some_and(|d| d.eq_ignore_ascii_case(ROOT));
    folder(&format!("{}{}", if under { "Notes/" } else { "" }, dirs.join("/")))
}

/// Whether the directories `dirs` below `Notes` are the folder: under its own name, which a
/// person may have given them in Finder, or under the name Mercury would have made for it.
fn holds(dirs: &[&str], folder_name: &str) -> bool {
    let parts = names(folder_name);
    key(&of_directories(dirs)) == key(&folder(folder_name))
        || (parts.len() == dirs.len() && parts.iter().zip(dirs).all(|(part, dir)| key(&safe_filename(part, "Folder")) == key(dir)))
}

/// The folder of a note read from `rel`, whose file says `written`. The disk wins: a file in a
/// subfolder of `Notes` is in that folder. Only a file directly in `Notes` goes by its own line.
pub(crate) fn folder_of(rel: &str, written: Option<String>) -> String {
    let parts: Vec<&str> = rel.split('/').collect();
    let dirs = &parts[1..parts.len().saturating_sub(1).max(1)];
    if parts[0] == MEMORY {
        return written.unwrap_or_else(|| parts[..parts.len() - 1].join("/"));
    }
    if parts[0] != ROOT {
        // A file of a folder as a person arranged it. Only one at the very top goes by its line.
        let dir = parts[..parts.len() - 1].join("/");
        return folder(if dir.is_empty() { written.as_deref().unwrap_or(ROOT) } else { &dir });
    }
    let written = written.map(|w| folder(&w));
    match written {
        Some(written) if dirs.is_empty() || holds(dirs, &written) => written,
        _ if dirs.is_empty() => ROOT.into(),
        _ => of_directories(dirs),
    }
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |p| p.0)
}

/// True when the file at `rel` is in the directory of `folder_name`. An agent's memory never moves.
pub(crate) fn in_place(rel: &str, folder_name: &str) -> bool {
    let dirs: Vec<&str> = parent(rel).split('/').collect();
    match dirs[0] {
        MEMORY => true,
        ROOT => holds(&dirs[1..], folder_name),
        dir => key(&folder(if dir.is_empty() { ROOT } else { parent(rel) })) == key(&folder(folder_name)),
    }
}

/// The directory of a folder, relative to the vault, spelled as the directories that are there.
/// `None` when a link or a file is in the way.
pub(crate) fn directory(root: &Path, folder_name: &str) -> Option<String> {
    directory_for(root, folder_name, false)
}

/// `directory` for a note that is now at `rel`: one from the top of the folder stays up there.
pub(crate) fn directory_of_move(root: &Path, folder_name: &str, rel: &str) -> Option<String> {
    directory_for(root, folder_name, parent(rel).split('/').next() != Some(ROOT))
}

fn directory_for(root: &Path, folder_name: &str, outside: bool) -> Option<String> {
    // A directory that is there under the folder's own name is used. Only a new one is named safely.
    let mut parts = names(folder_name);
    let mut dir = ROOT.to_string();
    // A folder that a person has beside `Notes` keeps its notes there.
    if let Some(first) = parts.first().filter(|first| own(first).is_none() && !names_folder(first, MEMORY) && !first.eq_ignore_ascii_case(ROOT)) {
        let there = fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| key(n) == key(first));
        let under = root.join(ROOT).join(first).is_dir() || root.join(ROOT).join(safe_filename(first, "Folder")).is_dir();
        match there {
            Some(there) if !under && fs::symlink_metadata(root.join(&there)).is_ok_and(|m| m.is_dir()) => dir = there,
            None if !under && outside => dir = safe_filename(first, "Folder"),
            _ => {}
        }
        if dir != ROOT {
            parts.remove(0);
        }
    }
    for part in parts {
        let own = spelled(root, dir.clone(), &[part.as_str()])?;
        dir = if root.join(&own).is_dir() { own } else { spelled(root, dir, &[safe_filename(&part, "Folder")])? };
    }
    Some(dir)
}

/// `dir` with `parts` below it, each spelled as what is there. `None` for a link or a file.
pub(crate) fn spelled(root: &Path, mut dir: String, parts: &[impl AsRef<str>]) -> Option<String> {
    for part in parts {
        let part = part.as_ref();
        let wanted = key(part);
        let mut there: Vec<String> = fs::read_dir(root.join(&dir))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| key(n) == wanted)
            .collect();
        there.sort_by_key(|n| n != part);
        let name = there.into_iter().next().unwrap_or_else(|| part.to_string());
        dir = format!("{dir}/{name}");
        match fs::symlink_metadata(root.join(&dir)) {
            Ok(found) if !found.is_dir() => return None,
            Err(e) if e.kind() != io::ErrorKind::NotFound => return None,
            _ => {}
        }
    }
    Some(dir)
}

/// The names taken in a directory, also by files that a cloud service keeps away.
fn used(root: &Path, dir: &str) -> HashSet<String> {
    let entries = fs::read_dir(root.join(dir)).into_iter().flatten().flatten();
    entries
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let real = name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud"));
            key(real.unwrap_or(&name))
        })
        .collect()
}

/// `dir/name`, where an empty `dir` is the top of the vault.
pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.into() } else { format!("{dir}/{name}") }
}

/// The first of `Title.md`, `Title 2.md`, ... in `dir` that nothing has, on disk or in `claimed`.
pub(crate) fn free(root: &Path, dir: &str, stem: &str, claimed: &HashSet<String>) -> String {
    let used = used(root, dir);
    let open = |name: &String| !used.contains(&key(name)) && !claimed.contains(&key(&join(dir, name)));
    let name = std::iter::once(format!("{stem}.md")).chain((2..).map(|n| format!("{stem} {n}.md"))).find(open);
    join(dir, &name.expect("an endless range"))
}

/// Where a new note goes. When its folder cannot hold it, it goes into `Notes`, where the line
/// in the file keeps the folder.
pub fn note_stem(title: &str) -> String {
    let trimmed = title.trim();
    let bytes = trimmed.as_bytes();
    let without_md = if bytes.len() > 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md") {
        trimmed[..bytes.len() - 3].trim_end()
    } else {
        trimmed
    };
    safe_filename(&without_md.replace(LINK_BREAKERS, " "), "Untitled")
}

/// What ends or breaks a link, so that the name of a note's file has none of it.
pub(crate) const LINK_BREAKERS: [char; 4] = ['#', '^', '[', ']'];

/// Where a new note goes, under the file name `note_stem` gives it.
pub(crate) fn new_note(root: &Path, folder_name: &str, title: &str) -> String {
    let dir = directory(root, folder_name).unwrap_or_else(|| ROOT.into());
    free(root, &dir, &note_stem(title), &HashSet::new())
}

/// True when the content is in a cloud service and not on this computer.
pub(crate) fn is_away(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const DATALESS: u32 = 0x4000_0000;
        if fs::symlink_metadata(path).is_ok_and(|m| m.st_flags() & DATALESS != 0) {
            return true;
        }
    }
    away(path)
}

/// Renames a file and fails when the new name is taken.
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use rustix::io::Errno;
        match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
            // Some network drives cannot do this in one step.
            Err(Errno::NOTSUP | Errno::INVAL | Errno::NOSYS) => {}
            done => return Ok(done?),
        }
    }
    if to.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}

/// Removes directories under `Notes` that a move or a delete has left with nothing but Finder's
/// own file in them. `dir` is relative to the vault.
pub(crate) fn prune(root: &Path, dir: &str) {
    let mut dir = dir;
    while dir.strip_prefix(ROOT).is_some_and(|rest| rest.starts_with('/')) {
        let path = root.join(dir);
        let Ok(entries) = fs::read_dir(&path) else { return };
        let names: Vec<_> = entries.flatten().map(|e| e.file_name()).collect();
        if names.iter().any(|n| n != ".DS_Store") {
            return;
        }
        if !names.is_empty() && fs::remove_file(path.join(".DS_Store")).is_err() {
            return;
        }
        // Fails when something arrived meanwhile.
        if fs::remove_dir(&path).is_err() {
            return;
        }
        dir = parent(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disk_wins_except_for_a_file_directly_in_notes() {
        let of = |rel, written: &str| folder_of(rel, Some(written.to_string()).filter(|w| !w.is_empty()));
        assert_eq!(of("Notes/Plan.md", ""), "Notes");
        assert_eq!(of("Notes/Plan.md", "Work/Plans"), "Work/Plans");
        assert_eq!(of("Notes/Home/Plan.md", "Work"), "Home");
        assert_eq!(of("Notes/Work/Plan.md", "Notes"), "Work");
        assert_eq!(of("Notes/Work/Plan.md", ""), "Work");
        assert_eq!(of("Notes/q3 plans/Plan.md", "Q3: Plans"), "Q3: Plans");
        assert_eq!(of("Notes/Cafe\u{301}/Plan.md", "Caf\u{e9}"), "Caf\u{e9}");
        assert_eq!(of("Memory/a/Plan.md", ""), "Memory/a");
    }

    #[test]
    fn a_folder_name_cannot_leave_the_vault() {
        assert_eq!(folder("../../etc"), "etc");
        assert_eq!(folder(" .rain/..\\x "), "rain/x");
        assert_eq!(folder("Notes/Work"), "Work");
        assert_eq!(folder(".."), "Notes");
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(new_note(dir.path(), "../up", "../../out"), "Notes/up/out.md");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_a_folder_and_nothing_is_replaced() {
        let (dir, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(dir.path().join("Notes/Work")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("Notes/Away")).unwrap();
        fs::write(dir.path().join("Notes/Work/Plan.md"), "kept").unwrap();
        assert_eq!(directory(dir.path(), "Away"), None);
        assert_eq!(directory(dir.path(), "away/deeper"), None);
        assert_eq!(new_note(dir.path(), "Away", "Plan"), "Notes/Plan.md");
        assert_eq!(new_note(dir.path(), "work", "plan"), "Notes/Work/plan 2.md");
        fs::write(dir.path().join("Notes/Work/.Big.md.icloud"), "").unwrap();
        assert_eq!(new_note(dir.path(), "Work", "Big"), "Notes/Work/Big 2.md");
        fs::write(dir.path().join("Notes/other.md"), "other").unwrap();
        assert!(rename_new(&dir.path().join("Notes/other.md"), &dir.path().join("Notes/Work/Plan.md")).is_err());
        assert_eq!(fs::read_to_string(dir.path().join("Notes/Work/Plan.md")).unwrap(), "kept");
    }

    #[test]
    fn a_title_ending_in_md_never_gets_a_double_extension() {
        assert_eq!(note_stem("Plan.md"), "Plan");
        assert_eq!(note_stem("README.MD"), "README");
        assert_eq!(note_stem("Q4 Notes.md  "), "Q4 Notes");
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(new_note(dir.path(), "Notes", "Plan.md"), "Notes/Plan.md");
    }
}

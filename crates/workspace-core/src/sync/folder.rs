//! A folder of a vault as one side of a round: this Mac's, and on the server the person's own.
//! Files travel byte for byte, so a locked note travels locked and nothing gets a header. What is
//! replaced is kept, as an earlier version of a note's text or else in the trash, and what is
//! deleted goes to the trash. What a lock took away is neither: it would stay readable.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use super::{Cut, Done, Entry, Listing, Side, key};
use crate::files::Stamp;
use crate::format::{atomic_write, safe_filename, safe_join, version_of};
use crate::lock::lock_id;
use crate::places;
use crate::format::NoteItem;
use crate::vault::{WorkspaceVault, parse_note};

/// A larger file is not carried, and is said so.
pub const MOST_BYTES: u64 = 25 * 1024 * 1024;
const TOO_LARGE: &str = "This file is larger than 25 MB, so it is not kept in step.";
/// The longest path inside a notes folder, in bytes, that a new file or folder may have. A disk takes
/// longer ones only until the folder is copied to a deeper place, as a backup of a server does.
pub const MOST_PATH: usize = 600;
pub const TOO_LONG: &str = "This path is too long to be kept: use shorter names, or fewer folders inside one another.";
const ATTACHMENTS: &str = "Attachments";

impl WorkspaceVault {
    /// Brings search up to what a round wrote, and removes earlier versions of notes that arrived
    /// locked.
    pub fn settle_arrived(&self) {
        self.drop_versions_of_locked();
        self.look();
    }

    /// For a server: a locked note has arrived as a new file. Unless it is still open here, what
    /// this vault kept of its open form goes.
    pub fn arrived_locked(&self, path: &str) {
        let Ok(text) = std::fs::read_to_string(self.root().join(path)) else { return };
        let note = parse_note(path, &stem(path), &text, Default::default);
        let id = lock_id(&note);
        if note.locked && !self.load_notes().iter().any(|open| !open.locked && lock_id(open) == id) {
            let _ = self.drop_versions(id);
            self.drop_open_copies(&[id], path);
        }
    }

    /// Whether this folder here can be kept in step. Not where the Brain is kept as files: each
    /// computer writes its own there, and two of them would take each other's for the person's.
    pub fn can_keep_in_step(&self, folder: &str) -> bool {
        let top = places::key(folder.split('/').next().unwrap_or_default());
        can_be_chosen(folder)
            && self.brain_folder().is_ok_and(|brain| [brain.folder, brain.sources].iter().all(|name| places::key(name) != top))
    }
}

/// Whether a path, relative to the vault, may be carried: no hidden file, nothing outside, and of
/// Mercury's own folders only the attachments.
pub fn carried(path: &str) -> bool {
    let plain = |part: &str| {
        let seen = places::seen(part);
        !seen.is_empty() && !seen.starts_with('.') && !part.contains(['\\', '\0'])
    };
    let top = path.split('/').next().unwrap_or_default();
    let own = places::own(top).is_some_and(|name| name != ATTACHMENTS) || places::names_folder(top, "Memory");
    !own && path.split('/').all(plain)
}

/// Whether this folder of a vault can be kept in step.
pub fn can_be_chosen(folder: &str) -> bool {
    carried(folder) && !folder.split('/').next().is_some_and(|top| places::names_folder(top, ATTACHMENTS))
}

/// The folders of a vault that can be kept in step, as paths from its top.
pub fn folders(vault: &WorkspaceVault) -> Vec<String> {
    fn walk(vault: &WorkspaceVault, at: &str, found: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(vault.root().join(at)) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = places::join(at, &name);
            // What is true of a folder at the top is true of all in it.
            let may = if at.is_empty() { vault.can_keep_in_step(&path) } else { can_be_chosen(&path) };
            if found.len() < 2000 && may && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                found.push(path.clone());
                walk(vault, &path, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(vault, "", &mut found);
    found.sort();
    found
}

/// What was last read of a file, so that an unchanged one is not read again.
#[derive(Clone)]
struct Seen {
    stamp: Stamp,
    version: String,
    locked: bool,
    note: Option<String>,
    attached: Vec<String>,
    /// Where the files of this note's own are.
    own: String,
}

static SEEN: LazyLock<Mutex<HashMap<PathBuf, Seen>>> = LazyLock::new(Mutex::default);

/// Where Mercury puts the files of the note `id`, as a key.
pub(super) fn own_files(id: &str) -> String {
    key(&format!("Attachments/{}/", safe_filename(id, "note")))
}

const NOT_ITS_OWN: &str = "A note names this file, but it is not among that note's own attachments, so it stays where it is.";
const USED_OUTSIDE: &str = "A note outside this folder uses this file too, so it stays where it is.";

fn stem(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn is_note(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".md")
}

/// Whether `content`, as the file `path`, is a locked note.
pub(super) fn says_locked(path: &str, content: &[u8]) -> bool {
    is_note(path) && std::str::from_utf8(content).is_ok_and(|text| parse_note(path, &stem(path), text, Default::default).locked)
}

fn look(path: &Path, rel: &str) -> std::io::Result<Seen> {
    let stamp = Stamp::of(&fs::metadata(path)?);
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = seen.get(path).filter(|known| known.stamp == stamp) {
        return Ok(known.clone());
    }
    let content = fs::read(path)?;
    let mut found = Seen { stamp, version: version_of(&content), locked: false, note: None, attached: Vec::new(), own: String::new() };
    if is_note(rel)
        && let Ok(text) = std::str::from_utf8(&content)
    {
        // The name gives a note without an id the one the vault knows it by.
        let note = parse_note(rel, &stem(rel), text, Default::default);
        found.locked = note.locked;
        found.note = Some(lock_id(&note).to_string());
        found.own = own_files(&note.id);
        found.attached = note.attachments.into_iter().map(|file| file.path).collect();
    }
    // A file written within the last moments could change again without its time changing.
    let age = fs::metadata(path)?.modified().ok().and_then(|at| at.elapsed().ok());
    if age.is_some_and(|age| age.as_secs() >= 2) {
        seen.insert(path.to_path_buf(), found.clone());
    }
    Ok(found)
}

pub struct Folder {
    vault: WorkspaceVault,
    /// The folder that was listed, which stays when a deletion empties it.
    chosen: String,
}

impl Folder {
    pub fn new(vault: WorkspaceVault) -> Self {
        Self { vault, chosen: String::new() }
    }

    /// Names the folder that stays when a deletion empties it, for a side that was not listed.
    pub fn keeping(&mut self, folder: &str) {
        self.chosen = folder.to_string();
    }

    /// `rel` as the disk spells it. `None` when a link or something else is in the way, or when two
    /// files could be meant.
    fn spelled(&self, rel: &str) -> Option<String> {
        if !carried(rel) {
            return None;
        }
        let root = self.vault.root();
        let parts: Vec<&str> = rel.split('/').collect();
        let (name, above) = parts.split_last()?;
        let mut dir = String::new();
        for part in above {
            dir = places::join(&dir, &spelling(&root.join(&dir), part)?);
            match fs::symlink_metadata(root.join(&dir)) {
                Ok(found) if !found.is_dir() => return None,
                _ => {}
            }
        }
        let path = places::join(&dir, &spelling(&root.join(&dir), name)?);
        match fs::symlink_metadata(root.join(&path)) {
            Ok(found) if !found.is_file() => None,
            _ => safe_join(root, &path).ok().map(|_| path),
        }
    }

    fn add(&self, listing: &mut Listing, rel: &str, of: Option<String>) {
        let path = self.vault.root().join(rel);
        let at = key(rel);
        if places::is_away(&path) {
            listing.unknown.insert(at, "This file is still in the cloud, not on this computer.".into());
            return;
        }
        let Ok(found) = fs::symlink_metadata(&path) else { return };
        if !found.is_file() {
            listing.unknown.insert(at, "This is a link or not a file, so it is left where it is.".into());
        } else if found.len() > MOST_BYTES {
            listing.unknown.insert(at, TOO_LARGE.into());
        } else {
            match look(&path, rel) {
                Ok(seen) => {
                    // What a note names may have come from another computer: only its own
                    // files go along.
                    for attached in &seen.attached {
                        if key(attached).starts_with(&seen.own) {
                            self.add(listing, attached, Some(at.clone()));
                        } else {
                            listing.unknown.insert(key(attached), NOT_ITS_OWN.into());
                        }
                    }
                    let stamp = stamp_of(&seen.stamp);
                    let entry = Entry { path: rel.into(), version: seen.version, stamp, locked: seen.locked, note: seen.note, of };
                    if let Some(other) = listing.files.insert(at.clone(), entry)
                        && other.path != rel
                    {
                        listing.unknown.insert(at, "Two files here have names that a Mac takes for one.".into());
                    }
                }
                Err(_) => {
                    listing.unknown.insert(at, "This file cannot be read right now.".into());
                }
            }
        }
    }

    fn walk(&self, listing: &mut Listing, dir: &str) {
        let entries = fs::read_dir(self.vault.root().join(dir)).and_then(Iterator::collect::<std::io::Result<Vec<_>>>);
        let Ok(entries) = entries else {
            listing.unknown.insert(key(dir), "This folder cannot be read right now.".into());
            return;
        };
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            // A file that iCloud keeps away leaves `.Name.icloud`.
            if let Some(real) = name.strip_prefix('.') {
                if let Some(real) = real.strip_suffix(".icloud") {
                    listing.unknown.insert(key(&places::join(dir, real)), "This file is still in the cloud, not on this computer.".into());
                }
                continue;
            }
            let rel = places::join(dir, &name);
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                self.walk(listing, &rel);
            } else {
                self.add(listing, &rel, None);
            }
        }
    }

    fn current(&self, path: &str) -> Result<Option<Vec<u8>>, Cut> {
        match fs::read(self.vault.root().join(path)) {
            Ok(content) => Ok(Some(content)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(Cut(format!("A file cannot be read: {error}"))),
        }
    }

    /// Keeps what a file said before it is replaced. A note that arrives locked leaves nothing
    /// readable behind: no version, and not the open files that were attached to it.
    fn before_replacing(&self, path: &str, old: &[u8], new: &[u8]) -> Result<(), String> {
        let to_trash = || self.vault.trash_copy(path).map_err(|error| error.to_string());
        let (Ok(old_text), Ok(new_text), true) = (std::str::from_utf8(old), std::str::from_utf8(new), is_note(path)) else { return to_trash() };
        let stem = stem(path);
        let after = parse_note(path, &stem, new_text, Default::default);
        let before = parse_note(path, &stem, old_text, Default::default);
        if !after.locked {
            // No version when only the properties changed.
            return match self.vault.keep_replaced(path, old, &after) {
                // Under another note's history the words would be as good as gone.
                Ok(true) if before.id == after.id => Ok(()),
                Ok(_) => to_trash(),
                Err(error) => Err(error.to_string()),
            };
        }
        // Sealed already, so keeping it shows nothing, and it may be the only copy of its words.
        if before.locked {
            return to_trash();
        }
        let _ = self.vault.drop_versions(&before.id);
        // Only the open note's own id: what the arriving file calls itself may be another note.
        self.vault.drop_open_copies(&[lock_id(&before)], path);
        let sealed_are_here = after.attachments.iter().all(|file| self.vault.root().join(&file.path).is_file());
        if sealed_are_here && after.attachments.len() >= before.attachments.len() {
            for file in before.attachments.iter().filter(|file| after.attachments.iter().all(|kept| kept.path != file.path)) {
                let _ = fs::remove_file(self.vault.root().join(&file.path));
            }
        }
        Ok(())
    }
}

/// The name in `dir` of what `name` names there: itself when it is there or nothing is.
fn spelling(dir: &Path, name: &str) -> Option<String> {
    let wanted = key(name);
    let mut found: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|there| key(there) == wanted)
        .collect();
    if found.iter().any(|there| there == name) {
        return Some(name.into());
    }
    match found.len() {
        0 => Some(name.into()),
        1 => found.pop(),
        _ => None,
    }
}

fn stamp_of(stamp: &Stamp) -> String {
    format!("{}.{}", stamp.inode, stamp.modified)
}

fn refused(why: impl std::fmt::Display) -> Done {
    Done::Refused(why.to_string())
}

const IN_THE_WAY: &str = "A link, a folder or a second file of the same name is in the way.";

impl Side for Folder {
    /// A note that arrived can say it is one that is not in the folder. Files such a note uses
    /// stay out of it.
    fn leave_others_files(&mut self, listing: &mut Listing, folder: &str) {
        if listing.files.values().all(|entry| entry.of.is_none()) {
            return;
        }
        let inside = format!("{}/", key(folder));
        let (mut named, mut owned) = (HashSet::new(), Vec::new());
        for note in self.vault.load_notes().iter().filter(|note| !key(&note.path).starts_with(&inside)) {
            named.extend(note.attachments.iter().map(|file| key(&file.path)));
            owned.push(own_files(&note.id));
        }
        let Listing { files, unknown, .. } = listing;
        files.retain(|at, entry| {
            let others = entry.of.is_some() && (named.contains(at) || owned.iter().any(|dir| at.starts_with(dir.as_str())));
            if others {
                unknown.insert(at.clone(), USED_OUTSIDE.into());
            }
            !others
        });
    }

    fn list(&mut self, folder: &str) -> Result<Listing, Cut> {
        self.chosen = folder.to_string();
        let mut listing = Listing::default();
        let dir = self.spelled_folder(folder);
        let Some(dir) = dir.filter(|_| self.vault.present().is_ok()) else { return Ok(listing) };
        if !fs::symlink_metadata(self.vault.root().join(&dir)).is_ok_and(|found| found.is_dir()) {
            return Ok(listing);
        }
        listing.there = true;
        self.walk(&mut listing, &dir);
        self.leave_others_files(&mut listing, folder);
        Ok(listing)
    }

    fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>, Cut> {
        match self.spelled(path) {
            Some(path) => self.current(&path),
            None => Ok(None),
        }
    }

    fn write(&mut self, path: &str, content: &[u8], expected: Option<&str>) -> Result<Done, Cut> {
        let was = self.spelled(path).filter(|path| is_note(path)).and_then(|path| fs::read_to_string(self.vault.root().join(path)).ok());
        let done = self.put(path, content, expected)?;
        // What arrives is not this computer's own words.
        if matches!(done, Done::Done(_))
            && let Some(path) = self.spelled(path).filter(|path| is_note(path))
            && let Ok(text) = std::str::from_utf8(content)
        {
            self.vault.note_arrived(&path, was.as_deref(), text);
        }
        Ok(done)
    }

    fn copy(&mut self, path: &str, content: &[u8]) -> Result<Done, Cut> {
        self.put(path, content, None)
    }

    fn rename(&mut self, from: &str, to: &str, expected: &str) -> Result<Done, Cut> {
        let _lock = self.vault.lock().map_err(|error| Cut(error.to_string()))?;
        let Some(from) = self.spelled(from).filter(|from| key(from) == key(to) && carried(to)) else { return Ok(refused(IN_THE_WAY)) };
        if to.len() > MOST_PATH {
            return Ok(refused(TOO_LONG));
        }
        if self.current(&from)?.as_deref().map(version_of).as_deref() != Some(expected) {
            return Ok(Done::Changed);
        }
        // Each folder on the way whose name changed, and then the file.
        let (root, mut dir) = (self.vault.root(), String::new());
        for (now, wanted) in from.split('/').zip(to.split('/')) {
            let next = places::join(&dir, wanted);
            if now != wanted
                && let Err(why) = fs::rename(root.join(places::join(&dir, now)), root.join(&next))
            {
                return Ok(refused(why));
            }
            dir = next;
        }
        self.vault.forget(&from);
        Ok(Done::Done(Stamp::at(&root.join(to)).as_ref().map(stamp_of).unwrap_or_default()))
    }

    fn moved(&mut self, path: &str, expected: &str, to: &str) -> Result<Done, Cut> {
        let Some(path) = self.spelled(path) else { return Ok(refused(IN_THE_WAY)) };
        let _lock = self.vault.lock().map_err(|error| Cut(error.to_string()))?;
        let Some(old) = self.current(&path)?.filter(|old| version_of(old) == expected) else { return Ok(Done::Changed) };
        let Some(to) = self.spelled(to).filter(|to| key(to) != key(&path)) else { return Ok(Done::Changed) };
        let Some(new) = self.current(&to)? else { return Ok(Done::Changed) };
        // The same bytes are there, or the note's earlier text goes to its history. Else the trash.
        if old == new || self.kept_as_version(&path, &to, &old, &new) {
            let target = self.vault.root().join(&path);
            if let Err(why) = fs::remove_file(&target) {
                return Ok(refused(why));
            }
            if path.starts_with("Attachments/") {
                // Refused while it holds something.
                let _ = target.parent().map(fs::remove_dir);
            }
            if let (true, Ok(words)) = (old == new && is_note(&path), std::str::from_utf8(&old)) {
                self.vault.note_moved(&path, &to, words);
            }
            self.vault.forget(&path);
            places::prune(self.vault.root(), path.rsplit_once('/').map_or("", |parts| parts.0));
        } else if let Err(why) = self.vault.trash_file(&path) {
            return Ok(refused(why));
        }
        self.keep_chosen()?;
        Ok(Done::Done(String::new()))
    }

    fn trash(&mut self, path: &str, expected: &str) -> Result<Done, Cut> {
        let Some(path) = self.spelled(path) else { return Ok(refused(IN_THE_WAY)) };
        let _lock = self.vault.lock().map_err(|error| Cut(error.to_string()))?;
        if self.current(&path)?.as_deref().map(version_of).as_deref() != Some(expected) {
            return Ok(Done::Changed);
        }
        if let Err(why) = self.vault.trash_file(&path) {
            return Ok(refused(why));
        }
        self.keep_chosen()?;
        Ok(Done::Done(String::new()))
    }

    fn locked_as(&mut self, path: &str, note: &str) -> Result<Option<String>, Cut> {
        let notes = self.vault.load_notes();
        // A note without an id is known by its name, which another note may have elsewhere: a lock
        // under a new id counts only in the folder the note was in.
        let folder = |path: &str| key(path.rsplit_once('/').map_or("", |parts| parts.0));
        let was = |n: &NoteItem| folder(&n.path) == folder(path) && self.vault.was_locked_as(n, note);
        let found = notes.iter().filter(|n| n.locked).find(|n| lock_id(n) == note || was(n));
        Ok(found.map(|n| lock_id(n).to_string()))
    }

    fn close(&mut self, path: &str, expected: &str, note: &str, locked: &str) -> Result<Done, Cut> {
        let Some(path) = self.spelled(path) else { return Ok(refused(IN_THE_WAY)) };
        let _lock = self.vault.lock().map_err(|error| Cut(error.to_string()))?;
        let sealed = self.vault.load_notes().iter().any(|n| n.locked && lock_id(n) == locked);
        if !sealed || self.current(&path)?.as_deref().map(version_of).as_deref() != Some(expected) {
            return Ok(Done::Changed);
        }
        // Remembered first, so that another Mac that asks later is told.
        if note != locked
            && let Err(why) = self.vault.remember_was(locked, note)
        {
            return Ok(refused(why));
        }
        if let Err(why) = self.vault.drop_versions(note) {
            return Ok(refused(why));
        }
        // Not `locked`: that is the other side's word, and may name another note.
        self.vault.drop_open_copies(&[note], &path);
        let target = self.vault.root().join(&path);
        if let Err(why) = fs::remove_file(&target) {
            return Ok(refused(why));
        }
        if path.starts_with("Attachments/") {
            // Refused while it holds something.
            let _ = target.parent().map(fs::remove_dir);
        }
        SEEN.lock().unwrap_or_else(PoisonError::into_inner).remove(&target);
        self.vault.forget(&path);
        Ok(Done::Done(String::new()))
    }

    fn make(&mut self, folder: &str) -> Result<(), Cut> {
        if folder.len() > MOST_PATH {
            return Err(Cut(TOO_LONG.into()));
        }
        self.vault.present().map_err(|error| Cut(error.to_string()))?;
        let dir = self.spelled_folder(folder).ok_or_else(|| Cut(IN_THE_WAY.into()))?;
        fs::create_dir_all(self.vault.root().join(dir)).map_err(|error| Cut(error.to_string()))
    }
}

impl Folder {
    /// `write` without noting that the words arrived from elsewhere.
    fn put(&mut self, path: &str, content: &[u8], expected: Option<&str>) -> Result<Done, Cut> {
        if content.len() as u64 > MOST_BYTES {
            return Ok(refused(TOO_LARGE));
        }
        if path.len() > MOST_PATH {
            return Ok(refused(TOO_LONG));
        }
        let _lock = self.vault.lock().map_err(|error| Cut(error.to_string()))?;
        let Some(path) = self.spelled(path) else { return Ok(refused(IN_THE_WAY)) };
        let found = self.current(&path)?;
        if found.as_deref().map(version_of).as_deref() != expected {
            return Ok(Done::Changed);
        }
        if let Some(found) = &found
            && !found.is_empty()
            && let Err(why) = self.before_replacing(&path, found, content)
        {
            return Ok(refused(why));
        }
        let target = self.vault.root().join(&path);
        if let Err(why) = atomic_write(&target, content) {
            return Ok(refused(why));
        }
        SEEN.lock().unwrap_or_else(PoisonError::into_inner).remove(&target);
        self.vault.forget(&path);
        Ok(Done::Done(Stamp::at(&target).as_ref().map(stamp_of).unwrap_or_default()))
    }

    /// Emptied by a round, the chosen folder is still there for the next one.
    fn keep_chosen(&self) -> Result<(), Cut> {
        if let Some(dir) = self.spelled_folder(&self.chosen)
            && !self.chosen.is_empty()
            && self.chosen.len() <= MOST_PATH
        {
            fs::create_dir_all(self.vault.root().join(dir)).map_err(|error| Cut(error.to_string()))?;
        }
        Ok(())
    }

    /// Keeps the open note `old` of the file `from`, now `new` in the file `path`, among the note's
    /// earlier texts.
    fn kept_as_version(&self, from: &str, path: &str, old: &[u8], new: &[u8]) -> bool {
        let (Ok(old_text), Ok(new_text), true) = (std::str::from_utf8(old), std::str::from_utf8(new), is_note(path)) else { return false };
        let after = parse_note(path, &stem(path), new_text, Default::default);
        let before = parse_note(path, &stem(path), old_text, Default::default);
        // Under another note's history the words would be as good as gone.
        !after.locked && !before.locked && before.id == after.id && matches!(self.vault.keep_replaced(from, old, &after), Ok(true))
    }

    fn spelled_folder(&self, folder: &str) -> Option<String> {
        if !can_be_chosen(folder) {
            return None;
        }
        let root = self.vault.root();
        let mut dir = String::new();
        for part in folder.split('/') {
            dir = places::join(&dir, &spelling(&root.join(&dir), part)?);
            match fs::symlink_metadata(root.join(&dir)) {
                Ok(found) if !found.is_dir() => return None,
                _ => {}
            }
        }
        Some(dir)
    }
}

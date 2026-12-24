//! The part of the person's folder where Mercury keeps the Brain as files: which two folders it
//! is, and every way a file of it is read, written and taken away. What is written and when is
//! decided by whoever holds the Brain. A file of Mercury's own says so in its header, and such a
//! file is never a note.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::files::{Listing, ReadError, Reader, Stamp, list, settings};
use crate::format::{FormatError, atomic_create, atomic_write, safe_filename, safe_join, split_frontmatter};
use crate::places::{self, key};
use crate::vault::WorkspaceVault;

/// The header line that makes a file Mercury's own.
pub const BRAIN_MARK: &str = "mercury-brain";
/// The other settings Mercury writes into its files. All else in a header is the person's.
pub const BRAIN_KEYS: [&str; 16] = ["id", "title", "workspace", "area", "audience", "source", "source-title", "source-url",
    "source-id", "original", "original-id", "slot", "description", "said", "checked", "version"];

/// What Mercury writes into a file of the Brain, with the settings it does not write left as they are.
pub fn brain_keep(found: &str, rendered: &str) -> String {
    crate::vault::header::keep_others(found, rendered, BRAIN_MARK, &BRAIN_KEYS)
}

pub(crate) const FILE: &str = ".rain/brain-files.json";

type Result<T> = std::result::Result<T, FormatError>;

/// The state of a file as one text, the same for a listed file and a looked-up one.
pub fn stamp_text(stamp: &Stamp) -> String {
    format!("{}:{}:{}", stamp.modified, stamp.size, stamp.inode)
}

/// The choice of the person for this folder, which travels with it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrainFolder {
    pub on: bool,
    /// The folder of the items, `Brain` unless the person already had one of their own.
    pub folder: String,
    /// The folder of the originals.
    pub sources: String,
    /// The originals Mercury wrote. One that is Markdown is not a note either.
    pub originals: BTreeSet<String>,
}

/// Whether a text is that of a file Mercury wrote.
pub(crate) fn is_ours(raw: &str) -> bool {
    raw.contains(BRAIN_MARK) && split_frontmatter(raw).0.contains_key(BRAIN_MARK)
}

impl WorkspaceVault {
    pub fn brain_folder(&self) -> Result<BrainFolder> {
        Ok(settings(&self.root().join(FILE)).map_err(FormatError::Unavailable)?.unwrap_or_default())
    }

    /// Saves the choice, and leaves the file alone when nothing in it changed.
    pub fn save_brain_folder(&self, next: &BrainFolder) -> Result<()> {
        let _lock = self.lock()?;
        if self.brain_folder()? == *next {
            return Ok(());
        }
        let text = serde_json::to_vec_pretty(next).map_err(|e| FormatError::Validation(e.to_string()))?;
        atomic_write(&self.root().join(FILE), &text)
    }

    /// Switches the files on or off. The first time on, the two folders are chosen.
    pub fn switch_brain_folder(&self, on: bool) -> Result<BrainFolder> {
        let mut chosen = self.brain_folder()?;
        chosen.on = on;
        if on && chosen.folder.is_empty() {
            chosen.folder = self.own_folder("Brain", "Mercury Brain", true);
            chosen.sources = self.own_folder("Sources", "Mercury Sources", false);
        }
        self.save_brain_folder(&chosen)?;
        Ok(chosen)
    }

    /// `plain` when nothing has that name, or when `marked` and all in it is Mercury's already.
    /// A folder that a person has stays theirs, and Mercury takes another name.
    fn own_folder(&self, plain: &str, other: &str, marked: bool) -> String {
        let there: Vec<String> = fs::read_dir(self.root()).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        let free = |name: &String| there.iter().find(|n| key(n) == key(name)).is_none_or(|real| marked && real == name && self.all_ours(real));
        let names = std::iter::once(plain.to_string()).chain(std::iter::once(other.to_string())).chain((2..).map(|n| format!("{other} {n}")));
        names.into_iter().find(free).expect("an endless range")
    }

    fn all_ours(&self, folder: &str) -> bool {
        let listing = list(self.root(), &[folder], &[""], &mut Reader::default());
        let ours = |rel: &str| rel.ends_with(".md") && Reader::default().text(&self.root().join(rel)).is_ok_and(|raw| is_ours(&raw));
        self.root().join(folder).is_dir() && listing.problems.is_empty() && !listing.files.is_empty() && listing.files.iter().all(|(rel, _)| ours(rel))
    }

    /// The Markdown files of the Brain's folder with their times and sizes, and what could not be
    /// looked at. A folder that is not there holds none.
    pub fn brain_files(&self, chosen: &BrainFolder) -> Listing {
        list(self.root(), &[chosen.folder.as_str()], &[".md"], &mut Reader::default())
    }

    /// What identifies the state of one file, or `None` when there is none.
    pub fn brain_stamp(&self, rel: &str) -> Option<String> {
        let at = safe_join(self.root(), rel).ok()?;
        Stamp::at(&at).map(|s| stamp_text(&s))
    }

    pub fn brain_read(&self, rel: &str) -> Result<String> {
        let raw = self.brain_bytes(rel)?;
        String::from_utf8(raw).map_err(|_| FormatError::Unavailable("This file is not UTF-8 text.".into()))
    }

    pub fn brain_bytes(&self, rel: &str) -> Result<Vec<u8>> {
        Reader::default().read(&safe_join(self.root(), rel)?).map_err(|why| match why {
            ReadError::Gone => FormatError::NotFound("This file is gone.".into()),
            ReadError::Skipped(reason) => FormatError::Unavailable(reason),
        })
    }

    /// A free name for a new file in `top/parts`, after the title. `claimed` holds names about to
    /// be taken. `None` when a link or a file is where a folder would be.
    pub fn brain_free(&self, top: &str, parts: &[&str], title: &str, ending: &str, claimed: &HashSet<String>) -> Option<String> {
        let parts: Vec<String> = parts.iter().map(|p| safe_filename(p, "Folder")).collect();
        let dir = places::spelled(self.root(), top.to_string(), &parts)?;
        let stem = places::note_stem(title);
        if ending == "md" {
            return Some(places::free(self.root(), &dir, &stem, claimed));
        }
        let dot = if ending.is_empty() { String::new() } else { format!(".{ending}") };
        let names = std::iter::once(format!("{dir}/{stem}{dot}")).chain((2..).map(|n| format!("{dir}/{stem} {n}{dot}")));
        names.into_iter().find(|rel| !claimed.contains(&key(rel)) && self.root().join(rel).symlink_metadata().is_err())
    }

    /// The place of `rel`, never through a link that leads elsewhere.
    fn brain_place(&self, rel: &str) -> Result<PathBuf> {
        let (dir, _) = rel.rsplit_once('/').ok_or_else(|| FormatError::UnsafePath(rel.into()))?;
        let mut parts = dir.split('/');
        let top = parts.next().unwrap_or_default().to_string();
        let parts: Vec<&str> = parts.collect();
        let linked = self.root().join(&top).symlink_metadata().is_ok_and(|m| m.is_symlink());
        if linked || places::spelled(self.root(), top, &parts).is_none() {
            return Err(FormatError::UnsafePath(rel.into()));
        }
        safe_join(self.root(), rel)
    }

    /// Writes one file in one step. `new` never takes the place of a file that is there.
    pub fn brain_write(&self, rel: &str, content: &[u8], new: bool) -> Result<()> {
        let _lock = self.lock()?;
        let at = self.brain_place(rel)?;
        if new { atomic_create(&at, content) } else { atomic_write(&at, content) }
    }

    /// Renames one of Mercury's files. One that is there is never replaced.
    pub fn brain_move(&self, from: &str, to: &str) -> Result<()> {
        let _lock = self.lock()?;
        let (old, new) = (self.brain_place(from)?, self.brain_place(to)?);
        fs::create_dir_all(new.parent().expect("a file in a folder"))?;
        places::rename_new(&old, &new)?;
        self.brain_prune(from);
        Ok(())
    }

    /// Removes one of Mercury's files and the folders it leaves empty.
    pub fn brain_remove(&self, rel: &str) -> Result<()> {
        let _lock = self.lock()?;
        match fs::remove_file(self.brain_place(rel)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        self.brain_prune(rel);
        Ok(())
    }

    fn brain_prune(&self, rel: &str) {
        let mut dir = rel;
        while let Some((up, _)) = dir.rsplit_once('/') {
            dir = up;
            let path = self.root().join(dir);
            let Ok(entries) = fs::read_dir(&path) else { return };
            let names: Vec<_> = entries.flatten().map(|e| e.file_name()).collect();
            if names.iter().any(|n| n != ".DS_Store") || !names.is_empty() && fs::remove_file(path.join(".DS_Store")).is_err() {
                return;
            }
            // Fails when something arrived meanwhile.
            if fs::remove_dir(&path).is_err() {
                return;
            }
        }
    }

    /// Moves Mercury's files into Mercury's trash, as one item.
    pub fn brain_trash(&self, rels: &[String], title: &str) -> Result<()> {
        let _lock = self.lock()?;
        let there: Vec<String> = rels.iter().filter(|rel| self.brain_place(rel).is_ok_and(|p| p.is_file())).cloned().collect();
        let Some(first) = there.first().cloned() else { return Ok(()) };
        let mut item = self.entry("brain", title, &first, "you");
        item.hold(there.clone());
        self.discard(item, &HashSet::new())?;
        for rel in &there {
            self.brain_prune(rel);
        }
        Ok(())
    }

    /// Removes what a write that was cut off left beside a file.
    pub fn brain_tidy(&self, rel: &str) {
        let Some((dir, _)) = rel.rsplit_once('/') else { return };
        for entry in fs::read_dir(self.root().join(dir)).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let cut = name.starts_with('.') && name.strip_suffix(".tmp").and_then(|n| n.rsplit_once('.')).is_some_and(|(_, id)| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
            if cut {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

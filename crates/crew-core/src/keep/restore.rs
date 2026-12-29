//! "Bring everything back": from a backup or an export of everything into an empty folder. The
//! database takes its place at the next start, after the present one was copied.

use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use rusqlite::Connection;
use serde::Serialize;
use zip::ZipArchive;

use super::content::{self, DATABASE, Left, NOTES};
use super::{alone, disk, home, new_file, record, records, seal};
use crate::backup;
use crate::error::{Error, Result, require, valid};
use crate::store::{Store, exists, vault_id};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Brought {
    /// The folder the notes are in now.
    pub notes: PathBuf,
    pub files: usize,
    pub sign_ins: Vec<String>,
    pub not_included: Vec<Left>,
    pub restart_needed: bool,
}

/// The zip inside `file`, opened with the recovery key when it is sealed.
pub fn unsealed(file: &Path, key: Option<&str>) -> Result<ZipArchive<File>> {
    let gone = |_| Error::new(422, "That file is not there or cannot be read.");
    let mut source = File::open(file).map_err(gone)?;
    let mut start = [0u8; 8];
    let sealed = source.read_exact(&mut start).is_ok() && seal::is_sealed(&start);
    source.rewind().map_err(gone)?;
    let zip = if sealed {
        let key = key.filter(|key| !key.trim().is_empty());
        let key = key.ok_or_else(|| Error::new(422, "This backup needs its recovery key."))?;
        let mut plain = tempfile::tempfile().map_err(disk)?;
        seal::open(key, &mut source, &mut plain)?;
        plain.rewind().map_err(disk)?;
        plain
    } else {
        source
    };
    let not_ours = "This file is not a Mercury backup or export, or it was cut off.";
    ZipArchive::new(zip).map_err(|_| Error::new(422, not_ours))
}

/// Only plain names, so that nothing is written outside the folder.
pub(super) fn inside(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.ends_with('/')
        && Path::new(rel).components().all(|part| matches!(part, Component::Normal(_)))
}

fn empty_folder(store: &Store, folder: &Path) -> Result<()> {
    valid(folder.is_absolute(), "Choose a folder by its full path.")?;
    workspace_core::state::keep_apart(folder).map_err(|why| Error::new(403, why))?;
    let own = [home(store.path()).to_path_buf(), workspace_core::state::base_dir()];
    valid(!own.iter().any(|own| folder.starts_with(own)), "Choose a folder outside Mercury’s own folder.")?;
    let taken = "Choose a new or an empty folder for your notes, so that nothing there is touched.";
    match fs::read_dir(folder) {
        Ok(entries) => {
            for entry in entries {
                valid(entry.map_err(disk)?.file_name() == ".DS_Store", taken)?;
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(Error::new(422, taken)),
    }
}

/// `notes` is the new or empty folder for the notes, and `open_next` remembers it as the one to open
/// at the next start. Everything is checked before the first file is written.
pub fn bring_back(
    store: &Store,
    file: &Path,
    key: Option<&str>,
    notes: &Path,
    open_next: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<Brought> {
    alone(store)?;
    empty_folder(store, notes)?;
    let mut zip = unsealed(file, key)?;
    let contents = content::check(&mut zip)?;
    require(contents.kind != "server", 422, "This is the backup of a server. Restore it on a server.")?;
    let files: Vec<&str> = contents.files.iter().filter_map(|f| f.path.strip_prefix(NOTES)).collect();
    let folders = contents.folders.iter().map(String::as_str);
    require(files.iter().copied().chain(folders).all(inside), 422, seal::DAMAGED)?;

    let work = tempfile::tempdir().map_err(disk)?;
    let made = work.path().join(DATABASE);
    let read = |zip: &mut ZipArchive<File>, path: &str| -> Result<Vec<u8>> {
        let mut content = Vec::new();
        let mut entry = zip.by_name(path).map_err(|_| Error::new(422, seal::DAMAGED))?;
        entry.read_to_end(&mut content).map_err(|_| Error::new(422, seal::DAMAGED))?;
        Ok(content)
    };
    if contents.files.iter().any(|f| f.path == DATABASE) {
        fs::write(&made, read(&mut zip, DATABASE)?).map_err(disk)?;
    } else {
        records::load(&mut zip, &contents, &made)?;
    }
    let db = Connection::open(&made)?;
    let mine = exists(&db, "SELECT 1 FROM accounts WHERE address=?", [super::desk(store)?])?;
    require(mine, 422, "This was saved for another person, so it was not brought in.")?;
    drop(db);
    if let Some(was) = &contents.vault {
        content::moved(&made, was, &vault_id(notes))?;
    }

    // It goes where the other copies are, and takes the workspace's place at the next start.
    let copies = backup::folder(store.path());
    fs::create_dir_all(&copies).map_err(disk)?;
    let name = format!("{}-brought.sqlite", Utc::now().format("%Y%m%dT%H%M%S%3f"));
    let mut copy = new_file(&copies.join(&name))?;
    copy.write_all(&fs::read(&made).map_err(disk)?).and_then(|()| copy.sync_all()).map_err(disk)?;
    drop(copy);

    record(store, "restore", notes, "bringing everything back")?;
    fs::create_dir_all(notes).map_err(disk)?;
    for rel in &files {
        let target = workspace_core::safe_join(notes, rel).map_err(|_| Error::new(422, seal::DAMAGED))?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(disk)?;
        }
        let content = read(&mut zip, &format!("{NOTES}{rel}"))?;
        // Never over a file that is there.
        File::create_new(&target)
            .and_then(|mut out| out.write_all(&content))
            .map_err(|why| Error::new(500, format!("{rel} could not be written: {why}")))?;
    }
    for rel in &contents.folders {
        let target = workspace_core::safe_join(notes, rel).map_err(|_| Error::new(422, seal::DAMAGED))?;
        fs::create_dir_all(target).map_err(disk)?;
    }
    // Where the folder it was saved from is still there, this one becomes a folder of its own.
    workspace_core::state::settle_twin(notes, true).map_err(disk)?;
    backup::plan(store.path(), &backup::workspace(), &name)?;
    open_next(notes).map_err(|why| Error::new(500, format!("The notes folder could not be remembered: {why}")))?;
    Ok(Brought {
        notes: notes.to_path_buf(),
        files: files.len(),
        sign_ins: contents.sign_ins,
        not_included: contents.not_included,
        restart_needed: true,
    })
}

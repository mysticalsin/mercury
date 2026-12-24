//! Files that belong to this computer rather than to the vault: the search index, locks,
//! connector progress and models. A vault can sit in a synced folder, these cannot.

use std::fs;
use std::path::{Path, PathBuf};

use crate::files::{ReadError, Reader};
use crate::format::version_of;

/// Mercury's application-support folder. `MERCURY_STATE_DIR` replaces it.
pub fn base_dir() -> PathBuf {
    named_dir().or_else(|| GIVEN.get().cloned()).unwrap_or_else(everyday_dir)
}

static GIVEN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keeps this process's state in `folder`, as a server does in its data folder. Only the first call
/// counts, and `MERCURY_STATE_DIR` still comes before it.
pub fn use_dir(folder: PathBuf) {
    let _ = GIVEN.set(folder);
}

fn named_dir() -> Option<PathBuf> {
    std::env::var_os("MERCURY_STATE_DIR").filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// Mercury's usual state folder, also while `MERCURY_STATE_DIR` names another.
pub fn everyday_dir() -> PathBuf {
    directories::BaseDirs::new()
        .map(|d| d.data_dir().join("dev.rain.mercury"))
        .unwrap_or_else(|| PathBuf::from(".mercury"))
}

/// The state folder of a test copy: `MERCURY_STATE_DIR` naming a folder other than the usual one.
/// This, and nothing else, makes a copy of Mercury a test copy. Whatever must not be shared with the
/// everyday one goes by it.
pub fn own_dir() -> Option<PathBuf> {
    own_of(named_dir().as_deref(), &everyday_dir())
}

fn own_of(named: Option<&Path>, everyday: &Path) -> Option<PathBuf> {
    let named = absolute(named.filter(|folder| !folder.as_os_str().is_empty())?);
    (!same(&named, &absolute(everyday))).then_some(named)
}

/// Refuses, in a test copy, a folder that is, holds or lies in the everyday notes or state.
/// A vault named by `MERCURY_VAULT` alone and never switched to in the app cannot be known here.
pub fn keep_apart(folder: &Path) -> Result<(), String> {
    if own_dir().is_none() {
        return Ok(());
    }
    let everyday = everyday_dir();
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()).unwrap_or_default();
    let mut protected = vec![home.join("Mercury"), home.join("RainLocalBrain")];
    protected.extend(chosen_in(&everyday));
    protected.push(everyday);
    if !reaches(folder, &protected) {
        return Ok(());
    }
    Err(format!(
        "This is a test copy of Mercury (MERCURY_STATE_DIR is set), so it does not open {}, which belongs to your \
         usual Mercury. Set MERCURY_VAULT to a folder of its own.",
        folder.display()
    ))
}

fn reaches(folder: &Path, protected: &[PathBuf]) -> bool {
    let folder = absolute(folder);
    let inside = |inner: &Path, outer: &Path| inner.ancestors().any(|at| same(at, outer));
    protected.iter().map(|p| absolute(p)).any(|p| inside(&folder, &p) || inside(&p, &folder))
}

fn absolute(path: &Path) -> PathBuf {
    real(&std::path::absolute(path).unwrap_or_else(|_| path.into()))
}

/// One folder under any name. Folders that do not exist yet are compared without regard to case,
/// which errs towards "the same" as the disk of a Mac does.
fn same(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    if let (Ok(a), Ok(b)) = (fs::metadata(a), fs::metadata(b)) {
        use std::os::unix::fs::MetadataExt;
        return (a.dev(), a.ino()) == (b.dev(), b.ino());
    }
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// Whether the state folder can be written to, which everything else depends on.
pub fn writable() -> std::io::Result<()> {
    let base = base_dir();
    fs::create_dir_all(&base)?;
    let probe = base.join(format!("write-check.{}", std::process::id()));
    fs::write(&probe, b"ok")?;
    fs::remove_file(probe)
}

const CHOSEN: &str = "vault-choice.txt";

/// Keeps the vault a person switched to, so that the next start opens it again.
pub fn remember_vault(root: &Path) -> std::io::Result<()> {
    remember_in(&base_dir(), root)
}

/// The vault last switched to, also while its folder is away.
pub fn chosen_vault() -> Option<PathBuf> {
    chosen_in(&base_dir())
}

fn remember_in(base: &Path, root: &Path) -> std::io::Result<()> {
    fs::create_dir_all(base)?;
    crate::format::atomic_write(&base.join(CHOSEN), root.to_string_lossy().as_bytes()).map_err(std::io::Error::other)
}

fn chosen_in(base: &Path) -> Option<PathBuf> {
    let saved = fs::read_to_string(base.join(CHOSEN)).ok()?;
    Some(PathBuf::from(saved)).filter(|path| path.is_absolute())
}

/// `path` without links. A folder that is away resolves as it did while it was there, as long as
/// the folders above it still exist.
fn real(path: &Path) -> PathBuf {
    if let Ok(real) = fs::canonicalize(path) {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(above), Some(name)) if !above.as_os_str().is_empty() => real(above).join(name),
        _ => path.to_path_buf(),
    }
}

/// `path` as the disk names it, so that one folder is written one way: without links or a slash at
/// the end, and in the letter case of its folders.
pub fn settled(path: &Path) -> PathBuf {
    let mut settled = PathBuf::new();
    for part in absolute(path).components() {
        let typed = settled.join(part);
        let found = match part {
            std::path::Component::Normal(name) => listed(&settled, name).map(|name| settled.join(name)),
            _ => None,
        };
        settled = found.unwrap_or(typed);
    }
    settled
}

/// The name in `folder` of what `name` names there, where it is written differently.
fn listed(folder: &Path, name: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    let lower = |name: &std::ffi::OsStr| name.to_string_lossy().to_lowercase();
    let wanted = lower(name);
    let mut close = None;
    for entry in fs::read_dir(folder).ok()?.flatten() {
        let found = entry.file_name();
        if found == name {
            return None;
        }
        if lower(&found) == wanted && same(&folder.join(&found), &folder.join(name)) {
            close = Some(found);
        }
    }
    close
}

/// The folder for one vault's machine-local state.
pub fn dir_for(vault: &Path) -> PathBuf {
    base_dir().join("Vaults").join(mark(vault))
}

fn mark(vault: &Path) -> String {
    version_of(real(vault).to_string_lossy().as_bytes())
}

/// Whether this computer has kept state for no vault but `vault`.
pub fn only_vault(vault: &Path) -> bool {
    only_in(&base_dir(), vault)
}

fn only_in(base: &Path, vault: &Path) -> bool {
    match fs::read_dir(base.join("Vaults")) {
        Ok(entries) => {
            let own = mark(vault);
            entries.flatten().all(|entry| entry.file_name() == own.as_str())
        }
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Creates the folder and moves state that earlier versions kept inside the vault.
pub fn prepare(vault: &Path) -> std::io::Result<PathBuf> {
    let dir = dir_for(vault);
    fs::create_dir_all(&dir)?;
    let lock = fs::File::create(dir.join("move.lock"))?;
    lock.lock()?;
    let label = dir.join("vault.txt");
    if !label.exists() {
        fs::write(&label, vault.to_string_lossy().as_bytes())?;
    }
    // A cloud service can hold these files back. The next start tries again.
    let _ = move_file(&vault.join(".rain/connectors.json"), &dir.join("connectors.json"));
    // The old index held titles of locked notes, so it is replaced rather than reused.
    for name in ["index.db", "index.db-wal", "index.db-shm", "index.db-journal"] {
        let _ = fs::remove_file(vault.join(".rain").join(name));
    }
    Ok(dir)
}

/// Copies, checks the copy, then removes the original. An existing target wins.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    let content = match Reader::default().read(from) {
        Ok(content) => content,
        Err(ReadError::Gone) => return Ok(()),
        Err(ReadError::Skipped(reason)) => return Err(std::io::Error::other(reason)),
    };
    if !to.exists() {
        let part = to.with_extension("part");
        fs::write(&part, &content)?;
        fs::File::open(&part)?.sync_all()?;
        if fs::read(&part)? != content {
            return Err(std::io::Error::other("the copy of the connector settings is not complete"));
        }
        fs::rename(&part, to)?;
    }
    fs::remove_file(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_that_opened_one_vault_knows_whose_the_old_items_are() {
        let (base, a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert!(only_in(base.path(), a.path()));
        let opened = |vault: &Path| fs::create_dir_all(base.path().join("Vaults").join(mark(vault))).unwrap();
        opened(a.path());
        assert!(only_in(base.path(), a.path()));
        assert!(!only_in(base.path(), b.path()));
        opened(b.path());
        assert!(!only_in(base.path(), a.path()));
    }

    #[test]
    fn old_state_moves_out_of_the_vault_once() {
        let vault = tempfile::tempdir().unwrap();
        let old = vault.path().join(".rain");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("connectors.json"), b"{\"a\":1}").unwrap();
        fs::write(old.join("index.db"), b"old index").unwrap();
        fs::write(old.join("index.db-wal"), b"old log").unwrap();
        fs::write(old.join("privacy.json"), b"{}").unwrap();

        let dir = prepare(vault.path()).unwrap();
        assert!(!dir.starts_with(vault.path()));
        assert_eq!(fs::read(dir.join("connectors.json")).unwrap(), b"{\"a\":1}");
        let left: Vec<_> = fs::read_dir(&old).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["privacy.json"], "settings that belong to the vault stay");

        // A second vault copy with an older file must not overwrite newer progress.
        fs::write(old.join("connectors.json"), b"{\"a\":0}").unwrap();
        prepare(vault.path()).unwrap();
        assert_eq!(fs::read(dir.join("connectors.json")).unwrap(), b"{\"a\":1}");
        assert!(!old.join("connectors.json").exists());
    }

    #[test]
    fn old_state_that_cannot_be_moved_does_not_close_the_vault() {
        let vault = tempfile::tempdir().unwrap();
        // Folders in place of the files fail like files that are still in the cloud.
        for name in ["connectors.json", "index.db"] {
            fs::create_dir_all(vault.path().join(".rain").join(name)).unwrap();
        }
        let dir = prepare(vault.path()).unwrap();
        assert!(!dir.join("connectors.json").exists());
        fs::remove_dir(vault.path().join(".rain/connectors.json")).unwrap();
        fs::write(vault.path().join(".rain/connectors.json"), b"[]").unwrap();
        prepare(vault.path()).unwrap();
        assert_eq!(fs::read(dir.join("connectors.json")).unwrap(), b"[]", "it moves on a later start");
    }

    #[test]
    fn a_chosen_vault_is_remembered_even_while_it_is_away() {
        let base = tempfile::tempdir().unwrap();
        assert_eq!(chosen_in(base.path()), None);
        let away = base.path().join("unplugged/vault");
        remember_in(base.path(), &away).unwrap();
        assert_eq!(chosen_in(base.path()), Some(away));
    }

    #[test]
    fn only_a_separate_state_folder_makes_a_test_copy() {
        let home = tempfile::tempdir().unwrap();
        let everyday = home.path().join("dev.rain.mercury");
        assert_eq!(own_of(None, &everyday), None);
        assert_eq!(own_of(Some(Path::new("")), &everyday), None);
        assert_eq!(own_of(Some(&everyday.join(".")), &everyday), None);
        fs::create_dir(&everyday).unwrap();
        assert_eq!(own_of(Some(&home.path().join("DEV.rain.mercury")), &everyday), None, "another spelling, same folder");
        let test = home.path().join("state");
        assert!(own_of(Some(&test), &everyday).is_some_and(|found| found.ends_with("state")));
    }

    #[cfg(unix)]
    #[test]
    fn a_test_copy_cannot_reach_the_everyday_folders_by_any_name() {
        let home = tempfile::tempdir().unwrap();
        let notes = home.path().join("Mercury");
        fs::create_dir_all(notes.join("Notes")).unwrap();
        std::os::unix::fs::symlink(&notes, home.path().join("link")).unwrap();
        let protected = [notes.clone(), home.path().join("RainLocalBrain")];
        for folder in [
            notes.clone(),
            notes.join("Notes"),
            notes.join("not yet there"),
            home.path().to_path_buf(),
            home.path().join("link"),
            home.path().join("rainlocalbrain"),
        ] {
            assert!(reaches(&folder, &protected), "{}", folder.display());
        }
        for folder in ["Mercury-Test", "Other"] {
            assert!(!reaches(&home.path().join(folder), &protected), "{folder}");
        }
    }

    #[test]
    fn each_vault_has_its_own_state() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert_ne!(dir_for(a.path()), dir_for(b.path()));
        assert_eq!(dir_for(a.path()), dir_for(&a.path().join(".")));
    }
}

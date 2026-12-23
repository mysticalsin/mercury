//! Files that belong to this computer rather than to the vault: the search index, locks,
//! connector progress and models. A vault can sit in a synced folder, these cannot.

use std::fs;
use std::path::{Path, PathBuf};

use crate::files::{ReadError, Reader};
use crate::format::version_of;

/// Mercury's application-support folder. `MERCURY_STATE_DIR` replaces it.
pub fn base_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("MERCURY_STATE_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    everyday_dir()
}

/// The folder of the copy of Mercury a person uses, whatever `MERCURY_STATE_DIR` says.
pub fn everyday_dir() -> PathBuf {
    directories::BaseDirs::new()
        .map(|d| d.data_dir().join("dev.rain.mercury"))
        .unwrap_or_else(|| PathBuf::from(".mercury"))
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
    fn each_vault_has_its_own_state() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert_ne!(dir_for(a.path()), dir_for(b.path()));
        assert_eq!(dir_for(a.path()), dir_for(&a.path().join(".")));
    }
}

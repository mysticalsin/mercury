//! Files that belong to this computer rather than to the vault: the search index, locks,
//! connector progress and models. A vault can sit in a synced folder, these cannot.

use std::fs;
use std::path::{Path, PathBuf};

use crate::files::{ReadError, Reader};
use crate::format::version_of;

/// Mercury's application-support folder. `MERCURY_STATE_DIR` replaces it.
pub fn base_dir() -> PathBuf {
    named_dir().or_else(|| GIVEN.get().cloned()).or_else(stray_dir).unwrap_or_else(everyday_dir)
}

/// Where a build for development keeps its state when nobody names a folder. Cargo names one
/// (`.cargo/config.toml`), but a test program can be started without Cargo, and it must not write
/// into the Mercury of the person at this Mac.
fn stray_dir() -> Option<PathBuf> {
    cfg!(debug_assertions).then(|| std::env::temp_dir().join("mercury-development"))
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
    own_of(named_dir().or_else(stray_dir).as_deref(), &everyday_dir())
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

/// The folder for one vault's machine-local state. It goes by the id inside the vault, so that a
/// vault that is moved or renamed keeps it. A copy that was not opened yet gets none of it.
pub fn dir_for(vault: &Path) -> PathBuf {
    dir_in(&base_dir(), vault)
}

fn dir_in(base: &Path, vault: &Path) -> PathBuf {
    let (vaults, here) = (base.join("Vaults"), real(vault));
    let by_path = vaults.join(mark(vault));
    match folder_id(vault) {
        Some(id) if belongs(&vaults.join(&id), &here) => vaults.join(id),
        Some(_) => by_path,
        // The folder is away or cannot be read: the state of the vault that was last there.
        None if by_path.exists() => by_path,
        None => fs::read_dir(&vaults).into_iter().flatten().flatten().map(|entry| entry.path()).find(|dir| belongs(dir, &here)).unwrap_or(by_path),
    }
}

/// The name state was kept under before it went by the id.
fn mark(vault: &Path) -> String {
    version_of(real(vault).to_string_lossy().as_bytes())
}

const MANIFEST: &str = ".noura/workspace.yaml";

/// The id inside the vault. One that could not name a folder, or could pass for the mark of a path,
/// counts as none.
pub fn folder_id(vault: &Path) -> Option<String> {
    let text = Reader::default().text(&vault.join(MANIFEST)).ok()?;
    let id = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&text).ok()?.get("id")?.as_str()?.to_string();
    let plain = (1..=80).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    let like_a_mark = id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit());
    (plain && !like_a_mark).then_some(id)
}

/// Writes a new id into the vault's own settings file, and into no other file.
fn new_identity(vault: &Path) -> std::io::Result<()> {
    let path = vault.join(MANIFEST);
    let old = Reader::default().text(&path).map_err(|_| std::io::Error::other("The settings of this vault cannot be read right now."))?;
    let mut text = format!("id: \"vault_{}\"\n", uuid::Uuid::new_v4().simple());
    text.extend(old.split_inclusive('\n').filter(|line| !line.starts_with("id:")));
    crate::format::atomic_write(&path, text.as_bytes()).map_err(std::io::Error::other)
}

const LABEL: &str = "vault.txt";
/// Every path this vault has had on this computer, one to a line. Jobs and sign-ins made under an
/// earlier one still belong to it.
const PATHS: &str = "paths.txt";

fn recorded(dir: &Path) -> Option<PathBuf> {
    fs::read_to_string(dir.join(LABEL)).ok().map(PathBuf::from)
}

fn belongs(dir: &Path, here: &Path) -> bool {
    recorded(dir).is_some_and(|path| same(&real(&path), here))
}

/// The paths this vault has had, the present one among them.
pub fn formerly(vault: &Path) -> Vec<PathBuf> {
    fs::read_to_string(dir_for(vault).join(PATHS)).unwrap_or_default().lines().map(PathBuf::from).collect()
}

/// Whether another vault on this computer has been at `path` too.
pub fn others_had(vault: &Path, path: &Path) -> bool {
    let own = dir_for(vault);
    let dirs = fs::read_dir(base_dir().join("Vaults")).into_iter().flatten().flatten().map(|entry| entry.path());
    dirs.filter(|dir| *dir != own).any(|dir| {
        let listed = fs::read_to_string(dir.join(PATHS)).unwrap_or_default();
        listed.lines().map(PathBuf::from).chain(recorded(&dir)).any(|at| at == path)
    })
}

/// The names this vault's state has had when they went by its path.
pub fn former_names(vault: &Path) -> Vec<String> {
    formerly(vault).iter().map(|path| mark(path)).collect()
}

fn remember_path(dir: &Path, path: &Path) -> std::io::Result<()> {
    let mut list = fs::read_to_string(dir.join(PATHS)).unwrap_or_default();
    let path = path.to_string_lossy();
    if !list.lines().any(|line| line == path) {
        list.push_str(&path);
        list.push('\n');
        crate::atomic_write(&dir.join(PATHS), list.as_bytes()).map_err(std::io::Error::other)?;
    }
    Ok(())
}

/// Another folder that is there now and carries the same id, when this one is not the folder the
/// state of that id was kept for. Only a person knows which of the two is the copy.
pub fn twin_of(vault: &Path) -> Option<PathBuf> {
    twin_in(&base_dir(), vault)
}

fn twin_in(base: &Path, vault: &Path) -> Option<PathBuf> {
    let id = folder_id(vault)?;
    let other = recorded(&base.join("Vaults").join(&id))?;
    (other.is_dir() && !same(&real(&other), &real(vault)) && folder_id(&other) == Some(id)).then_some(other)
}

/// Gives the copy of two folders with one id its own, so that each is one vault again.
pub fn settle_twin(vault: &Path, this_is_the_copy: bool) -> std::io::Result<()> {
    match twin_of(vault) {
        Some(_) if this_is_the_copy => new_identity(vault),
        Some(other) => new_identity(&other),
        None => Ok(()),
    }
}

/// Whether this computer has kept state for no vault but `vault`.
pub fn only_vault(vault: &Path) -> bool {
    only_in(&base_dir(), vault)
}

fn only_in(base: &Path, vault: &Path) -> bool {
    match fs::read_dir(base.join("Vaults")) {
        Ok(entries) => {
            let own = dir_in(base, vault);
            entries.flatten().all(|entry| Some(entry.file_name().as_os_str()) == own.file_name())
        }
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Tests open thousands of throwaway vaults, and a day of them fills gigabytes. Drops what was kept
/// about those whose temporary folder, as the crate tempfile names it, is gone.
#[cfg(debug_assertions)]
fn sweep(base: &Path) {
    let throwaway = |folder: &&Path| folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with(".tmp"));
    for dir in fs::read_dir(base.join("Vaults")).into_iter().flatten().flatten().map(|entry| entry.path()) {
        let vault = recorded(&dir).unwrap_or_default();
        if vault.ancestors().find(throwaway).is_some_and(|folder| !folder.exists()) {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

/// Finds the state of a vault, creating it, taking over what an earlier version kept under the
/// path, or following a folder that was moved. A release only ever renames state, and deletes none.
fn take_over(base: &Path, vault: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(base.join("Vaults"))?;
    let lock = fs::File::create(base.join("vaults.lock"))?;
    lock.lock()?;
    if vault.join(MANIFEST).is_file() && folder_id(vault).is_none() {
        // Without one the state goes by the path, as before. The next start tries again.
        let _ = new_identity(vault);
    }
    let (here, by_path) = (real(vault), base.join("Vaults").join(mark(vault)));
    let dir = match folder_id(vault) {
        None => by_path,
        Some(id) => {
            let dir = base.join("Vaults").join(id);
            if let Some(other) = twin_in(base, vault) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!(
                        "Two folders carry the same identity: {} and {}. Open the second one from the Files and folder page and say which is the copy.",
                        other.display(),
                        vault.display()
                    ),
                ));
            }
            // One that cannot be renamed now stays where it is, and nothing is lost.
            if !dir.exists() && by_path.exists() && fs::rename(&by_path, &dir).is_err() { by_path } else { dir }
        }
    };
    fs::create_dir_all(&dir)?;
    if !belongs(&dir, &here) {
        if let Some(before) = recorded(&dir) {
            remember_path(&dir, &before)?;
            // Found at another place, which may be a copy while the first folder is away. What
            // may leave this Mac is asked again.
            crate::privacy::forget_yes(&dir)?;
        }
        crate::format::atomic_write(&dir.join(LABEL), vault.to_string_lossy().as_bytes()).map_err(std::io::Error::other)?;
    }
    remember_path(&dir, vault)?;
    remember_path(&dir, &here)?;
    Ok(dir)
}

/// Creates the folder and moves state that earlier versions kept inside the vault.
pub fn prepare(vault: &Path) -> std::io::Result<PathBuf> {
    #[cfg(debug_assertions)]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| sweep(&base_dir()));
    }
    let dir = take_over(&base_dir(), vault)?;
    let lock = fs::File::create(dir.join("move.lock"))?;
    lock.lock()?;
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
    fn what_was_kept_about_a_finished_test_goes_and_nothing_else_does() {
        let (base, running, over) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        // Away for a moment in a test that still runs, and a drive that is not plugged in.
        let (away, drive) = (running.path().join("notes"), PathBuf::from("/Volumes/Elsewhere/notes"));
        let kept = |name: &str, vault: &Path| {
            let dir = base.path().join("Vaults").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(LABEL), vault.to_string_lossy().as_bytes()).unwrap();
            dir
        };
        let (done, away, drive) = (kept("done", &over.path().join("notes")), kept("away", &away), kept("drive", &drive));
        fs::create_dir(base.path().join("Vaults/unnamed")).unwrap();
        drop(over);
        sweep(base.path());
        assert!(!done.exists());
        assert!(away.exists() && drive.exists() && base.path().join("Vaults/unnamed").exists());
    }

    /// Cargo names a folder for the tests. This one says something when its program is started by hand.
    #[test]
    fn a_program_in_development_keeps_away_from_the_everyday_mercury() {
        assert!(!base_dir().starts_with(everyday_dir()), "{:?}", base_dir());
        assert!(own_dir().is_some());
    }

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

    fn folder(at: &Path, id: &str) {
        fs::create_dir_all(at.join(".noura")).unwrap();
        fs::write(at.join(MANIFEST), format!("id: \"{id}\"\nname: \"Mine\"\n")).unwrap();
    }

    #[test]
    fn state_made_by_the_path_is_moved_to_the_id_and_follows_the_folder() {
        let (base, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let before = disk.path().join("Before");
        folder(&before, "vault_abc");
        // As the version before this one left it.
        let old = base.path().join("Vaults").join(mark(&before));
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("vault.txt"), before.to_string_lossy().as_bytes()).unwrap();
        fs::write(old.join("approved_addresses.txt"), "https://kept.example\n").unwrap();
        assert_eq!(dir_in(base.path(), &before), old);

        let dir = take_over(base.path(), &before).unwrap();
        assert_eq!(dir, base.path().join("Vaults/vault_abc"));
        assert!(!old.exists());
        assert_eq!(fs::read_to_string(dir.join("approved_addresses.txt")).unwrap(), "https://kept.example\n");
        assert_eq!(dir_in(base.path(), &before), dir);

        let after = disk.path().join("After");
        fs::rename(&before, &after).unwrap();
        assert_eq!(take_over(base.path(), &after).unwrap(), dir);
        assert!(fs::read_to_string(dir.join(PATHS)).unwrap().contains("Before"));
        assert!(only_in(base.path(), &after));
    }

    #[test]
    fn a_folder_without_an_id_gets_one_in_its_settings_and_no_note_changes() {
        let (base, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(disk.path().join(".noura")).unwrap();
        fs::write(disk.path().join(MANIFEST), "name: \"Mine\"\n").unwrap();
        fs::write(disk.path().join("Plan.md"), "kept\n").unwrap();
        let old = base.path().join("Vaults").join(mark(disk.path()));
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("approved_addresses.txt"), "https://kept.example\n").unwrap();
        let dir = take_over(base.path(), disk.path()).unwrap();
        assert_eq!(dir, base.path().join("Vaults").join(folder_id(disk.path()).unwrap()));
        assert_eq!(fs::read_to_string(dir.join("approved_addresses.txt")).unwrap(), "https://kept.example\n");
        assert_eq!(fs::read_to_string(disk.path().join("Plan.md")).unwrap(), "kept\n");
    }

    #[test]
    fn a_folder_that_is_away_is_still_known_by_where_it_was() {
        let (base, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let at = disk.path().join("Notes");
        folder(&at, "vault_away");
        let dir = take_over(base.path(), &at).unwrap();
        fs::rename(&at, disk.path().join("elsewhere")).unwrap();
        assert_eq!(dir_in(base.path(), &at), dir);
    }

    #[test]
    fn a_copy_gets_nothing_until_a_person_says_which_it_is() {
        let (base, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (one, two) = (disk.path().join("one"), disk.path().join("two"));
        folder(&one, "vault_same");
        folder(&two, "vault_same");
        let dir = take_over(base.path(), &one).unwrap();
        assert_ne!(dir_in(base.path(), &two), dir);
        assert_eq!(twin_in(base.path(), &two), Some(one.clone()));
        assert_eq!(take_over(base.path(), &two).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        new_identity(&two).unwrap();
        assert_ne!(folder_id(&two), folder_id(&one));
        assert_ne!(take_over(base.path(), &two).unwrap(), dir);
        assert!(fs::read_to_string(two.join(MANIFEST)).unwrap().contains("name: \"Mine\""));
    }

    #[test]
    fn each_vault_has_its_own_state() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert_ne!(dir_for(a.path()), dir_for(b.path()));
        assert_eq!(dir_for(a.path()), dir_for(&a.path().join(".")));
    }
}

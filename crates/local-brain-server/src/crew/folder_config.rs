//! Machine-local connected folder registry (`connected_folders.json` next to `workspace.sqlite`,
//! never inside a synced vault). Merges immutable startup CLI `--brain-folder`/`--save-folder`
//! flags with runtime-configured folders so the Mac/desktop app can enable and revoke local
//! folders without command-line flags or restarts.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

use crew_core::command_safety::is_sensitive_path;
use crew_core::{Config, Error, Result, valid};
use directories::UserDirs;
use regex::Regex;
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "connected_folders.json";
const MAX_FOLDERS: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedFolder {
    #[serde(default)]
    user: String,
    label: String,
    path: PathBuf,
    #[serde(default)]
    allow_save: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfiguredFolder {
    pub label: String,
    pub path: String,
    pub allow_save: bool,
    pub exists: bool,
    pub from_cli: bool,
}

pub struct FolderConfig {
    file: PathBuf,
    state_dir: PathBuf,
    user: String,
    vault: Option<PathBuf>,
    cli_folders: BTreeMap<String, PathBuf>,
    cli_save_folders: Vec<String>,
    lock: Mutex<()>,
}

fn label_regex() -> &'static Regex {
    static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\w[\w .()-]{0,62}$").expect("label"));
    &LABEL
}

fn settled(path: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    abs.ancestors()
        .find_map(|known| Some(known.canonicalize().ok()?.join(abs.strip_prefix(known).ok()?)))
        .unwrap_or(abs)
}

fn overlaps(a: &Path, b: &Path) -> bool {
    let (ra, rb) = (settled(a), settled(b));
    ra.starts_with(&rb) || rb.starts_with(&ra)
}

fn is_system_root(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let lower = s.to_lowercase();
    const FORBIDDEN_PREFIXES: &[&str] = &[
        "/etc",
        "/private/etc",
        "/var",
        "/private/var",
        "/usr",
        "/bin",
        "/sbin",
        "/system",
        "/library",
        "/proc",
        "/sys",
        "/dev",
        "/opt/antigravity/tokens",
    ];
    // Allow OS temp directories under `/var/folders` or `/private/var/folders` (macOS tempdir) and `/tmp`,
    // while blocking system `/var` roots like `/var`, `/var/log`, `/var/db`, `/var/run`.
    if lower.starts_with("/var/folders/") || lower.starts_with("/private/var/folders/") {
        return false;
    }
    FORBIDDEN_PREFIXES.iter().any(|prefix| lower == *prefix || lower.starts_with(&format!("{prefix}/")))
}

fn expand_home(raw: &str) -> Result<PathBuf> {
    let trimmed = raw.trim();
    valid(!trimmed.is_empty() && !trimmed.contains('\0'), "Enter a folder path on this computer.")?;
    if trimmed == "~" || trimmed.starts_with("~/") {
        let home = UserDirs::new()
            .map(|d| d.home_dir().to_path_buf())
            .ok_or_else(|| Error::new(500, "The home folder is unavailable."))?;
        return Ok(match trimmed.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => home,
        });
    }
    valid(!trimmed.starts_with('~'), "Enter a path inside your own account or an absolute path.")?;
    Ok(PathBuf::from(trimmed))
}

impl FolderConfig {
    /// Captures startup CLI folder flags, loads machine-local persisted folders next to `db`,
    /// and publishes the merged set into `config`.
    pub fn open(db: &Path, config: &Config) -> Self {
        let state_dir = db.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        let file = state_dir.join(FILE_NAME);
        let cli_folders = config.folders();
        let cli_save_folders = config.save_folders();
        let vault = config.vault.clone();
        let user = config.user.clone();
        let registry = Self {
            file,
            state_dir,
            user,
            vault,
            cli_folders,
            cli_save_folders,
            lock: Mutex::new(()),
        };
        {
            let _g = registry.guard();
            if let Ok(saved) = registry.load_saved() {
                registry.sync_into_config(config, &saved);
            }
        }
        registry
    }

    fn owns(&self, item: &SavedFolder) -> bool {
        item.user.is_empty() || item.user == self.user
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn load_saved(&self) -> Result<Vec<SavedFolder>> {
        match fs::read(&self.file) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| Error::new(500, format!("Could not read configured folders: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(Error::new(500, format!("Could not read configured folders: {e}"))),
        }
    }

    fn save_atomic(&self, list: &[SavedFolder]) -> Result<()> {
        use std::io::Write;

        let parent = self.file.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)
            .map_err(|e| Error::new(500, format!("Could not create folder settings directory: {e}")))?;
        let bytes = serde_json::to_vec_pretty(list)
            .map_err(|e| Error::new(500, format!("Could not encode configured folders: {e}")))?;
        let tmp = parent.join(format!(".connected-folders-{}.part", uuid::Uuid::new_v4().simple()));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let written = opts.open(&tmp).and_then(|mut f| {
            f.write_all(&bytes)?;
            f.sync_all()?;
            Ok(())
        });
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(Error::new(500, format!("Could not write configured folders: {e}")));
        }
        if let Err(e) = fs::rename(&tmp, &self.file) {
            let _ = fs::remove_file(&tmp);
            return Err(Error::new(500, format!("Could not save configured folders: {e}")));
        }
        Ok(())
    }

    fn merged_entries(&self, saved: &[SavedFolder]) -> Vec<ConfiguredFolder> {
        let mut by_label: BTreeMap<String, ConfiguredFolder> = BTreeMap::new();
        for (label, path) in &self.cli_folders {
            by_label.insert(
                label.clone(),
                ConfiguredFolder {
                    label: label.clone(),
                    path: path.to_string_lossy().into_owned(),
                    allow_save: self.cli_save_folders.iter().any(|item| item == label),
                    exists: path.is_dir(),
                    from_cli: true,
                },
            );
        }
        for item in saved.iter().filter(|s| self.owns(s)) {
            if by_label.keys().any(|k| k.eq_ignore_ascii_case(&item.label)) {
                continue;
            }
            by_label.insert(
                item.label.clone(),
                ConfiguredFolder {
                    label: item.label.clone(),
                    path: item.path.to_string_lossy().into_owned(),
                    allow_save: item.allow_save,
                    exists: item.path.is_dir(),
                    from_cli: false,
                },
            );
        }
        by_label.into_values().collect()
    }

    fn sync_into_config(&self, config: &Config, saved: &[SavedFolder]) {
        let mut folders = self.cli_folders.clone();
        let mut saves = self.cli_save_folders.clone();
        for item in saved.iter().filter(|s| self.owns(s)) {
            if folders.keys().any(|k| k.eq_ignore_ascii_case(&item.label)) {
                continue;
            }
            folders.insert(item.label.clone(), item.path.clone());
            if item.allow_save {
                saves.push(item.label.clone());
            }
        }
        config.set_folders(folders, saves);
    }

    fn validate_path(&self, raw_path: &str) -> Result<PathBuf> {
        let expanded = expand_home(raw_path)?;
        let abs = std::path::absolute(&expanded)
            .map_err(|_| Error::new(422, "Enter a valid folder path on this computer."))?;
        let real = fs::canonicalize(&abs)
            .map_err(|_| Error::new(422, "Choose an existing folder on this computer."))?;
        valid(real.is_dir(), "Choose a folder, not a single file.")?;
        valid(real.parent().is_some(), "Choose a dedicated folder, not the whole drive.")?;
        if let Some(home) = UserDirs::new().map(|d| settled(d.home_dir())) {
            valid(real != home, "Choose a dedicated subfolder instead of your entire home folder.")?;
        }
        valid(
            !is_sensitive_path(&real) && !is_system_root(&real),
            "System and credential folders cannot be connected to Mercury.",
        )?;
        valid(
            !overlaps(&real, &self.state_dir),
            "Choose a folder outside Mercury’s application support directory.",
        )?;
        if let Some(vault) = &self.vault {
            valid(
                !overlaps(&real, vault),
                "Choose a folder outside your Mercury Notes vault.",
            )?;
        }
        Ok(real)
    }

    pub fn list(&self) -> Result<Vec<ConfiguredFolder>> {
        let _g = self.guard();
        let saved = self.load_saved()?;
        Ok(self.merged_entries(&saved))
    }

    pub fn add(&self, config: &Config, raw_label: &str, raw_path: &str, allow_save: bool) -> Result<ConfiguredFolder> {
        let label = raw_label.trim();
        valid(
            !label.is_empty() && label_regex().is_match(label),
            "Use a folder label of 1–63 letters, numbers, spaces, dots, dashes or parentheses.",
        )?;
        let real = self.validate_path(raw_path)?;

        let _g = self.guard();
        let mut saved = self.load_saved()?;
        let mine: Vec<&SavedFolder> = saved.iter().filter(|s| self.owns(s)).collect();
        valid(mine.len() < MAX_FOLDERS, "You can configure up to 64 folders on this computer.")?;

        let label_taken = self.cli_folders.keys().any(|k| k.eq_ignore_ascii_case(label))
            || mine.iter().any(|s| s.label.eq_ignore_ascii_case(label));
        valid(!label_taken, "A folder with that label is already configured.")?;

        let path_taken = self.cli_folders.values().any(|p| settled(p) == real)
            || mine.iter().any(|s| settled(&s.path) == real);
        valid(!path_taken, "This folder is already configured under another label.")?;

        saved.push(SavedFolder {
            user: self.user.clone(),
            label: label.to_string(),
            path: real.clone(),
            allow_save,
        });
        saved.sort_by(|a, b| a.user.cmp(&b.user).then_with(|| a.label.cmp(&b.label)));
        self.save_atomic(&saved)?;
        self.sync_into_config(config, &saved);

        Ok(ConfiguredFolder {
            label: label.to_string(),
            path: real.to_string_lossy().into_owned(),
            allow_save,
            exists: true,
            from_cli: false,
        })
    }

    pub fn set_allow_save(&self, config: &Config, label: &str, allow_save: bool) -> Result<ConfiguredFolder> {
        let _g = self.guard();
        if self.cli_folders.keys().any(|k| k == label) {
            return Err(Error::new(
                422,
                "Folders passed on the command line are read-only here. Restart without the flag to change them.",
            ));
        }
        let mut saved = self.load_saved()?;
        let Some(entry) = saved.iter_mut().find(|s| self.owns(s) && s.label == label) else {
            return Err(Error::new(404, "That configured folder was not found."));
        };
        entry.allow_save = allow_save;
        let updated = ConfiguredFolder {
            label: entry.label.clone(),
            path: entry.path.to_string_lossy().into_owned(),
            allow_save: entry.allow_save,
            exists: entry.path.is_dir(),
            from_cli: false,
        };
        self.save_atomic(&saved)?;
        self.sync_into_config(config, &saved);
        Ok(updated)
    }

    pub fn remove(&self, config: &Config, label: &str) -> Result<bool> {
        let _g = self.guard();
        if self.cli_folders.keys().any(|k| k == label) {
            return Err(Error::new(
                422,
                "Folders passed on the command line cannot be removed here.",
            ));
        }
        let mut saved = self.load_saved()?;
        let before = saved.len();
        saved.retain(|s| !(self.owns(s) && s.label == label));
        if saved.len() == before {
            return Err(Error::new(404, "That configured folder was not found."));
        }
        self.save_atomic(&saved)?;
        self.sync_into_config(config, &saved);
        Ok(true)
    }
}

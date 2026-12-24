//! What a person allows for one vault, kept in `.rain/privacy.json`.
//!
//! That file goes wherever the folder goes: to a colleague, or to the person's other Mac. It can
//! hold "cloud allowed", but that counts only when this Mac also remembers the person's own yes, in
//! Mercury's state folder, for this folder and this vault.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::files::settings;
use crate::format::{WorkspaceManifest, atomic_write};
use crate::state;

const PATH: &str = ".rain/privacy.json";
const YES: &str = "cloud-allowed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrivacySettings {
    /// "this_mac" or "enterprise_connected"
    pub storage_mode: String,
    /// "on_device_only" or "cloud_enabled"
    pub model_mode: String,
    /// Assistants outside Mercury can add notes and tasks, but not change existing ones.
    pub mcp_safe_append_only: bool,
}

impl Default for PrivacySettings {
    fn default() -> Self {
        Self { storage_mode: "this_mac".into(), model_mode: "on_device_only".into(), mcp_safe_append_only: true }
    }
}

impl PrivacySettings {
    /// Anything unknown becomes the strict choice.
    fn known(mut self) -> Self {
        let strict = Self::default();
        if self.storage_mode != "enterprise_connected" {
            self.storage_mode = strict.storage_mode;
        }
        if self.model_mode != "cloud_enabled" {
            self.model_mode = strict.model_mode;
        }
        self
    }
}

/// The settings in force. Strict when there are none, when the file cannot be read, and for "cloud
/// allowed" without a yes on this Mac.
pub fn load_privacy_settings(vault_root: &Path) -> PrivacySettings {
    let mut settings = in_folder(vault_root);
    if settings.model_mode == "cloud_enabled" && !said_yes_here(vault_root) {
        settings.model_mode = PrivacySettings::default().model_mode;
    }
    settings
}

/// The folder says "cloud allowed" and this Mac has no yes for it, so the person is asked.
pub fn asks_again(vault_root: &Path) -> bool {
    in_folder(vault_root).model_mode == "cloud_enabled" && !said_yes_here(vault_root)
}

/// Keeps or drops the person's yes on this Mac. Only the settings screen and the end of setup call
/// this: never anything that reads the folder.
pub fn remember_cloud_yes(vault_root: &Path, yes: bool) -> Result<(), String> {
    let lost = |why: String| format!("Your choice could not be saved on this Mac: {why}");
    if yes {
        return atomic_write(&yes_file(vault_root), vault_id(vault_root).as_bytes()).map_err(|e| lost(e.to_string()));
    }
    match std::fs::remove_file(yes_file(vault_root)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(lost(e.to_string())),
        _ => Ok(()),
    }
}

/// Drops the yes kept in the state folder `dir`.
pub(crate) fn forget_yes(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(dir.join(YES)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// What the folder itself says, whether or not this Mac has a yes for it.
pub fn in_folder(vault_root: &Path) -> PrivacySettings {
    settings::<PrivacySettings>(&vault_root.join(PATH)).ok().flatten().unwrap_or_default().known()
}

/// Kept in the folder's state, and dropped when the folder is found at another place.
fn yes_file(vault_root: &Path) -> PathBuf {
    state::dir_for(vault_root).join(YES)
}

fn vault_id(vault_root: &Path) -> String {
    let manifest = std::fs::read_to_string(vault_root.join(".noura/workspace.yaml")).ok();
    manifest.and_then(|raw| serde_yaml_ng::from_str::<WorkspaceManifest>(&raw).ok()).map(|m| m.id).unwrap_or_default()
}

fn said_yes_here(vault_root: &Path) -> bool {
    std::fs::read_to_string(yes_file(vault_root)).is_ok_and(|id| id == vault_id(vault_root))
}

pub fn save_privacy_settings(vault_root: &Path, settings: PrivacySettings) -> Result<PrivacySettings, String> {
    let settings = settings.known();
    let content = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    atomic_write(&vault_root.join(PATH), &content).map_err(|e| format!("The privacy settings could not be saved: {e}"))?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anything_unknown_is_strict() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_privacy_settings(dir.path()), PrivacySettings::default());
        let open = PrivacySettings { model_mode: "cloud_enabled".into(), mcp_safe_append_only: false, ..Default::default() };
        save_privacy_settings(dir.path(), open.clone()).unwrap();
        remember_cloud_yes(dir.path(), true).unwrap();
        assert_eq!(load_privacy_settings(dir.path()), open);
        for damaged in ["{", r#"{"modelMode":"anything"}"#, ""] {
            std::fs::write(dir.path().join(PATH), damaged).unwrap();
            assert_eq!(load_privacy_settings(dir.path()), PrivacySettings::default(), "{damaged}");
        }
    }

    #[test]
    fn cloud_allowed_needs_a_yes_on_this_mac_for_this_folder_and_vault() {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let manifest = |root: &Path, id: &str| {
            std::fs::create_dir_all(root.join(".noura")).unwrap();
            let text = format!("id: {id}\nname: n\nformat_version: 1\ncreated: ''\nupdated: ''\n");
            std::fs::write(root.join(".noura/workspace.yaml"), text).unwrap();
        };
        let cloud = PrivacySettings { model_mode: "cloud_enabled".into(), ..Default::default() };
        for root in [dir.path(), other.path()] {
            manifest(root, "one");
            save_privacy_settings(root, cloud.clone()).unwrap();
        }
        // The file alone, as it arrives with a shared or synced folder.
        assert_eq!(load_privacy_settings(dir.path()).model_mode, "on_device_only");
        assert!(asks_again(dir.path()));

        remember_cloud_yes(dir.path(), true).unwrap();
        assert_eq!(load_privacy_settings(dir.path()), cloud);
        assert!(!asks_again(dir.path()));
        assert!(asks_again(other.path()), "the yes is for one folder");

        manifest(dir.path(), "two");
        assert!(asks_again(dir.path()), "another vault in the same folder");
        manifest(dir.path(), "one");

        save_privacy_settings(dir.path(), PrivacySettings::default()).unwrap();
        assert_eq!(load_privacy_settings(dir.path()), PrivacySettings::default(), "a strict folder always applies");
        assert!(!asks_again(dir.path()));
        remember_cloud_yes(dir.path(), false).unwrap();
        remember_cloud_yes(dir.path(), false).unwrap();
        save_privacy_settings(dir.path(), cloud).unwrap();
        assert!(asks_again(dir.path()));
    }
}

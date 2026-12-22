//! What a person allows for one vault, kept in `.rain/privacy.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::format::atomic_write;

const PATH: &str = ".rain/privacy.json";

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

/// The strict settings when there are none, or when the file cannot be read.
pub fn load_privacy_settings(vault_root: &Path) -> PrivacySettings {
    let read = std::fs::read(vault_root.join(PATH)).ok();
    read.and_then(|b| serde_json::from_slice::<PrivacySettings>(&b).ok()).unwrap_or_default().known()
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
        assert_eq!(load_privacy_settings(dir.path()), open);
        for damaged in ["{", r#"{"modelMode":"anything"}"#, ""] {
            std::fs::write(dir.path().join(PATH), damaged).unwrap();
            assert_eq!(load_privacy_settings(dir.path()), PrivacySettings::default(), "{damaged}");
        }
    }
}

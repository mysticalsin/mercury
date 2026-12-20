//! Halos Sovereignty & Privacy Controls persisted per vault in `.rain/privacy.json`.
//! Enforced at the Rust server layer:
//! - `model_mode = "on_device_only"` (default) refuses any cloud LLM API call.
//! - `storage_mode = "this_mac"` (default) keeps Mind local until user explicitly connects Rain Enterprise.
//! - `mcp_safe_append_only` prevents external MCP assistants from overwriting existing notes.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

const PRIVACY_PATH: &str = ".rain/privacy.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacySettings {
    /// "this_mac" | "enterprise_connected"
    #[serde(default = "default_storage")]
    pub storage_mode: String,
    /// "on_device_only" | "cloud_enabled"
    #[serde(default = "default_model_mode")]
    pub model_mode: String,
    /// When true, external MCP assistants can search, read, and save new notes, never overwrite existing notes.
    #[serde(default = "default_true")]
    pub mcp_safe_append_only: bool,
}

fn default_storage() -> String {
    "this_mac".into()
}

fn default_model_mode() -> String {
    "on_device_only".into()
}

fn default_true() -> bool {
    true
}

impl Default for PrivacySettings {
    fn default() -> Self {
        Self {
            storage_mode: default_storage(),
            model_mode: default_model_mode(),
            mcp_safe_append_only: true,
        }
    }
}

pub fn load_privacy_settings(vault_root: &Path) -> PrivacySettings {
    let p = vault_root.join(PRIVACY_PATH);
    fs::read(&p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_privacy_settings(
    vault_root: &Path,
    mut settings: PrivacySettings,
) -> Result<PrivacySettings, String> {
    settings.storage_mode = match settings.storage_mode.as_str() {
        "this_mac" | "enterprise_connected" => settings.storage_mode,
        _ => "this_mac".into(),
    };
    settings.model_mode = match settings.model_mode.as_str() {
        "on_device_only" | "cloud_enabled" => settings.model_mode,
        _ => "on_device_only".into(),
    };
    let p = vault_root.join(PRIVACY_PATH);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&p, serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(settings)
}

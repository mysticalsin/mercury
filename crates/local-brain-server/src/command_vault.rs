//! Encrypted Command Secrets Vault (`Settings -> Vault`, Agently 0.1.59 parity).
//!
//! Secrets are sealed with `guard::secrets::seal_purpose` (macOS Keychain or `ring` AES-256-GCM),
//! never stored in plaintext on disk, never returned to the UI/chat/logs/model, and automatically
//! scrubbed from command outputs via [`scrub_command_secrets`].

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use chrono::Utc;
use guard::secrets::{delete_secret, open_purpose, seal_purpose};
use serde::{Deserialize, Serialize};

const FILE: &str = ".rain/command-vault.json";
const MAX_SECRETS: usize = 128;

static LOCK: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSecret {
    name: String,
    #[serde(default)]
    description: String,
    sealed: String,
    created_at: String,
    updated_at: String,
}

/// Public metadata returned to Settings -> Vault. Never contains the secret value.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommandSecretMeta {
    pub name: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
}

impl From<&StoredSecret> for CommandSecretMeta {
    fn from(s: &StoredSecret) -> Self {
        Self {
            name: s.name.clone(),
            description: s.description.clone(),
            created_at: s.created_at.clone(),
            updated_at: s.updated_at.clone(),
        }
    }
}

fn path_for(vault_root: &Path) -> PathBuf {
    vault_root.join(FILE)
}

fn purpose(name: &str) -> String {
    format!("command-vault:{name}")
}

fn account(name: &str) -> String {
    format!("command_vault_{name}_{}", uuid::Uuid::new_v4().simple())
}

/// Validates a secret environment variable name (`A-Z`, `0-9`, `_`, starting with `A-Z`, <= 64 chars).
pub fn validate_secret_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() || name.len() > 64 {
        return Err("Use an uppercase secret name between 1 and 64 characters (e.g. STRIPE_API_KEY).".into());
    }
    let mut chars = name.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_uppercase());
    let rest_ok = chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    if !first_ok || !rest_ok {
        return Err("Secret names must start with A–Z and use only A–Z, 0–9, and underscores.".into());
    }
    if matches!(
        name,
        "PATH"
            | "HOME"
            | "USER"
            | "SHELL"
            | "IFS"
            | "ENV"
            | "BASH_ENV"
            | "LD_PRELOAD"
            | "LD_LIBRARY_PATH"
            | "DYLD_INSERT_LIBRARIES"
            | "DYLD_LIBRARY_PATH"
            | "DYLD_FRAMEWORK_PATH"
            | "PYTHONPATH"
            | "NODE_OPTIONS"
            | "RUSTFLAGS"
            | "CARGO_BUILD_RUSTC_WRAPPER"
            | "SSH_ASKPASS"
            | "GIT_SSH_COMMAND"
            | "HTTP_PROXY"
            | "HTTPS_PROXY"
            | "ALL_PROXY"
            | "NO_PROXY"
            | "MERCURY_LAUNCH_TOKEN"
    ) {
        return Err("System environment variable names cannot be stored in the Command Vault.".into());
    }
    Ok(name.to_string())
}

fn load(vault_root: &Path) -> Result<Vec<StoredSecret>, String> {
    let path = path_for(vault_root);
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("Could not read Command Vault metadata: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Could not read Command Vault metadata: {e}")),
    }
}

fn save(vault_root: &Path, list: &[StoredSecret]) -> Result<(), String> {
    use std::io::Write;

    let path = path_for(vault_root);
    let folder = path.parent().expect("vault parent");
    fs::create_dir_all(folder).map_err(|e| format!("Could not create vault folder: {e}"))?;
    let bytes = serde_json::to_vec_pretty(list)
        .map_err(|e| format!("Could not encode Command Vault metadata: {e}"))?;
    let tmp_path = folder.join(format!(".command-vault-{}.part", uuid::Uuid::new_v4().simple()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let written = opts.open(&tmp_path).and_then(|mut f| {
        f.write_all(&bytes)?;
        f.sync_all()?;
        Ok(())
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Could not write Command Vault metadata: {e}"));
    }
    if let Err(e) = fs::rename(&tmp_path, &path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Could not save Command Vault metadata: {e}"));
    }
    Ok(())
}

fn forget_sealed(sealed: &str) {
    if let Some(acct) = sealed.strip_prefix("keychain:") {
        delete_secret(acct);
    }
}

/// Lists stored command secrets (names & metadata only; values are NEVER exposed).
pub fn list_command_secrets(vault_root: &Path) -> Result<Vec<CommandSecretMeta>, String> {
    let _g = alone();
    let mut list = load(vault_root)?;
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list.iter().map(CommandSecretMeta::from).collect())
}

/// Seals and stores (or rotates) a named command secret. Never writes plaintext to disk.
pub fn save_command_secret(
    vault_root: &Path,
    raw_name: &str,
    raw_value: &str,
    description: &str,
) -> Result<CommandSecretMeta, String> {
    let name = validate_secret_name(raw_name)?;
    let value = raw_value.trim_end_matches(['\r', '\n']);
    if value.is_empty() || value.len() > 16_384 {
        return Err("Enter a secret value between 1 and 16,384 bytes.".into());
    }
    if value.contains('\0') {
        return Err("Secret values cannot contain null bytes.".into());
    }
    let desc: String = description.trim().chars().take(200).collect();

    let _g = alone();
    let mut list = load(vault_root)?;
    let pos = list.iter().position(|s| s.name == name);
    if pos.is_none() && list.len() >= MAX_SECRETS {
        return Err("Command Vault is full (128 secrets max). Remove an unused secret first.".into());
    }

    let sealed = seal_purpose(vault_root, &account(&name), &purpose(&name), value)?;
    let now = Utc::now().to_rfc3339();
    let old_sealed = match pos {
        Some(idx) => {
            let old = std::mem::replace(&mut list[idx].sealed, sealed);
            list[idx].description = desc;
            list[idx].updated_at = now;
            Some(old)
        }
        None => {
            list.push(StoredSecret {
                name: name.clone(),
                description: desc,
                sealed,
                created_at: now.clone(),
                updated_at: now,
            });
            None
        }
    };
    save(vault_root, &list)?;
    if let Some(old) = old_sealed {
        forget_sealed(&old);
    }
    let saved = list.iter().find(|s| s.name == name).expect("just saved");
    Ok(CommandSecretMeta::from(saved))
}

/// Removes a named command secret and deletes its keychain entry if applicable.
pub fn delete_command_secret(vault_root: &Path, raw_name: &str) -> Result<bool, String> {
    let name = validate_secret_name(raw_name)?;
    let _g = alone();
    let mut list = load(vault_root)?;
    let Some(pos) = list.iter().position(|s| s.name == name) else {
        return Ok(false);
    };
    let removed = list.remove(pos);
    save(vault_root, &list)?;
    forget_sealed(&removed.sealed);
    Ok(true)
}

/// Opens only the requested secret names for sandboxed subprocess injection.
pub fn resolve_command_secrets(vault_root: &Path, names: &[String]) -> Result<BTreeMap<String, String>, String> {
    let _g = alone();
    let list = load(vault_root)?;
    let mut out = BTreeMap::new();
    for raw in names {
        let name = validate_secret_name(raw)?;
        let Some(entry) = list.iter().find(|s| s.name == name) else {
            return Err(format!("Command Vault secret '{name}' was not found."));
        };
        let value = open_purpose(vault_root, &entry.sealed, &purpose(&name), false)
            .map_err(|e| format!("Could not unlock Command Vault secret '{name}': {e}"))?;
        out.insert(name, value);
    }
    Ok(out)
}

/// Redacts any stored Command Vault secret values (length >= 6, raw or percent-encoded) from command output/logs/receipts.
pub fn scrub_command_secrets(vault_root: &Path, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let _g = alone();
    let Ok(list) = load(vault_root) else {
        return text.to_string();
    };
    // Collect and sort longest-first so shorter prefix secrets never fragment a longer secret before redaction.
    let mut opened: Vec<(String, String)> = Vec::new();
    for entry in &list {
        if let Ok(secret) = open_purpose(vault_root, &entry.sealed, &purpose(&entry.name), false)
            && secret.len() >= 6
        {
            opened.push((entry.name.clone(), secret));
        }
    }
    opened.sort_by_key(|a| std::cmp::Reverse(a.1.len()));

    let mut cleaned = text.to_string();
    for (name, secret) in &opened {
        let tag = format!("[REDACTED:{name}]");
        if cleaned.contains(secret.as_str()) {
            cleaned = cleaned.replace(secret.as_str(), &tag);
        }
        let encoded = percent_encoding::utf8_percent_encode(secret, percent_encoding::NON_ALPHANUMERIC).to_string();
        if encoded != *secret && cleaned.contains(encoded.as_str()) {
            cleaned = cleaned.replace(encoded.as_str(), &tag);
        }
        // Also catch standard URI-component encoding where `-_.~` remain unencoded.
        const URI_COMP: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
            .remove(b'-')
            .remove(b'_')
            .remove(b'.')
            .remove(b'~');
        let uri_encoded = percent_encoding::utf8_percent_encode(secret, URI_COMP).to_string();
        if uri_encoded != *secret && uri_encoded != encoded && cleaned.contains(uri_encoded.as_str()) {
            cleaned = cleaned.replace(uri_encoded.as_str(), &tag);
        }
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_vault_seals_never_stores_plaintext_and_scrubs_output() {
        let dir = tempfile::tempdir().unwrap();
        let secret_val = "sk_live_super_secret_token_987654321";

        let meta = save_command_secret(dir.path(), "STRIPE_KEY", secret_val, "Billing CLI").unwrap();
        assert_eq!(meta.name, "STRIPE_KEY");
        assert_eq!(meta.description, "Billing CLI");

        // On-disk metadata must NEVER contain plaintext secret value.
        let disk = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!disk.contains(secret_val), "plaintext secret must never appear on disk");

        // Listing returns metadata only.
        let listed = list_command_secrets(dir.path()).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "STRIPE_KEY");

        // Resolve opens purpose-bound secret.
        let env = resolve_command_secrets(dir.path(), &["STRIPE_KEY".into()]).unwrap();
        assert_eq!(env.get("STRIPE_KEY").map(String::as_str), Some(secret_val));

        // Scrubbing redacts leaked values in command output.
        let leaked = format!("Authorization: Bearer {secret_val}\nOK");
        let scrubbed = scrub_command_secrets(dir.path(), &leaked);
        assert!(!scrubbed.contains(secret_val));
        assert!(scrubbed.contains("[REDACTED:STRIPE_KEY]"));

        // Invalid & dangerous names are refused.
        assert!(save_command_secret(dir.path(), "lowercase", "val123456", "").is_err());
        assert!(save_command_secret(dir.path(), "PATH", "/tmp/evil", "").is_err());
        assert!(save_command_secret(dir.path(), "LD_PRELOAD", "/tmp/x.so", "").is_err());

        // Deletion removes secret cleanly.
        assert!(delete_command_secret(dir.path(), "STRIPE_KEY").unwrap());
        assert!(list_command_secrets(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn command_vault_blocks_injection_env_vars_and_scrubs_encoded_and_overlapping_secrets() {
        let dir = tempfile::tempdir().unwrap();
        for blocked in [
            "NODE_OPTIONS",
            "GIT_SSH_COMMAND",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "MERCURY_LAUNCH_TOKEN",
            "LD_LIBRARY_PATH",
            "DYLD_LIBRARY_PATH",
            "RUSTFLAGS",
            "BASH_ENV",
        ] {
            assert!(
                save_command_secret(dir.path(), blocked, "secret_value_123", "").is_err(),
                "expected blocked env var: {blocked}"
            );
        }

        // Overlapping secrets: longer secret must be redacted cleanly before shorter prefix.
        save_command_secret(dir.path(), "SHORT_TOK", "tok_abc123", "").unwrap();
        save_command_secret(dir.path(), "LONG_TOK", "tok_abc123_plus/special=1", "").unwrap();

        let output = "raw=tok_abc123_plus/special=1 url=tok_abc123_plus%2Fspecial%3D1";
        let scrubbed = scrub_command_secrets(dir.path(), output);
        assert!(!scrubbed.contains("tok_abc123"), "secret leaked: {scrubbed}");
        assert!(!scrubbed.contains("special"), "partial suffix leaked: {scrubbed}");
        assert!(scrubbed.contains("[REDACTED:LONG_TOK]"), "expected LONG_TOK tag: {scrubbed}");
    }
}

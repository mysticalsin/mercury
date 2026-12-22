//! Secure Secret Storage for Rain Local Brain:
//! - On macOS: stores Rain PATs and Custom MCP Bearer tokens directly in the native
//!   macOS Keychain (`security add-generic-password` / `find-generic-password`), keeping
//!   plaintext credentials completely off disk JSON files.
//! - On Linux/Windows (or headless CI fallback): encrypts secrets at rest with `ring`
//!   AES-256-GCM + PBKDF2-HMAC-SHA256 using a vault-scoped random 256-bit key (`0600`).

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ring::rand::{SecureRandom, SystemRandom};
use workspace_core::crypto::{decrypt_note_body, encrypt_note_body};

const VAULT_KEY_REL: &str = ".rain/.vault_secret.key";
#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "dev.rain.mercury";

fn vault_key_path(vault_root: &Path) -> PathBuf {
    vault_root.join(VAULT_KEY_REL)
}

fn load_or_create_vault_passphrase(vault_root: &Path) -> Result<String, String> {
    let p = vault_key_path(vault_root);
    if let Ok(existing) = fs::read_to_string(&p) {
        let trimmed = existing.trim();
        if trimmed.len() >= 32 {
            return Ok(trimmed.to_string());
        }
    }
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create .rain dir: {e}"))?;
    }
    let mut raw = [0u8; 32];
    SystemRandom::new()
        .fill(&mut raw)
        .map_err(|_| "CSPRNG failure creating vault secret key".to_string())?;
    let encoded = B64.encode(raw);
    fs::write(&p, encoded.as_bytes()).map_err(|e| format!("Could not save vault key: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
    }
    Ok(encoded)
}

/// Seals a secret token before persistence. Uses macOS Keychain when available
/// (returning `"keychain:<account>"`), or AES-256-GCM vault encryption otherwise.
pub fn seal_secret(vault_root: &Path, account: &str, secret: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        if macos_keychain_set(account, secret).is_ok() {
            return Ok(format!("keychain:{account}"));
        }
    }
    let _ = account;
    let pass = load_or_create_vault_passphrase(vault_root)?;
    encrypt_note_body(secret, &pass)
}

/// Opens a sealed secret token from macOS Keychain, AES-256-GCM blob, or legacy plaintext.
pub fn open_secret(vault_root: &Path, stored: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    if let Some(account) = stored.strip_prefix("keychain:") {
        return macos_keychain_get(account);
    }
    if stored.starts_with("rain-lock-v1:") {
        let pass = load_or_create_vault_passphrase(vault_root)?;
        return decrypt_note_body(stored, &pass);
    }
    // Backward-compatibility read for pre-hardening plaintext tokens
    Ok(stored.to_string())
}

/// Deletes a secret from macOS Keychain when disconnecting.
pub fn delete_secret(account: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("security")
            .args(["delete-generic-password", "-s", KEYCHAIN_SERVICE, "-a", account])
            .output();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = account;
    }
}

#[cfg(target_os = "macos")]
fn macos_keychain_set(account: &str, secret: &str) -> Result<(), String> {
    let out = std::process::Command::new("security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            account,
            "-w",
            secret,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(target_os = "macos")]
fn macos_keychain_get(account: &str) -> Result<String, String> {
    let out = std::process::Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            account,
            "-w",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err("Secret not found in macOS Keychain".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn seals_and_opens_pat_without_plaintext_on_disk() {
        let dir = tempdir().unwrap();
        let raw_pat = "sec_pat_tenant_demo.0123456789abcdef0123456789abcdef0123456789abcdef";
        let sealed = seal_secret(dir.path(), "enterprise_pat", raw_pat).unwrap();
        assert!(!sealed.contains("sec_pat_tenant_demo"));
        let opened = open_secret(dir.path(), &sealed).unwrap();
        assert_eq!(opened, raw_pat);
    }
}

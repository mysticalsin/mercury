//! Secure Secret Storage for Rain Local Brain:
//! - On macOS: stores Rain PATs, model keys and Custom MCP Bearer tokens directly in the native
//!   macOS Keychain through its API, so a secret is never on disk in plain text and never on a
//!   command line, where other programs could read it.
//! - On Linux/Windows (or headless CI fallback): encrypts secrets at rest with `ring`
//!   AES-256-GCM + PBKDF2-HMAC-SHA256 using a vault-scoped random 256-bit key (`0600`).

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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
    // Two first uses at once would each make a key, and only one of them would be kept.
    static MAKING: Mutex<()> = Mutex::new(());
    let _one = MAKING.lock().unwrap_or_else(|held| held.into_inner());
    let p = vault_key_path(vault_root);
    match fs::read_to_string(&p) {
        Ok(existing) if existing.trim().len() >= 32 => return Ok(existing.trim().to_string()),
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        // A new key would make every saved secret unreadable.
        Err(e) => return Err(format!("Could not read the vault key: {e}")),
    }
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create .rain dir: {e}"))?;
    }
    let mut raw = [0u8; 32];
    SystemRandom::new()
        .fill(&mut raw)
        .map_err(|_| "CSPRNG failure creating vault secret key".to_string())?;
    let encoded = B64.encode(raw);
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(&p)
        .and_then(|mut file| file.write_all(encoded.as_bytes()))
        .map_err(|e| format!("Could not save vault key: {e}"))?;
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
    let _ = security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, account);
    #[cfg(not(target_os = "macos"))]
    let _ = account;
}

// The service and account names are the ones earlier versions wrote with the `security` tool, so
// their entries are found here too.
#[cfg(target_os = "macos")]
fn macos_keychain_set(account: &str, secret: &str) -> Result<(), String> {
    security_framework::passwords::set_generic_password(KEYCHAIN_SERVICE, account, secret.as_bytes())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn macos_keychain_get(account: &str) -> Result<String, String> {
    let bytes = security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, account)
        .map_err(|_| "Secret not found in macOS Keychain".to_string())?;
    String::from_utf8(bytes)
        .map(|secret| secret.trim().to_string())
        .map_err(|_| "Secret in macOS Keychain is not text".to_string())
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

    #[test]
    fn the_first_secrets_sealed_at_once_share_one_key() {
        for _ in 0..50 {
            let dir = tempdir().unwrap();
            let start = std::sync::Barrier::new(8);
            let make = || {
                start.wait();
                load_or_create_vault_passphrase(dir.path()).unwrap()
            };
            let made: Vec<String> = std::thread::scope(|scope| {
                let threads: Vec<_> = (0..8).map(|_| scope.spawn(make)).collect();
                threads.into_iter().map(|thread| thread.join().unwrap()).collect()
            });
            let kept = load_or_create_vault_passphrase(dir.path()).unwrap();
            assert!(made.iter().all(|key| *key == kept));
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_vault_key_is_private_and_an_unreadable_one_is_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        load_or_create_vault_passphrase(dir.path()).unwrap();
        let path = vault_key_path(dir.path());
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        fs::write(&path, [0xff; 44]).unwrap();
        assert!(load_or_create_vault_passphrase(dir.path()).is_err());
        assert_eq!(fs::read(&path).unwrap(), [0xff; 44]);
    }

    /// A command line is visible to every program on the computer.
    #[test]
    fn secrets_never_reach_a_command_line() {
        let source = include_str!("secrets.rs");
        assert!(!source.contains(concat!("Command", "::new")));
    }
}

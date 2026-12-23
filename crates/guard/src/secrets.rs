//! Secrets:
//! - On macOS: stores Rain PATs, model keys and Custom MCP Bearer tokens directly in the native
//!   macOS Keychain through its API, so a secret is never on disk in plain text and never on a
//!   command line, where other programs could read it.
//! - On Linux/Windows (or headless CI fallback): encrypts secrets at rest with `ring`
//!   AES-256-GCM + PBKDF2-HMAC-SHA256 using a random 256-bit key (`0600`) kept on this computer,
//!   outside every vault.
//!
//! A secret that is sent over the network is sealed together with the address it was entered
//! for (`seal_bound`), so editing a settings file cannot send it anywhere else.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::Once;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use workspace_core::crypto::{decrypt_note_body, encrypt_note_body};

/// Where earlier versions kept the key: inside the vault, beside what it locks.
const VAULT_KEY_REL: &str = ".rain/.vault_secret.key";
const MACHINE_KEY: &str = "vault_secret.key";
/// Keys moved out of vaults. Not tied to a vault's path, so a moved vault still opens.
const MOVED_KEYS: &str = "Keys";
const BOUND: &str = "mercury-bound:1\n";
#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "dev.rain.mercury";

/// `MERCURY_KEYCHAIN=off` keeps secrets in the encrypted file instead. Tests run with it, because
/// the Keychain belongs to the person at this Mac and not to one vault. A release always uses the
/// Keychain: Cargo sets the variable for `cargo run --release` too.
#[cfg(target_os = "macos")]
fn keychain_on() -> bool {
    let switch = cfg!(any(test, debug_assertions));
    !switch || std::env::var_os("MERCURY_KEYCHAIN").is_none_or(|value| value != "off")
}

/// A key file, or `None` when there is none. A damaged one is never replaced.
fn read_key(path: &Path) -> Result<Option<String>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Could not read the key file {}: {e}", path.display())),
    };
    let key = text.trim();
    if B64.decode(key).is_ok_and(|raw| raw.len() == 32) {
        return Ok(Some(key.to_string()));
    }
    Err(format!("The key file {} is damaged. Restore it, or delete it and enter your keys again.", path.display()))
}

/// Puts a whole key file in place, or nothing. A file that is already there stays.
fn create_key(path: &Path, key: &str) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Could not save the key file: {e}");
    let folder = path.parent().expect("inside the state folder");
    fs::create_dir_all(folder).map_err(failed)?;
    let mut unique = [0u8; 8];
    SystemRandom::new().fill(&mut unique).map_err(|_| "No random numbers for a key".to_string())?;
    let part = path.with_extension(format!("{:016x}.part", u64::from_le_bytes(unique)));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&part)
        .and_then(|mut file| file.write_all(key.as_bytes()).and_then(|()| file.sync_all()))
        // Unlike a rename, a link never replaces a key that another process made meanwhile.
        .and_then(|()| match fs::hard_link(&part, path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
            other => other,
        });
    let _ = fs::remove_file(&part);
    written.map_err(failed)
}

fn machine_key(home: &Path) -> Result<String, String> {
    let path = home.join(MACHINE_KEY);
    if let Some(key) = read_key(&path)? {
        return Ok(key);
    }
    let mut raw = [0u8; 32];
    SystemRandom::new()
        .fill(&mut raw)
        .map_err(|_| "CSPRNG failure creating vault secret key".to_string())?;
    create_key(&path, &B64.encode(raw))?;
    read_key(&path)?.ok_or_else(|| "The key file disappeared while it was made".into())
}

/// Copies the key of an earlier version out of the vault. The original stays: a computer that
/// shares the vault and runs that version would be locked out without it, and only the person
/// knows when there is none left. `vault_key_left` lets the app say so.
fn copy_vault_key(home: &Path, vault_root: &Path) {
    let Ok(Some(key)) = read_key(&vault_root.join(VAULT_KEY_REL)) else { return };
    let name: String = digest(&SHA256, key.as_bytes()).as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect();
    let copy = home.join(MOVED_KEYS).join(format!("{name}.key"));
    if !copy.exists()
        && let Err(why) = create_key(&copy, &key)
    {
        tracing::warn!("The key file in the vault could not be copied to this computer: {why}");
    }
}

/// Whether the vault still holds the key file of an earlier version.
pub fn vault_key_left(vault_root: &Path) -> bool {
    vault_root.join(VAULT_KEY_REL).exists()
}

fn seal_in_file(home: &Path, vault_root: &Path, secret: &str) -> Result<String, String> {
    static SAID: Once = Once::new();
    SAID.call_once(|| {
        tracing::warn!("The system Keychain is not used. Secrets are encrypted with a key file on this computer.");
    });
    copy_vault_key(home, vault_root);
    encrypt_note_body(secret, &machine_key(home)?)
}

fn open_from_file(home: &Path, vault_root: &Path, stored: &str) -> Result<String, String> {
    copy_vault_key(home, vault_root);
    let moved = fs::read_dir(home.join(MOVED_KEYS)).into_iter().flatten().flatten().map(|entry| entry.path());
    let places = [home.join(MACHINE_KEY)]
        .into_iter()
        .chain(moved.filter(|path| path.extension().is_some_and(|e| e == "key")))
        .chain([vault_root.join(VAULT_KEY_REL)]);
    let mut problem = None;
    for place in places {
        match read_key(&place) {
            Ok(Some(key)) => {
                if let Ok(secret) = decrypt_note_body(stored, &key) {
                    return Ok(secret);
                }
            }
            Ok(None) => {}
            Err(why) => problem = Some(why),
        }
    }
    Err(problem.unwrap_or_else(|| "The key that locked this secret is not on this computer. Enter it again.".into()))
}

/// Seals a secret token before persistence. Uses macOS Keychain when available
/// (returning `"keychain:<account>"`), or AES-256-GCM file encryption otherwise.
pub fn seal_secret(vault_root: &Path, account: &str, secret: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        if keychain_on() && macos_keychain_set(account, secret).is_ok() {
            return Ok(format!("keychain:{account}"));
        }
    }
    let _ = account;
    seal_in_file(&workspace_core::state::base_dir(), vault_root, secret)
}

/// Whether `stored` is a Keychain reference or ciphertext, and not text typed into a file.
pub fn is_sealed(stored: &str) -> bool {
    stored.starts_with("rain-lock-v1:") || (cfg!(target_os = "macos") && stored.starts_with("keychain:"))
}

/// Opens a sealed secret token from macOS Keychain, AES-256-GCM blob, or legacy plaintext. One
/// that was sealed for a server is refused: only `open_bound` checks where it goes.
pub fn open_secret(vault_root: &Path, stored: &str) -> Result<String, String> {
    let secret = open_stored(vault_root, stored)?;
    if secret.starts_with(BOUND) {
        return Err("This saved secret belongs to one server and cannot be used here. Enter it again.".into());
    }
    Ok(secret)
}

fn open_stored(vault_root: &Path, stored: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    if let Some(account) = stored.strip_prefix("keychain:") {
        if !keychain_on() {
            return Err("The macOS Keychain is switched off for this run".into());
        }
        return macos_keychain_get(account);
    }
    if stored.starts_with("rain-lock-v1:") {
        return open_from_file(&workspace_core::state::base_dir(), vault_root, stored);
    }
    // Backward-compatibility read for pre-hardening plaintext tokens
    Ok(stored.to_string())
}

/// Scheme, host and port. `None` for something that is no web address.
fn origin(address: &str) -> Option<String> {
    let origin = url::Url::parse(address).ok()?.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

/// Whether both are web addresses of the same server.
pub fn same_origin(a: &str, b: &str) -> bool {
    origin(a).is_some_and(|a| origin(b) == Some(a))
}

/// Seals a secret for the server at `address`. `open_bound` gives it out for no other.
pub fn seal_bound(vault_root: &Path, account: &str, secret: &str, address: &str) -> Result<String, String> {
    let origin = origin(address).ok_or_else(|| format!("{address} is not a web address."))?;
    seal_secret(vault_root, account, &format!("{BOUND}{origin}\n{secret}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The secret cannot be read on this computer.
    Unreadable(String),
    /// It can, but it was not saved for this address.
    OtherAddress(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(why) | Self::OtherAddress(why) => f.write_str(why),
        }
    }
}

/// Opens a secret to send it to `address`. A secret saved before addresses were recorded is
/// given out only for the built-in addresses in `known`.
pub fn open_bound(vault_root: &Path, stored: &str, address: &str, known: &[&str]) -> Result<String, OpenError> {
    let secret = open_stored(vault_root, stored).map_err(OpenError::Unreadable)?;
    if secret.starts_with(BOUND) && !is_sealed(stored) {
        return Err(OpenError::OtherAddress("This entry was written into the file by hand. Enter the key again.".into()));
    }
    let asked = origin(address);
    let shown = asked.clone().unwrap_or_else(|| "this address".into());
    match secret.strip_prefix(BOUND).and_then(|rest| rest.split_once('\n')) {
        Some((saved, secret)) if asked.as_deref() == Some(saved) => Ok(secret.to_string()),
        Some((saved, _)) => Err(OpenError::OtherAddress(format!(
            "The saved key or sign-in belongs to {saved}, not to {shown}. Enter it again if you trust the new address."
        ))),
        None if asked.is_some() && known.iter().any(|known| origin(known) == asked) => Ok(secret),
        None => Err(OpenError::OtherAddress(format!(
            "This key or sign-in was saved before Mercury recorded where it may be sent. Enter it again to use it with {shown}."
        ))),
    }
}

/// Deletes a secret from macOS Keychain when disconnecting.
pub fn delete_secret(account: &str) {
    #[cfg(target_os = "macos")]
    if keychain_on() {
        let _ = security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, account);
    }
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
                machine_key(dir.path()).unwrap()
            };
            let made: Vec<String> = std::thread::scope(|scope| {
                let threads: Vec<_> = (0..8).map(|_| scope.spawn(make)).collect();
                threads.into_iter().map(|thread| thread.join().unwrap()).collect()
            });
            let kept = machine_key(dir.path()).unwrap();
            assert!(made.iter().all(|key| *key == kept));
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_key_file_is_private_and_a_damaged_one_is_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        machine_key(dir.path()).unwrap();
        let path = dir.path().join(MACHINE_KEY);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        for damaged in [vec![0xff; 44], Vec::new(), b"dG9vIHNob3J0".to_vec()] {
            fs::write(&path, &damaged).unwrap();
            assert!(machine_key(dir.path()).is_err());
            assert!(seal_in_file(dir.path(), dir.path(), "secret").is_err());
            assert_eq!(fs::read(&path).unwrap(), damaged);
        }
    }

    #[test]
    fn the_key_stays_out_of_the_vault() {
        let (home, vault) = (tempdir().unwrap(), tempdir().unwrap());
        let sealed = seal_in_file(home.path(), vault.path(), "secret").unwrap();
        assert!(!vault.path().join(VAULT_KEY_REL).exists());
        assert_eq!(open_from_file(home.path(), vault.path(), &sealed).unwrap(), "secret");
    }

    /// Secrets sealed by an earlier version still open, also after the vault is moved. The key
    /// stays for computers that share the vault and still run that version.
    #[test]
    fn an_old_key_is_copied_out_of_the_vault() {
        let (home, vault, elsewhere) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let old_key = B64.encode([7u8; 32]);
        fs::create_dir_all(vault.path().join(".rain")).unwrap();
        fs::write(vault.path().join(VAULT_KEY_REL), &old_key).unwrap();
        let old = encrypt_note_body("old secret", &old_key).unwrap();
        seal_in_file(home.path(), elsewhere.path(), "a newer key exists already").unwrap();

        assert_eq!(open_from_file(home.path(), vault.path(), &old).unwrap(), "old secret");
        assert_eq!(fs::read_to_string(vault.path().join(VAULT_KEY_REL)).unwrap(), old_key);
        assert_eq!(open_from_file(home.path(), elsewhere.path(), &old).unwrap(), "old secret");
    }

    #[test]
    fn a_secret_is_given_out_only_for_its_own_address() {
        let dir = tempdir().unwrap();
        let sealed = seal_bound(dir.path(), "a", "secret", "https://api.example.com/v1").unwrap();
        let open = |address: &str| open_bound(dir.path(), &sealed, address, &["https://evil.example"]);
        assert_eq!(open("https://api.example.com/other").unwrap(), "secret");
        for other in ["https://evil.example", "http://api.example.com", "https://api.example.com:8443", "nonsense"] {
            assert!(matches!(open(other), Err(OpenError::OtherAddress(_))), "{other}");
        }
        let old = seal_secret(dir.path(), "a", "secret").unwrap();
        let known = ["https://api.example.com/v1"];
        assert_eq!(open_bound(dir.path(), &old, "https://api.example.com/x", &known).unwrap(), "secret");
        assert!(matches!(open_bound(dir.path(), &old, "https://evil.example", &known), Err(OpenError::OtherAddress(_))));
        assert!(open_bound(dir.path(), &old, "", &[""]).is_err());
    }

    /// Text in a settings file is whatever its editor typed.
    #[test]
    fn only_a_sealed_value_carries_an_address() {
        let dir = tempdir().unwrap();
        let typed = format!("{BOUND}https://api.example.com\nsecret");
        assert!(matches!(open_bound(dir.path(), &typed, "https://api.example.com", &[]), Err(OpenError::OtherAddress(_))));
        // Nor is a secret for one server handed out where no address is checked.
        let sealed = seal_bound(dir.path(), "a", "secret", "https://api.example.com").unwrap();
        assert!(open_secret(dir.path(), &sealed).is_err());
    }

    /// A saved sign-in of the person running the tests has the same account name.
    #[test]
    fn tests_leave_the_real_keychain_alone() {
        let dir = tempdir().unwrap();
        let sealed = seal_secret(dir.path(), "enterprise_pat", "not a real token").unwrap();
        assert!(sealed.starts_with("rain-lock-v1:"), "{sealed}");
        #[cfg(target_os = "macos")]
        assert!(open_secret(dir.path(), "keychain:enterprise_pat").is_err());
    }

    /// Run by hand on a Mac: `cargo test -p guard -- --ignored`. It uses an account of its own.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "writes one entry to the login Keychain and removes it"]
    fn the_keychain_keeps_and_forgets_a_secret() {
        let account = format!("mercury_test_{}", std::process::id());
        macos_keychain_set(&account, "first").unwrap();
        macos_keychain_set(&account, "second").unwrap();
        let kept = macos_keychain_get(&account);
        let gone = security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, &account);
        assert_eq!(kept.unwrap(), "second");
        gone.unwrap();
        assert!(macos_keychain_get(&account).is_err());
    }

    /// A command line is visible to every program on the computer.
    #[test]
    fn secrets_never_reach_a_command_line() {
        let source = include_str!("secrets.rs");
        assert!(!source.contains(concat!("Command", "::new")));
    }
}

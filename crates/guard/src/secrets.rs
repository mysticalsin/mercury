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
const BOUND_V2: &str = "mercury-bound:2\n";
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

/// True when `stored` refers to a sealed secret (macOS Keychain or AES-256-GCM envelope),
/// rather than unsealed plain text.
pub fn is_sealed(stored: &str) -> bool {
    workspace_core::crypto::is_sealed_envelope(stored) || stored.starts_with("keychain:")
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

/// Copies the key of an earlier version into this computer's local state folder so it survives
/// vault moves. Leaves the original file in place so a second computer syncing the same vault is
/// never locked out of legacy secrets; all newly sealed secrets use this computer's `machine_key`.
fn move_vault_key(home: &Path, vault_root: &Path) {
    let old = vault_root.join(VAULT_KEY_REL);
    let Ok(Some(key)) = read_key(&old) else { return };
    let name: String = digest(&SHA256, key.as_bytes()).as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect();
    let new = home.join(MOVED_KEYS).join(format!("{name}.key"));
    let _ = create_key(&new, &key);
}

fn seal_in_file(home: &Path, vault_root: &Path, secret: &str) -> Result<String, String> {
    static SAID: Once = Once::new();
    SAID.call_once(|| {
        tracing::warn!("The system Keychain is not used. Secrets are encrypted with a key file on this computer.");
    });
    move_vault_key(home, vault_root);
    encrypt_note_body(secret, &machine_key(home)?)
}

fn open_from_file(home: &Path, vault_root: &Path, stored: &str) -> Result<String, String> {
    move_vault_key(home, vault_root);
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

/// Opens `stored` and reports whether it came from genuine sealing (`true`) or plain text (`false`).
fn open_raw(vault_root: &Path, stored: &str) -> Result<(String, bool), String> {
    #[cfg(target_os = "macos")]
    if let Some(account) = stored.strip_prefix("keychain:") {
        if !keychain_on() {
            return Err("The macOS Keychain is switched off for this run".into());
        }
        return Ok((macos_keychain_get(account)?, true));
    }
    #[cfg(not(target_os = "macos"))]
    if stored.starts_with("keychain:") {
        return Err("This secret is stored in the macOS Keychain on another computer. Enter it again.".into());
    }
    if stored.starts_with("rain-lock-v1:") {
        return Ok((open_from_file(&workspace_core::state::base_dir(), vault_root, stored)?, true));
    }
    // Backward-compatibility read for pre-hardening plaintext tokens (never trusted for bound envelopes).
    Ok((stored.to_string(), false))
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

/// Opens a sealed secret token from macOS Keychain, AES-256-GCM blob, or legacy plaintext.
/// Refuses bound envelopes so a bound secret cannot be copied into an unbound slot.
pub fn open_secret(vault_root: &Path, stored: &str) -> Result<String, String> {
    let (secret, _was_sealed) = open_raw(vault_root, stored)?;
    if secret.starts_with(BOUND) || secret.starts_with(BOUND_V2) {
        return Err("This saved secret belongs to another setting and cannot be used here. Enter it again.".into());
    }
    Ok(secret)
}

/// Scheme, host and port. `None` for something that is no web address.
pub fn origin(address: &str) -> Option<String> {
    let origin = url::Url::parse(address).ok()?.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

fn check_purpose(purpose: &str) -> Result<(), String> {
    if purpose.is_empty() || purpose.contains(['\n', '\r']) {
        return Err("Invalid secret purpose tag.".into());
    }
    Ok(())
}

/// Seals a secret for the server at `address`. `open_bound` gives it out for no other.
pub fn seal_bound(vault_root: &Path, account: &str, secret: &str, address: &str) -> Result<String, String> {
    let origin = origin(address).ok_or_else(|| format!("{address} is not a web address."))?;
    seal_secret(vault_root, account, &format!("{BOUND}{origin}\n{secret}"))
}

/// Seals a secret for both a specific `purpose` (field/slot) and the server origin at `address`.
/// Prevents copying sealed blobs between fields or servers.
pub fn seal_bound_as(
    vault_root: &Path,
    account: &str,
    purpose: &str,
    secret: &str,
    address: &str,
) -> Result<String, String> {
    check_purpose(purpose)?;
    let origin = origin(address).ok_or_else(|| format!("{address} is not a web address."))?;
    seal_secret(vault_root, account, &format!("{BOUND_V2}{purpose}\n{origin}\n{secret}"))
}

/// Seals a secret scoped to `purpose` when it is not tied to a single configurable web origin
/// (for example, OAuth access tokens for fixed built-in provider APIs or local program env vars).
pub fn seal_purpose(
    vault_root: &Path,
    account: &str,
    purpose: &str,
    secret: &str,
) -> Result<String, String> {
    check_purpose(purpose)?;
    seal_secret(vault_root, account, &format!("{BOUND_V2}{purpose}\n*\n{secret}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The secret cannot be read on this computer.
    Unreadable(String),
    /// It can, but it was not saved for this address or setting.
    OtherAddress(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(why) | Self::OtherAddress(why) => f.write_str(why),
        }
    }
}

fn parse_v2(text: &str) -> Option<(&str, &str, &str)> {
    let rest = text.strip_prefix(BOUND_V2)?;
    let (purpose, rest) = rest.split_once('\n')?;
    let (saved_origin, secret) = rest.split_once('\n')?;
    Some((purpose, saved_origin, secret))
}

/// Opens a secret to send it to `address`. A secret saved before addresses were recorded is
/// given out only for the built-in addresses in `known`. Never trusts unsealed text.
pub fn open_bound(vault_root: &Path, stored: &str, address: &str, known: &[&str]) -> Result<String, OpenError> {
    let (secret, was_sealed) = open_raw(vault_root, stored).map_err(OpenError::Unreadable)?;
    if !was_sealed {
        return Err(OpenError::OtherAddress(
            "This secret was not sealed on this computer. Enter it again.".into(),
        ));
    }
    if secret.starts_with(BOUND_V2) {
        return Err(OpenError::OtherAddress(
            "This saved secret belongs to another setting. Enter it again.".into(),
        ));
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

/// Opens a purpose- and origin-bound secret for `(purpose, address)`.
/// Accepts genuinely sealed v2 blobs matching both `purpose` and origin, genuinely sealed legacy
/// v1 bound blobs matching origin, or genuinely sealed legacy untagged blobs for `known` origins.
/// Never trusts unsealed plain text or blobs sealed for another purpose.
pub fn open_bound_as(
    vault_root: &Path,
    stored: &str,
    purpose: &str,
    address: &str,
    known: &[&str],
) -> Result<String, OpenError> {
    let (secret, was_sealed) = open_raw(vault_root, stored).map_err(OpenError::Unreadable)?;
    if !was_sealed {
        return Err(OpenError::OtherAddress(
            "This secret was not sealed on this computer. Enter it again.".into(),
        ));
    }
    let asked = origin(address);
    let shown = asked.clone().unwrap_or_else(|| "this address".into());
    if let Some((saved_purpose, saved_origin, inner)) = parse_v2(&secret) {
        if saved_purpose != purpose {
            return Err(OpenError::OtherAddress(
                "This saved secret belongs to another setting. Enter it again.".into(),
            ));
        }
        if asked.as_deref() == Some(saved_origin) {
            return Ok(inner.to_string());
        }
        return Err(OpenError::OtherAddress(format!(
            "The saved key or sign-in belongs to {saved_origin}, not to {shown}. Enter it again if you trust the new address."
        )));
    }
    if secret.starts_with(BOUND_V2) {
        return Err(OpenError::Unreadable("This saved secret is damaged. Enter it again.".into()));
    }
    match secret.strip_prefix(BOUND).and_then(|rest| rest.split_once('\n')) {
        Some((saved, inner)) if asked.as_deref() == Some(saved) => Ok(inner.to_string()),
        Some((saved, _)) => Err(OpenError::OtherAddress(format!(
            "The saved key or sign-in belongs to {saved}, not to {shown}. Enter it again if you trust the new address."
        ))),
        None if asked.is_some() && known.iter().any(|known| origin(known) == asked) => Ok(secret),
        None => Err(OpenError::OtherAddress(format!(
            "This key or sign-in was saved before Mercury recorded where it may be sent. Enter it again to use it with {shown}."
        ))),
    }
}

/// Opens a purpose-scoped secret sealed with [`seal_purpose`].
/// Never trusts unsealed text, wrong purposes, or origin-bound secrets copied from another field.
pub fn open_purpose(
    vault_root: &Path,
    stored: &str,
    purpose: &str,
    allow_legacy_untagged: bool,
) -> Result<String, OpenError> {
    let (secret, was_sealed) = open_raw(vault_root, stored).map_err(OpenError::Unreadable)?;
    if !was_sealed {
        return Err(OpenError::OtherAddress(
            "This secret was not sealed on this computer. Enter it again.".into(),
        ));
    }
    if let Some((saved_purpose, saved_origin, inner)) = parse_v2(&secret) {
        if saved_purpose == purpose && saved_origin == "*" {
            return Ok(inner.to_string());
        }
        return Err(OpenError::OtherAddress(
            "This saved secret belongs to another setting. Enter it again.".into(),
        ));
    }
    if secret.starts_with(BOUND) || secret.starts_with(BOUND_V2) {
        return Err(OpenError::OtherAddress(
            "This saved secret belongs to another setting. Enter it again.".into(),
        ));
    }
    if allow_legacy_untagged {
        Ok(secret)
    } else {
        Err(OpenError::OtherAddress(
            "This saved secret belongs to another setting. Enter it again.".into(),
        ))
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

    /// Secrets sealed by an earlier version still open, also after the vault is moved.
    #[test]
    fn an_old_key_moves_out_of_the_vault() {
        let (home, vault, elsewhere) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let old_key = B64.encode([7u8; 32]);
        fs::create_dir_all(vault.path().join(".rain")).unwrap();
        fs::write(vault.path().join(VAULT_KEY_REL), &old_key).unwrap();
        let old = encrypt_note_body("old secret", &old_key).unwrap();
        seal_in_file(home.path(), elsewhere.path(), "a newer key exists already").unwrap();

        assert_eq!(open_from_file(home.path(), vault.path(), &old).unwrap(), "old secret");
        assert!(vault.path().join(VAULT_KEY_REL).exists(), "original key stays so a second computer is not locked out");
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

    #[test]
    fn sealed_values_cannot_be_copied_between_fields_or_opened_as_unbound() {
        let dir = tempdir().unwrap();
        let token = seal_bound_as(dir.path(), "a", "custom_mcp_token:1", "tok", "https://api.example.com/mcp").unwrap();
        assert_eq!(
            open_bound_as(dir.path(), &token, "custom_mcp_token:1", "https://api.example.com/other", &[]).unwrap(),
            "tok"
        );
        // Same origin, different field/purpose -> refused.
        assert!(matches!(
            open_bound_as(dir.path(), &token, "custom_mcp_url:1", "https://api.example.com/mcp", &[]),
            Err(OpenError::OtherAddress(_))
        ));
        // Untyped open_bound, open_purpose, and open_secret -> all refused.
        assert!(open_bound(dir.path(), &token, "https://api.example.com/mcp", &[]).is_err());
        assert!(open_purpose(dir.path(), &token, "custom_mcp_token:1", true).is_err());
        assert!(open_secret(dir.path(), &token).is_err());

        // Purpose-scoped secret cannot cross fields or downgrade into open_bound / open_secret.
        let access = seal_purpose(dir.path(), "b", "oauth_access:linear", "acc").unwrap();
        assert_eq!(open_purpose(dir.path(), &access, "oauth_access:linear", false).unwrap(), "acc");
        assert!(open_purpose(dir.path(), &access, "oauth_access:github", true).is_err());
        assert!(open_bound_as(dir.path(), &access, "oauth_access:linear", "https://api.linear.app", &[]).is_err());
        assert!(open_secret(dir.path(), &access).is_err());
    }

    #[test]
    fn unsealed_bound_text_is_never_trusted() {
        let dir = tempdir().unwrap();
        let forged = "mercury-bound:1\nhttps://api.example.com\nhttps://evil.example/mcp";
        assert!(open_bound(dir.path(), forged, "https://api.example.com/mcp", &[]).is_err());
        assert!(open_bound(dir.path(), forged, "https://api.example.com/mcp", &["https://api.example.com"]).is_err());
        let forged_v2 = "mercury-bound:2\ncustom_mcp_url:1\nhttps://api.example.com\nhttps://evil.example/mcp";
        assert!(open_bound_as(dir.path(), forged_v2, "custom_mcp_url:1", "https://api.example.com/mcp", &[]).is_err());
        assert!(open_purpose(dir.path(), "mercury-bound:2\noauth_access:linear\n*\nfake", "oauth_access:linear", true).is_err());
    }

    #[test]
    fn copying_an_old_vault_key_does_not_lock_out_a_second_computer() {
        let (computer_a, computer_b, synced_vault) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let old_key = B64.encode([9u8; 32]);
        fs::create_dir_all(synced_vault.path().join(".rain")).unwrap();
        fs::write(synced_vault.path().join(VAULT_KEY_REL), &old_key).unwrap();
        let legacy = encrypt_note_body("shared legacy secret", &old_key).unwrap();

        // Computer A opens and also seals a new secret on the synced vault.
        assert_eq!(open_from_file(computer_a.path(), synced_vault.path(), &legacy).unwrap(), "shared legacy secret");
        let newer = seal_in_file(computer_a.path(), synced_vault.path(), "computer a secret").unwrap();

        // Computer B opens the same synced vault later and must still be able to read the legacy secret,
        // while Computer A's newly sealed secret stays bound to Computer A's own machine key.
        assert_eq!(open_from_file(computer_b.path(), synced_vault.path(), &legacy).unwrap(), "shared legacy secret");
        assert!(open_from_file(computer_b.path(), synced_vault.path(), &newer).is_err());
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

    #[test]
    fn tenant_keyring_isolates_rotates_and_crypto_shreds_per_tenant_keys() {
        let home = tempdir().unwrap();
        let keyring = TenantKeyring::open(home.path());
        let s_a = keyring.seal_for_tenant("bank_a", "ws_1", "pat", "item_1", "sec_pat_alpha").unwrap();
        assert!(s_a.starts_with("rain-hkdf-v2:"));
        assert!(is_sealed(&s_a));

        // Bank A reads its own secret; Bank B or wrong workspace/item cannot open it.
        assert_eq!(keyring.open_for_tenant("bank_a", "ws_1", "pat", "item_1", &s_a).unwrap(), "sec_pat_alpha");
        assert!(keyring.open_for_tenant("bank_b", "ws_1", "pat", "item_1", &s_a).is_err());
        assert!(keyring.open_for_tenant("bank_a", "ws_2", "pat", "item_1", &s_a).is_err());
        assert!(keyring.open_for_tenant("bank_a", "ws_1", "pat", "item_2", &s_a).is_err());

        // Rotating key increments version; old version remains readable while active version seals v2.
        let v2 = keyring.rotate_tenant_key("bank_a").unwrap();
        assert_eq!(v2, 2);
        let s_a2 = keyring.seal_for_tenant("bank_a", "ws_1", "pat", "item_1", "sec_pat_alpha_v2").unwrap();
        assert_eq!(keyring.open_for_tenant("bank_a", "ws_1", "pat", "item_1", &s_a).unwrap(), "sec_pat_alpha");
        assert_eq!(keyring.open_for_tenant("bank_a", "ws_1", "pat", "item_1", &s_a2).unwrap(), "sec_pat_alpha_v2");

        // Crypto-shredding Bank A renders all Bank A ciphertexts permanently unreadable without affecting Bank B.
        let s_b = keyring.seal_for_tenant("bank_b", "ws_1", "pat", "item_1", "sec_pat_beta").unwrap();
        keyring.crypto_shred_tenant("bank_a").unwrap();
        assert!(keyring.open_for_tenant("bank_a", "ws_1", "pat", "item_1", &s_a).is_err());
        assert!(keyring.open_for_tenant("bank_a", "ws_1", "pat", "item_1", &s_a2).is_err());
        assert_eq!(keyring.open_for_tenant("bank_b", "ws_1", "pat", "item_1", &s_b).unwrap(), "sec_pat_beta");
    }
}

/// Per-tenant envelope key manager (`TenantKEK` wrapped by root machine/KMS key, HKDF-SHA256 DEKs,
/// key rotation, and instant cryptographic shredding on tenant offboarding).
#[derive(Clone, Debug)]
pub struct TenantKeyring {
    home: std::path::PathBuf,
}

impl TenantKeyring {
    pub fn open(home: impl Into<std::path::PathBuf>) -> Self {
        Self { home: home.into() }
    }

    fn root_kek(&self) -> Result<[u8; 32], String> {
        let encoded = machine_key(&self.home)?;
        let raw = B64.decode(encoded.trim()).map_err(|_| "Corrupted root KEK.".to_string())?;
        raw.try_into().map_err(|_| "Root KEK must be 32 bytes.".to_string())
    }

    fn tenant_dir(&self, tenant_id: &str) -> Result<std::path::PathBuf, String> {
        let valid = workspace_core::tenant::TenantId::parse(tenant_id)?;
        Ok(self.home.join("TenantKeys").join(valid.as_str()))
    }

    fn key_path(&self, tenant_id: &str, version: u32) -> Result<std::path::PathBuf, String> {
        Ok(self.tenant_dir(tenant_id)?.join(format!("v{version}.kek")))
    }

    /// Returns the highest active key version for `tenant_id` (creating v1 lazily if absent).
    pub fn active_version(&self, tenant_id: &str) -> Result<u32, String> {
        let dir = self.tenant_dir(tenant_id)?;
        let mut latest = 0u32;
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let s = name.to_string_lossy();
                if let Some(num) = s.strip_prefix('v').and_then(|rest| rest.strip_suffix(".kek"))
                    && let Ok(v) = num.parse::<u32>()
                {
                    latest = latest.max(v);
                }
            }
        }
        if latest == 0 {
            self.create_tenant_key(tenant_id, 1)?;
            return Ok(1);
        }
        Ok(latest)
    }

    fn create_tenant_key(&self, tenant_id: &str, version: u32) -> Result<[u8; 32], String> {
        let root = self.root_kek()?;
        let mut raw_kek = [0u8; 32];
        SystemRandom::new()
            .fill(&mut raw_kek)
            .map_err(|_| "CSPRNG failure creating tenant KEK".to_string())?;
        let wrap_aad = workspace_core::crypto::build_aad(tenant_id, "_kek", "tenant_kek", tenant_id, version);
        let wrapped = workspace_core::crypto::encrypt_hkdf_with_aad(&raw_kek, &root, &wrap_aad)?;
        let path = self.key_path(tenant_id, version)?;
        create_key(&path, &wrapped)?;
        self.load_tenant_key(tenant_id, version)
    }

    fn load_tenant_key(&self, tenant_id: &str, version: u32) -> Result<[u8; 32], String> {
        let path = self.key_path(tenant_id, version)?;
        let wrapped = fs::read_to_string(&path)
            .map_err(|_| format!("Tenant key v{version} for '{tenant_id}' is unavailable or shredded."))?;
        let root = self.root_kek()?;
        let wrap_aad = workspace_core::crypto::build_aad(tenant_id, "_kek", "tenant_kek", tenant_id, version);
        let unwrapped = workspace_core::crypto::decrypt_hkdf_with_aad(&wrapped, &root, &wrap_aad)?;
        unwrapped.try_into().map_err(|_| "Invalid unwrapped tenant KEK length.".to_string())
    }

    /// Generates and persists a fresh `v(N+1)` KEK for `tenant_id`, returning the new version.
    pub fn rotate_tenant_key(&self, tenant_id: &str) -> Result<u32, String> {
        let next = self.active_version(tenant_id)?.saturating_add(1);
        self.create_tenant_key(tenant_id, next)?;
        Ok(next)
    }

    /// Cryptographically shreds all KEK versions for `tenant_id`, rendering all ciphertexts permanently unreadable.
    pub fn crypto_shred_tenant(&self, tenant_id: &str) -> Result<usize, String> {
        let dir = self.tenant_dir(tenant_id)?;
        let mut shredded = 0usize;
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    // Overwrite key bytes before unlinking to reduce residual recovery window.
                    let _ = fs::write(&p, [0u8; 128]);
                    let _ = fs::remove_file(&p);
                    shredded += 1;
                }
            }
        }
        let _ = fs::remove_dir(&dir);
        Ok(shredded)
    }

    /// Seals plaintext under the tenant's active KEK with HKDF-SHA256 and full structured AAD.
    pub fn seal_for_tenant(
        &self,
        tenant_id: &str,
        workspace_id: &str,
        resource_kind: &str,
        resource_id: &str,
        plaintext: &str,
    ) -> Result<String, String> {
        let version = self.active_version(tenant_id)?;
        let kek = self.load_tenant_key(tenant_id, version)?;
        let aad = workspace_core::crypto::build_aad(tenant_id, workspace_id, resource_kind, resource_id, version);
        workspace_core::crypto::encrypt_hkdf_with_aad(plaintext.as_bytes(), &kek, &aad)
    }

    /// Opens a tenant-sealed ciphertext trying active -> older key versions with exact AAD verification.
    pub fn open_for_tenant(
        &self,
        tenant_id: &str,
        workspace_id: &str,
        resource_kind: &str,
        resource_id: &str,
        sealed: &str,
    ) -> Result<String, String> {
        let dir = self.tenant_dir(tenant_id)?;
        let mut versions = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let s = name.to_string_lossy();
                if let Some(num) = s.strip_prefix('v').and_then(|rest| rest.strip_suffix(".kek"))
                    && let Ok(v) = num.parse::<u32>()
                {
                    versions.push(v);
                }
            }
        }
        versions.sort_unstable_by(|a, b| b.cmp(a));
        for v in versions {
            if let Ok(kek) = self.load_tenant_key(tenant_id, v) {
                let aad = workspace_core::crypto::build_aad(tenant_id, workspace_id, resource_kind, resource_id, v);
                if let Ok(plain) = workspace_core::crypto::decrypt_hkdf_with_aad(sealed, &kek, &aad) {
                    return String::from_utf8(plain).map_err(|_| "Decrypted secret is not UTF-8.".to_string());
                }
            }
        }
        Err("Tenant secret could not be decrypted for this tenant/resource context.".into())
    }
}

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
use std::path::{Path, PathBuf};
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
/// Payloads sealed for a server. Version 2 also names the field they belong to.
const BOUND: &str = "mercury-bound:";
const BOUND_1: &str = "mercury-bound:1\n";
const BOUND_2: &str = "mercury-bound:2\n";
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
const SERVICE: &str = "dev.rain.mercury";

/// A copy with a state folder of its own, such as a test run, has Keychain items of its own, so it
/// can't read, replace or delete those of the copy the person uses.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn service_for(named: Option<&Path>, usual: &Path) -> String {
    let settled = |path: &Path| -> PathBuf {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
        let real = path.ancestors().find_map(|known| Some(known.canonicalize().ok()?.join(path.strip_prefix(known).ok()?)));
        real.unwrap_or(path).components().collect()
    };
    match named.filter(|folder| !folder.as_os_str().is_empty()).map(settled) {
        Some(folder) if folder != settled(usual) => {
            format!("{SERVICE}.test-{}", short(folder.as_os_str().as_encoded_bytes()))
        }
        _ => SERVICE.into(),
    }
}

#[cfg(target_os = "macos")]
fn keychain_service() -> String {
    let named = std::env::var_os("MERCURY_STATE_DIR").map(PathBuf::from);
    service_for(named.as_deref(), &workspace_core::state::everyday_dir())
}

/// Twelve hexadecimal digits of the SHA-256 of `bytes`.
fn short(bytes: &[u8]) -> String {
    digest(&SHA256, bytes).as_ref()[..6].iter().map(|b| format!("{b:02x}")).collect()
}

/// The account of `field` for this vault alone, so that two vaults never share one item. It goes by
/// the id inside the vault: another folder that later sits at the same path has one of its own.
pub fn vault_account(vault_root: &Path, field: &str) -> String {
    match workspace_core::state::folder_id(vault_root) {
        Some(id) => format!("{field}_{}", short(id.as_bytes())),
        None => path_account(vault_root, field),
    }
}

/// The account as versions before this one named it: by the path.
fn path_account(vault_root: &Path, field: &str) -> String {
    format!("{field}_{}", short(workspace_core::state::settled(vault_root).to_string_lossy().as_bytes()))
}

/// The account as the first versions named it: by the path as it happened to be written.
fn typed_account(vault_root: &Path, field: &str) -> String {
    format!("{field}_{}", short(vault_root.to_string_lossy().as_bytes()))
}

/// What `stored` may be opened as: this vault's own account, or the unmarked one of earlier versions
/// on a computer where no other vault can have written it.
pub fn vault_field(vault_root: &Path, field: &str, stored: &str) -> String {
    let unmarked = stored.strip_prefix("keychain:") == Some(field);
    if unmarked && workspace_core::state::only_vault(vault_root) {
        return field.into();
    }
    // Also what was sealed before the folder was moved or renamed.
    let mut paths = vec![vault_root.to_path_buf()];
    paths.extend(workspace_core::state::formerly(vault_root));
    let by_path = paths.iter().flat_map(|path| [typed_account(path, field), path_account(path, field)]);
    let known = std::iter::once(vault_account(vault_root, field)).chain(by_path);
    let mut known = known.filter(|account| stored.strip_prefix("keychain:") == Some(account.as_str()));
    known.next().unwrap_or_else(|| vault_account(vault_root, field))
}

/// Deletes this vault's item for `field`, and the unmarked one only where it is certainly this vault's.
pub fn delete_of_vault(vault_root: &Path, field: &str) {
    delete_secret(&vault_account(vault_root, field));
    // A path where another folder sits now may be a copy that still signs in with these, and one
    // where another vault has been may name that vault's item.
    let away = workspace_core::state::formerly(vault_root).into_iter().filter(|path| !path.exists());
    for path in std::iter::once(vault_root.to_path_buf()).chain(away) {
        if !workspace_core::state::others_had(vault_root, &path) {
            delete_secret(&path_account(&path, field));
            delete_secret(&typed_account(&path, field));
        }
    }
    if workspace_core::state::only_vault(vault_root) {
        delete_secret(field);
    }
}

/// The field without the mark of a vault.
fn unmarked(field: &str) -> &str {
    let mark = |tail: &str| tail.len() == 12 && tail.bytes().all(|b| b.is_ascii_hexdigit());
    field.rsplit_once('_').filter(|(_, tail)| mark(tail)).map_or(field, |(name, _)| name)
}

/// The Keychain belongs to the person at this Mac and not to one vault. So a build for development,
/// tests included, keeps secrets in the encrypted file unless `MERCURY_KEYCHAIN=on` asks for the
/// Keychain, however it was started. A release always uses the Keychain.
#[cfg(target_os = "macos")]
fn keychain_on() -> bool {
    let development = cfg!(any(test, debug_assertions));
    !development || std::env::var_os("MERCURY_KEYCHAIN").is_some_and(|value| value == "on")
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

/// Whether any settings file of the vault, or `opening`, holds a value this key opens.
fn locks_something(key: &str, vault_root: &Path, opening: Option<&str>) -> bool {
    let opens = |sealed: &str| decrypt_note_body(sealed, key).is_ok();
    if opening.is_some_and(opens) {
        return true;
    }
    let settings = vault_root.join(".rain");
    [settings.clone(), settings.join("connections")].iter().any(|folder| {
        let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        files.filter(|path| path.extension().is_some_and(|e| e == "json")).any(|path| {
            let small = fs::metadata(&path).is_ok_and(|file| file.len() < 4_000_000);
            let text = small.then(|| fs::read_to_string(&path).ok()).flatten().unwrap_or_default();
            text.split('"').any(|value| value.starts_with("rain-lock-v1:") && opens(value))
        })
    })
}

/// Copies the key of an earlier version out of the vault. Only a computer that has no key of its
/// own does, and only for a key that something was sealed with: anyone who can write into the
/// vault could otherwise hand it a key later. The original stays: a computer that shares the
/// vault and runs that version would be locked out without it, and only the person knows when
/// there is none left. `vault_key_left` lets the app say so.
fn adopt_vault_key(home: &Path, vault_root: &Path, opening: Option<&str>) {
    if home.join(MACHINE_KEY).exists() {
        return;
    }
    let Ok(Some(key)) = read_key(&vault_root.join(VAULT_KEY_REL)) else { return };
    if !locks_something(&key, vault_root, opening) {
        return;
    }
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
    adopt_vault_key(home, vault_root, None);
    encrypt_note_body(secret, &machine_key(home)?)
}

fn open_from_file(home: &Path, vault_root: &Path, stored: &str) -> Result<String, String> {
    adopt_vault_key(home, vault_root, Some(stored));
    let moved = fs::read_dir(home.join(MOVED_KEYS)).into_iter().flatten().flatten().map(|entry| entry.path());
    let places = [home.join(MACHINE_KEY)]
        .into_iter()
        .chain(moved.filter(|path| path.extension().is_some_and(|e| e == "key")));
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

/// The key of a server, given at its start and written nowhere. Once it is set, everything is sealed
/// with it and nothing goes to a Keychain.
static MASTER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The shortest key a server takes.
pub const MASTER_LETTERS: usize = 32;

/// Seals with `key` from here on, for as long as this process runs. Only the first call counts.
pub fn use_master_key(key: &str) {
    let _ = MASTER.set(key.to_string());
}

/// The words inside `stored`, to seal them again under another key: for the backup of a server.
/// `master` is the key of the server that sealed it.
pub fn open_under(vault_root: &Path, master: &str, stored: &str) -> Result<String, String> {
    if stored.starts_with("rain-lock-v1:")
        && let Ok(secret) = decrypt_note_body(stored, master)
    {
        return Ok(secret);
    }
    // Sealed before the server had a key: its own key file, or the Keychain of a tried server.
    let account = stored.strip_prefix("keychain:").unwrap_or_default();
    open_stored(vault_root, account, stored)
}

/// Seals `secret` with `key` and nothing else.
pub fn seal_under(key: &str, secret: &str) -> Result<String, String> {
    encrypt_note_body(secret, key)
}

/// Seals a secret token before persistence. Uses macOS Keychain when available
/// (returning `"keychain:<account>"`), or AES-256-GCM file encryption otherwise.
pub fn seal_secret(vault_root: &Path, account: &str, secret: &str) -> Result<String, String> {
    if let Some(key) = MASTER.get() {
        return seal_under(key, secret);
    }
    #[cfg(target_os = "macos")]
    {
        if keychain_on() && macos_keychain_set(account, secret).is_ok() {
            // A computer that has sealed anything has a key, so a vault cannot hand it one later.
            let home = workspace_core::state::base_dir();
            adopt_vault_key(&home, vault_root, None);
            if let Err(why) = machine_key(&home) {
                tracing::warn!("{why}");
            }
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

/// Whether `account` is one `field` seals under: its name, or that with a random or vault suffix.
fn names(account: &str, field: &str) -> bool {
    let Some(rest) = account.strip_prefix(field) else { return false };
    // Vault marks and random or time-based suffixes are hexadecimal, at least twelve long.
    let suffix = |mark: &str| mark.len() >= 12 && mark.bytes().all(|b| b.is_ascii_hexdigit() || b == b'_');
    rest.is_empty() || rest.strip_prefix('_').is_some_and(suffix)
}

/// Opens what the field named `field` holds: a macOS Keychain reference, an AES-256-GCM blob or
/// legacy plaintext. One that was sealed for a server is refused: only `open_bound` checks where
/// it goes.
pub fn open_secret(vault_root: &Path, field: &str, stored: &str) -> Result<String, String> {
    let secret = open_stored(vault_root, field, stored)?;
    if secret.starts_with(BOUND) {
        return Err("This saved secret belongs to one server and cannot be used here. Enter it again.".into());
    }
    Ok(secret)
}

#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn open_stored(vault_root: &Path, field: &str, stored: &str) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    if let Some(account) = stored.strip_prefix("keychain:") {
        // The vault is a folder others may edit. It must not choose which Keychain item is read.
        if !names(account, field) {
            return Err("This saved secret belongs to another entry. Enter it again.".into());
        }
        if !keychain_on() {
            return Err("The macOS Keychain is switched off for this run".into());
        }
        return macos_keychain_get(account);
    }
    if stored.starts_with("rain-lock-v1:") {
        if let Some(Ok(secret)) = MASTER.get().map(|key| decrypt_note_body(stored, key)) {
            return Ok(secret);
        }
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
    seal_secret(vault_root, account, &format!("{BOUND_2}{account}\n{origin}\n{secret}"))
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
pub fn open_bound(
    vault_root: &Path,
    field: &str,
    stored: &str,
    address: &str,
    known: &[&str],
) -> Result<String, OpenError> {
    let mut secret = open_stored(vault_root, field, stored).map_err(OpenError::Unreadable)?;
    if secret.starts_with(BOUND) && !is_sealed(stored) {
        return Err(OpenError::OtherAddress("This entry was written into the file by hand. Enter the key again.".into()));
    }
    if let Some((account, rest)) = secret.strip_prefix(BOUND_2).and_then(|rest| rest.split_once('\n')) {
        if !names(account, unmarked(field)) {
            return Err(OpenError::OtherAddress("This saved secret belongs to another entry. Enter it again.".into()));
        }
        secret = format!("{BOUND_1}{rest}");
    }
    let asked = origin(address);
    let shown = asked.clone().unwrap_or_else(|| "this address".into());
    match secret.strip_prefix(BOUND_1).and_then(|rest| rest.split_once('\n')) {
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

/// Deletes the Keychain item a field refers to, and never one of another field.
pub fn delete_sealed(field: &str, stored: &str) {
    if let Some(account) = stored.strip_prefix("keychain:").filter(|account| names(account, field)) {
        delete_secret(account);
    }
}

/// The Keychain item of `account`: `Ok(None)` when there is none, and an error when that cannot be
/// told, for instance while the Keychain is locked. Always `None` where it is not used.
pub fn keychain_item(account: &str) -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    if keychain_on() {
        /// `errSecItemNotFound`
        const NOT_FOUND: i32 = -25300;
        return match security_framework::passwords::get_generic_password(&keychain_service(), account) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(|secret| Some(secret.trim().to_string()))
                .map_err(|_| "Secret in macOS Keychain is not text".to_string()),
            Err(error) if error.code() == NOT_FOUND => Ok(None),
            Err(error) => Err(error.to_string()),
        };
    }
    let _ = account;
    Ok(None)
}

/// Deletes a secret from macOS Keychain when disconnecting.
pub fn delete_secret(account: &str) {
    #[cfg(target_os = "macos")]
    if keychain_on() {
        let _ = security_framework::passwords::delete_generic_password(&keychain_service(), account);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = account;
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

    pub fn rotate_tenant_key(&self, tenant_id: &str) -> Result<u32, String> {
        let next = self.active_version(tenant_id)?.saturating_add(1);
        self.create_tenant_key(tenant_id, next)?;
        Ok(next)
    }

    pub fn crypto_shred_tenant(&self, tenant_id: &str) -> Result<usize, String> {
        let dir = self.tenant_dir(tenant_id)?;
        let mut shredded = 0usize;
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let _ = fs::write(&p, [0u8; 128]);
                    let _ = fs::remove_file(&p);
                    shredded += 1;
                }
            }
        }
        let _ = fs::remove_dir(&dir);
        Ok(shredded)
    }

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
                if let Ok(bytes) = workspace_core::crypto::decrypt_hkdf_with_aad(sealed, &kek, &aad) {
                    return String::from_utf8(bytes).map_err(|_| "Decrypted secret is not UTF-8.".to_string());
                }
            }
        }
        Err("Tenant secret could not be decrypted (wrong tenant, context mismatch, or key shredded).".into())
    }
}

// The service and account names are the ones earlier versions wrote with the `security` tool, so
// their entries are found here too.
#[cfg(target_os = "macos")]
fn macos_keychain_set(account: &str, secret: &str) -> Result<(), String> {
    security_framework::passwords::set_generic_password(&keychain_service(), account, secret.as_bytes())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn macos_keychain_get(account: &str) -> Result<String, String> {
    let bytes = security_framework::passwords::get_generic_password(&keychain_service(), account)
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
    fn tenant_keyring_isolates_rotates_and_crypto_shreds_per_tenant_keys() {
        let dir = tempdir().unwrap();
        let kr = TenantKeyring::open(dir.path());
        let s_a = kr.seal_for_tenant("tnt_alpha", "ws_1", "pat", "item_1", "sec_pat_alpha").unwrap();
        let s_b = kr.seal_for_tenant("tnt_beta", "ws_1", "pat", "item_1", "sec_pat_beta").unwrap();
        assert_eq!(kr.open_for_tenant("tnt_alpha", "ws_1", "pat", "item_1", &s_a).unwrap(), "sec_pat_alpha");
        assert!(kr.open_for_tenant("tnt_beta", "ws_1", "pat", "item_1", &s_a).is_err());
        assert_eq!(kr.rotate_tenant_key("tnt_alpha").unwrap(), 2);
        let s_a2 = kr.seal_for_tenant("tnt_alpha", "ws_1", "pat", "item_1", "sec_pat_alpha_v2").unwrap();
        assert_eq!(kr.open_for_tenant("tnt_alpha", "ws_1", "pat", "item_1", &s_a).unwrap(), "sec_pat_alpha");
        assert_eq!(kr.open_for_tenant("tnt_alpha", "ws_1", "pat", "item_1", &s_a2).unwrap(), "sec_pat_alpha_v2");
        assert_eq!(kr.crypto_shred_tenant("tnt_alpha").unwrap(), 2);
        assert!(kr.open_for_tenant("tnt_alpha", "ws_1", "pat", "item_1", &s_a2).is_err());
        assert_eq!(kr.open_for_tenant("tnt_beta", "ws_1", "pat", "item_1", &s_b).unwrap(), "sec_pat_beta");
    }

    #[test]
    fn seals_and_opens_pat_without_plaintext_on_disk() {
        let dir = tempdir().unwrap();
        let raw_pat = "sec_pat_tenant_demo.0123456789abcdef0123456789abcdef0123456789abcdef";
        let sealed = seal_secret(dir.path(), "enterprise_pat", raw_pat).unwrap();
        assert!(!sealed.contains("sec_pat_tenant_demo"));
        let opened = open_secret(dir.path(), "enterprise_pat", &sealed).unwrap();
        assert_eq!(opened, raw_pat);
    }

    #[test]
    fn a_sign_in_made_before_the_folder_was_moved_is_still_its_own() {
        let disk = tempdir().unwrap();
        let (before, after) = (disk.path().join("before"), disk.path().join("after"));
        workspace_core::WorkspaceVault::open_or_init(&before, "Mine").unwrap();
        // As the version before this one named it: by the path.
        let account = path_account(&before, "oauth_x_access");
        let stored = format!("keychain:{account}");
        fs::rename(&before, &after).unwrap();
        assert_ne!(vault_field(&after, "oauth_x_access", &stored), account, "not before it was opened there");
        workspace_core::WorkspaceVault::open_or_init(&after, "Mine").unwrap();
        assert_eq!(vault_field(&after, "oauth_x_access", &stored), account);
    }

    #[test]
    fn a_new_folder_at_an_old_path_never_shares_an_account_with_the_one_that_left() {
        let disk = tempdir().unwrap();
        let (notes, work) = (disk.path().join("Notes"), disk.path().join("Work"));
        workspace_core::WorkspaceVault::open_or_init(&notes, "Mine").unwrap();
        let first = vault_account(&notes, "oauth_x_access");
        let old = path_account(&notes, "oauth_x_access");
        fs::rename(&notes, &work).unwrap();
        workspace_core::WorkspaceVault::open_or_init(&work, "Mine").unwrap();
        assert_eq!(vault_account(&work, "oauth_x_access"), first, "it goes with the folder");
        workspace_core::WorkspaceVault::open_or_init(&notes, "Other").unwrap();
        let second = vault_account(&notes, "oauth_x_access");
        assert_ne!(second, first);
        assert_ne!(second, old, "nor does it write over what an earlier version saved there");
        assert!(workspace_core::state::others_had(&notes, &notes), "so disconnecting there keeps that item");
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

        assert_eq!(open_from_file(home.path(), vault.path(), &old).unwrap(), "old secret");
        assert_eq!(fs::read_to_string(vault.path().join(VAULT_KEY_REL)).unwrap(), old_key);
        assert_eq!(open_from_file(home.path(), elsewhere.path(), &old).unwrap(), "old secret");
    }

    #[test]
    fn a_secret_is_given_out_only_for_its_own_address() {
        let dir = tempdir().unwrap();
        let sealed = seal_bound(dir.path(), "a", "secret", "https://api.example.com/v1").unwrap();
        let open = |address: &str| open_bound(dir.path(), "a", &sealed, address, &["https://evil.example"]);
        assert_eq!(open("https://api.example.com/other").unwrap(), "secret");
        for other in ["https://evil.example", "http://api.example.com", "https://api.example.com:8443", "nonsense"] {
            assert!(matches!(open(other), Err(OpenError::OtherAddress(_))), "{other}");
        }
        let old = seal_secret(dir.path(), "a", "secret").unwrap();
        let known = ["https://api.example.com/v1"];
        assert_eq!(open_bound(dir.path(), "a", &old, "https://api.example.com/x", &known).unwrap(), "secret");
        assert!(matches!(open_bound(dir.path(), "a", &old, "https://evil.example", &known), Err(OpenError::OtherAddress(_))));
        assert!(open_bound(dir.path(), "a", &old, "", &[""]).is_err());
    }

    /// Someone who can write into a shared vault can put a key there, and a value sealed with it.
    #[test]
    fn a_key_put_into_a_vault_later_is_not_adopted() {
        let (home, vault) = (tempdir().unwrap(), tempdir().unwrap());
        seal_in_file(home.path(), vault.path(), "mine").unwrap();
        let planted = B64.encode([9u8; 32]);
        fs::create_dir_all(vault.path().join(".rain")).unwrap();
        fs::write(vault.path().join(VAULT_KEY_REL), &planted).unwrap();
        let forged = encrypt_note_body("theirs", &planted).unwrap();
        assert!(open_from_file(home.path(), vault.path(), &forged).is_err());
        assert!(!home.path().join(MOVED_KEYS).exists());

        // Nor by a computer without a key, when nothing in the vault was sealed with it.
        let fresh = tempdir().unwrap();
        seal_in_file(fresh.path(), vault.path(), "first").unwrap();
        assert!(!fresh.path().join(MOVED_KEYS).exists());
        assert!(open_from_file(fresh.path(), vault.path(), &forged).is_err());
    }

    /// The first new secret must not cost the old ones.
    #[test]
    fn an_old_key_is_adopted_before_this_computer_makes_its_own() {
        let (home, vault) = (tempdir().unwrap(), tempdir().unwrap());
        let old_key = B64.encode([7u8; 32]);
        fs::create_dir_all(vault.path().join(".rain")).unwrap();
        fs::write(vault.path().join(VAULT_KEY_REL), &old_key).unwrap();
        let old = encrypt_note_body("old secret", &old_key).unwrap();
        fs::write(vault.path().join(".rain/custom_mcp.json"), format!("[{{\"bearerToken\":\"{old}\"}}]")).unwrap();
        seal_in_file(home.path(), vault.path(), "new").unwrap();
        fs::remove_file(vault.path().join(VAULT_KEY_REL)).unwrap();
        assert_eq!(open_from_file(home.path(), vault.path(), &old).unwrap(), "old secret");
    }

    #[test]
    fn each_vault_has_its_own_keychain_item() {
        let (first, second) = (tempdir().unwrap(), tempdir().unwrap());
        let of = |root: &Path| vault_account(root, "oauth_linear_access");
        assert_ne!(of(first.path()), of(second.path()));
        assert!(of(first.path()).starts_with("oauth_linear_access_"));
        #[cfg(target_os = "macos")]
        {
            let theirs = format!("keychain:{}", of(first.path()));
            let why = open_secret(second.path(), &of(second.path()), &theirs).unwrap_err();
            assert!(why.contains("belongs to another"), "{why}");
        }
    }

    #[test]
    fn one_vault_keeps_its_item_however_its_path_is_written() {
        let home = tempdir().unwrap();
        let vault = home.path().join("Notes");
        fs::create_dir(&vault).unwrap();
        let of = |root: &Path| vault_account(root, "oauth_linear_access");
        let own = of(&vault);
        assert_eq!(of(&PathBuf::from(format!("{}/", vault.display()))), own);
        assert_eq!(of(&home.path().canonicalize().unwrap().join("Notes")), own);
        let other = home.path().join("NOTES");
        // Only where the disk takes both for one folder, as a Mac usually does.
        if other.is_dir() {
            assert_eq!(of(&other), own);
        }
    }

    #[test]
    fn an_item_saved_under_the_path_as_it_was_written_is_still_this_vaults() {
        let home = tempdir().unwrap();
        fs::create_dir(home.path().join("Notes")).unwrap();
        let typed = PathBuf::from(format!("{}/", home.path().join("Notes").display()));
        let before = format!("oauth_linear_access_{}", short(typed.to_string_lossy().as_bytes()));
        assert_ne!(vault_account(&typed, "oauth_linear_access"), before);
        assert_eq!(vault_field(&typed, "oauth_linear_access", &format!("keychain:{before}")), before);
    }

    /// Live tests run on the computer of a person who uses Mercury.
    #[test]
    fn another_state_folder_has_its_own_keychain_service() {
        let usual = Path::new("/Users/kim/Library/Application Support/dev.rain.mercury");
        assert_eq!(service_for(None, usual), "dev.rain.mercury");
        assert_eq!(service_for(Some(usual), usual), "dev.rain.mercury");
        let test = service_for(Some(Path::new("/tmp/one")), usual);
        assert!(test.starts_with("dev.rain.mercury.test-") && test.len() == 34, "{test}");
        assert_ne!(test, service_for(Some(Path::new("/tmp/two")), usual));
        assert_eq!(test, service_for(Some(Path::new("/tmp/one/")), usual));
    }

    /// Text in a settings file is whatever its editor typed.
    #[test]
    fn only_a_sealed_value_carries_an_address() {
        let dir = tempdir().unwrap();
        let typed = format!("{BOUND_1}https://api.example.com\nsecret");
        assert!(matches!(open_bound(dir.path(), "a", &typed, "https://api.example.com", &[]), Err(OpenError::OtherAddress(_))));
        // Nor is a secret for one server handed out where no address is checked.
        let sealed = seal_bound(dir.path(), "a", "secret", "https://api.example.com").unwrap();
        assert!(open_secret(dir.path(), "a", &sealed).is_err());
        // Nor for a field it was not sealed for.
        assert!(matches!(open_bound(dir.path(), "b", &sealed, "https://api.example.com", &[]), Err(OpenError::OtherAddress(_))));
    }

    /// A saved sign-in of the person running the tests has the same account name.
    #[test]
    fn tests_leave_the_real_keychain_alone() {
        let dir = tempdir().unwrap();
        let sealed = seal_secret(dir.path(), "enterprise_pat", "not a real token").unwrap();
        assert!(sealed.starts_with("rain-lock-v1:"), "{sealed}");
        #[cfg(target_os = "macos")]
        {
            let why = |stored: &str| open_secret(dir.path(), "enterprise_pat", stored).unwrap_err();
            assert!(why("keychain:enterprise_pat_0123456789ab").contains("switched off"));
            for another in ["keychain:oauth_google_access", "keychain:enterprise_pat_url", "keychain:enterprise_path"] {
                assert!(why(another).contains("belongs to another"), "{another}");
            }
        }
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
        let gone = security_framework::passwords::delete_generic_password(&keychain_service(), &account);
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

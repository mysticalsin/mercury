//! Server addresses a person entered on this computer. A settings file in a shared vault can
//! name any server, so what is sent there needs more than the file's word.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE: &str = "approved_addresses.txt";

fn file(vault_root: &Path) -> PathBuf {
    workspace_core::state::dir_for(vault_root).join(FILE)
}

fn origin(address: &str) -> Option<String> {
    let origin = url::Url::parse(address).ok()?.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

fn read(path: &Path) -> Result<String, String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("The list of server addresses cannot be read: {e}")),
        found => Ok(found.unwrap_or_default()),
    }
}

/// Records that the person entered the server of `address` for this vault.
pub fn approve_address(vault_root: &Path, address: &str) -> Result<(), String> {
    static CHANGING: Mutex<()> = Mutex::new(());
    let _one = CHANGING.lock().unwrap_or_else(|held| held.into_inner());
    let origin = origin(address).ok_or_else(|| format!("{address} is not a web address."))?;
    let path = file(vault_root);
    let mut list = read(&path)?;
    if list.lines().any(|line| line == origin) {
        return Ok(());
    }
    list.push_str(&origin);
    list.push('\n');
    workspace_core::write_private(&path, list.as_bytes()).map_err(|e| format!("The server address could not be saved: {e}"))
}

/// Whether `address` is on this computer.
pub fn on_this_computer(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|url| match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    })
}

/// Whether text may be sent to `address` for this vault: it is on this computer, or the person
/// entered it here.
pub fn is_approved(vault_root: &Path, address: &str) -> bool {
    if on_this_computer(address) {
        return true;
    }
    let Some(origin) = origin(address) else { return false };
    read(&file(vault_root)).is_ok_and(|list| list.lines().any(|line| line == origin))
}

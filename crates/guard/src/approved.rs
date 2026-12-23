//! Machine-local record of remote addresses entered on this computer for a vault.
//!
//! Settings files such as `.rain/providers.json` and `.rain/connections/*.json` live inside the
//! vault, which can be synced or edited elsewhere. Recording non-local addresses in this
//! computer's own state folder ensures Mercury never sends prompts, notes, or credentials to a
//! remote server that was not entered here.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn file_for(vault_root: &Path, scope: &str) -> PathBuf {
    workspace_core::state::dir_for(vault_root).join(format!("approved_{scope}.txt"))
}

fn normalize(address: &str) -> Option<String> {
    let trimmed = address.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.contains(['\t', '\r', '\n']) {
        return None;
    }
    Some(trimmed.to_string())
}

fn read_map(path: &Path) -> BTreeMap<String, String> {
    let Ok(text) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(id, addr)| (id.to_string(), addr.to_string()))
        .collect()
}

fn write_map(path: &Path, map: &BTreeMap<String, String>) -> Result<(), String> {
    let mut out = String::new();
    for (id, addr) in map {
        out.push_str(id);
        out.push('\t');
        out.push_str(addr);
        out.push('\n');
    }
    workspace_core::write_private(path, out.as_bytes()).map_err(|e| e.to_string())
}

/// Records that `address` for `id` in `scope` was entered on this computer.
pub fn approve(vault_root: &Path, scope: &str, id: &str, address: &str) -> Result<(), String> {
    if id.is_empty() || id.contains(['\t', '\r', '\n']) {
        return Err("Invalid identifier for address approval.".into());
    }
    let Some(norm) = normalize(address) else {
        return Err("Invalid address for approval.".into());
    };
    let _guard = lock();
    let path = file_for(vault_root, scope);
    let mut map = read_map(&path);
    map.insert(id.to_string(), norm);
    write_map(&path, &map)
}

/// True when `address` for `id` in `scope` was entered on this computer.
pub fn is_approved(vault_root: &Path, scope: &str, id: &str, address: &str) -> bool {
    let Some(norm) = normalize(address) else {
        return false;
    };
    let _guard = lock();
    let map = read_map(&file_for(vault_root, scope));
    map.get(id).is_some_and(|saved| saved == &norm)
}

/// Forgets the locally approved address for `id` in `scope`.
pub fn revoke(vault_root: &Path, scope: &str, id: &str) {
    let _guard = lock();
    let path = file_for(vault_root, scope);
    let mut map = read_map(&path);
    if map.remove(id).is_some() {
        let _ = write_map(&path, &map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn approvals_are_scoped_per_vault_and_id_and_replace_old_addresses() {
        let (vault_a, vault_b) = (tempdir().unwrap(), tempdir().unwrap());
        assert!(!is_approved(vault_a.path(), "providers", "custom", "https://api.example.com/v1"));

        approve(vault_a.path(), "providers", "custom", "https://api.example.com/v1/").unwrap();
        assert!(is_approved(vault_a.path(), "providers", "custom", "https://api.example.com/v1"));
        assert!(!is_approved(vault_a.path(), "providers", "other", "https://api.example.com/v1"));
        assert!(!is_approved(vault_a.path(), "providers", "custom", "https://evil.example/v1"));
        assert!(!is_approved(vault_b.path(), "providers", "custom", "https://api.example.com/v1"));

        approve(vault_a.path(), "providers", "custom", "https://next.example.com/v1").unwrap();
        assert!(!is_approved(vault_a.path(), "providers", "custom", "https://api.example.com/v1"));
        assert!(is_approved(vault_a.path(), "providers", "custom", "https://next.example.com/v1"));

        revoke(vault_a.path(), "providers", "custom");
        assert!(!is_approved(vault_a.path(), "providers", "custom", "https://next.example.com/v1"));
    }
}

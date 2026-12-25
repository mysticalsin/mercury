//! Programs a person has let into a vault. Each has its own token and its own rights, and
//! can be removed without touching the others. Only the hash of a token is kept.

use std::fs::File;
use std::path::PathBuf;

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use workspace_core::embed::sha256_hex;
use workspace_core::privacy::load_privacy_settings;
use workspace_core::{WorkspaceVault, write_private};

/// What a client may do. Each level includes the ones before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Search and read.
    Read,
    /// Also add notes, tasks and views.
    #[default]
    Append,
    /// Also change existing notes and tasks.
    Full,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub id: String,
    /// The app it was made for, or "other".
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub access: Access,
    pub created: String,
    #[serde(default)]
    pub last_used: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    token_hash: String,
}

fn file(vault: &WorkspaceVault) -> PathBuf {
    vault.state_dir().join("clients.json")
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn read(vault: &WorkspaceVault) -> Result<Vec<Client>, String> {
    match std::fs::read(file(vault)) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(|e| format!("The list of connected assistants is damaged: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("The list of connected assistants could not be read: {e}")),
    }
}

fn change<T>(vault: &WorkspaceVault, work: impl FnOnce(&mut Vec<Client>) -> Result<T, String>) -> Result<T, String> {
    let failed = |e: &dyn std::fmt::Display| format!("The list of connected assistants could not be saved: {e}");
    let lock = File::create(vault.state_dir().join("clients.lock")).map_err(|e| failed(&e))?;
    lock.lock().map_err(|e| failed(&e))?;
    let mut clients = read(vault)?;
    let out = work(&mut clients)?;
    let content = serde_json::to_vec_pretty(&clients).map_err(|e| failed(&e))?;
    write_private(&file(vault), &content).map_err(|e| failed(&e))?;
    Ok(out)
}

/// The clients without their token hashes.
pub fn list(vault: &WorkspaceVault) -> Result<Vec<Client>, String> {
    Ok(read(vault)?.into_iter().map(|c| Client { token_hash: String::new(), ..c }).collect())
}

/// Lets a client in. The token is returned once and cannot be shown again.
pub fn issue(vault: &WorkspaceVault, kind: &str, name: &str, access: Access) -> Result<(Client, String), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("Give the assistant a name of up to 60 characters.".into());
    }
    let token = format!("mcy_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let id = format!("client_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let client = Client { id, kind: kind.into(), name: name.into(), access, created: now(), last_used: None, token_hash: sha256_hex(token.as_bytes()) };
    let stored = client.clone();
    change(vault, |all| {
        all.push(stored);
        Ok(())
    })?;
    Ok((Client { token_hash: String::new(), ..client }, token))
}

pub fn set_access(vault: &WorkspaceVault, id: &str, access: Access) -> Result<Client, String> {
    change(vault, |all| {
        let client = all.iter_mut().find(|c| c.id == id).ok_or("This assistant is not connected any more.")?;
        client.access = access;
        Ok(Client { token_hash: String::new(), ..client.clone() })
    })
}

pub fn revoke(vault: &WorkspaceVault, id: &str) -> Result<bool, String> {
    change(vault, |all| {
        let before = all.len();
        all.retain(|c| c.id != id);
        Ok(all.len() < before)
    })
}

fn ct_eq_str(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// The client this token belongs to, as a person set it up.
pub fn find(vault: &WorkspaceVault, token: &str) -> Option<Client> {
    let hash = sha256_hex(token.trim().as_bytes());
    let mut matched = None;
    for client in read(vault).ok()? {
        if ct_eq_str(&client.token_hash, &hash) {
            matched = Some(client);
        }
    }
    matched
}

/// Lets a client in with the rights it has right now, and notes that it was here.
pub fn check(vault: &WorkspaceVault, token: &str) -> Option<Client> {
    let mut client = find(vault, token)?;
    let recent = client.last_used.as_deref().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).is_some_and(|t| Utc::now() - t.to_utc() < Duration::minutes(1));
    if !recent {
        let _ = change(vault, |all| {
            all.iter_mut().filter(|c| c.id == client.id).for_each(|c| c.last_used = Some(now()));
            Ok(())
        });
    }
    if load_privacy_settings(vault.root()).mcp_safe_append_only {
        client.access = client.access.min(Access::Append);
    }
    client.token_hash = String::new();
    Some(client)
}

#[cfg(test)]
mod tests {
    use workspace_core::privacy::{PrivacySettings, save_privacy_settings};

    use super::*;

    #[test]
    fn tokens_are_separate_revocable_and_stored_as_hashes() {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        let (cursor, first) = issue(&vault, "cursor", "Cursor", Access::Full).unwrap();
        let (other, second) = issue(&vault, "other", "My script", Access::Read).unwrap();
        let stored = std::fs::read_to_string(file(&vault)).unwrap();
        assert!(!stored.contains(&first) && !stored.contains(&second) && !file(&vault).starts_with(vault.root()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(file(&vault)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(!serde_json::to_string(&list(&vault).unwrap()).unwrap().contains("tokenHash"));

        assert_eq!(check(&vault, &first).unwrap().access, Access::Append, "the switch for the vault comes first");
        save_privacy_settings(vault.root(), PrivacySettings { mcp_safe_append_only: false, ..Default::default() }).unwrap();
        assert_eq!(check(&vault, &first).unwrap().access, Access::Full);
        assert_eq!(check(&vault, &second).unwrap().access, Access::Read);
        assert!(list(&vault).unwrap().iter().all(|c| c.last_used.is_some()));
        assert!(check(&vault, "").is_none() && check(&vault, "mcy_guess").is_none());

        assert_eq!(set_access(&vault, &other.id, Access::Append).unwrap().access, Access::Append);
        assert!(revoke(&vault, &cursor.id).unwrap() && !revoke(&vault, &cursor.id).unwrap());
        assert!(check(&vault, &first).is_none() && check(&vault, &second).is_some());
    }
}

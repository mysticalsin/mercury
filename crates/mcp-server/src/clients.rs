//! Programs a person has let into a vault. Each has its own token and its own rights, and
//! can be removed without touching the others. Only the hash of a token is kept.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use workspace_core::embed::sha256_hex;
use workspace_core::privacy::load_privacy_settings;
use workspace_core::{WorkspaceVault, write_private};

/// Counts the keys made while the program runs.
static MADE: AtomicU64 = AtomicU64::new(0);

/// How many tools a vault can have connected at once.
pub const MAX_KEYS: usize = 10;
/// For how many days Mercury counts what a tool read.
const READ_DAYS: i64 = 7;

/// What a client may do. Each level includes the ones before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Search and read. A new key has no more than this unless the person chooses more.
    #[default]
    Read,
    /// Also add notes, tasks and views.
    Append,
    /// Also change existing notes and tasks.
    Full,
}

/// The company Brain a key reaches, as the person who made the key sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reach {
    pub workspace: String,
    pub person: String,
}

/// One room a key was given: whose it is and since when. It reads nothing older.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub workspace: String,
    pub person: String,
    pub room: String,
    pub since: i64,
}

/// What a key covers and may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rights {
    pub access: Access,
    /// My notes: the vault.
    pub notes: bool,
    pub brain: Option<Reach>,
    pub rooms: Vec<Seat>,
    /// The only notes it sees. Empty: every note it may see.
    pub only: Vec<String>,
    /// When the key stops working, as RFC 3339. `None`: never.
    pub ends: Option<String>,
}

/// The most notes a key can be limited to.
pub const MAX_CHOSEN: usize = 200;

impl Rights {
    /// My notes alone.
    pub fn notes(access: Access) -> Self {
        Self { access, notes: true, brain: None, rooms: Vec::new(), only: Vec::new(), ends: None }
    }

    fn checked(&self) -> Result<(), String> {
        if !(self.notes || self.brain.is_some() || !self.rooms.is_empty()) {
            return Err("Choose what the tool may reach: My notes, the Company Brain or a room.".into());
        }
        if !(self.only.is_empty() || self.notes && self.brain.is_none() && self.rooms.is_empty() && self.access == Access::Read) {
            return Err("A tool that gets chosen notes can only read those notes. Set Access to Read only and leave out the Company Brain and rooms.".into());
        }
        if self.only.len() > MAX_CHOSEN {
            return Err(format!("Choose at most {MAX_CHOSEN} notes."));
        }
        if self.ends.as_deref().is_some_and(|ends| DateTime::parse_from_rfc3339(ends).is_err()) {
            return Err("The end of the access is not a date. Choose it again.".into());
        }
        Ok(())
    }
}

fn yes() -> bool {
    true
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
    /// Keys made before there was a choice cover the notes.
    #[serde(default = "yes")]
    pub notes: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brain: Option<Reach>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rooms: Vec<Seat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    /// What it read lately: by day, then by kind, a count. Never any text.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reads: BTreeMap<String, BTreeMap<String, u32>>,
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

/// Lets a client into the notes. The token is returned once and cannot be shown again.
pub fn issue(vault: &WorkspaceVault, kind: &str, name: &str, access: Access) -> Result<(Client, String), String> {
    issue_with(vault, kind, name, Rights::notes(access), None)
}

/// [`issue`] with a chosen coverage. `replaces` is a key of the same program that goes away next.
pub fn issue_with(vault: &WorkspaceVault, kind: &str, name: &str, rights: Rights, replaces: Option<&str>) -> Result<(Client, String), String> {
    let name = named(name)?;
    rights.checked()?;
    let token = format!("mcy_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let id = format!("client_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let Rights { access, notes, brain, rooms, only, ends } = rights;
    let only = kept(vault, only);
    let client = Client { id, kind: kind.into(), name: name.into(), access, notes, brain, rooms, only, ends, reads: BTreeMap::new(), created: now(), last_used: None, token_hash: sha256_hex(token.as_bytes()) };
    let stored = client.clone();
    change(vault, |all| {
        room(all, replaces)?;
        all.push(stored);
        Ok(())
    })?;
    MADE.fetch_add(1, Ordering::SeqCst);
    Ok((Client { token_hash: String::new(), ..client }, token))
}

/// A name as it is kept: on one line, because it stands before what its key writes.
fn named(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let fits = !name.is_empty() && name.chars().count() <= 60 && !name.chars().any(char::is_control);
    fits.then_some(name).ok_or_else(|| "Give the assistant a name of up to 60 characters, on one line.".into())
}

fn room(all: &[Client], replaces: Option<&str>) -> Result<(), String> {
    if all.iter().filter(|c| Some(c.id.as_str()) != replaces).count() >= MAX_KEYS {
        return Err(format!("{MAX_KEYS} tools are connected, which is the most. Remove one first."));
    }
    Ok(())
}

/// Why [`issue_with`] would refuse this name, these rights or one more key. Asked before anything
/// about a new key is written down.
pub fn may_issue(vault: &WorkspaceVault, name: &str, rights: &Rights) -> Result<(), String> {
    named(name)?;
    rights.checked()?;
    room(&read(vault)?, None)
}

/// The chosen notes as they are kept, see [`WorkspaceVault::choice`]. What no note has stays as it is.
fn kept(vault: &WorkspaceVault, only: Vec<String>) -> Vec<String> {
    if only.is_empty() {
        return only;
    }
    let notes = vault.load_notes();
    only.into_iter().map(|id| notes.iter().find(|n| n.id == id).map_or(id, WorkspaceVault::choice)).collect()
}

/// The chosen notes of each key as note ids, for the page where they are picked. One whose file is
/// gone stays as it is kept, so that a key is never shown as one that covers every note.
pub fn name_chosen(vault: &WorkspaceVault, keys: &mut [Client]) {
    if keys.iter().all(|key| key.only.is_empty()) {
        return;
    }
    let notes = vault.load_notes();
    for choice in keys.iter_mut().flat_map(|key| &mut key.only) {
        if let Some(note) = notes.iter().find(|n| WorkspaceVault::choice(n) == *choice) {
            choice.clone_from(&note.id);
        }
    }
}

/// Why [`set_rights`] would refuse these rights.
pub fn may_set(rights: &Rights) -> Result<(), String> {
    rights.checked()
}

/// Takes the company Brain and the rooms of one workspace away from every key, for good: its person
/// is no longer in it.
pub fn leave(vault: &WorkspaceVault, workspace: &str) -> Result<(), String> {
    let there = |c: &Client| c.brain.as_ref().is_some_and(|b| b.workspace == workspace) || c.rooms.iter().any(|s| s.workspace == workspace);
    if !read(vault)?.iter().any(there) {
        return Ok(());
    }
    change(vault, |all| {
        for client in all {
            client.brain.take_if(|brain| brain.workspace == workspace);
            client.rooms.retain(|seat| seat.workspace != workspace);
        }
        Ok(())
    })
}

/// Changes whenever a key is made, so that an index of keys knows when to be read again.
pub fn made() -> u64 {
    MADE.load(Ordering::SeqCst)
}

/// What is kept of a token.
pub fn hashed(token: &str) -> String {
    sha256_hex(token.trim().as_bytes())
}

/// The hash of every key of these notes.
pub fn hashes(vault: &WorkspaceVault) -> Result<Vec<String>, String> {
    Ok(read(vault)?.into_iter().map(|c| c.token_hash).collect())
}

fn altered(vault: &WorkspaceVault, id: &str, work: impl FnOnce(&mut Client)) -> Result<Client, String> {
    change(vault, |all| {
        let client = all.iter_mut().find(|c| c.id == id).ok_or("This assistant is not connected any more.")?;
        work(client);
        Ok(Client { token_hash: String::new(), ..client.clone() })
    })
}

pub fn set_access(vault: &WorkspaceVault, id: &str, access: Access) -> Result<Client, String> {
    altered(vault, id, |client| client.access = if client.only.is_empty() { access } else { Access::Read })
}

/// Changes what a key covers and may do. It counts from the key's next request.
pub fn set_rights(vault: &WorkspaceVault, id: &str, rights: Rights) -> Result<Client, String> {
    rights.checked()?;
    let Rights { access, notes, brain, rooms, only, ends } = rights;
    let only = kept(vault, only);
    altered(vault, id, |client| {
        (client.access, client.notes, client.brain, client.rooms, client.only, client.ends) = (access, notes, brain, rooms, only, ends);
    })
}

/// Counts one read of one kind, and forgets days that are no longer shown.
pub fn note_read(vault: &WorkspaceVault, id: &str, kind: &str) {
    let day = |back: i64| (Utc::now() - Duration::days(back)).format("%Y-%m-%d").to_string();
    let (today, oldest) = (day(0), day(READ_DAYS - 1));
    let counted = altered(vault, id, |client| {
        client.reads.retain(|at, _| *at >= oldest);
        let count = client.reads.entry(today).or_default().entry(kind.into()).or_default();
        *count = count.saturating_add(1);
    });
    if let Err(why) = counted {
        eprintln!("What an assistant read was not counted: {why}");
    }
}

pub fn revoke(vault: &WorkspaceVault, id: &str) -> Result<bool, String> {
    change(vault, |all| {
        let before = all.len();
        all.retain(|c| c.id != id);
        Ok(all.len() < before)
    })
}

/// The client this token belongs to, as a person set it up.
pub fn find(vault: &WorkspaceVault, token: &str) -> Option<Client> {
    let hash = hashed(token);
    read(vault).ok()?.into_iter().find(|c| c.token_hash == hash)
}

/// Whether an end still lies ahead. One that cannot be read counts as passed.
pub(crate) fn ahead(ends: &str) -> bool {
    DateTime::parse_from_rfc3339(ends).is_ok_and(|at| at.to_utc() > Utc::now())
}

/// Lets a client in with the rights it has right now, and notes that it was here.
pub fn check(vault: &WorkspaceVault, token: &str) -> Option<Client> {
    let mut client = find(vault, token)?;
    if client.ends.as_deref().is_some_and(|ends| !ahead(ends)) {
        return None;
    }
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

    #[test]
    fn a_new_key_only_reads_and_ten_is_the_most() {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        assert_eq!(Access::default(), Access::Read);
        let ids: Vec<String> = (0..MAX_KEYS).map(|n| issue(&vault, "other", &format!("Tool {n}"), Access::Read).unwrap().0.id).collect();
        assert!(issue(&vault, "other", "One more", Access::Read).unwrap_err().contains("10 tools"));
        issue_with(&vault, "cursor", "Again", Rights::notes(Access::Read), Some(&ids[0])).expect("a program set up again keeps its place");
        assert!(issue_with(&vault, "other", "Nothing", Rights { notes: false, ..Rights::notes(Access::Read) }, None).unwrap_err().contains("Choose what"));
    }

    #[test]
    fn a_key_with_an_end_is_refused_once_it_has_passed() {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        let at = |minutes| Some((Utc::now() + Duration::minutes(minutes)).to_rfc3339_opts(SecondsFormat::Secs, true));
        let (key, token) = issue_with(&vault, "other", "Guest", Rights { ends: at(15), ..Rights::notes(Access::Read) }, None).unwrap();
        assert!(check(&vault, &token).is_some() && list(&vault).unwrap()[0].ends.is_some());
        set_rights(&vault, &key.id, Rights { ends: at(-1), ..Rights::notes(Access::Read) }).unwrap();
        assert!(check(&vault, &token).is_none());
        let chosen = Rights { only: vec!["a".into()], ..Rights::notes(Access::Full) };
        assert!(issue_with(&vault, "other", "Writer", chosen, None).unwrap_err().contains("Read only"));
    }

    #[test]
    fn what_was_read_is_counted_by_kind_for_a_week() {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Test").unwrap();
        let (client, _) = issue(&vault, "other", "Tool", Access::Read).unwrap();
        altered(&vault, &client.id, |c| drop(c.reads.insert("2000-01-01".into(), BTreeMap::from([("notes".into(), 9)])))).unwrap();
        note_read(&vault, &client.id, "notes");
        note_read(&vault, &client.id, "notes");
        note_read(&vault, &client.id, "searches");
        let reads = list(&vault).unwrap()[0].reads.clone();
        assert_eq!(reads.values().collect::<Vec<_>>(), [&BTreeMap::from([("notes".into(), 2), ("searches".into(), 1)])]);
    }
}

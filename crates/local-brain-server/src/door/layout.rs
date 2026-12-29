//! The folders of a server: `company/` for what everybody shares, `people/<id>/notes` for the notes of
//! one person. `<id>` is `accounts.instance`, the id of one lifetime of an account, never the address.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crew_core::Homes;
use crew_core::sign_in::Person;
use mcp_server::clients;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use workspace_core::WorkspaceVault;

pub(super) struct Layout {
    data: PathBuf,
    database: PathBuf,
    /// A connection of its own, because the notes are also asked for in the middle of a transaction.
    reader: Mutex<Option<Connection>>,
    open: Mutex<HashMap<String, WorkspaceVault>>,
    keys: Mutex<Option<Keys>>,
}

/// Whose each key is, so that asking opens one person's notes and not everybody's.
struct Keys {
    /// [`clients::made`] when this was read.
    made: u64,
    /// The hash of a key, then the address and account of its person.
    of: HashMap<String, (String, String)>,
    /// The address and account of those whose list could not be read. Theirs alone are read again
    /// when a key is not found.
    unread: Vec<(String, String)>,
}

impl fmt::Debug for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Layout")
    }
}

impl Layout {
    pub(super) fn new(data: &Path, database: &Path) -> Self {
        let (reader, open, keys) = Default::default();
        Self { data: data.into(), database: database.into(), reader, open, keys }
    }

    fn with_reader<T>(&self, read: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
        let mut reader = self.reader.lock().unwrap_or_else(|held| held.into_inner());
        if reader.is_none() {
            let db = Connection::open_with_flags(&self.database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            db.busy_timeout(Duration::from_secs(8))?;
            *reader = Some(db);
        }
        read(reader.as_ref().expect("just opened"))
    }

    fn account(&self, address: &str) -> rusqlite::Result<Option<String>> {
        let sql = "SELECT instance FROM accounts WHERE address=?";
        self.with_reader(|db| db.query_row(sql, [address], |r| r.get(0)).optional())
    }
}

impl Layout {
    /// The people who may sign in and have a notes folder by now, each with that folder.
    pub(super) fn kept(&self) -> Vec<(String, WorkspaceVault)> {
        let folder = |account: &str| self.data.join("people").join(account).join("notes").is_dir();
        let listed = self.listed().unwrap_or_else(|error| {
            tracing::error!("people with notes: {error}");
            Vec::new()
        });
        let kept = listed.into_iter().filter(|(_, account)| folder(account));
        kept.filter_map(|(address, _)| self.notes(&address).map(|vault| (address, vault))).collect()
    }

    /// Whose key `token` is, with their notes. The keys of everybody are read only when one was made
    /// since the last time, so that a wrong key opens nobody's file. Somebody who is switched off
    /// has none.
    pub(super) fn holder(&self, token: &str) -> rusqlite::Result<Option<(Person, WorkspaceVault)>> {
        let found = {
            let mut keys = self.keys.lock().unwrap_or_else(|held| held.into_inner());
            // Asked before the files are read, so that a key made meanwhile is read the next time.
            let made = clients::made();
            let hash = clients::hashed(token);
            match keys.as_mut().filter(|keys| keys.made == made) {
                Some(keys) if !keys.of.contains_key(&hash) && !keys.unread.is_empty() => {
                    let again = std::mem::take(&mut keys.unread);
                    self.read_keys(again, keys);
                }
                Some(_) => {}
                None => {
                    let mut read = Keys { made, of: HashMap::new(), unread: Vec::new() };
                    self.read_keys(self.listed()?, &mut read);
                    if !read.unread.is_empty() {
                        tracing::error!("keys: the lists of {} people could not be read", read.unread.len());
                    }
                    *keys = Some(read);
                }
            }
            keys.as_ref().and_then(|keys| keys.of.get(&hash)).cloned()
        };
        let Some((address, account)) = found else { return Ok(None) };
        let sql = "SELECT 1 FROM accounts a JOIN credentials c ON c.account=a.instance \
                   WHERE a.address=? AND a.instance=? AND c.disabled=0";
        let still = self.with_reader(|db| db.prepare_cached(sql)?.exists([&address, &account]))?;
        let vault = still.then(|| self.notes(&address)).flatten().filter(|vault| clients::find(vault, token).is_some());
        Ok(vault.map(|vault| (Person { account, address, name: String::new(), owner: false }, vault)))
    }

    /// Adds the keys of `people` to `keys`, and notes whose could not be read.
    fn read_keys(&self, people: Vec<(String, String)>, keys: &mut Keys) {
        for (address, account) in people {
            if !self.data.join("people").join(&account).join("notes").is_dir() {
                continue;
            }
            match self.notes(&address).map(|vault| clients::hashes(&vault)) {
                Some(Ok(hashes)) => {
                    keys.of.extend(hashes.into_iter().map(|hash| (hash, (address.clone(), account.clone()))));
                }
                _ => keys.unread.push((address, account)),
            }
        }
    }

    /// Keys this person made up to this moment have ended: they were signed out everywhere or switched
    /// off, or the server was restored.
    pub(super) fn keys_ended(&self, address: &str) -> rusqlite::Result<Option<i64>> {
        let sql = "SELECT c.keys_ended FROM credentials c JOIN accounts a ON a.instance=c.account WHERE a.address=?";
        self.with_reader(|db| db.query_row(sql, [address], |r| r.get(0)).optional())
    }

    /// The address and account of everybody who is not switched off.
    fn listed(&self) -> rusqlite::Result<Vec<(String, String)>> {
        let sql = "SELECT a.address,a.instance FROM accounts a JOIN credentials c ON c.account=a.instance WHERE c.disabled=0";
        self.with_reader(|db| {
            let mut statement = db.prepare_cached(sql)?;
            let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect()
        })
    }
}

impl Homes for Layout {
    fn company(&self) -> PathBuf {
        self.data.join("company")
    }

    fn left(&self, person: &str, workspace: &str) -> crew_core::Result<()> {
        let account = self.account(person)?.unwrap_or_default();
        // Somebody who never opened their notes has no key.
        if account.is_empty() || !self.data.join("people").join(&account).join("notes").is_dir() {
            return Ok(());
        }
        let vault = self.notes(person).ok_or_else(|| crew_core::Error::new(500, "Their keys could not be changed. Try again."))?;
        clients::leave(&vault, workspace).map_err(|why| {
            tracing::error!("keys of a person who left: {why}");
            crew_core::Error::new(500, "Their keys could not be changed. Try again.")
        })
    }

    /// Made the first time it is asked for. `None` when there is no such account.
    fn notes(&self, person: &str) -> Option<WorkspaceVault> {
        let account = match self.account(person) {
            Ok(account) => account?,
            Err(error) => {
                tracing::error!("notes of a person: {error}");
                return None;
            }
        };
        // It becomes the name of a folder.
        if account.is_empty() || !account.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return None;
        }
        let mut open = self.open.lock().unwrap_or_else(|held| held.into_inner());
        if let Some(vault) = open.get(&account) {
            return Some(vault.clone());
        }
        let folder = self.data.join("people").join(&account).join("notes");
        match WorkspaceVault::open_or_init(folder, "Notes") {
            Ok(vault) => {
                // Sign-ins and copies go by the company's settings, not by ones beside the notes.
                crate::oauth::served_by(vault.root(), self.company());
                open.insert(account, vault.clone());
                Some(vault)
            }
            Err(error) => {
                tracing::error!("notes of a person: {error}");
                None
            }
        }
    }
}

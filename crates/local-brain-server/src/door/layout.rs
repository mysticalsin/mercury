//! The folders of a server: `company/` for what everybody shares, `people/<id>/notes` for the notes of
//! one person. `<id>` is `accounts.instance`, the id of one lifetime of an account, never the address.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crew_core::Homes;
use crew_core::sign_in::Person;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use workspace_core::WorkspaceVault;

pub(super) struct Layout {
    data: PathBuf,
    database: PathBuf,
    /// A connection of its own, because the notes are also asked for in the middle of a transaction.
    reader: Mutex<Option<Connection>>,
    open: Mutex<HashMap<String, WorkspaceVault>>,
}

impl fmt::Debug for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Layout")
    }
}

impl Layout {
    pub(super) fn new(data: &Path, database: &Path) -> Self {
        Self { data: data.into(), database: database.into(), reader: Mutex::default(), open: Mutex::default() }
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

    /// The first person whose notes `holds` what is looked for.
    pub(super) fn holder(&self, holds: impl Fn(&WorkspaceVault) -> bool) -> Option<(Person, WorkspaceVault)> {
        let listed = self.listed().unwrap_or_else(|error| {
            tracing::error!("people with notes: {error}");
            Vec::new()
        });
        listed.into_iter().filter(|(_, account)| self.data.join("people").join(account).join("notes").is_dir()).find_map(|(address, account)| {
            let vault = self.notes(&address).filter(|vault| holds(vault))?;
            Some((Person { account, address, name: String::new(), owner: false }, vault))
        })
    }

    /// When this person was last signed out everywhere or switched off.
    pub(super) fn keys_ended(&self, address: &str) -> rusqlite::Result<Option<i64>> {
        let sql = "SELECT max(at) FROM action_record WHERE person=?1 AND \
                   ((kind='sign-out' AND outcome='Signed out everywhere') OR (kind='account' AND outcome='Switched off') \
                    OR (kind='disconnect' AND outcome=?2))";
        self.with_reader(|db| db.query_row(sql, [address, crew_core::sign_in::KEYS_ENDED], |r| r.get::<_, Option<i64>>(0)))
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

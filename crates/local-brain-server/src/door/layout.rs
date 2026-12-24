//! The folders of a server: `company/` for what everybody shares, `people/<id>/notes` for the notes of
//! one person. `<id>` is `accounts.instance`, the id of one lifetime of an account, never the address.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crew_core::Homes;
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

    fn account(&self, address: &str) -> rusqlite::Result<Option<String>> {
        let mut reader = self.reader.lock().unwrap_or_else(|held| held.into_inner());
        if reader.is_none() {
            let db = Connection::open_with_flags(&self.database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            db.busy_timeout(Duration::from_secs(8))?;
            *reader = Some(db);
        }
        let db = reader.as_ref().expect("just opened");
        let sql = "SELECT instance FROM accounts WHERE address=?";
        db.query_row(sql, [address], |r| r.get(0)).optional()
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

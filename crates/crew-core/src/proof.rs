//! Proof of identity before sensitive changes. Only the program that hosts the server can say that a
//! proof succeeded: no route does.

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, params};

use crate::actions;
use crate::error::{Result, allow};
use crate::module::Module;
use crate::store::exists;

pub static MODULE: Module = Module {
    name: "proof",
    migrations: &[("proof", include_str!("../migrations/proof.sql"))],
    ..Module::NONE
};

/// How long one proof counts.
pub const LASTS: Duration = Duration::from_secs(10 * 60);

type CanAsk = Box<dyn Fn() -> bool + Send + Sync>;

/// What this process knows about the person at the computer. It is never saved.
#[derive(Default)]
pub struct Identity {
    can_ask: OnceLock<CanAsk>,
    proved: Mutex<Option<SystemTime>>,
}

impl Identity {
    /// The Mac app says how to tell whether this Mac can ask for Touch ID or a password.
    pub fn attach(&self, can_ask: impl Fn() -> bool + Send + Sync + 'static) {
        let _ = self.can_ask.set(Box::new(can_ask));
    }

    pub fn available(&self) -> bool {
        self.can_ask.get().is_some_and(|can| can())
    }

    /// The Mac app's own prompt succeeded.
    pub fn proved(&self) {
        self.proved_at(SystemTime::now());
    }

    pub fn proved_at(&self, at: SystemTime) {
        *self.proved.lock().unwrap_or_else(PoisonError::into_inner) = Some(at);
    }

    /// Wall clock time, so that a night with the lid closed counts. A clock that was set back does not.
    pub fn fresh(&self, now: SystemTime) -> bool {
        let proved = *self.proved.lock().unwrap_or_else(PoisonError::into_inner);
        proved.and_then(|at| now.duration_since(at).ok()).is_some_and(|age| age < LASTS)
    }

    /// Whether the next sensitive change has to wait for a proof.
    pub fn due(&self, db: &Connection, actor: &str) -> Result<bool> {
        Ok(on(db, actor)? && !self.fresh(SystemTime::now()) && self.available())
    }
}

pub fn on(db: &Connection, actor: &str) -> Result<bool> {
    Ok(!exists(db, "SELECT 1 FROM proof_off WHERE address=?", [actor])?)
}

/// Whether this person owns a workspace here, or has none yet.
pub fn may_switch(db: &Connection, actor: &str) -> Result<bool> {
    let owner = exists(db, "SELECT 1 FROM members WHERE address=? AND role='owner'", [actor])?;
    Ok(owner || !exists(db, "SELECT 1 FROM members WHERE address=?", [actor])?)
}

pub fn set(db: &Connection, actor: &str, wanted: bool) -> Result<()> {
    allow(may_switch(db, actor)?)?;
    if wanted == on(db, actor)? {
        return Ok(());
    }
    actions::append(db, actor, &actions::Act {
        kind: "setting",
        destination: "Proof of identity",
        decision: if wanted { "on" } else { "off" },
        outcome: "changed",
        ..actions::Act::default()
    })?;
    let sql = if wanted { "DELETE FROM proof_off WHERE address=?" } else { "INSERT INTO proof_off VALUES(?)" };
    db.execute(sql, params![actor])?;
    Ok(())
}

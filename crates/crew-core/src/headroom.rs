//! Is there room on the disk? One question for every change and one for every way bytes come in.
//!
//! All but full, nothing that writes is let through but what frees room or puts things right. Before
//! new bytes come in, twice of them and a reserve have to stay free: on a server what the next backup
//! needs and 500 MB, on a person's own computer 1 GB.

use std::path::Path;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::{Result, require};
use crate::store::{Config, Host};

/// With less than this free, nothing is added or changed.
pub const FLOOR: u64 = 200_000_000;
/// The reserve on a person's own computer.
const DESK: u64 = 1_000_000_000;
/// The reserve of a server, on top of what its next backup needs.
const ABOVE_BACKUP: u64 = 500_000_000;

pub const FULL: &str = "The disk is almost full, so nothing can be added or changed. Delete files and empty the \
     trash, or get more room on the disk.";
const NO_ROOM: &str = "There is not enough free room on the disk for this. Delete some files, or get more room on \
     the disk.";
const OVER: &str = "This would take you over the room that the owner of this server gives each person. Delete some \
     of your files, or ask the owner for more.";

/// Asks a disk how much of it is free.
type Free = dyn Fn(&Path) -> Option<u64> + Send + Sync;

/// Says how many bytes are free where a folder is. Only a test has one of its own.
#[derive(Clone)]
pub struct Disk(pub Arc<Free>);

impl std::fmt::Debug for Disk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Disk")
    }
}

pub fn free(config: &Config, data: &Path) -> Option<u64> {
    match config.disk.get() {
        Some(disk) => (disk.0)(data),
        None => crate::storage::free_space(data),
    }
}

/// Measuring looks at every file of the server. A folder of notes brings one request for each file, so
/// a measure is used for this long, with what came in since on top of it.
const HOLDS: Duration = Duration::from_secs(60);

/// What has to stay free. `fresh` measures anew.
pub fn reserve(config: &Config, data: &Path, fresh: bool) -> u64 {
    if matches!(config.host, Host::Desk) {
        return DESK;
    }
    let mut measured = config.measured.lock().unwrap_or_else(PoisonError::into_inner);
    let known = measured.filter(|(at, _)| !fresh && at.elapsed() < HOLDS);
    let (_, need) = *measured.insert(known.unwrap_or_else(|| (Instant::now(), crate::keep::server::needed(data))));
    need.saturating_add(ABOVE_BACKUP)
}

/// `new` bytes come in, so the next backup needs twice of them more.
fn came_in(config: &Config, new: u64) {
    if let Some((_, need)) = config.measured.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        *need = need.saturating_add(new.saturating_mul(2));
    }
}

/// Whether a person's own computer has room for `new` bytes that no request brought.
pub fn desk(folder: &Path, new: u64) -> Result<()> {
    let kept = new.saturating_mul(2).saturating_add(DESK);
    require(crate::storage::free_space(folder).is_none_or(|free| free >= kept), 507, NO_ROOM)
}

/// Whether a request may change something without regard to room: it reads, frees room, signs
/// somebody in or out, sets something right or puts a backup back.
fn always(method: &str, path: &str) -> bool {
    if matches!(method, "GET" | "HEAD" | "OPTIONS" | "DELETE") {
        return true;
    }
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    let frees = |word: &str| {
        matches!(word, "delete" | "remove" | "clear" | "trash" | "disconnect" | "cancel" | "stop" | "pause"
            | "revoke" | "off" | "unpublish" | "undo")
    };
    match parts[..] {
        // Signing in and out, settings, restore and backups. A key's tools are asked one by one.
        ["api", "door" | "admin" | "trash" | "identity" | "account" | "model-setup", ..] | ["mcp"] => true,
        ["api", "limits" | "privacy" | "policy"] | ["api", "connect", "llm"] | ["api", "backups", ..] => true,
        ["api", "actions", "verify" | "confirm"] | ["api", "import" | "firewall", "preview"] => true,
        ["api", "w", _, "library-search" | "outside-look" | "confirmations"] => true,
        ["api", "w", _, "action", op] => {
            // Some pages ask what there is with a POST. That is only read.
            matches!(op, "settings" | "tasks.list" | "records.list" | "records.page" | "links.list" | "forget.find"
                | "browser.state" | "meeting.preview" | "meeting.people" | "meeting.shared")
                || op.rsplit('.').next().is_some_and(frees)
        }
        // A locked note or one of its files, opened to be read.
        ["api", "notes", _, "locked"] | ["api", "notes", _, "attachments", _] => true,
        _ => parts.last().is_some_and(|last| frees(last)),
    }
}

/// Refuses a change while the disk is all but full.
pub fn for_change(config: &Config, data: &Path, method: &str, path: &str) -> Result<()> {
    let full = !always(method, path) && free(config, data).is_some_and(|free| free < FLOOR);
    require(!full, 507, FULL)
}

/// The requests that bring new bytes in: a file, an attachment, an import, notes in step.
pub fn brings(method: &str, path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    matches!(method, "POST" | "PUT")
        && matches!(
            parts[..],
            ["api", "w", _, "upload"]
                | ["api", "w", _, "sent", "upload"]
                | ["api", "moves", "upload"]
                | ["api", "notes", _, "attachments"]
                | ["api", "import", "run" | "noura"]
                | ["api", "capture"]
                | ["api", "capture", "link" | "page"]
                | ["api", "step", "file"]
        )
}

/// Whether `new` bytes of `person` may come in.
pub fn for_new(db: &Connection, config: &Config, data: &Path, person: &str, new: u64) -> Result<()> {
    if let Some(free) = free(config, data) {
        require(free >= FLOOR, 507, FULL)?;
        let fits = |reserve: u64| free >= new.saturating_mul(2).saturating_add(reserve);
        // Nobody is refused on an old measure: they may just have deleted something.
        require(fits(reserve(config, data, false)) || fits(reserve(config, data, true)), 507, NO_ROOM)?;
    }
    let most = crate::company_limits::read(db, config)?.person_room;
    let most = u64::try_from(most).unwrap_or(0);
    if most > 0 {
        require(used(db, data, person)?.saturating_add(new) <= most, 507, OVER)?;
    }
    came_in(config, new);
    Ok(())
}

/// The bytes that one person takes on a server: what they keep in workspaces and their notes folder.
pub fn used(db: &Connection, data: &Path, person: &str) -> Result<u64> {
    let sql = "SELECT COALESCE(SUM(length(CAST(e.data AS BLOB)) \
                 + COALESCE((SELECT length(content) FROM binaries WHERE entry=e.id),0) \
                 + COALESCE((SELECT SUM(length(CAST(data AS BLOB))) FROM revisions WHERE entry=e.id),0) \
                 + COALESCE((SELECT SUM(length(CAST(lines AS BLOB))) FROM import_chunks WHERE entry=e.id),0)),0) \
               FROM entries e WHERE e.owner=?";
    let kept: i64 = db.query_row(sql, params![person], |r| r.get(0))?;
    let account = "SELECT instance FROM accounts WHERE address=?";
    let account: Option<String> = db.query_row(account, [person], |r| r.get(0)).optional()?;
    let folder = account.filter(|account| !account.is_empty()).map(|account| data.join("people").join(account));
    let notes = folder.map_or(0, |folder| crate::keep::server::size_of(&folder));
    Ok(u64::try_from(kept).unwrap_or(0).saturating_add(notes))
}

/// The folder of the database.
pub fn folder_of(db: &Connection) -> &Path {
    db.path().and_then(|path| Path::new(path).parent()).unwrap_or(Path::new("."))
}

/// The same question where only the database and its settings are at hand.
pub fn ask(db: &Connection, config: &Config, person: &str, new: u64) -> Result<()> {
    for_new(db, config, folder_of(db), person, new)
}

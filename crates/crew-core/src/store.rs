//! Transactional SQLite store and the single read boundary for a workspace.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Params, Row, params};
use serde_json::{Map, Value};
use tokio::sync::broadcast;

use crate::entry::Entry;
use crate::error::{Error, Result, allow, require, stale};
use crate::module;

#[cfg(feature = "sim")]
pub mod sim_env {
    use std::cell::Cell;

    thread_local! {
        static ENABLED: Cell<bool> = const { Cell::new(false) };
        static CLOCK_MS: Cell<i64> = const { Cell::new(1_767_225_600_000) };
        static RNG: Cell<u64> = const { Cell::new(0x9E37_79B9_7F4A_7C15) };
    }

    pub fn enable(seed: u64, start_ms: i64) {
        ENABLED.set(true);
        CLOCK_MS.set(start_ms);
        RNG.set(seed.max(1));
    }

    pub fn disable() {
        ENABLED.set(false);
    }

    pub fn set_clock(ms: i64) {
        CLOCK_MS.set(ms);
    }

    pub fn advance(delta_ms: i64) -> i64 {
        let next = CLOCK_MS.get().saturating_add(delta_ms);
        CLOCK_MS.set(next);
        next
    }

    fn next_u64() -> u64 {
        let mut x = RNG.get().wrapping_add(0x9E37_79B9_7F4A_7C15);
        RNG.set(x);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }

    pub(crate) fn maybe_now() -> Option<i64> {
        ENABLED.get().then(|| CLOCK_MS.get())
    }

    pub(crate) fn maybe_uid() -> Option<String> {
        ENABLED.get().then(|| format!("{:016x}{:016x}", next_u64(), next_u64()))
    }
}

pub fn now() -> i64 {
    #[cfg(feature = "sim")]
    if let Some(ms) = sim_env::maybe_now() {
        return ms;
    }
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn uid() -> String {
    #[cfg(feature = "sim")]
    if let Some(id) = sim_env::maybe_uid() {
        return id;
    }
    uuid::Uuid::new_v4().simple().to_string()
}

/// Pushed to open windows. Carries ids and text for the owner only.
#[derive(Clone, Debug)]
pub enum Event {
    Revision { workspace: String },
    /// Live text or reasoning of a running job. Never stored as is.
    Delta { workspace: String, owner: String, job: String, thinking: bool, text: String },
}

/// Host-owned runtime configuration. Never writable through workspace actions.
#[derive(Debug, Default)]
pub struct Config {
    /// Labels such as `Local tools` or `Ollama · qwen3`, refreshed when a provider changes.
    pub models: RwLock<Vec<String>>,
    /// Origins that may be read as public websites. Empty means any public https site.
    pub sites: Vec<String>,
    pub agent_origins: Vec<String>,
    pub tool_urls: Vec<String>,
    /// Dedicated local directories enabled for private Brain sync (CLI flags + machine-local settings).
    pub folders: RwLock<BTreeMap<String, PathBuf>>,
    /// Subset of `folders` labels allowed for explicitly reviewed file saves.
    pub save_folders: RwLock<Vec<String>>,
    /// The identity this process was started for.
    pub user: String,
    /// The Markdown vault behind Notes, Meetings and Tasks.
    pub vault: Option<PathBuf>,
    /// The same vault, open, for the agents of the person at this computer.
    pub notebook: Option<workspace_core::WorkspaceVault>,
    /// The program that reads text from pictures. `None` looks for Tesseract.
    pub text_reader: Option<PathBuf>,
}

impl Config {
    pub fn models(&self) -> Vec<String> {
        self.models.read().expect("models").clone()
    }

    pub fn folders(&self) -> BTreeMap<String, PathBuf> {
        self.folders.read().expect("folders").clone()
    }

    pub fn folder(&self, name: &str) -> Option<PathBuf> {
        self.folders.read().expect("folders").get(name).cloned()
    }

    pub fn has_folders(&self) -> bool {
        !self.folders.read().expect("folders").is_empty()
    }

    pub fn folder_names(&self) -> Vec<String> {
        self.folders.read().expect("folders").keys().cloned().collect()
    }

    pub fn save_folders(&self) -> Vec<String> {
        self.save_folders.read().expect("save_folders").clone()
    }

    pub fn can_save_folder(&self, name: &str) -> bool {
        self.save_folders.read().expect("save_folders").iter().any(|item| item == name)
    }

    pub fn set_folders(&self, folders: BTreeMap<String, PathBuf>, mut save_folders: Vec<String>) {
        save_folders.retain(|name| folders.contains_key(name));
        save_folders.sort();
        save_folders.dedup();
        *self.folders.write().expect("folders") = folders;
        *self.save_folders.write().expect("save_folders") = save_folders;
    }

    pub fn add_folder(&self, label: impl Into<String>, path: PathBuf, allow_save: bool) {
        let label = label.into();
        self.folders.write().expect("folders").insert(label.clone(), path);
        if allow_save {
            let mut saves = self.save_folders.write().expect("save_folders");
            if !saves.contains(&label) {
                saves.push(label);
                saves.sort();
            }
        }
    }
}

/// Scripts numbered from 001 share `PRAGMA user_version`. Modules add named scripts of their own.
pub(crate) const BASE: &[&str] = &[
    include_str!("../migrations/001_base.sql"),
    include_str!("../migrations/002_imports.sql"),
    include_str!("../migrations/003_org.sql"),
    include_str!("../migrations/004_skills.sql"),
    include_str!("../migrations/005_history.sql"),
    include_str!("../migrations/006_web_due.sql"),
    include_str!("../migrations/007_scheduled_review.sql"),
    include_str!("../migrations/008_exports.sql"),
    include_str!("../migrations/009_schedule_gaps.sql"),
    include_str!("../migrations/010_note_checks.sql"),
    include_str!("../migrations/011_account_instances.sql"),
    include_str!("../migrations/012_attention_order.sql"),
    include_str!("../migrations/013_local_sessions.sql"),
    include_str!("../migrations/014_notch_cards.sql"),
];

pub struct Store {
    path: PathBuf,
    pub config: Arc<Config>,
    pub events: broadcast::Sender<Event>,
    /// Address and lifetime id of the account this process serves.
    identity: RwLock<Option<(String, String)>>,
    /// Row in `local_sessions` for this process.
    session: RwLock<Option<i64>>,
    pool: Mutex<Vec<Connection>>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>, config: Arc<Config>) -> Result<Arc<Self>> {
        let path = path.as_ref().to_path_buf();
        prepare_file(&path).map_err(|e| Error::new(500, format!("Can’t open the workspace file: {e}")))?;
        let store = Self {
            path,
            config,
            events: broadcast::channel(1024).0,
            identity: RwLock::default(),
            session: RwLock::default(),
            pool: Mutex::default(),
        };
        store.migrate()?;
        Ok(Arc::new(store))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn bind(&self, address: &str, instance: &str, session: i64) {
        *self.identity.write().expect("identity") = Some((address.into(), instance.into()));
        *self.session.write().expect("session") = Some(session);
    }

    fn connect(&self) -> Result<Connection> {
        if let Some(db) = self.pool.lock().expect("pool").pop() {
            return Ok(db);
        }
        let db = Connection::open(&self.path)?;
        db.busy_timeout(Duration::from_secs(8))?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON; \
             PRAGMA synchronous=NORMAL; \
             PRAGMA secure_delete=ON; \
             PRAGMA cache_size=-16000; \
             PRAGMA temp_store=MEMORY; \
             PRAGMA mmap_size=268435456;",
        )?;
        Ok(db)
    }

    fn return_conn(&self, db: Connection) {
        const MAX_POOL_CONNS: usize = 16;
        let mut pool = self.pool.lock().expect("pool");
        if pool.len() < MAX_POOL_CONNS {
            pool.push(db);
        }
    }

    /// Checkpoints and truncates the SQLite WAL cleanly during graceful shutdown.
    pub fn checkpoint_truncate(&self) -> Result<()> {
        let db = self.connect()?;
        let res = db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").map_err(Into::into);
        self.return_conn(db);
        res
    }

    fn migrate(&self) -> Result<()> {
        let db = self.connect()?;
        db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
        // An exclusive transaction serializes upgrades between local processes.
        db.execute_batch("BEGIN EXCLUSIVE")?;
        let run = || -> Result<()> {
            let version: usize = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
            require(version <= BASE.len(), 500, "This workspace was opened by a newer version of Mercury.")?;
            for script in &BASE[version..] {
                db.execute_batch(script)?;
            }
            db.execute_batch(&format!("PRAGMA user_version={}", BASE.len()))?;
            db.execute_batch("CREATE TABLE IF NOT EXISTS module_migrations(name TEXT PRIMARY KEY, applied INTEGER NOT NULL)")?;
            for (name, script) in module::all().flat_map(|m| m.migrations) {
                let known = db.query_row("SELECT 1 FROM module_migrations WHERE name=?", [name], |_| Ok(())).optional()?;
                if known.is_none() {
                    db.execute_batch(script)?;
                    db.execute("INSERT INTO module_migrations VALUES(?,?)", params![name, now()])?;
                }
            }
            Ok(())
        };
        match run() {
            Ok(()) => db.execute_batch("COMMIT")?,
            Err(error) => {
                db.execute_batch("ROLLBACK")?;
                return Err(error);
            }
        }
        self.return_conn(db);
        Ok(())
    }

    fn check_session(&self, db: &Connection) -> Result<()> {
        let identity = self.identity.read().expect("identity").clone();
        let Some((address, instance)) = identity else { return Ok(()) };
        let alive = exists(db, "SELECT 1 FROM accounts WHERE address=? AND instance=?", params![address, instance])?;
        if !alive {
            let mut error = Error::new(410, "This local account was deleted. Its session has ended.");
            error.ended = Some("deleted");
            return Err(error);
        }
        if let Some(id) = *self.session.read().expect("session")
            && !exists(db, "SELECT 1 FROM local_sessions WHERE id=? AND account=? AND ended=0", params![id, address])?
        {
            let mut error = Error::new(410, "This local server has been signed out.");
            error.ended = Some("signed-out");
            return Err(error);
        }
        Ok(())
    }

    fn transaction<T>(&self, begin: &str, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = self.connect()?;
        db.execute_batch(begin)?;
        let result = self.check_session(&db).and_then(|()| f(&db)).and_then(|value| {
            db.execute_batch("COMMIT")?;
            Ok(value)
        });
        if result.is_err() && !db.is_autocommit() {
            db.execute_batch("ROLLBACK")?;
        }
        self.return_conn(db);
        result
    }

    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.transaction("BEGIN", f)
    }

    /// One immediate write transaction that does NOT emit an SSE revision broadcast
    /// (used for session heartbeats and usage metering to prevent idle broadcast storms).
    pub fn write_silent<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.transaction("BEGIN IMMEDIATE", f)
    }

    /// One immediate write transaction. Any error rolls back everything.
    pub fn write<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.write_for("", f)
    }

    fn write_for<T>(&self, workspace: &str, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let (value, touched) = self.transaction("BEGIN IMMEDIATE", |db| {
            let before = db.total_changes();
            let value = f(db)?;
            for hook in module::all().filter_map(|m| m.before_commit) {
                hook(db)?;
            }
            Ok((value, db.total_changes() != before))
        })?;
        if touched {
            let _ = self.events.send(Event::Revision { workspace: workspace.into() });
        }
        Ok(value)
    }

    pub fn view<T>(&self, workspace: &str, actor: &str, f: impl FnOnce(&Ctx) -> Result<T>) -> Result<T> {
        self.read(|db| f(&Ctx::new(db, workspace, actor, &self.config)?))
    }

    pub fn edit<T>(&self, workspace: &str, actor: &str, f: impl FnOnce(&Ctx) -> Result<T>) -> Result<T> {
        self.write_for(workspace, |db| f(&Ctx::new(db, workspace, actor, &self.config)?))
    }
}

fn prepare_file(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let mut folder = fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(parent)?;
    }
    fs::OpenOptions::new().create(true).append(true).open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn exists(db: &Connection, sql: &str, params: impl Params) -> Result<bool> {
    Ok(db.prepare_cached(sql)?.exists(params)?)
}

const COLUMNS: &str = "id,workspace,kind,owner,scope,data,created,updated,version";

fn unpack(row: &Row) -> rusqlite::Result<(Entry, String)> {
    let raw: String = row.get("data")?;
    Ok((
        Entry {
            id: row.get("id")?,
            workspace: row.get("workspace")?,
            kind: row.get("kind")?,
            owner: row.get("owner")?,
            scope: row.get("scope")?,
            created: row.get("created")?,
            updated: row.get("updated")?,
            version: row.get("version")?,
            data: Map::new(),
        },
        raw,
    ))
}

fn decode((mut entry, raw): (Entry, String)) -> Result<Entry> {
    entry.data = serde_json::from_str(&raw)?;
    Ok(entry)
}

/// One authenticated member, one transaction. Share reads never imply write rights.
pub struct Ctx<'a> {
    pub db: &'a Connection,
    pub config: &'a Arc<Config>,
    pub wid: String,
    pub actor: String,
    pub role: String,
    pub admin: bool,
    pub name: String,
    pub revision: i64,
    pub options: Map<String, Value>,
    pub prefs: Map<String, Value>,
    room_vis: RefCell<HashMap<String, bool>>,
}

impl<'a> Ctx<'a> {
    pub fn new(db: &'a Connection, workspace: &str, actor: &str, config: &'a Arc<Config>) -> Result<Self> {
        let row = db
            .prepare_cached(
                "SELECT w.name,w.revision,w.options,m.role,m.prefs FROM workspaces w \
                 JOIN members m ON m.workspace=w.id WHERE w.id=? AND m.address=?",
            )?
            .query_row(params![workspace, actor], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
            })
            .optional()?;
        let Some((name, revision, options, role, prefs)) = row else {
            return Err(Error::new(404, "This workspace isn’t available."));
        };
        Ok(Self {
            db,
            config,
            wid: workspace.into(),
            actor: actor.into(),
            admin: role == "owner" || role == "admin",
            role,
            name,
            revision,
            options: serde_json::from_str(&options)?,
            prefs: serde_json::from_str(&prefs)?,
            room_vis: RefCell::new(HashMap::new()),
        })
    }

    /// The same transaction seen by another member. Used by the worker and by owner-side cleanup.
    pub fn as_member(&self, actor: &str) -> Result<Ctx<'a>> {
        Ctx::new(self.db, &self.wid, actor, self.config)
    }

    /// `(role, manager)` of a member.
    pub fn member(&self, address: &str) -> Result<Option<(String, Option<String>)>> {
        Ok(self
            .db
            .prepare_cached("SELECT role,manager FROM members WHERE workspace=? AND address=?")?
            .query_row(params![self.wid, address], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    pub fn touch(&self) -> Result<()> {
        self.room_vis.borrow_mut().clear();
        self.db.prepare_cached("UPDATE workspaces SET revision=revision+1 WHERE id=?")?.execute([&self.wid])?;
        Ok(())
    }

    /// Unchecked read. Callers must apply [`Ctx::visible`] before showing anything.
    pub fn load(&self, id: &str) -> Result<Option<Entry>> {
        self.db
            .prepare_cached(&format!("SELECT {COLUMNS} FROM entries WHERE workspace=? AND id=?"))?
            .query_row(params![self.wid, id], unpack)
            .optional()?
            .map(decode)
            .transpose()
    }

    pub fn visible(&self, entry: &Entry) -> Result<bool> {
        if entry.workspace != self.wid {
            return Ok(false);
        }
        if entry.kind == "room" {
            let can = entry.owner == self.actor || entry.contains("members", &self.actor);
            self.room_vis.borrow_mut().insert(entry.id.clone(), can);
            return Ok(can);
        }
        if entry.scope == "room" {
            let room_id = entry.text("room");
            if let Some(&cached) = self.room_vis.borrow().get(room_id) {
                return Ok(cached);
            }
            let can = match self.load(room_id)? {
                Some(room) if room.kind == "room" => self.visible(&room)?,
                _ => false,
            };
            self.room_vis.borrow_mut().insert(room_id.to_string(), can);
            return Ok(can);
        }
        Ok(entry.scope == "workspace" || entry.owner == self.actor)
    }

    /// A visible entry of any kind, or 404.
    pub fn find(&self, id: &str) -> Result<Entry> {
        match self.load(id)? {
            Some(entry) if self.visible(&entry)? => Ok(entry),
            _ => Err(Error::new(404, "This item isn’t available.")),
        }
    }

    /// A visible entry of one kind, or 404.
    pub fn get(&self, id: &str, kind: &str) -> Result<Entry> {
        let entry = self.find(id)?;
        require(entry.kind == kind, 404, "This item isn’t available.")?;
        Ok(entry)
    }

    pub fn own(&self, id: &str, kind: &str) -> Result<Entry> {
        let entry = self.get(id, kind)?;
        allow(entry.owner == self.actor)?;
        Ok(entry)
    }

    /// Like [`Ctx::get`], refusing with 409 unless the caller saw the current version.
    pub fn at(&self, id: &str, kind: &str, version: i64) -> Result<Entry> {
        let entry = self.get(id, kind)?;
        if entry.version == version { Ok(entry) } else { stale() }
    }

    pub fn own_at(&self, id: &str, kind: &str, version: i64) -> Result<Entry> {
        let entry = self.own(id, kind)?;
        if entry.version == version { Ok(entry) } else { stale() }
    }

    pub fn all(&self, kind: &str) -> Result<Vec<Entry>> {
        self.select("workspace=? AND kind=? ORDER BY rowid", params![self.wid, kind])
    }

    pub fn everything(&self) -> Result<Vec<Entry>> {
        self.select("workspace=? ORDER BY rowid", params![self.wid])
    }

    /// Visible entries matching a trusted SQL condition over the `entries` table.
    pub fn select(&self, condition: &str, params: impl Params) -> Result<Vec<Entry>> {
        let mut statement = self.db.prepare_cached(&format!("SELECT {COLUMNS} FROM entries WHERE {condition}"))?;
        let rows = statement.query_map(params, unpack)?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let entry = decode(row)?;
            if self.visible(&entry)? {
                out.push(entry);
            }
        }
        Ok(out)
    }

    pub fn create(&self, kind: &str, data: Value, scope: &str) -> Result<Entry> {
        let Value::Object(data) = data else { unreachable!("entry data is an object") };
        if scope == "room" {
            self.get(data.get("room").and_then(Value::as_str).unwrap_or(""), "room")?;
        }
        let (id, at) = (uid(), now());
        self.db.prepare_cached("INSERT INTO entries VALUES (?,?,?,?,?,?,?,?,1)")?.execute(params![
            id, self.wid, kind, self.actor, scope, serde_json::to_string(&data)?, at, at
        ])?;
        self.touch()?;
        self.find(&id)
    }

    /// Caller checks operation-specific permission first. 409 when `entry` is out of date.
    pub fn save(&self, entry: &mut Entry) -> Result<()> {
        self.at(&entry.id, &entry.kind, entry.version)?;
        let at = now();
        self.db
            .prepare_cached("UPDATE entries SET data=?,scope=?,updated=?,version=version+1 WHERE workspace=? AND id=?")?
            .execute(params![serde_json::to_string(&entry.data)?, entry.scope, at, self.wid, entry.id])?;
        self.touch()?;
        entry.updated = at;
        entry.version += 1;
        Ok(())
    }

    /// [`Ctx::save`] that keeps the previous contents in `revisions`.
    pub fn save_with_history(&self, entry: &mut Entry) -> Result<()> {
        let before = self.at(&entry.id, &entry.kind, entry.version)?;
        self.db.prepare_cached("INSERT INTO revisions VALUES(?,?,?,?,?)")?.execute(params![
            entry.id, entry.version, now(), self.actor, serde_json::to_string(&before.data)?
        ])?;
        self.save(entry)
    }

    pub fn delete(&self, entry: &Entry) -> Result<()> {
        self.at(&entry.id, &entry.kind, entry.version)?;
        self.db.prepare_cached("DELETE FROM entries WHERE workspace=? AND id=?")?.execute(params![self.wid, entry.id])?;
        self.touch()
    }
}

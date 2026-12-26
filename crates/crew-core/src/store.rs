//! Transactional SQLite store and the single read boundary for a workspace.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, ErrorCode, OptionalExtension, Params, Row, params};
use serde_json::{Map, Value, json};
use tokio::sync::broadcast;

use crate::backup;
use crate::entry::Entry;
use crate::error::{Error, Result, allow, require, stale, valid};
use crate::module;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn uid() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Pushed to open windows. Carries ids and text for the owner only.
#[derive(Clone, Debug)]
pub enum Event {
    /// `only` names a person when nobody else can see what changed.
    Revision { workspace: String, only: Option<String> },
    /// Hover, which works outside every workspace, has something new for its owner.
    Hover { owner: String },
    /// Where the spoken conversation of its owner stands, as the windows show it. Never stored.
    Talk { owner: String, state: String },
    /// Live text or reasoning of a running job. Never stored as is. `shared` when the job is in a
    /// room, where other people may read it too.
    Delta { workspace: String, owner: String, job: String, shared: bool, thinking: bool, text: String },
}

/// Set once at start by the trusted host process. Never writable through an action.
#[derive(Debug, Default)]
pub struct Config {
    /// Labels such as `Local tools` or `Ollama · qwen3`, refreshed when a provider changes.
    pub models: RwLock<Vec<String>>,
    /// Labels in `models` that name a service and model already there under another name.
    pub twins: RwLock<BTreeSet<String>>,
    /// Where each found model runs and who pays, by its label.
    pub offers: RwLock<BTreeMap<String, crate::model_status::Offer>>,
    /// Providers that stopped listing their models for a reason a stopped run can explain: signed
    /// out, a refused key or a limit.
    pub stopped: RwLock<BTreeSet<String>>,
    /// Until when a run whose model is not known waits for it. A start sets this while it looks for the
    /// models, and the end of that look sets it back.
    pub looking_until: AtomicI64,
    /// Origins that may be read as public websites. Empty means any public https site.
    pub sites: Vec<String>,
    pub agent_origins: Vec<String>,
    pub tool_urls: Vec<String>,
    /// Local tool addresses the person has chosen since Mercury started. They count at once.
    pub added_tool_urls: RwLock<Vec<String>>,
    pub folders: BTreeMap<String, PathBuf>,
    pub save_folders: Vec<String>,
    /// The identity this process was started for.
    pub user: String,
    /// Where Mercury runs. Ask [`Config::at_desk`], [`Config::notes_of`] or [`Config::settings_root`].
    pub host: Host,
    /// The Markdown vault behind Notes, Meetings and Tasks.
    pub vault: Option<PathBuf>,
    /// The open vault, for the agents of the person at this computer. Switching vaults swaps what is
    /// inside, so this is the same handle the vault's own routes use.
    pub notebook: Option<Notebook>,
    /// The program that reads text from pictures. `None` looks for Tesseract.
    pub text_reader: Option<PathBuf>,
    /// The person's connected apps. Set once by the host process.
    pub apps: std::sync::OnceLock<Arc<crate::apps::Hub>>,
    /// Whether agents may run commands. Off in everything that ships: nothing but a test sets it, and
    /// no setting, request, import, policy or environment variable reaches it. See
    /// docs/rebuild/CONTRACTS.md for what has to be true before it is switched on.
    pub commands: bool,
    /// The on-device search model, once it is installed. `None` searches knowledge by words only.
    pub meaning: Option<fn() -> Option<Arc<workspace_core::embed::Model>>>,
    /// Bytes this Mac keeps free: copying a connected folder pauses before it would take them.
    pub keep_free: u64,
    /// The free room of the disk as a test says it is. Unset, the disk is asked.
    pub disk: std::sync::OnceLock<crate::headroom::Disk>,
    /// What the next backup of a server needs, and when that was measured.
    pub measured: std::sync::Mutex<Option<(std::time::Instant, u64)>>,
    /// The agents' own browser windows. Set once by a host that has them.
    pub browser: std::sync::OnceLock<crate::browser_tools::Browser>,
    /// The other apps of this Mac. Set once by a host that can reach them.
    pub mac: std::sync::OnceLock<crate::mac_tools::Hands>,
    /// The words each running reply has so far, and when they were last written down.
    pub partial: Mutex<HashMap<String, (String, i64)>>,
    /// Tokens set aside for requests to the company's models that have not reported yet.
    pub under_way: crate::company_limits::UnderWay,
}

pub type Notebook = Arc<RwLock<workspace_core::WorkspaceVault>>;

/// Where Mercury runs, which decides who may touch that machine and whose notes are whose.
#[derive(Debug, Default)]
pub enum Host {
    /// A person's own computer. That person, [`Config::user`], may touch it, and the notes in
    /// [`Config::notebook`] are theirs.
    #[default]
    Desk,
    /// A server for one company. Nobody may touch the machine.
    Shared { homes: Arc<dyn Homes> },
}

/// The folders of a server.
pub trait Homes: std::fmt::Debug + Send + Sync {
    /// Where the company's model providers and privacy setting live.
    fn company(&self) -> PathBuf;
    /// The notes of this person and of nobody else. `None` when they have none.
    fn notes(&self, person: &str) -> Option<workspace_core::WorkspaceVault>;
    /// `person` is no longer in `workspace`. Whatever else they set up that reaches into it, such as
    /// the keys of their AI tools, loses it for good.
    fn left(&self, _person: &str, _workspace: &str) -> crate::Result<()> {
        Ok(())
    }
}

/// Names a vault on this computer without telling anyone where it is.
pub fn vault_id(root: &std::path::Path) -> String {
    let dir = workspace_core::state::dir_for(root);
    dir.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Whether `name`, as written on a job, is this vault: its name now, or one it had while the state
/// of a folder went by its path.
pub(crate) fn is_vault(root: &std::path::Path, name: &str) -> bool {
    name == vault_id(root) || workspace_core::state::former_names(root).iter().any(|former| former == name)
}

impl Config {
    /// Every local tool address that agents may use now.
    pub fn tool_addresses(&self) -> Vec<String> {
        let added = self.added_tool_urls.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.tool_urls.iter().chain(added.iter()).cloned().collect()
    }

    /// The one person whose computer this is. `None` on a server.
    pub fn desk_person(&self) -> Option<&str> {
        match self.host {
            Host::Desk => Some(&self.user),
            Host::Shared { .. } => None,
        }
    }

    /// Whether `actor` may touch the machine Mercury runs on: its programs, folders, screen,
    /// local services and the agents' browser.
    pub fn at_desk(&self, actor: &str) -> bool {
        self.desk_person() == Some(actor)
    }

    /// The notes that are `person`'s own. Nobody is ever handed those of somebody else.
    pub fn notes_of(&self, person: &str) -> Option<workspace_core::WorkspaceVault> {
        match &self.host {
            Host::Desk => self.open_vault().filter(|_| person == self.user),
            Host::Shared { homes } => homes.notes(person),
        }
    }

    /// Where model providers and the privacy setting live: on a desk the open vault, or else the one
    /// named at the start.
    pub fn settings_root(&self) -> Option<PathBuf> {
        match &self.host {
            Host::Desk => self.open_vault().map(|vault| vault.root().to_path_buf()).or_else(|| self.vault.clone()),
            Host::Shared { homes } => Some(homes.company()),
        }
    }

    /// The vault whose settings apply.
    pub fn root(&self) -> Option<PathBuf> {
        self.settings_root()
    }

    /// The vault that is open now.
    pub fn open_vault(&self) -> Option<workspace_core::WorkspaceVault> {
        Some(self.notebook.as_ref()?.read().expect("vault lock").clone())
    }

    /// The vault a run for `owner` stays with: on a desk the open one, whoever asked.
    pub(crate) fn run_vault(&self, owner: &str) -> Option<workspace_core::WorkspaceVault> {
        match &self.host {
            Host::Desk => self.open_vault(),
            Host::Shared { homes } => homes.notes(owner),
        }
    }

    /// The vault of `job`, unless the run has already worked in another one.
    pub(crate) fn vault_of(&self, job: &crate::Entry) -> Option<workspace_core::WorkspaceVault> {
        self.run_vault(&job.owner).filter(|vault| !job.has("vault") || is_vault(vault.root(), job.text("vault")))
    }

    /// Whether a vault is open that is not the one `job` was sent in.
    pub(crate) fn moved(&self, job: &crate::Entry) -> bool {
        self.run_vault(&job.owner).is_some() && self.vault_of(job).is_none()
    }

    /// Whether nothing of a request to this model leaves this Mac. A model that was not looked up
    /// counts as local only when Ollama does not name it a cloud model.
    pub(crate) fn on_this_mac(&self, label: &str) -> bool {
        let known = self.offers.read().expect("offers").get(label).map(|offer| offer.on_device);
        known.unwrap_or_else(|| !(label.ends_with(":cloud") || label.ends_with("-cloud")))
    }

    /// Whether a run may be sent to this model. One whose provider stopped listing is let through,
    /// so that the call itself says why, or works again.
    pub(crate) fn may_run(&self, label: &str) -> bool {
        let stopped = |(provider, _): (&str, &str)| self.stopped.read().expect("stopped").contains(provider);
        self.models().iter().any(|known| known == label) || label.split_once(" · ").is_some_and(stopped)
    }

    /// Whether nobody can say yet if this model may be used, because a start still looks for the models.
    pub(crate) fn not_looked_for(&self, label: &str) -> bool {
        now() < self.looking_until.load(Ordering::Relaxed) && !self.may_run(label)
    }

    pub fn models(&self) -> Vec<String> {
        self.models.read().expect("models").clone()
    }

    /// What a person chooses from: each service and model once. A twin chosen before still runs.
    pub fn listed_models(&self) -> Vec<String> {
        let twins = self.twins.read().expect("twins");
        self.models().into_iter().filter(|label| !twins.contains(label)).collect()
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
    /// What happened to a restore that was asked for before this start.
    pub restored: Option<Result<()>>,
    /// Set when this start changed the database for a newer version.
    pub updated: Option<Updated>,
    pool: Mutex<Vec<Connection>>,
}

/// How long a call waits for another one to finish with the database.
const WAIT: Duration = Duration::from_secs(8);

/// Lets reads go on during a write. SQLite does not wait for others when it makes this change, so this does.
fn write_ahead(db: &Connection) -> rusqlite::Result<()> {
    let until = Instant::now() + WAIT;
    loop {
        match db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(())) {
            Err(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

impl Store {
    pub fn open(path: impl AsRef<Path>, config: Arc<Config>) -> Result<Arc<Self>> {
        let path = path.as_ref().to_path_buf();
        let known = backup::workspace();
        crate::capture::register();
        // Before anything is written: a damaged or a newer file is left exactly as it is.
        if let Some(why) = backup::trouble(&path, &known)? {
            return Err(Error::new(500, why));
        }
        // Before a restore, which could bring the deleted account back.
        if let Err(error) = backup::finish_forgetting(&path) {
            tracing::error!("{error}");
        }
        let restored = backup::restore_planned(&path, &known);
        if let Some(Err(error)) = &restored {
            tracing::error!("restore: {error}");
        }
        prepare_file(&path).map_err(|e| Error::new(500, format!("Can’t open the workspace file: {e}")))?;
        let updated = update(&path)?;
        let store = Self {
            restored,
            updated,
            path,
            config,
            events: broadcast::channel(1024).0,
            identity: RwLock::default(),
            session: RwLock::default(),
            pool: Mutex::default(),
        };
        store.migrate()?;
        // Also after a recovery, or a restore that was cut off right after the file was replaced.
        let restored = backup::runs_to_stop(&store.path);
        if let Err(error) = store.apart(|db| crate::actions::opened(db, restored)) {
            tracing::error!("record of actions: {error}");
        }
        if restored {
            crate::jobs::stop_restored(&store)?;
            backup::runs_stopped(&store.path)?;
        }
        Ok(Arc::new(store))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Closes the idle connections, as quitting does.
    pub fn release(&self) {
        self.pool.lock().expect("pool").clear();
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
        db.busy_timeout(WAIT)?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL; PRAGMA journal_size_limit=16777216;")?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        let db = self.connect()?;
        write_ahead(&db)?;
        // An exclusive transaction serializes upgrades between local processes.
        db.execute_batch("BEGIN EXCLUSIVE")?;
        let run = || -> Result<()> {
            let version: usize = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
            require(version <= BASE.len(), 500, "This workspace was opened by a newer version of Mercury.")?;
            // Only when another Mercury has the file open, so that no copy could take its place.
            if outdated(&db, version)? {
                // This transaction keeps others from writing while the copy is read.
                backup::copy(&self.path, backup::Kind::Upgrade).map_err(|why| not_kept(&why))?;
            }
            scripts(&db, version)
        };
        match run() {
            Ok(()) => db.execute_batch("COMMIT")?,
            Err(error) => {
                db.execute_batch("ROLLBACK")?;
                return Err(error);
            }
        }
        self.pool.lock().expect("pool").push(db);
        Ok(())
    }

    /// Puts the file back as it was before this start updated it, so that the older version of
    /// Mercury still opens it. For a start that fails before anybody was let in.
    pub fn take_back_update(&self) -> Result<()> {
        let Some(updated) = &self.updated else { return Ok(()) };
        self.release();
        updated.undo()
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

    /// A large write that failed leaves what it wrote beside the database. That room is given back.
    fn give_back(&self, db: &Connection) {
        if fs::metadata(suffixed(&self.path, "-wal")).is_ok_and(|wal| wal.len() > 16_777_216) {
            // Refused while somebody reads; the next checkpoint does it then.
            let _ = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
    }

    fn transaction<T>(&self, begin: &str, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = self.connect()?;
        db.execute_batch(begin)?;
        let result = self.check_session(&db).and_then(|()| f(&db)).and_then(|value| {
            db.execute_batch("COMMIT")?;
            Ok(value)
        });
        if result.is_err() {
            if !db.is_autocommit() {
                db.execute_batch("ROLLBACK")?;
            }
            self.give_back(&db);
        }
        crate::actions::ended(&db, result.is_ok());
        self.pool.lock().expect("pool").push(db);
        result
    }

    /// A connection with no transaction open, for what must not happen while the database is locked.
    pub(crate) fn apart<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = self.connect()?;
        let result = f(&db);
        self.pool.lock().expect("pool").push(db);
        result
    }

    /// Truncates the WAL checkpoint on graceful shutdown or backup completion.
    pub fn checkpoint_truncate(&self) -> Result<()> {
        self.apart(|db| {
            db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        })
    }

    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.transaction("BEGIN", f)
    }

    /// One immediate write transaction. Any error rolls back everything.
    pub fn write<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let (value, told) = self.transaction("BEGIN IMMEDIATE", |db| {
            // A server has many people, so it says which workspaces changed. A desk tells its one person.
            let stood = matches!(self.config.host, Host::Shared { .. }).then(|| Stand::of(db)).transpose()?;
            let before = db.total_changes();
            let value = f(db)?;
            for hook in module::all().filter_map(|m| m.before_commit) {
                hook(db)?;
            }
            let told = match stood {
                _ if db.total_changes() == before => Vec::new(),
                Some(stood) => stood.changed(db)?,
                None => vec![(String::new(), None)],
            };
            Ok((value, told))
        })?;
        for (workspace, only) in told {
            let _ = self.events.send(Event::Revision { workspace, only });
        }
        crate::brain_files::after_write(self);
        Ok(value)
    }

    /// One immediate write transaction that does not broadcast workspace revision events (used by WORM audit ledger).
    pub fn write_silent<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.transaction("BEGIN IMMEDIATE", f)
    }

    /// Writes down the words a reply has so far, for a run that a crash cuts off. No window is told:
    /// they already have them.
    pub(crate) fn keep_partial(&self, job: &str, text: &str) {
        let kept = self.transaction("BEGIN IMMEDIATE", |db| {
            // Only ever longer, so a write that arrives late changes nothing.
            let sql = "UPDATE entries SET data=json_set(data,'$.partial',?1) WHERE id=?2 \
                AND json_extract(data,'$.status')='running' \
                AND length(coalesce(json_extract(data,'$.partial'),''))<length(?1)";
            Ok(db.execute(sql, params![text, job])?)
        });
        if let Err(error) = kept {
            tracing::warn!("The reply so far could not be saved: {error}");
        }
    }

    pub fn view<T>(&self, workspace: &str, actor: &str, f: impl FnOnce(&Ctx) -> Result<T>) -> Result<T> {
        self.read(|db| f(&Ctx::new(db, workspace, actor, &self.config)?))
    }

    pub fn edit<T>(&self, workspace: &str, actor: &str, f: impl FnOnce(&Ctx) -> Result<T>) -> Result<T> {
        self.write(|db| {
            let mut ctx = Ctx::new(db, workspace, actor, &self.config)?;
            // What a person or their tools change. The worker's own steps go by `write`.
            ctx.frozen = crate::keep::moving::moved(db, &ctx.wid)?;
            f(&ctx)
        })
    }
}

/// The revisions that windows compare, as they stood before a write.
struct Stand {
    workspaces: HashMap<String, i64>,
    accounts: HashMap<String, i64>,
    /// By workspace and address.
    quiet: HashMap<(String, String), i64>,
}

impl Stand {
    fn of(db: &Connection) -> Result<Self> {
        let read = |sql: &str| -> Result<HashMap<String, i64>> {
            let mut statement = db.prepare_cached(sql)?;
            let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        Ok(Self {
            workspaces: read("SELECT id,revision FROM workspaces")?,
            accounts: read("SELECT address,revision FROM accounts")?,
            quiet: db
                .prepare_cached("SELECT workspace,address,quiet FROM members")?
                .query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?,
        })
    }

    /// The workspaces whose windows have something new to read, and for whom if not for all. An empty
    /// name means everybody, when a workspace is gone. A write that moved no revision has nothing for
    /// any window.
    fn changed(self, db: &Connection) -> Result<Vec<(String, Option<String>)>> {
        let now = Self::of(db)?;
        if self.workspaces.keys().any(|id| !now.workspaces.contains_key(id)) {
            return Ok(vec![(String::new(), None)]);
        }
        let moved = |(id, revision): &(&String, &i64)| self.workspaces.get(*id) != Some(*revision);
        let mut told: BTreeSet<String> = now.workspaces.iter().filter(moved).map(|(id, _)| id.clone()).collect();
        // A new name or preference shows in every workspace of that person.
        for (address, revision) in &now.accounts {
            if self.accounts.get(address).is_some_and(|before| before != revision) {
                let mut mine = db.prepare_cached("SELECT workspace FROM members WHERE address=?")?;
                for workspace in mine.query_map([address], |r| r.get(0))? {
                    told.insert(workspace?);
                }
            }
        }
        let quiet = now.quiet.into_iter().filter(|(member, count)| self.quiet.get(member).is_some_and(|before| before != count));
        let quiet = quiet.map(|((workspace, person), _)| (workspace, Some(person))).filter(|(workspace, _)| !told.contains(workspace));
        let quiet: Vec<_> = quiet.collect();
        Ok(told.into_iter().map(|workspace| (workspace, None)).chain(quiet).collect())
    }
}

/// The file as it was before an update, and where the new one is.
#[derive(Debug)]
pub struct Updated {
    path: PathBuf,
    old: PathBuf,
}

impl Updated {
    fn undo(&self) -> Result<()> {
        let failed = |why: std::io::Error| Error::new(500, format!("The workspace could not be put back: {why}"));
        for suffix in ["-wal", "-shm"] {
            let _ = fs::remove_file(suffixed(&self.path, suffix));
        }
        let next = suffixed(&self.path, UPDATING);
        let _ = fs::remove_file(&next);
        // A copy, never a second name of the kept file, which would change with every write from now on.
        fs::copy(&self.old, &next).map_err(failed)?;
        fs::rename(&next, &self.path).map_err(failed)
    }
}

const UPDATING: &str = ".updating";

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn not_kept(why: &Error) -> Error {
    let kept = "Mercury could not make a safety copy of your workspace before updating it, so the workspace \
        was not changed.";
    Error::new(500, format!("{kept} {why}"))
}

/// Most changes of a newer version are named scripts, which leave the version number as it is.
fn refuse_newer(db: &Connection) -> Result<()> {
    let listed = "SELECT 1 FROM sqlite_schema WHERE name='module_migrations'";
    if db.query_row(listed, [], |_| Ok(())).optional()?.is_none() {
        return Ok(());
    }
    let known: std::collections::HashSet<&str> =
        module::all().flat_map(|m| m.migrations).map(|(name, _)| *name).collect();
    let mut statement = db.prepare("SELECT name FROM module_migrations")?;
    for name in statement.query_map([], |r| r.get::<_, String>(0))? {
        require(known.contains(name?.as_str()), 500, "This workspace was opened by a newer version of Mercury.")?;
    }
    Ok(())
}

/// Every script the database does not have yet.
fn scripts(db: &Connection, version: usize) -> Result<()> {
    refuse_newer(db)?;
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
}

/// Whether opening the database at `path` would change it.
pub fn needs_update(path: &Path) -> Result<bool> {
    if fs::metadata(path).map_or(0, |found| found.len()) == 0 {
        return Ok(false);
    }
    let db = Connection::open(path)?;
    db.busy_timeout(WAIT)?;
    let version = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    Ok(version <= BASE.len() && outdated(&db, version)?)
}

/// Changes a copy of the database for this version, and takes it into use only when all of it
/// worked. The file as it was stays as the copy from before the update, without being copied again.
/// Nothing is done while another process has the file open: the change is then made in place, in one
/// transaction.
fn update(path: &Path) -> Result<Option<Updated>> {
    if !needs_update(path)? {
        return Ok(None);
    }
    let Some(old) = backup::alone(path)? else { return Ok(None) };
    let version = old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if !outdated(&old, version)? {
        return Ok(None);
    }
    // Everything in the one file, which is what is kept.
    old.query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))?;
    let next = suffixed(path, UPDATING);
    let failed = |why: &dyn std::fmt::Display| {
        Error::new(500, format!("The workspace could not be updated, so it was not changed: {why}"))
    };
    // What an update that was cut off left.
    match fs::remove_file(&next) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(failed(&error)),
        _ => {}
    }
    let done = (|| -> Result<Updated> {
        let text = next.to_str().ok_or_else(|| failed(&"the folder name is not plain text"))?;
        old.execute("VACUUM INTO ?", [text]).map_err(|why| not_kept(&why.into()))?;
        prepare_file(&next).map_err(|why| failed(&why))?;
        let new = Connection::open(&next)?;
        new.execute_batch("BEGIN IMMEDIATE")?;
        if let Err(why) = scripts(&new, version) {
            drop(new);
            // The copy from before the update is kept also when the update fails: the new file, rolled back.
            backup::set_aside(path, &next).map_err(|why| not_kept(&why))?;
            return Err(failed(&why));
        }
        new.execute_batch("COMMIT")?;
        let sound: String = new.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        require(sound == "ok", 500, "The updated copy of the workspace is damaged, so nothing was changed.")?;
        drop(new);
        let kept = backup::set_aside(path, path).map_err(|why| not_kept(&why))?;
        fs::rename(&next, path).map_err(|why| failed(&why))?;
        Ok(Updated { path: path.into(), old: kept })
    })();
    if done.is_err() {
        let _ = fs::remove_file(&next);
    }
    done.map(Some)
}

/// Whether an existing database is about to get a schema script.
fn outdated(db: &Connection, version: usize) -> Result<bool> {
    if !exists(db, "SELECT 1 FROM sqlite_schema", [])? {
        return Ok(false);
    }
    if version < BASE.len() || !exists(db, "SELECT 1 FROM sqlite_schema WHERE name='module_migrations'", [])? {
        return Ok(true);
    }
    for (name, _) in module::all().flat_map(|m| m.migrations) {
        if !exists(db, "SELECT 1 FROM module_migrations WHERE name=?", [name])? {
            return Ok(true);
        }
    }
    Ok(false)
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

/// Leaves out what [`Ctx::visible`] would refuse to the person `?2` anyway: private items of others
/// that name no team. In a company most items are such, and reading them took most of each look.
const PERHAPS: &str = "(scope<>'private' OR owner=?2 OR kind='room' OR instr(data,'sharedTeam')>0)";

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
    /// The notes closed to agents, by person, once asked for. `None` when all of them are.
    pub(crate) closed: std::cell::RefCell<std::collections::HashMap<String, std::rc::Rc<Option<std::collections::HashSet<String>>>>>,
    /// The locked notes of each vault, once asked for.
    pub(crate) locks: crate::agent_tools::Locks<'a>,
    /// The workspace moved away from this computer, so nothing in it changes.
    pub frozen: bool,
}

impl<'a> Ctx<'a> {
    pub fn new(db: &'a Connection, workspace: &str, actor: &str, config: &'a Arc<Config>) -> Result<Self> {
        let row = db
            .prepare_cached(
                "SELECT w.name,w.revision+m.quiet,w.options,m.role,m.prefs FROM workspaces w \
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
            closed: Default::default(),
            locks: crate::agent_tools::Locks::new(config),
            frozen: false,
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
        self.db.prepare_cached("UPDATE workspaces SET revision=revision+1 WHERE id=?")?.execute([&self.wid])?;
        Ok(())
    }

    /// Tells the windows that may show an item that it changed: the item as it was, as it is, or one
    /// of the two when it is new or gone. Others have nothing to load for a private item, except where
    /// something of it shows elsewhere: a room, the name of an agent, a run that begins, waits or ends
    /// (others queue behind it) or that a rule puts before a colleague.
    fn touch_for(&self, items: &[&Entry]) -> Result<()> {
        let elsewhere = |item: &&Entry| {
            let kind = item.kind.as_str();
            item.scope != "private" || matches!(kind, "room" | "agent") || item.has(crate::team::FIELD) || item.has("ruled")
        };
        let turns = items[0].kind == "job" && (items.len() == 1 || items[0].text("status") != items[1].text("status"));
        if turns || items.iter().any(elsewhere) {
            return self.touch();
        }
        let quietly = "UPDATE members SET quiet=quiet+1 WHERE workspace=? AND address=?";
        self.db.prepare_cached(quietly)?.execute([&self.wid, &items[0].owner])?;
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
            return Ok(entry.owner == self.actor || entry.contains("members", &self.actor));
        }
        if entry.scope == "room" {
            let room = self.load(entry.text("room"))?;
            return match room {
                Some(room) if room.kind == "room" => self.visible(&room),
                _ => Ok(false),
            };
        }
        Ok(entry.scope == "workspace" || entry.owner == self.actor || self.in_team(entry)?)
    }

    /// A private item that names a team is for the people of that team as well. Asked on every read,
    /// so that leaving the team, or deleting it, ends access at once. What somebody shared ends with
    /// them: removed or switched off, nobody else finds it until they are back.
    fn in_team(&self, entry: &Entry) -> Result<bool> {
        let team = entry.text(crate::team::FIELD);
        if entry.scope != "private" || team.is_empty() {
            return Ok(false);
        }
        let theirs = self.load(team)?.is_some_and(|team| team.kind == "group" && team.contains("people", &self.actor));
        Ok(theirs && crate::workspaces::at_work(self.db, &self.wid, &entry.owner)?)
    }

    /// The people of a team see what was shared with it and change none of it. A room has its own
    /// rules for what its members may do.
    fn keeps_team_item(&self, stored: &Entry) -> Result<()> {
        let theirs = stored.kind != "room" && stored.has(crate::team::FIELD) && stored.owner != self.actor;
        require(!theirs, 403, "Only the person who shared this with a team can change it.")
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
        self.select(&format!("workspace=?1 AND {PERHAPS} AND kind=?3 ORDER BY rowid"), params![self.wid, self.actor, kind])
    }

    pub fn everything(&self) -> Result<Vec<Entry>> {
        self.select(&format!("workspace=?1 AND {PERHAPS} ORDER BY rowid"), params![self.wid, self.actor])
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
        self.changeable()?;
        let Value::Object(mut data) = data else { unreachable!("entry data is an object") };
        // A copy of an item does not take its team along.
        data.shift_remove(crate::team::FIELD);
        if scope == "room" {
            self.get(data.get("room").and_then(Value::as_str).unwrap_or(""), "room")?;
        }
        let (id, at) = (uid(), now());
        self.db.prepare_cached("INSERT INTO entries VALUES (?,?,?,?,?,?,?,?,1)")?.execute(params![
            id, self.wid, kind, self.actor, scope, serde_json::to_string(&data)?, at, at
        ])?;
        let made = self.find(&id)?;
        self.touch_for(&[&made])?;
        Ok(made)
    }

    /// Caller checks operation-specific permission first. 409 when `entry` is out of date.
    pub fn save(&self, entry: &mut Entry) -> Result<()> {
        self.changeable()?;
        let stored = self.at(&entry.id, &entry.kind, entry.version)?;
        self.keeps_team_item(&stored)?;
        if entry.kind == "job" {
            crate::others::mark(self, entry)?;
        }
        // Shared with everybody, it needs no team, and made private again it names none.
        if entry.scope != "private" {
            entry.remove(crate::team::FIELD);
        }
        // Refused here, so that no edit and no earlier version gets around the rule for sharing.
        let people = entry.kind == "knowledge" && entry.has(crate::team::FIELD) && entry.text("area") == "People";
        valid(!people, "What you know about people stays yours. Stop sharing this with the team first.")?;
        let at = now();
        self.db
            .prepare_cached("UPDATE entries SET data=?,scope=?,updated=?,version=version+1 WHERE workspace=? AND id=?")?
            .execute(params![serde_json::to_string(&entry.data)?, entry.scope, at, self.wid, entry.id])?;
        self.touch_for(&[&stored, entry])?;
        entry.updated = at;
        entry.version += 1;
        Ok(())
    }

    /// Says that the person asking wrote what is about to be saved, for the list of earlier versions.
    pub fn wrote(&self, entry: &mut Entry) {
        entry.set("written", json!({"by": self.actor}));
    }

    /// [`Ctx::save`] that keeps the previous contents in `revisions`.
    pub fn save_with_history(&self, entry: &mut Entry) -> Result<()> {
        let before = self.at(&entry.id, &entry.kind, entry.version)?;
        // When these words were written, and by whom where that is known: an agent that edited the
        // page, or the person as [`Ctx::wrote`] says. What Mercury wrote on its own names nobody.
        if ["agent", "artifact", "knowledge", "skill", "source"].contains(&entry.kind.as_str()) {
            let changed = |key: &str| (entry.get(key) != before.get(key)).then(|| entry.get(key).clone());
            let agent = changed("lastEdit").map(|edit| edit["agent"].clone()).filter(Value::is_string);
            let by = agent.or_else(|| changed("written").map(|written| written["by"].clone()));
            entry.set("written", json!({"at": now(), "by": by}));
        }
        self.db.prepare_cached("INSERT INTO revisions VALUES(?,?,?,?,?)")?.execute(params![
            entry.id, entry.version, now(), self.actor, serde_json::to_string(&before.data)?
        ])?;
        self.save(entry)
    }

    fn changeable(&self) -> Result<()> {
        if self.frozen { Err(crate::keep::moving::frozen()) } else { Ok(()) }
    }

    pub fn delete(&self, entry: &Entry) -> Result<()> {
        self.changeable()?;
        let stored = self.at(&entry.id, &entry.kind, entry.version)?;
        self.keeps_team_item(&stored)?;
        self.db.prepare_cached("DELETE FROM entries WHERE workspace=? AND id=?")?.execute(params![self.wid, entry.id])?;
        self.touch_for(&[&stored])
    }
}

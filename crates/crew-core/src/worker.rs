//! Single local dispatcher per database. SQLite is the queue, never process memory.

use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use futures::future::BoxFuture;
use rusqlite::{Connection, params};
use serde_json::Value;
use tokio::runtime::Runtime;
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio_util::sync::CancellationToken;

use crate::brain::Known;
use crate::model_run::{self, Ask, Models, Reply, Run};
use crate::module::{Done, Memory};
use crate::store::exists;
use crate::{Ctx, Entry, Error, Next, Result, Store, backup, imports, inbox, jobs, module, now, pictures, queueing, uid};

/// What [`crate::Phase::done`] receives when Mercury stopped before the work reported back.
pub const INTERRUPTED: &str = "The work was interrupted by restart. Review and retry.";

const BROKEN: &str = "The local tool could not complete this request.";
/// Marks the claim of a model call, so a restart can tell it from other work.
const MODEL: &str = "model-";

#[derive(Clone)]
enum Outcome {
    Work(Result<Value>),
    Model(Result<Reply>),
}

impl Outcome {
    fn lost(claim: &str, model: &str, work: &str) -> Self {
        if claim.starts_with(MODEL) {
            Self::Model(Err(Error::new(409, model)))
        } else {
            Self::Work(Err(Error::new(409, work)))
        }
    }
}

enum Task {
    Work(BoxFuture<'static, Result<Value>>),
    Model(Box<Ask>, String),
}

struct Pending {
    claim: String,
    cancel: CancellationToken,
    receiver: oneshot::Receiver<Outcome>,
    outcome: Option<Outcome>,
}

impl Pending {
    fn ready(&mut self) -> bool {
        if self.outcome.is_none() {
            self.outcome = match self.receiver.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(TryRecvError::Empty) => None,
                // Cut off by [`Worker::stop`]. The next start reports it as interrupted.
                Err(TryRecvError::Closed) if self.cancel.is_cancelled() => None,
                Err(TryRecvError::Closed) => Some(Outcome::lost(&self.claim, BROKEN, BROKEN)),
            };
        }
        self.outcome.is_some()
    }
}

struct Row {
    id: String,
    owner: String,
    workspace: String,
    running: bool,
    /// In a room with other people.
    shared: bool,
    model: String,
}

#[derive(Default)]
struct State {
    pending: HashMap<String, Pending>,
    /// When the once-a-second module ticks run next.
    due: i64,
    /// When to see next whether a daily backup is owed. Zero before the first tick.
    backup_due: i64,
    errands: HashMap<&'static str, Running>,
    memory: HashMap<&'static str, Memory>,
    /// What the running import has already compared against.
    known: Known,
}

pub struct Worker {
    store: Arc<Store>,
    models: Arc<dyn Models>,
    runtime: Option<Runtime>,
    state: Mutex<State>,
    stopping: CancellationToken,
    thread: Mutex<Option<JoinHandle<()>>>,
    leading: AtomicBool,
}

/// Runs one module's work, undoing only its own writes when it fails.
fn isolated(db: &Connection, name: &str, work: impl FnOnce() -> Result<()>) -> Result<()> {
    db.execute_batch("SAVEPOINT module")?;
    if let Err(error) = guarded(work) {
        tracing::error!("{name} could not update: {error}");
        db.execute_batch("ROLLBACK TO module")?;
    }
    db.execute_batch("RELEASE module")?;
    Ok(())
}

/// A panic in one feature becomes an error there and never ends the dispatcher.
fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(Error::new(500, BROKEN)))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const ERRAND_LIMIT: Duration = Duration::from_secs(60);

/// An errand that is still out.
struct Running {
    receiver: oneshot::Receiver<Result<Value>>,
    done: Done,
}

impl Worker {
    pub fn new(store: Arc<Store>, models: Arc<dyn Models>) -> Arc<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mercury-work")
            .enable_all()
            .build()
            .expect("start worker threads");
        Arc::new(Self {
            store,
            models,
            runtime: Some(runtime),
            state: Mutex::default(),
            stopping: CancellationToken::new(),
            thread: Mutex::default(),
            leading: AtomicBool::new(false),
        })
    }

    /// Whether this process does the background work of its database. Exports follow it.
    pub fn leading(&self) -> bool {
        self.leading.load(Ordering::Relaxed)
    }

    /// Dispatch on a thread of its own. Another process with the same database waits its turn.
    pub fn start(self: &Arc<Self>) {
        let mut thread = lock(&self.thread);
        if thread.is_some() {
            return;
        }
        let mut path = self.store.path().as_os_str().to_owned();
        path.push(".worker");
        let worker = Arc::downgrade(self);
        let spawned = std::thread::Builder::new().name("mercury-dispatch".into());
        *thread = Some(spawned.spawn(move || run(&worker, path.into())).expect("start dispatcher"));
    }

    /// Ends dispatching and cancels calls that are still out. Their jobs fail for review at the next start.
    pub fn stop(&self) {
        self.stopping.cancel();
        if let Some(thread) = lock(&self.thread).take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
        self.leading.store(false, Ordering::Relaxed);
    }

    /// Apply finished work, move every running job one phase and start queued ones.
    /// Returns whether any job was active. `now` drives schedules and expiry.
    pub fn tick(&self, now: i64) -> Result<bool> {
        // A copy was put back and its runs are not stopped yet. The next opening does that.
        if backup::runs_to_stop(self.store.path()) {
            return Ok(false);
        }
        let mut state = lock(&self.state);
        self.back_up(&mut state, now);
        self.errands(&mut state, now)?;
        if now >= state.due {
            self.modules(&mut state, now)?;
            self.imports(&mut state.known);
            state.due = now + 1000;
        }
        let rows = self.store.read(|db| {
            let mut statement = db.prepare_cached(
                "SELECT id,owner,workspace,json_extract(data,'$.status')='running',scope='room', \
                 COALESCE(json_extract(data,'$.model'),'') FROM entries WHERE kind='job' \
                 AND json_extract(data,'$.status') IN ('running','queued') ORDER BY created,rowid",
            )?;
            let rows = statement.query_map([], |r| {
                Ok(Row {
                    id: r.get(0)?,
                    owner: r.get(1)?,
                    workspace: r.get(2)?,
                    running: r.get(3)?,
                    shared: r.get(4)?,
                    model: r.get(5)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        // A call may outlive a stopped job. Cancel it and forget its reply.
        let live: HashSet<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        state.pending.retain(|id, pending| {
            let keep = live.contains(id.as_str());
            if !keep {
                pending.cancel.cancel();
            }
            keep
        });
        let (running, queued): (Vec<_>, Vec<_>) =
            rows.iter().filter(|row| !self.store.config.not_looked_for(&row.model)).partition(|row| row.running);
        for row in running {
            match guarded(|| self.advance(&mut state.pending, row)) {
                Err(error) if error.ended.is_some() => return Err(error),
                Err(error) => tracing::error!("A run could not advance: {error}"),
                Ok(()) => {}
            }
        }
        let queued: HashSet<String> = queued.into_iter().map(|row| row.id.clone()).collect();
        if !queued.is_empty() {
            self.store.write(|db| queueing::start(db, &self.store.config, &queued))?;
        }
        Ok(!rows.is_empty())
    }

    /// A Mercury that stays open for days still makes its daily backup. [`backup::daily`] limits it to
    /// one a day, and only after a change. Its start made the first one.
    fn back_up(&self, state: &mut State, now: i64) {
        // A server has its sealed backups instead.
        if now < state.backup_due || self.store.config.desk_person().is_none() {
            return;
        }
        if state.backup_due > 0
            && let Err(error) = backup::daily(self.store.path())
        {
            tracing::warn!("{error}");
        }
        state.backup_due = now + 60 * 60 * 1000;
    }

    /// One failing module never holds up the others. New errands start once their choice is saved.
    fn modules(&self, state: &mut State, now: i64) -> Result<()> {
        let mut picked = Vec::new();
        self.store.write(|db| {
            // After a restore nothing starts by itself until the owner says so.
            let resting = crate::keep::server::resting(db)?;
            let rests = |name: &str| resting && ["schedules", "room_tasks", "mail_send", "watch", "board", "updates"].contains(&name);
            for module in module::all() {
                if let Some(tick) = module.tick.filter(|_| !rests(module.name)) {
                    isolated(db, module.name, || tick(db, &self.store.config, now))?;
                }
                if let Some(errand) = module.errand.filter(|_| !rests(module.name))
                    && !state.errands.contains_key(module.name)
                {
                    let memory = state.memory.entry(module.name).or_default();
                    isolated(db, module.name, || {
                        picked.extend(errand(&self.store, db, now, memory)?.map(|errand| (module.name, errand)));
                        Ok(())
                    })?;
                }
            }
            if !state.errands.contains_key(pictures::NAME) {
                isolated(db, pictures::NAME, || {
                    let errand = pictures::errand(&self.store, &self.models, db)?;
                    picked.extend(errand.map(|errand| (pictures::NAME, errand)));
                    Ok(())
                })?;
            }
            // Sorting what needs the person may ask a model, as reading pictures does.
            if !resting && !state.errands.contains_key(inbox::NAME) {
                isolated(db, inbox::NAME, || {
                    let errand = inbox::errand(&self.store, &self.models, db, now)?;
                    picked.extend(errand.map(|errand| (inbox::NAME, errand)));
                    Ok(())
                })?;
            }
            Ok(())
        })?;
        let runtime = self.runtime.as_ref().expect("running until dropped");
        for (name, errand) in picked {
            let (sender, receiver) = oneshot::channel();
            let cancel = self.stopping.child_token();
            runtime.spawn(async move {
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => {}
                    result = tokio::time::timeout(ERRAND_LIMIT, errand.work) => {
                        // A module has one errand out, so one that never returns would stop it for good.
                        let _ = sender.send(result.unwrap_or_else(|_| Err(Error::new(408, "The check took too long."))));
                    }
                }
            });
            state.errands.insert(name, Running { receiver, done: errand.done });
        }
        Ok(())
    }

    /// A few chunks of the oldest import, each in a transaction of its own, so that a long one
    /// never holds up the other writers or loses what it already saved.
    fn imports(&self, known: &mut Known) {
        for _ in 0..imports::PER_TICK {
            match self.store.write(|db| imports::advance(db, &self.store.config, known)) {
                Ok(true) => {}
                Ok(false) => break,
                Err(error) => {
                    tracing::error!("imports: {error}");
                    break;
                }
            }
        }
    }

    /// Records every errand that has come back.
    fn errands(&self, state: &mut State, now: i64) -> Result<()> {
        let mut back = Vec::new();
        for name in state.errands.keys().copied().collect::<Vec<_>>() {
            let Some(running) = state.errands.get_mut(name) else { continue };
            let result = match running.receiver.try_recv() {
                Err(TryRecvError::Empty) => continue,
                Ok(result) => result,
                Err(TryRecvError::Closed) => Err(Error::new(500, BROKEN)),
            };
            if let Some(running) = state.errands.remove(name) {
                back.push((name, running.done, result));
            }
        }
        for (name, done, result) in back {
            let memory = state.memory.entry(name).or_default();
            self.store.write(|db| isolated(db, name, || done(db, &self.store.config, now, memory, result)))?;
        }
        Ok(())
    }

    fn advance(&self, pending: &mut HashMap<String, Pending>, row: &Row) -> Result<()> {
        let mut finished = None;
        if let Some(call) = pending.get_mut(&row.id) {
            if !call.ready() {
                return Ok(());
            }
            finished = call.outcome.clone().map(|outcome| (call.claim.clone(), outcome));
        }
        let task = self.store.write(|db| {
            if !exists(db, "SELECT 1 FROM members WHERE workspace=? AND address=?", params![row.workspace, row.owner])?
            {
                return Ok(None);
            }
            let ctx = Ctx::new(db, &row.workspace, &row.owner, &self.store.config)?;
            let Some(mut job) = ctx.load(&row.id)? else { return Ok(None) };
            if job.text("status") != "running" || !ctx.visible(&job)? {
                return Ok(None);
            }
            db.execute_batch("SAVEPOINT phase")?;
            let task = guarded(|| self.phase(&ctx, &mut job, finished)).or_else(|error| -> Result<_> {
                db.execute_batch("ROLLBACK TO phase")?;
                let mut job = ctx.get(&row.id, "job")?;
                jobs::finish(&ctx, &mut job, "failed", &error.message)?;
                Ok(None)
            })?;
            db.execute_batch("RELEASE phase")?;
            Ok(task)
        })?;
        pending.remove(&row.id);
        if let Some((claim, task)) = task {
            pending.insert(row.id.clone(), self.spawn(row, claim, task));
        }
        Ok(())
    }

    /// Run or complete the job's phase. A returned task starts once this transaction has committed.
    fn phase(&self, ctx: &Ctx, job: &mut Entry, finished: Option<(String, Outcome)>) -> Result<Option<(String, Task)>> {
        let phase = module::phase(job.text("phase"));
        let phase = phase.ok_or_else(|| Error::new(422, jobs::UNSUPPORTED))?;
        let claim = job.remove("claim").as_str().unwrap_or("").to_string();
        let next = if claim.is_empty() {
            (phase.run)(&self.store, ctx, job)
        } else {
            let known = finished.filter(|(current, _)| *current == claim).map(|(_, outcome)| outcome);
            match known.unwrap_or_else(|| Outcome::lost(&claim, model_run::INTERRUPTED, INTERRUPTED)) {
                Outcome::Work(result) => (phase.done)(ctx, job, result),
                Outcome::Model(result) => model_run::received(ctx, job, result),
            }
        }?;
        let (claim, task) = match next {
            Next::Rest => return Ok(None),
            Next::Spawn(work) => (uid(), Task::Work(work)),
            Next::Model(ask) => (MODEL.to_string() + &uid(), Task::Model(ask, job.text("model").into())),
        };
        job.set("claim", claim.as_str());
        ctx.save(job)?;
        Ok(Some((claim, task)))
    }

    fn spawn(&self, row: &Row, claim: String, task: Task) -> Pending {
        let cancel = self.stopping.child_token();
        let (sender, receiver) = oneshot::channel();
        let runtime = self.runtime.as_ref().expect("running until dropped");
        match task {
            Task::Work(work) => {
                let cancel = cancel.clone();
                runtime.spawn(async move {
                    // Biased, so work that finishes just after a stop is not continued.
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => {}
                        result = work => { let _ = sender.send(Outcome::Work(result)); }
                    }
                });
            }
            Task::Model(ask, label) => {
                let stopped = cancel.clone();
                let run = Run {
                    store: self.store.clone(),
                    models: self.models.clone(),
                    workspace: row.workspace.clone(),
                    owner: row.owner.clone(),
                    job: row.id.clone(),
                    shared: row.shared,
                    label,
                    ask: *ask,
                    cancel: cancel.clone(),
                };
                runtime.spawn(async move {
                    let reply = run.reply().await.map_err(|error| Error::new(502, error.to_string()));
                    if !stopped.is_cancelled() {
                        let _ = sender.send(Outcome::Model(reply));
                    }
                });
            }
        }
        Pending { claim, cancel, receiver, outcome: None }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stopping.cancel();
        // A plain drop would wait, which is not allowed inside another runtime.
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

fn run(worker: &Weak<Worker>, path: PathBuf) {
    let file = match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(file) => file,
        Err(error) => return tracing::error!("Runs cannot start: {error}"),
    };
    let mut locked = false;
    while let Some(worker) = worker.upgrade() {
        if worker.stopping.is_cancelled() {
            return;
        }
        locked = locked || file.try_lock().is_ok();
        worker.leading.store(locked, Ordering::Relaxed);
        let pause = if !locked {
            500
        } else {
            match guarded(|| worker.tick(now())) {
                Ok(true) => 75,
                Ok(false) => 220,
                Err(error) if error.ended.is_some() => return worker.stopping.cancel(),
                Err(error) => {
                    tracing::error!("Runs paused after a local error: {error}");
                    1000
                }
            }
        };
        drop(worker);
        std::thread::park_timeout(Duration::from_millis(pause));
    }
}

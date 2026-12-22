//! Single local dispatcher per database. SQLite is the queue, never process memory.

use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

use agent_engine::{ChatRequest, Turn};
use futures::future::BoxFuture;
use rusqlite::params;
use serde_json::Value;
use tokio::runtime::Runtime;
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio_util::sync::CancellationToken;

use crate::model_run::{self, Models, Run};
use crate::store::exists;
use crate::{Ctx, Entry, Error, Next, Result, Store, jobs, module, now, queueing, uid};

/// What [`crate::Phase::done`] receives when Mercury stopped before the work reported back.
pub const INTERRUPTED: &str = "The work was interrupted by restart. Review and retry.";

const BROKEN: &str = "The local tool could not complete this request.";
/// Marks the claim of a model call, so a restart can tell it from other work.
const MODEL: &str = "model-";

#[derive(Clone)]
enum Outcome {
    Work(Result<Value>),
    Model(Result<Turn>),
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
    Model(Box<ChatRequest>, String),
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
}

#[derive(Default)]
struct State {
    pending: HashMap<String, Pending>,
    /// When the once-a-second module ticks run next.
    due: i64,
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

/// A panic in one feature becomes an error there and never ends the dispatcher.
fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(Error::new(500, BROKEN)))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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
        let mut state = lock(&self.state);
        if now >= state.due {
            self.modules(now)?;
            state.due = now + 1000;
        }
        let rows = self.store.read(|db| {
            let mut statement = db.prepare_cached(
                "SELECT id,owner,workspace,json_extract(data,'$.status')='running' FROM entries WHERE kind='job' \
                 AND json_extract(data,'$.status') IN ('running','queued') ORDER BY created,rowid",
            )?;
            let rows = statement.query_map([], |r| {
                Ok(Row { id: r.get(0)?, owner: r.get(1)?, workspace: r.get(2)?, running: r.get(3)? })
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
        for row in rows.iter().filter(|row| row.running) {
            match guarded(|| self.advance(&mut state.pending, row)) {
                Err(error) if error.ended.is_some() => return Err(error),
                Err(error) => tracing::error!("A run could not advance: {error}"),
                Ok(()) => {}
            }
        }
        let queued: HashSet<String> = rows.iter().filter(|row| !row.running).map(|row| row.id.clone()).collect();
        if !queued.is_empty() {
            self.store.write(|db| queueing::start(db, &self.store.config, &queued))?;
        }
        Ok(!rows.is_empty())
    }

    /// One failing module never holds up the others.
    fn modules(&self, now: i64) -> Result<()> {
        self.store.write(|db| {
            for module in module::all() {
                let Some(tick) = module.tick else { continue };
                db.execute_batch("SAVEPOINT module")?;
                if let Err(error) = guarded(|| tick(db, &self.store.config, now)) {
                    tracing::error!("{} could not update: {error}", module.name);
                    db.execute_batch("ROLLBACK TO module")?;
                }
                db.execute_batch("RELEASE module")?;
            }
            Ok(())
        })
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
            Next::Model(request) => (MODEL.to_string() + &uid(), Task::Model(request, job.text("model").into())),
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
            Task::Model(request, label) => {
                let stopped = cancel.clone();
                let run = Run {
                    store: self.store.clone(),
                    models: self.models.clone(),
                    workspace: row.workspace.clone(),
                    owner: row.owner.clone(),
                    job: row.id.clone(),
                    label,
                    request: *request,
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

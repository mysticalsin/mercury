//! A disposable workspace whose computer allows one loopback site.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use agent_engine::{EngineError, Provider};
use crew_core::{Config, Ctx, Entry, Models, Result, Store, Worker, execute, now, workspaces};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::site::Site;

pub const OWNER: &str = "owner@example.invalid";
pub const OTHER: &str = "member@example.invalid";

struct NoModels;

impl Models for NoModels {
    fn provider(&self, label: &str) -> std::result::Result<Arc<dyn Provider>, EngineError> {
        Err(EngineError::Unreachable { provider: label.into() })
    }
}

pub struct Case {
    dir: TempDir,
    pub store: Arc<Store>,
    pub worker: Arc<Worker>,
    pub site: Site,
    pub wid: String,
    pub lead: Entry,
    pub main: Entry,
    /// The time the worker is told.
    pub clock: i64,
}

pub fn rev(entry: &Entry) -> Value {
    json!({"id": entry.id, "version": entry.version})
}

pub fn with(entry: &Entry, fields: Value) -> Value {
    let mut data = rev(entry);
    data.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    data
}

#[track_caller]
pub fn denied<T: std::fmt::Debug>(code: u16, result: Result<T>) -> String {
    let error = result.expect_err("a refusal");
    assert_eq!(error.status, code, "{}", error.message);
    error.message
}

fn open(dir: &TempDir, sites: Vec<String>, operator: &str, vault: Option<std::path::PathBuf>) -> Arc<Store> {
    let config = Config {
        models: RwLock::new(vec!["Local tools".into()]),
        sites,
        user: operator.into(),
        vault,
        ..Config::default()
    };
    Store::open(dir.path().join("workspace.sqlite"), Arc::new(config)).unwrap()
}

impl Case {
    pub fn new() -> Self {
        let site = Site::new();
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir, vec![site.origin.clone()], OWNER, None);
        let wid = store
            .write(|db| {
                for actor in [OWNER, OTHER] {
                    workspaces::introduce(db, actor)?;
                }
                workspaces::create_workspace(db, &store.config, OWNER, "Studio")
            })
            .unwrap();
        let (lead, main) = store
            .view(&wid, OWNER, |ctx| Ok((ctx.all("agent")?.remove(0), ctx.all("thread")?.remove(0))))
            .unwrap();
        let worker = Worker::new(store.clone(), Arc::new(NoModels));
        Self { dir, store, worker, site, wid, lead, main, clock: now() + 1000 }
    }

    /// Forget everything in memory, as a new process would.
    pub fn restart(&mut self) {
        self.worker.stop();
        self.worker = Worker::new(self.store.clone(), Arc::new(NoModels));
    }

    /// The same workspace, started again with other allowed origins or another operator.
    pub fn reopen(&mut self, sites: Vec<String>, operator: &str) {
        self.reopen_in(sites, operator, None);
    }

    pub fn reopen_in(&mut self, sites: Vec<String>, operator: &str, vault: Option<std::path::PathBuf>) {
        self.worker.stop();
        self.store = open(&self.dir, sites, operator, vault);
        self.worker = Worker::new(self.store.clone(), Arc::new(NoModels));
    }

    pub fn open<T>(&self, actor: &str, f: impl FnOnce(&Ctx) -> Result<T>) -> Result<T> {
        self.store.edit(&self.wid, actor, f)
    }

    pub fn try_act_as(&self, actor: &str, op: &str, data: Value) -> Result<Value> {
        self.open(actor, |ctx| execute(ctx, op, data))
    }

    pub fn try_act(&self, op: &str, data: Value) -> Result<Value> {
        self.try_act_as(OWNER, op, data)
    }

    #[track_caller]
    pub fn act_as(&self, actor: &str, op: &str, data: Value) -> Value {
        self.try_act_as(actor, op, data).unwrap_or_else(|e| panic!("{op}: {} {e}", e.status))
    }

    #[track_caller]
    pub fn act(&self, op: &str, data: Value) -> Value {
        self.act_as(OWNER, op, data)
    }

    pub fn items(&self, kind: &str) -> Vec<Entry> {
        self.open(OWNER, |ctx| ctx.all(kind)).unwrap()
    }

    pub fn try_get(&self, actor: &str, id: &str) -> Result<Entry> {
        self.open(actor, |ctx| ctx.find(id))
    }

    #[track_caller]
    pub fn get(&self, id: &str) -> Entry {
        self.try_get(OWNER, id).unwrap()
    }

    #[track_caller]
    pub fn entry(&self, result: &Value) -> Entry {
        self.try_get(result["owner"].as_str().unwrap(), result["id"].as_str().unwrap()).unwrap()
    }

    pub fn join(&self, role: &str) {
        self.act("people.invite", json!({"address": OTHER, "role": role}));
        self.store
            .write(|db| workspaces::answer_invite(db, &self.store.config, OTHER, &self.wid, true))
            .unwrap();
    }

    pub fn sql(&self, sql: &str) {
        self.store.write(|db| Ok(db.execute_batch(sql)?)).unwrap();
    }

    pub fn tick(&self, stamp: i64) {
        self.worker.tick(stamp).unwrap();
    }

    /// Moves time on and lets whatever was started come back.
    pub fn step(&mut self) {
        self.clock += 2500;
        self.tick(self.clock);
        std::thread::sleep(Duration::from_millis(60));
    }

    pub fn send(&self, prompt: &str, fields: Value) -> Entry {
        let mut data = json!({"prompt": prompt, "thread": self.main.id});
        data.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        self.entry(&self.act("job.send", data))
    }
}

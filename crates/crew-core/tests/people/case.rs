//! A disposable workspace with one owner. All identities are synthetic.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use crew_core::{Config, Ctx, Entry, Result, Store, agents, execute, workspaces};
use serde_json::{Value, json};
use tempfile::TempDir;

pub const OWNER: &str = "owner@example.invalid";
pub const OTHER: &str = "member@example.invalid";
pub const ADMIN: &str = "admin@example.invalid";

pub struct Case {
    pub dir: TempDir,
    pub store: Arc<Store>,
    pub wid: String,
    pub lead: Entry,
    /// The owner's main chat with Mercury.
    pub main: Entry,
}

pub fn config() -> Config {
    Config { models: RwLock::new(vec!["Local tools".into()]), sites: vec!["https://site.invalid".into()], ..Config::default() }
}

/// The id and version a window would send with an edit.
pub fn rev(entry: &Entry) -> Value {
    json!({"id": entry.id, "version": entry.version})
}

/// `rev` with more fields.
pub fn edit(entry: &Entry, fields: Value) -> Value {
    let mut data = rev(entry);
    data.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    data
}

/// The refusal's HTTP status and message.
#[track_caller]
pub fn denied<T: std::fmt::Debug>(code: u16, result: Result<T>) -> String {
    let error = result.expect_err("a refusal");
    assert_eq!(error.status, code, "{}", error.message);
    error.message
}

impl Case {
    pub fn new() -> Self {
        Self::with(config())
    }

    pub fn with(config: Config) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("workspace.sqlite"), Arc::new(config)).unwrap();
        let wid = store
            .write(|db| {
                for actor in [OWNER, OTHER, ADMIN] {
                    workspaces::introduce(db, actor)?;
                }
                workspaces::create_workspace(db, &store.config, OWNER, "Studio")
            })
            .unwrap();
        let (lead, main) = store
            .view(&wid, OWNER, |ctx| Ok((ctx.all("agent")?.remove(0), ctx.all("thread")?.remove(0))))
            .unwrap();
        Self { dir, store, wid, lead, main }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.path().join("workspace.sqlite")
    }

    pub fn open<T>(&self, actor: &str, f: impl FnOnce(&Ctx) -> Result<T>) -> Result<T> {
        self.store.edit(&self.wid, actor, f)
    }

    pub fn try_act(&self, op: &str, actor: &str, data: Value) -> Result<Value> {
        self.open(actor, |ctx| execute(ctx, op, data))
    }

    #[track_caller]
    pub fn act(&self, op: &str, data: Value) -> Value {
        self.act_as(OWNER, op, data)
    }

    #[track_caller]
    pub fn act_as(&self, actor: &str, op: &str, data: Value) -> Value {
        self.try_act(op, actor, data).unwrap_or_else(|e| panic!("{op}: {} {e}", e.status))
    }

    pub fn items(&self, kind: &str) -> Vec<Entry> {
        self.items_as(OWNER, kind)
    }

    pub fn items_as(&self, actor: &str, kind: &str) -> Vec<Entry> {
        self.open(actor, |ctx| ctx.all(kind)).unwrap()
    }

    pub fn try_get(&self, actor: &str, id: &str) -> Result<Entry> {
        self.open(actor, |ctx| ctx.find(id))
    }

    #[track_caller]
    pub fn get(&self, id: &str) -> Entry {
        self.try_get(OWNER, id).unwrap()
    }

    pub fn join(&self, actor: &str, role: &str) {
        self.act("people.invite", json!({"address": actor, "role": role}));
        self.store
            .write(|db| workspaces::answer_invite(db, &self.store.config, actor, &self.wid, true))
            .unwrap();
    }

    pub fn hire(&self, name: &str, fields: Value) -> Entry {
        let mut data = json!({"name": name, "purpose": "Review local notes."});
        data.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        self.entry(&self.act("agent.hire", data))
    }

    /// The stored record behind an action's result, as its owner sees it.
    #[track_caller]
    pub fn entry(&self, result: &Value) -> Entry {
        self.try_get(result["owner"].as_str().unwrap(), result["id"].as_str().unwrap()).unwrap()
    }

    /// A record as another feature would have left it.
    pub fn seed(&self, actor: &str, kind: &str, data: Value, scope: &str) -> Entry {
        self.open(actor, |ctx| ctx.create(kind, data, scope)).unwrap()
    }

    /// A shared or private room with its main chat, led by its first agent.
    pub fn room(&self, actor: &str, name: &str, agent: &Entry, members: &[&str]) -> (Entry, Entry) {
        let data = json!({
            "name": name, "members": members, "agents": [agent.id], "lead": agent.id, "shared": !members.is_empty(),
        });
        self.open(actor, |ctx| {
            let room = ctx.create("room", data, "private")?;
            let thread = agents::main(ctx, &room)?;
            Ok((room, thread))
        })
        .unwrap()
    }

    /// A run in the given state.
    pub fn job(&self, actor: &str, thread: &Entry, fields: Value) -> Entry {
        let mut data = json!({
            "thread": thread.id, "agent": thread.text("target"), "agentName": "Mercury", "room": thread.text("room"),
            "prompt": "/today", "status": "queued", "wait": "", "phase": "plan", "steps": [], "ended": 0,
            "started": 0, "result": "", "answer": "", "schedule": "", "delegatedBy": "", "skill": "",
        });
        data.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        self.seed(actor, "job", data, if thread.has("room") { "room" } else { "private" })
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

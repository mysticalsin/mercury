//! Disposable workspaces, a worker and a scripted model for the job tests.
//! Agents, notes, rooms and schedules are written directly, so these tests only depend on jobs.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_engine::{Block, ChatRequest, Delta, EngineError, ModelInfo, Provider, Stop, Turn, Usage};
use crew_core::{Config, Ctx, Entry, Models, Result, Store, Worker, attention, execute, module, notch, now, uid};
use rusqlite::params;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub const OWNER: &str = "owner@example.invalid";
pub const OTHER: &str = "member@example.invalid";
pub const FIXTURE: &str = "Ollama · fixture";

pub enum Reply {
    Text(&'static str),
    Turn(Turn),
    Fail(EngineError),
    /// Refuses the request because of its tools, and says so from then on.
    NoTools,
    /// Sends one word, then waits until it is cancelled.
    Hang,
    /// Sends one word, then more in the same poll after it was cancelled, like buffered chunks.
    Burst,
    /// Keeps its value until the call is cancelled.
    Held(Arc<()>),
    /// Ignores cancellation and answers once the flag is set.
    Late(Arc<tokio::sync::Notify>),
}

/// Answers from a list and records exactly what would leave the chat.
#[derive(Default)]
pub struct Script {
    pub replies: Mutex<VecDeque<Reply>>,
    pub requests: Mutex<Vec<ChatRequest>>,
    pub without_tools: AtomicBool,
    pub blind: AtomicBool,
    /// The provider is elsewhere, so what it is sent leaves this computer.
    pub remote: AtomicBool,
    /// The provider runs here, but the model it is asked for runs elsewhere.
    pub cloud_model: AtomicBool,
    /// Runs once when a stretch of work begins, before an approved call is made.
    pub meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

pub fn turn(text: &str) -> Turn {
    Turn {
        blocks: vec![Block::Text { text: text.into() }],
        stop: Stop::End,
        usage: Usage { input: 12, output: 3, cached: 0 },
    }
}

#[async_trait::async_trait]
impl Provider for Script {
    fn name(&self) -> &str {
        "Ollama"
    }
    fn on_device(&self) -> bool {
        !self.remote.load(Ordering::Relaxed)
    }
    async fn model_on_device(&self, _: &str) -> std::result::Result<bool, EngineError> {
        Ok(self.on_device() && !self.cloud_model.load(Ordering::Relaxed))
    }
    async fn can_see(&self, _: &str) -> std::result::Result<bool, EngineError> {
        Ok(!self.blind.load(Ordering::Relaxed))
    }
    async fn can_use_tools(&self, _: &str) -> std::result::Result<bool, EngineError> {
        let meanwhile = self.meanwhile.lock().unwrap().take();
        if let Some(meanwhile) = meanwhile {
            meanwhile();
        }
        Ok(!self.without_tools.load(Ordering::Relaxed))
    }
    async fn models(&self) -> std::result::Result<Vec<ModelInfo>, EngineError> {
        Ok(vec![])
    }
    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> std::result::Result<Turn, EngineError> {
        self.requests.lock().unwrap().push(request.clone());
        let reply = self.replies.lock().unwrap().pop_front();
        match reply.unwrap_or(Reply::Text("Test fixture answer")) {
            Reply::Text(text) => {
                sink(Delta::Thinking("hm".into()));
                for word in text.split_inclusive(' ') {
                    sink(Delta::Text(word.into()));
                }
                Ok(turn(text))
            }
            Reply::Turn(turn) => Ok(turn),
            Reply::Fail(error) => Err(error),
            Reply::NoTools => {
                self.without_tools.store(true, Ordering::Relaxed);
                Err(EngineError::Provider { provider: "Ollama".into(), message: "no tools".into(), retryable: false })
            }
            Reply::Hang => {
                sink(Delta::Text("Partial".into()));
                cancel.cancelled().await;
                Err(EngineError::Cancelled)
            }
            Reply::Held(_call) => {
                cancel.cancelled().await;
                Err(EngineError::Cancelled)
            }
            Reply::Burst => {
                sink(Delta::Text("Partial".into()));
                while !cancel.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                sink(Delta::Text("after stop".into()));
                Ok(turn("Partial after stop"))
            }
            Reply::Late(flag) => {
                flag.notified().await;
                Ok(turn("Too late"))
            }
        }
    }
}

pub struct Scripted(pub Arc<Script>);

impl Models for Scripted {
    fn provider(&self, label: &str) -> std::result::Result<Arc<dyn Provider>, EngineError> {
        if label.starts_with("Ollama") {
            Ok(self.0.clone())
        } else {
            Err(EngineError::Unreachable { provider: label.split(" · ").next().unwrap_or("").into() })
        }
    }
}

pub struct Crew {
    pub dir: tempfile::TempDir,
    pub store: Arc<Store>,
    pub worker: Arc<Worker>,
    pub script: Arc<Script>,
    pub wid: String,
    pub lead: Entry,
    pub main: Entry,
}

/// `{"id", "version"}` of a record, with more fields added.
pub fn rev(item: &Entry, mut more: Value) -> Value {
    more["id"] = item.id.as_str().into();
    more["version"] = item.version.into();
    more
}

pub fn status<T: std::fmt::Debug>(result: Result<T>) -> u16 {
    result.expect_err("refused").status
}

fn workspace(store: &Store, name: &str) -> String {
    let wid = uid();
    store
        .write(|db| {
            db.execute("INSERT INTO workspaces(id,name,created) VALUES(?,?,1)", params![wid, name])?;
            db.execute("INSERT INTO members(workspace,address,role) VALUES(?,?,'owner')", params![wid, OWNER])?;
            Ok(())
        })
        .unwrap();
    wid
}

impl Crew {
    pub fn new() -> Self {
        Self::with(Config::default())
    }

    pub fn with(config: Config) -> Self {
        let dir = tempfile::tempdir().unwrap();
        *config.models.write().unwrap() = vec!["Local tools".into(), FIXTURE.into(), "Cloud · fixture".into()];
        let store = Store::open(dir.path().join("w.sqlite"), Arc::new(config)).unwrap();
        store
            .write(|db| {
                for who in [OWNER, OTHER] {
                    db.execute("INSERT INTO accounts(address,name) VALUES(?,'x')", [who])?;
                }
                Ok(())
            })
            .unwrap();
        let wid = workspace(&store, "Studio");
        let script = Arc::new(Script::default());
        let worker = Worker::new(store.clone(), Arc::new(Scripted(script.clone())));
        let (lead, main) = agent(&store, &wid, OWNER, json!({"name": "Mercury", "lead": true}), "private");
        Self { dir, store, worker, script, wid, lead, main }
    }

    /// Forget everything in memory, as a new process would.
    pub fn restart(&mut self) {
        self.worker.stop();
        self.worker = Worker::new(self.store.clone(), Arc::new(Scripted(self.script.clone())));
    }

    /// Another workspace of the same owner, with its lead's main chat.
    pub fn space(&self) -> (String, Entry) {
        let wid = workspace(&self.store, "Other project");
        let (_, thread) = agent(&self.store, &wid, OWNER, json!({"name": "Mercury", "lead": true}), "private");
        (wid, thread)
    }

    pub fn join(&self) -> Entry {
        let sql = "INSERT INTO members(workspace,address,role) VALUES(?,?,'member')";
        self.store.write(|db| Ok(db.execute(sql, params![self.wid, OTHER])?)).unwrap();
        agent(&self.store, &self.wid, OTHER, json!({"name": "Mercury", "lead": true}), "private").1
    }

    /// An agent and its main chat.
    pub fn hire(&self, name: &str, mut fields: Value) -> (Entry, Entry) {
        fields["name"] = name.into();
        let scope = if fields["shared"] == true { "workspace" } else { "private" };
        agent(&self.store, &self.wid, OWNER, fields, scope)
    }

    /// A shared room on the owner's computer, with OTHER as a member.
    pub fn room(&self, agents: &[&Entry]) -> (Entry, Entry) {
        let ids: Vec<&str> = agents.iter().map(|a| a.id.as_str()).collect();
        let fields = json!({"name": "Team", "agents": ids, "members": [OTHER], "lead": ids[0], "shared": true,
            "location": "Local", "goal": "", "rules": "", "permission": "Ask me first"});
        let edit = |ctx: &Ctx| {
            let room = ctx.create("room", fields, "private")?;
            let thread = json!({"target": room.id, "type": "main", "room": room.id, "name": "Main chat",
                "model": "", "closed": false});
            let thread = ctx.create("thread", thread, "room")?;
            Ok((room, thread))
        };
        self.store.edit(&self.wid, OWNER, edit).unwrap()
    }

    pub fn create(&self, kind: &str, fields: Value) -> Entry {
        self.store.edit(&self.wid, OWNER, |ctx| ctx.create(kind, fields, "private")).unwrap()
    }

    /// An approved personal note with its source.
    pub fn note(&self, text: &str, agent: &str) -> Entry {
        let source = self.create(
            "source",
            json!({"title": text, "type": "Memory", "enabled": true, "agent": agent, "room": "", "folder": ""}),
        );
        self.create(
            "knowledge",
            json!({"source": source.id, "area": "Business", "slot": "", "title": text, "text": text,
                "description": "", "room": "", "agent": agent, "inferred": false, "state": "approved"}),
        )
    }

    pub fn file(&self, name: &str, text: &str) -> Entry {
        self.create(
            "artifact",
            json!({"name": name, "text": text, "type": "Pages", "size": text.len(), "room": "", "agent": "",
                "uploaded": false, "maker": "", "job": ""}),
        )
    }

    pub fn act_as(&self, actor: &str, op: &str, data: Value) -> Result<Value> {
        self.store.edit(&self.wid, actor, |ctx| execute(ctx, op, data))
    }

    pub fn act(&self, op: &str, data: Value) -> Result<Value> {
        self.act_as(OWNER, op, data)
    }

    pub fn load(&self, id: &str) -> Entry {
        self.store.view(&self.wid, OWNER, |ctx| ctx.find(id)).unwrap()
    }

    pub fn get(&self, item: &Entry) -> Entry {
        self.store.view(&item.workspace, &item.owner, |ctx| ctx.find(&item.id)).unwrap()
    }

    pub fn items(&self, kind: &str) -> Vec<Entry> {
        self.store.view(&self.wid, OWNER, |ctx| ctx.all(kind)).unwrap()
    }

    /// Every record of a kind in the workspace, whoever it belongs to.
    pub fn items_of_everyone(&self, kind: &str) -> Vec<Entry> {
        let sql = "SELECT id,owner FROM entries WHERE workspace=? AND kind=? ORDER BY rowid";
        let found = self.store.write(|db| {
            let rows = db.prepare(sql)?
                .query_map([&self.wid, kind], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        });
        let load = |(id, owner): (String, String)| self.store.view(&self.wid, &owner, |ctx| ctx.find(&id)).unwrap();
        found.unwrap().into_iter().map(load).collect()
    }

    /// Change stored fields as their owner and bump the version, like any edit would.
    pub fn change(&self, item: &Entry, fields: Value) -> Entry {
        let edit = |ctx: &Ctx| {
            let mut current = ctx.find(&item.id)?;
            current.update(fields);
            ctx.save(&mut current)?;
            Ok(current)
        };
        self.store.edit(&item.workspace, &item.owner, edit).unwrap()
    }

    /// Direct SQL, for moving time without waiting.
    pub fn sql(&self, sql: &str, params: impl rusqlite::Params) -> usize {
        self.store.write(|db| Ok(db.execute(sql, params)?)).unwrap()
    }

    pub fn entry(&self, value: Result<Value>) -> Entry {
        self.load(value.unwrap()["id"].as_str().unwrap())
    }

    /// Send in the main chat unless `options` names another thread.
    pub fn try_send(&self, prompt: &str, mut options: Value) -> Result<Value> {
        options["prompt"] = prompt.into();
        if options.get("thread").is_none() {
            options["thread"] = self.main.id.as_str().into();
        }
        self.act("job.send", options)
    }

    pub fn send(&self, prompt: &str) -> Entry {
        self.entry(self.try_send(prompt, json!({})))
    }

    pub fn send_with(&self, prompt: &str, options: Value) -> Entry {
        self.entry(self.try_send(prompt, options))
    }

    pub fn tick(&self) {
        self.worker.tick(now()).unwrap();
    }

    pub fn advance(&self, job: &Entry) -> Entry {
        self.tick();
        self.tick();
        self.get(job)
    }

    /// Tick until the job stops running, waiting for its model.
    pub fn settle(&self, job: &Entry) -> Entry {
        let limit = Instant::now() + Duration::from_secs(10);
        loop {
            self.tick();
            let job = self.get(job);
            if !matches!(job.text("status"), "queued" | "running") {
                return job;
            }
            assert!(Instant::now() < limit, "{} is still {}", job.text("prompt"), job.text("status"));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Start the job and wait until its model call has gone out.
    pub fn asked(&self, job: &Entry) -> Entry {
        let before = self.script.requests.lock().unwrap().len();
        self.advance(job);
        let limit = Instant::now() + Duration::from_secs(10);
        while self.script.requests.lock().unwrap().len() == before {
            assert!(Instant::now() < limit, "no model request");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.get(job)
    }

    pub fn respond(&self, job: &Entry, choice: &str, more: Value) -> Result<Value> {
        let mut data = rev(job, more);
        data["choice"] = choice.into();
        self.act_as(&job.owner, "job.respond", data)
    }

    pub fn approve(&self, job: &Entry) -> Entry {
        self.respond(job, "approve", json!({})).unwrap();
        self.advance(job)
    }

    /// Everything the last model request contained, one message per line.
    pub fn last_request(&self) -> String {
        let requests = self.script.requests.lock().unwrap();
        let request = requests.last().expect("a model request");
        let mut text = request.system.clone();
        for block in request.messages.iter().flat_map(|m| &m.blocks) {
            if let Block::Text { text: part } = block {
                text = format!("{text}\n{part}");
            }
        }
        text
    }

    /// The parts of a workspace snapshot that jobs contribute to.
    pub fn snapshot(&self, wid: &str, actor: &str) -> Value {
        let build = |ctx: &Ctx| {
            let mut entries = ctx.everything()?;
            let notices = attention::notices(ctx, &entries)?;
            entries.extend(notices);
            let mut items: Vec<Value> = entries.iter().map(Entry::view).collect();
            for present in module::all().filter_map(|m| m.present) {
                present(ctx, &mut items)?;
            }
            Ok(json!({"entries": items, "inbox": attention::summary(ctx, &entries)?,
                "notch": notch::visible(ctx, &entries)?}))
        };
        self.store.view(wid, actor, build).unwrap()
    }

    pub fn inbox(&self, actor: &str) -> Value {
        self.snapshot(&self.wid, actor)["inbox"].take()
    }

    /// A schedule, and one run submitted the way the schedule itself does it.
    pub fn schedule(&self, prompt: &str) -> Entry {
        self.create(
            "schedule",
            json!({"name": "Repeat", "prompt": prompt, "agent": self.lead.id, "room": "", "thread": self.main.id,
                "enabled": true, "next": now() + 3_600_000, "last": "", "reason": ""}),
        )
    }

    pub fn occurrence(&self, schedule: &Entry, replace: Option<&Entry>) -> Entry {
        let submit = |ctx: &Ctx| {
            let send = crew_core::jobs::Send {
                thread: schedule.text("thread").into(),
                prompt: schedule.text("prompt").into(),
                delegate: schedule.text("agent").into(),
                ..Default::default()
            };
            let from = crew_core::jobs::Submit { schedule: schedule.id.clone(), ..Default::default() };
            let mut job = crew_core::jobs::submit(ctx, send, from)?;
            job.set("trigger", "Scheduled").set("scheduledFor", now());
            if let Some(older) = replace {
                job.set("previousAsk", older.id.as_str());
            }
            ctx.save(&mut job)?;
            Ok(job)
        };
        self.store.edit(&self.wid, OWNER, submit).unwrap()
    }
}

fn agent(store: &Store, wid: &str, owner: &str, fields: Value, scope: &str) -> (Entry, Entry) {
    let mut all = json!({
        "title": "Assistant", "purpose": "Review local notes.", "instructions": "", "rules": "", "reports": "",
        "model": "Local tools", "effort": "Auto", "permission": "Ask me first", "location": "Local",
        "tools": ["Brain", "Attachments", "Artifacts", "Drafts", "Memory", "Delegation"],
        "skills": [], "lead": false, "archived": false, "task": "brief",
    });
    all.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    let edit = |ctx: &Ctx| {
        let agent = ctx.create("agent", all, scope)?;
        let thread = json!({"target": agent.id, "type": "main", "room": "", "name": "Main chat", "model": "",
            "closed": false});
        let thread = ctx.create("thread", thread, "private")?;
        Ok((agent, thread))
    };
    store.edit(wid, owner, edit).unwrap()
}

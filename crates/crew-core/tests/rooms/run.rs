//! A disposable workspace with its dispatcher, and the shapes the interface sends.

use std::sync::Arc;

use crew_core::{Entry, Models, Worker, attention, now};
use serde_json::{Value, json};

use crate::case::{Case, OTHER, OWNER, denied};
pub use crate::case::{edit, rev};

struct NoModels;

impl Models for NoModels {
    fn provider(&self, label: &str) -> Result<Arc<dyn agent_engine::Provider>, agent_engine::EngineError> {
        Err(agent_engine::EngineError::NotConfigured { label: label.into() })
    }
}

pub struct Run {
    pub case: Case,
    pub worker: Arc<Worker>,
}

impl std::ops::Deref for Run {
    type Target = Case;
    fn deref(&self) -> &Case {
        &self.case
    }
}

impl Run {
    pub fn new() -> Self {
        let case = Case::new();
        let worker = Worker::new(case.store.clone(), Arc::new(NoModels));
        Self { case, worker }
    }

    /// Forget everything in memory, as a new process would.
    pub fn restart(&mut self) {
        self.worker = Worker::new(self.store.clone(), Arc::new(NoModels));
    }

    pub fn fails(&self, code: u16, actor: &str, op: &str, data: Value) -> String {
        denied(code, self.try_act(op, actor, data))
    }

    pub fn does(&self, actor: &str, op: &str, data: Value) -> Entry {
        let result = self.act_as(actor, op, data);
        self.try_get(result["owner"].as_str().unwrap(), result["id"].as_str().unwrap()).unwrap()
    }

    /// The record as its owner sees it now.
    pub fn fresh(&self, item: &Entry) -> Entry {
        self.try_get(&item.owner, &item.id).unwrap()
    }

    pub fn thread_of(&self, room: &Entry) -> Entry {
        self.items("thread").into_iter().find(|t| t.text("room") == room.id && t.text("type") == "main").unwrap()
    }

    pub fn send(&self, actor: &str, thread: &Entry, prompt: &str) -> Entry {
        self.does(actor, "job.send", json!({"thread": thread.id, "prompt": prompt}))
    }

    pub fn advance(&self, job: &Entry) -> Entry {
        self.ticks(job, 2)
    }

    pub fn ticks(&self, job: &Entry, count: usize) -> Entry {
        for _ in 0..count {
            self.worker.tick(now()).unwrap();
        }
        self.fresh(job)
    }

    pub fn respond(&self, actor: &str, job: &Entry, choice: &str, more: Value) -> Entry {
        let mut data = edit(job, more);
        data["choice"] = choice.into();
        self.does(actor, "job.respond", data)
    }

    /// The ids waiting for this person, as Needs you lists them.
    pub fn needs(&self, actor: &str) -> Vec<String> {
        let found = self.open(actor, |ctx| {
            let entries = ctx.everything()?;
            attention::summary(ctx, &entries)
        });
        found.unwrap()["ids"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().into()).collect()
    }

    pub fn shared_hire(&self, name: &str) -> Entry {
        self.hire(name, json!({"scope": "workspace"}))
    }
}

/// The owner and a member sharing a room led by "Team lead".
pub struct Team {
    pub run: Run,
    pub leader: Entry,
    pub doer: Entry,
    pub reviewer: Entry,
    pub options: Value,
    pub room: Entry,
    pub thread: Entry,
}

impl std::ops::Deref for Team {
    type Target = Run;
    fn deref(&self) -> &Run {
        &self.run
    }
}

impl Team {
    pub fn new() -> Self {
        let run = Run::new();
        run.join(OTHER, "member");
        let leader = run.shared_hire("Team lead");
        let doer = run.shared_hire("Analyst");
        let reviewer = run.shared_hire("Reviewer");
        let options = json!({"name": "Study", "agents": [leader.id, doer.id, reviewer.id], "members": [OTHER],
            "location": "Local"});
        let room = run.does(OWNER, "room.save", options.clone());
        let thread = run.thread_of(&room);
        Self { run, leader, doer, reviewer, options, room, thread }
    }

    /// Save the room form again with these fields changed.
    pub fn change(&mut self, fields: Value) {
        self.options.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        let current = self.fresh(&self.room);
        self.room = self.does(OWNER, "room.save", edit(&current, self.options.clone()));
    }
}

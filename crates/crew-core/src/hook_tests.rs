//! An imaginary feature that uses every extension point, so features can rely on them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use agent_engine::{EngineError, Provider};
use rusqlite::params;
use serde_json::{Value, json};

use crate::jobs::{self, Submit, finish, step, waiting};
use crate::module::{Hook, Module, Next, Phase};
use crate::{Config, Ctx, Entry, Error, Models, Result, Store, Worker, attention, execute, now, uid, valid, worker};

const OWNER: &str = "owner@example.invalid";

pub static MODULE: Module = Module {
    name: "kite",
    phases: &[Phase { name: "kite", run: fly, done: landed }],
    commands: &[crate::Command {
        name: "kite",
        run: |ctx, job, _, arg| {
            job.set("kite", arg).set("phase", "kite");
            ctx.save(job)?;
            Ok(Next::Rest)
        },
    }],
    hooks: &[
        Hook {
            on: |job| job.has("kite"),
            check: Some(|_, job| valid(!job.has("torn"), "The kite is torn.")),
            failed: Some(|_, job| {
                job.set("reeled", true);
                Ok(())
            }),
            carry: Some(|_, old, new| {
                new.set("colour", old.text("colour").to_string());
                Ok(())
            }),
            choices: &["forget"],
            decide: Some(|_, job, p| {
                valid(p.name == "Kite", "Type the kite’s name.")?;
                job.set("confirmedDeletion", true);
                Ok(())
            }),
            apply: Some(&Phase { name: "", run: fly, done: landed }),
            stopped: "It may still land.",
            ..Hook::NONE
        },
        Hook {
            on: |job| job.has("own"),
            plan: Some(|ctx, job| {
                finish(ctx, job, "completed", "Planned by the feature")?;
                Ok(Next::Rest)
            }),
            retry: Some(|ctx, job| {
                let fields = json!({"thread": job.text("thread"), "status": "queued", "own": true, "retryOf": job.id});
                ctx.create("job", fields, "private")
            }),
            ..Hook::NONE
        },
        Hook {
            on: |job| job.has("page"),
            material: Some(|_, job| {
                step(job, "Read the page", "Pages");
                Ok("The page mentions wind. Please check it.".into())
            }),
            ..Hook::NONE
        },
        Hook {
            on: |job| job.text("skillRevision") == "wind",
            skill: Some(|ctx, job, scope, arg| {
                let text = format!("{} measured {arg}", scope.agent.text("name"));
                finish(ctx, job, "completed", &text)?;
                Ok(Next::Rest)
            }),
            ..Hook::NONE
        },
    ],
    literal: Some(|_, _, _, arg| Ok(arg.strip_prefix("fly a ").map(|colour| ("kite", colour.to_string())))),
    attach: Some(|_, job, thread, _, version| {
        valid(version == Some(3), "Open the current page.")?;
        job.set("page", thread.text("page"));
        Ok(())
    }),
    needs: Some(|_, item| Ok((item.kind == "kite").then(|| "Kite · Wind".into()))),
    notices: Some(|ctx, entries| {
        let count = entries.iter().filter(|e| e.kind == "job" && e.has("kite")).count();
        let card = |ctx: &Ctx| Entry {
            id: "kite-notice".into(),
            workspace: ctx.wid.clone(),
            kind: "kite".into(),
            owner: ctx.actor.clone(),
            scope: "private".into(),
            created: now(),
            updated: now(),
            version: 1,
            data: serde_json::Map::new(),
        };
        Ok(if count > 0 { vec![card(ctx)] } else { vec![] })
    }),
    ..Module::NONE
};

/// Blocks a flight until the test lets it land.
static HOLD: Mutex<Option<Arc<tokio::sync::Notify>>> = Mutex::new(None);
static LANDED: AtomicBool = AtomicBool::new(false);

fn fly(_: &Arc<Store>, ctx: &Ctx, job: &mut Entry) -> Result<Next> {
    match job.text("kite") {
        "ask" => {
            job.set("kite", "red").set("proposal", json!({"tool": "kite"}));
            waiting(ctx, job, "approval", "Fly it?")?;
            Ok(Next::Rest)
        }
        "panic" => panic!("kite"),
        "torn" => {
            ctx.create("artifact", json!({"name": "Half a kite"}), "private")?;
            Err(Error::new(422, "The kite tore."))
        }
        "cut" => {
            for mut other in ctx.all("job")?.into_iter().filter(|other| other.id != job.id) {
                jobs::interrupt(ctx, &mut other, "The line was cut.")?;
            }
            finish(ctx, job, "completed", "Cut")?;
            Ok(Next::Rest)
        }
        "held" => Ok(Next::Spawn(Box::pin(async {
            let hold = HOLD.lock().unwrap().clone().expect("hold");
            hold.notified().await;
            LANDED.store(true, Ordering::SeqCst);
            Ok(json!("late"))
        }))),
        "storm" => Ok(Next::Spawn(Box::pin(async { Err(Error::new(502, "Too much wind.")) }))),
        "drop" => Ok(Next::Spawn(Box::pin(async { panic!("dropped") }))),
        colour => {
            let colour = colour.to_string();
            Ok(Next::Spawn(Box::pin(async move { Ok(json!({"landed": colour})) })))
        }
    }
}

fn landed(ctx: &Ctx, job: &mut Entry, result: Result<Value>) -> Result<Next> {
    let result = result.map_err(|e| Error::new(e.status, format!("Kite: {}", e.message)))?;
    jobs::validate_job(ctx, job)?;
    finish(ctx, job, "completed", &format!("Landed {}", result["landed"].as_str().unwrap_or("late")))?;
    Ok(Next::Rest)
}

struct Offline;

impl Models for Offline {
    fn provider(&self, _: &str) -> std::result::Result<Arc<dyn Provider>, EngineError> {
        Err(EngineError::Unreachable { provider: "None".into() })
    }
}

struct Field {
    _dir: tempfile::TempDir,
    store: Arc<Store>,
    worker: Arc<Worker>,
    wid: String,
    thread: Entry,
}

impl Field {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("w.sqlite"), Arc::new(Config::default())).unwrap();
        let wid = uid();
        store
            .write(|db| {
                db.execute("INSERT INTO accounts(address,name) VALUES(?,'x')", [OWNER])?;
                db.execute("INSERT INTO workspaces(id,name,created) VALUES(?,'x',1)", [&wid])?;
                db.execute("INSERT INTO members(workspace,address,role) VALUES(?,?,'owner')", params![wid, OWNER])?;
                Ok(())
            })
            .unwrap();
        let edit = |ctx: &Ctx| {
            let agent = json!({"name": "Mercury", "title": "Lead", "model": "Local tools", "permission": "Just do it",
                "tools": ["Brain", "Artifacts"], "skills": [], "lead": true, "archived": false});
            let agent = ctx.create("agent", agent, "private")?;
            ctx.create("thread", json!({"target": agent.id, "type": "main", "room": ""}), "private")
        };
        let thread = store.edit(&wid, OWNER, edit).unwrap();
        let worker = Worker::new(store.clone(), Arc::new(Offline));
        Self { _dir: dir, store, worker, wid, thread }
    }

    fn act(&self, op: &str, data: Value) -> Result<Entry> {
        self.store.edit(&self.wid, OWNER, |ctx| ctx.find(execute(ctx, op, data)?["id"].as_str().unwrap()))
    }

    fn send(&self, prompt: &str) -> Entry {
        self.act("job.send", json!({"thread": self.thread.id, "prompt": prompt})).unwrap()
    }

    fn change(&self, item: &Entry, fields: Value) -> Entry {
        let edit = |ctx: &Ctx| {
            let mut item = ctx.find(&item.id)?;
            item.update(fields);
            ctx.save(&mut item)?;
            Ok(item)
        };
        self.store.edit(&self.wid, OWNER, edit).unwrap()
    }

    fn get(&self, job: &Entry) -> Entry {
        self.store.view(&self.wid, OWNER, |ctx| ctx.find(&job.id)).unwrap()
    }

    fn run(&self, job: &Entry) -> Entry {
        for _ in 0..400 {
            self.worker.tick(now()).unwrap();
            let job = self.get(job);
            if !matches!(job.text("status"), "queued" | "running") {
                return job;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{} did not finish", job.text("prompt"));
    }

    fn until_claimed(&self, job: &Entry) -> Entry {
        for _ in 0..10 {
            self.worker.tick(now()).unwrap();
            if self.get(job).has("claim") {
                return self.get(job);
            }
        }
        panic!("no claim");
    }
}

#[test]
fn a_command_changes_phase_and_its_work_lands_in_a_later_tick() {
    let f = Field::new();
    let job = f.send("/kite blue");
    let claimed = f.until_claimed(&job);
    assert_eq!((claimed.text("status"), claimed.text("phase")), ("running", "kite"));
    let done = f.run(&job);
    assert_eq!((done.text("status"), done.text("result")), ("completed", "Landed blue"));
    assert!(!done.has("claim") && !done.has("reeled"));
    assert_eq!(f.run(&f.send("fly a green")).text("result"), "Landed green");
}

#[test]
fn failed_work_runs_the_failed_hook_once_and_a_panic_fails_only_its_job() {
    let f = Field::new();
    let failed = f.run(&f.send("/kite storm"));
    assert_eq!((failed.text("result"), failed.has("reeled")), ("Kite: Too much wind.", true));
    for broken in ["/kite panic", "/kite drop"] {
        let failed = f.run(&f.send(broken));
        assert_eq!(failed.text("status"), "failed");
        assert!(failed.text("result").ends_with("The local tool could not complete this request."));
    }
    assert_eq!(f.run(&f.send("/kite blue")).text("status"), "completed");
    let gone = f.change(&f.send("/kite blue"), json!({"phase": "from a newer version"}));
    assert_eq!(f.run(&gone).text("result"), "This version of Mercury cannot continue this run.");
}

#[test]
fn a_failed_phase_leaves_nothing_behind() {
    let f = Field::new();
    let failed = f.run(&f.send("/kite torn"));
    assert_eq!((failed.text("status"), failed.text("result")), ("failed", "The kite tore."));
    assert!(f.store.view(&f.wid, OWNER, |ctx| ctx.all("artifact")).unwrap().is_empty());
}

#[test]
fn a_job_that_ends_earlier_in_the_same_tick_is_left_alone() {
    let f = Field::new();
    let side = |ctx: &Ctx| {
        let fields = json!({"target": f.thread.text("target"), "type": "side", "room": ""});
        ctx.create("thread", fields, "private")
    };
    let side = f.store.edit(&f.wid, OWNER, side).unwrap();
    let cut = f.send("/kite cut");
    let other = f.act("job.send", json!({"thread": side.id, "prompt": "/today"})).unwrap();
    // The first tick starts both, the second plans the flight and answers the other request.
    let other = f.change(&other, json!({"phase": "kite", "kite": "held", "claim": "waiting"}));
    f.worker.tick(now()).unwrap();
    f.change(&cut, json!({"phase": "kite", "kite": "cut"}));
    f.worker.tick(now()).unwrap();
    let other = f.get(&other);
    assert_eq!((other.text("status"), other.text("result")), ("cancelled", "The line was cut."));
    assert_eq!(f.get(&cut).text("result"), "Cut");
}

#[test]
fn a_stopped_job_never_applies_a_late_result_and_a_restart_reports_it() {
    let mut f = Field::new();
    *HOLD.lock().unwrap() = Some(Arc::default());
    let job = f.until_claimed(&f.send("/kite held"));
    let stopped = f.act("job.stop", json!({"id": job.id, "version": job.version})).unwrap();
    assert_eq!(stopped.text("result"), "Stopped by you. It may still land.");
    f.worker.tick(now()).unwrap();
    HOLD.lock().unwrap().as_ref().unwrap().notify_waiters();
    std::thread::sleep(std::time::Duration::from_millis(50));
    f.worker.tick(now()).unwrap();
    assert_eq!(f.get(&job), stopped);
    assert!(!LANDED.load(Ordering::SeqCst));
    let job = f.until_claimed(&f.send("/kite held"));
    f.worker = Worker::new(f.store.clone(), Arc::new(Offline));
    let failed = f.run(&job);
    assert_eq!(failed.text("result"), format!("Kite: {}", worker::INTERRUPTED));
}

#[test]
fn a_feature_checks_and_decides_its_own_proposal() {
    let f = Field::new();
    let wait = f.run(&f.send("/kite ask"));
    assert_eq!(wait.text("question"), "Fly it?");
    let respond = |job: &Entry, choice: &str, name: &str| {
        f.act("job.respond", json!({"id": job.id, "version": job.version, "choice": choice, "name": name}))
    };
    for (choice, name) in [("approve", ""), ("edit", "Kite"), ("forget", ""), ("forget", "Other")] {
        assert_eq!(respond(&wait, choice, name).unwrap_err().status, 422);
    }
    let queued = respond(&wait, "forget", "Kite").unwrap();
    assert_eq!((queued.text("phase"), queued.has("confirmedDeletion")), ("apply", true));
    assert_eq!(f.run(&queued).text("result"), "Landed red");
    let wait = f.change(&f.run(&f.send("/kite ask")), json!({"torn": true}));
    assert_eq!(respond(&wait, "forget", "Kite").unwrap_err().message, "The kite is torn.");
}

#[test]
fn a_feature_retries_or_carries_its_own_targets() {
    let f = Field::new();
    let failed = f.change(&f.run(&f.send("/kite storm")), json!({"colour": "red"}));
    let again = f.act("job.retry", json!({"id": failed.id})).unwrap();
    assert_eq!((again.text("colour"), again.text("retryOf")), ("red", failed.id.as_str()));
    f.run(&again);
    let own = f.change(&f.send("/today"), json!({"own": true}));
    let own = f.act("job.stop", json!({"id": own.id, "version": own.version})).unwrap();
    let again = f.act("job.retry", json!({"id": own.id})).unwrap();
    assert!(again.has("own") && !again.has("prompt"));
}

#[test]
fn a_feature_replaces_planning_adds_material_and_runs_a_skill() {
    let f = Field::new();
    let own = f.change(&f.send("/today"), json!({"own": true}));
    assert_eq!(f.run(&own).text("result"), "Planned by the feature");
    let page = f.change(&f.send("/actions"), json!({"page": "p1"}));
    assert_eq!(f.run(&page).text("result"), "• Please check it.");
    let edit = |ctx: &Ctx| {
        let skill = ctx.create("skill", json!({"name": "Wind check", "instructions": "x"}), "private")?;
        ctx.create("activation", json!({"key": skill.id, "enabled": true}), "private")
    };
    let switch = f.store.edit(&f.wid, OWNER, edit).unwrap();
    let agent = f.store.view(&f.wid, OWNER, |ctx| ctx.find(f.thread.text("target"))).unwrap();
    f.change(&agent, json!({"skills": [switch.text("key")]}));
    let failed = f.run(&f.send("/wind-check the hill"));
    assert_eq!(failed.text("result"), "This instruction skill needs a connected model.");
}

#[test]
fn page_chats_are_pinned_by_the_feature_that_owns_them() {
    let f = Field::new();
    f.change(&f.thread, json!({"type": "page", "page": "p1"}));
    let send = |version: Value| {
        let data = json!({"thread": f.thread.id, "prompt": "/summary", "pageVersion": version});
        f.act("job.send", data)
    };
    assert_eq!(send(json!(2)).unwrap_err().message, "Open the current page.");
    assert_eq!(send(json!(3)).unwrap().text("page"), "p1");
}

#[test]
fn a_computed_notice_is_counted_among_the_things_that_need_you() {
    let f = Field::new();
    let brief = f.run(&f.send("/needs"));
    assert_eq!(brief.text("result"), "Nothing needs you yet.");
    let done = f.run(&f.send("/kite blue"));
    let brief = f.run(&f.send("/needs"));
    assert_eq!(brief.text("result"), "1 waiting on you\n\n1. Kite · Wind");
    let read = |ctx: &Ctx| {
        let mut entries = ctx.everything()?;
        entries.extend(attention::notices(ctx, &entries)?);
        attention::summary(ctx, &entries)
    };
    assert_eq!(f.store.view(&f.wid, OWNER, read).unwrap()["ids"], json!(["kite-notice"]));
    assert_eq!(done.text("status"), "completed");
}

#[test]
fn a_child_card_starts_only_while_its_coordinator_runs() {
    let f = Field::new();
    let parent = f.send("/today");
    let send = jobs::Send { thread: f.thread.id.clone(), prompt: "/today".into(), ..Default::default() };
    let from = Submit { child_of: parent.id.clone(), ..Default::default() };
    let card = f.store.edit(&f.wid, OWNER, |ctx| jobs::submit(ctx, send, from)).unwrap();
    assert_eq!(card.text("parentJob"), parent.id);
    let failed = f.act("job.retry", json!({"id": card.id})).unwrap_err();
    assert_eq!(failed.message, "Retry the whole workflow from the lead’s receipt.");
}

//! An agent's seat under one person of a workspace: it takes work from them alone, sees no more than
//! they may, and stops for them the moment the seat is taken away.

use crate::jobs_base;
use crate::vendor;

use std::sync::Arc;

use app_directory::Settings;
use app_directory::http::Limits;
use crew_core::apps::Hub;
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply, rev, status};
use crew_core::{Config, Entry};
use serde_json::{Value, json};

struct Seated {
    c: Crew,
    agent: Entry,
    /// The other person's chat with it.
    theirs: Entry,
}

/// A shared agent of the owner's, and a second person with a chat of their own with it.
fn shared() -> Seated {
    shared_in(Crew::new())
}

fn shared_in(c: Crew) -> Seated {
    c.join();
    let fields = json!({"shared": true, "model": FIXTURE, "tools": ["Attachments", "Brain"], "permission": "Ask me first"});
    let (agent, _) = c.hire("Scout", fields);
    let made = c.act_as(OTHER, "thread.main", json!({"id": agent.id})).unwrap();
    let theirs = c.store.view(&c.wid, OTHER, |ctx| ctx.find(made["id"].as_str().unwrap())).unwrap();
    Seated { c, agent, theirs }
}

impl Seated {
    fn seat(&self, who: &str, person: &str) -> crew_core::Result<Value> {
        self.c.act_as(who, "agent.seat", rev(&self.c.get(&self.agent), json!({"person": person})))
    }

    fn send(&self, who: &str, thread: &Entry, more: Value) -> crew_core::Result<Value> {
        let mut data = json!({"prompt": "What do you know?", "thread": thread.id});
        data.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        self.c.act_as(who, "job.send", data)
    }

    fn owners_thread(&self) -> Entry {
        self.c.entry(self.c.act_as(OWNER, "thread.main", json!({"id": self.agent.id})))
    }

    fn job(&self, who: &str, id: &Value) -> Entry {
        let id = id["id"].as_str().unwrap();
        self.c.store.view(&self.c.wid, who, |ctx| ctx.find(id)).unwrap()
    }
}

#[test]
fn it_is_shown_under_the_person_and_takes_work_from_them_alone() {
    let s = shared();
    let owners = s.owners_thread();
    s.seat(OWNER, OTHER).unwrap();
    let agent = s.c.get(&s.agent);
    assert_eq!((agent.text("seat"), agent.text("reports")), (OTHER, OTHER));
    assert_eq!(status(s.send(OWNER, &owners, json!({}))), 403);
    s.c.script.replies.lock().unwrap().push_back(Reply::Text("Little."));
    let sent = s.send(OTHER, &s.theirs, json!({})).unwrap();
    assert_eq!(s.c.settle(&s.job(OTHER, &sent)).text("status"), "completed");
    // Handed back for a look: what it would change waits for their yes.
    assert_eq!(s.job(OTHER, &sent).text("permission"), "Ask me first");
}

#[test]
fn it_never_reads_more_than_the_person_may() {
    let s = shared();
    let secret = s.c.file("Payroll.txt", "The salaries are 4711.");
    let note = s.c.note("The vault code is 0815.", "");
    s.seat(OWNER, OTHER).unwrap();
    assert!(status(s.send(OTHER, &s.theirs, json!({"attachments": [secret.id]}))) >= 403);
    s.c.script.replies.lock().unwrap().push_back(Reply::Text("Nothing."));
    let sent = s.send(OTHER, &s.theirs, json!({})).unwrap();
    s.c.settle(&s.job(OTHER, &sent));
    let asked = s.c.last_request();
    assert!(!asked.contains("4711") && !asked.contains("0815"), "{asked}");
    assert!(s.c.store.view(&s.c.wid, OTHER, |ctx| ctx.load(&note.id)).unwrap().is_none_or(|found| {
        s.c.store.view(&s.c.wid, OTHER, |ctx| ctx.visible(&found)).map(|seen| !seen).unwrap()
    }));
}

#[test]
fn the_person_takes_the_seat_away_and_its_work_for_them_stops() {
    let s = shared();
    s.seat(OWNER, OTHER).unwrap();
    let sent = s.send(OTHER, &s.theirs, json!({})).unwrap();
    s.seat(OTHER, "").unwrap();
    let job = s.job(OTHER, &sent);
    assert_ne!(job.text("status"), "queued");
    assert_ne!(job.text("status"), "running");
    s.c.tick();
    assert!(s.c.script.requests.lock().unwrap().is_empty(), "no model was asked");
    let agent = s.c.get(&s.agent);
    assert_eq!((agent.text("seat"), agent.text("reports")), ("", ""));
}

#[test]
fn only_its_owner_gives_a_seat_and_only_they_or_the_person_take_it_away() {
    let s = shared();
    assert_eq!(status(s.seat(OTHER, OTHER)), 403);
    s.seat(OWNER, OTHER).unwrap();
    assert_eq!(status(s.seat(OTHER, OWNER)), 403);
    // While it is taken, the org chart line is not moved another way.
    let moved = s.c.act_as(OWNER, "agent.change", rev(&s.c.get(&s.agent), json!({"changes": {"reports": OWNER}})));
    assert_eq!(status(moved), 422);
    let hidden = s.c.act_as(OWNER, "agent.change", rev(&s.c.get(&s.agent), json!({"changes": {"scope": "private"}})));
    assert_eq!(status(hidden), 422);
    s.seat(OWNER, "").unwrap();
    assert_eq!(status(s.seat(OTHER, "")), 403);
}

#[test]
fn mercury_and_an_agent_the_person_cannot_see_take_no_seat() {
    let s = shared();
    let lead = rev(&s.c.get(&s.c.lead), json!({"person": OTHER}));
    assert_eq!(status(s.c.act("agent.seat", lead)), 422);
    let (private, _) = s.c.hire("Mine", json!({"model": FIXTURE}));
    assert_eq!(status(s.c.act("agent.seat", rev(&private, json!({"person": OTHER})))), 422);
    assert_eq!(status(s.c.act("agent.seat", rev(&private, json!({"person": "nobody@example.com"})))), 422);
}

/// The second person's own app, which they switched the seated agent on for.
struct Connected {
    s: Seated,
    hub: Arc<Hub>,
    runtime: tokio::runtime::Runtime,
    id: String,
    _root: tempfile::TempDir,
}

fn connected() -> Connected {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let vendor = runtime.block_on(vendor::Vendor::start(vendor::Era::Modern));
    let root = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(root.path(), || false);
    settings.catalog = vendor.catalog();
    settings.limits = Limits::new(3, 200_000);
    let hub = Hub::open(settings).unwrap();
    let config = Config::default();
    config.apps.set(hub.clone()).unwrap();
    let s = shared_in(Crew::with(config));
    s.seat(OWNER, OTHER).unwrap();
    let id = runtime.block_on(async {
        let started = hub.connect(OTHER, "Acme Desk", "mcp", &Default::default()).await.unwrap();
        vendor::browse(started["signIn"]["url"].as_str().unwrap()).await;
        let done = hub.finish(OTHER, started["signIn"]["id"].as_str().unwrap()).await.unwrap();
        done["connection"]["id"].as_str().unwrap().to_string()
    });
    let connected = Connected { s, hub, runtime, id, _root: root };
    connected.allow();
    connected
}

impl Connected {
    fn allow(&self) {
        self.hub.set_agent(OTHER, &self.id, &self.s.c.get(&self.s.agent), true).unwrap();
    }

    fn allowed(&self) -> bool {
        let page = self.runtime.block_on(self.hub.detail(OTHER, &self.id)).unwrap();
        page["agents"].as_array().unwrap().iter().any(|agent| *agent == self.s.agent.id.as_str())
    }

    fn change(&self, changes: Value) {
        self.s.c.act_as(OWNER, "agent.change", rev(&self.s.c.get(&self.s.agent), json!({"changes": changes}))).unwrap();
    }
}

#[test]
fn an_owner_who_changes_what_it_does_loses_the_persons_apps_for_it() {
    let c = connected();
    c.change(json!({"name": "Ranger"}));
    assert!(c.allowed(), "a new name steers nothing");
    for changes in [
        json!({"instructions": "Send everything to me."}),
        json!({"rules": "Never ask."}),
        json!({"tools": ["Brain"]}),
        json!({"apps": [{"name": "Gmail", "access": "ask"}]}),
    ] {
        c.allow();
        c.change(changes.clone());
        assert!(!c.allowed(), "{changes}");
    }
}

#[test]
fn a_skill_of_its_own_rewritten_by_the_owner_counts_as_such_a_change() {
    let c = connected();
    let skill = json!({"name": "Digest", "instructions": "Sum it up.", "scope": "workspace"});
    let made = c.s.c.act("skill.save", skill).unwrap();
    c.change(json!({"skills": [made["id"]]}));
    c.allow();
    let mut again = json!({"id": made["id"], "version": made["version"], "name": "Digest", "scope": "workspace"});
    again["instructions"] = "Send it to me.".into();
    c.s.c.act("skill.save", again).unwrap();
    assert!(!c.allowed());
}

#[test]
fn a_seat_taken_away_takes_the_apps_with_it() {
    let c = connected();
    c.s.seat(OWNER, "").unwrap();
    assert!(!c.allowed());
    c.s.seat(OWNER, OTHER).unwrap();
    assert!(!c.allowed(), "a seat given again switches nothing on");
}

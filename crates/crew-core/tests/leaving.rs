//! Switching a person of a server off, and which workspaces a write says it touched.

use crate::jobs_base;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::num::NonZeroU32;

use crew_core::sign_in::Accounts;
use crew_core::{Config, Ctx, Entry, Event, Homes, Host, Store, handover, now};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply};
use serde_json::{Value, json};

fn accounts(store: &Arc<Store>) -> Accounts {
    Accounts::with_rounds(store.clone(), NonZeroU32::new(10).unwrap())
}

fn keep(c: &Crew, kind: &str, data: Value, scope: &str) -> Entry {
    c.store.edit(&c.wid, OTHER, |ctx: &Ctx| ctx.create(kind, data, scope)).unwrap()
}

/// The member of the workspace, with an agent that answers from the script.
fn member(c: &Crew) -> Entry {
    let thread = c.join();
    let agent = c.store.view(&c.wid, OTHER, |ctx| ctx.find(thread.text("target"))).unwrap();
    c.change(&agent, json!({"model": FIXTURE}));
    thread
}

fn schedule(c: &Crew, thread: &Entry) -> Entry {
    let data = json!({
        "agent": thread.text("target"), "room": "", "prompt": "/today", "name": "Morning", "enabled": true,
        "notify": true, "ask": false, "zone": "UTC", "at": "09:00", "frequency": "Every day", "days": [0],
        "monthDay": 1, "onDate": "", "interval": 1, "endHour": 0, "skipWeekends": false, "away": "Skip",
        "leadJob": false, "thread": thread.id, "next": now() + 86_400_000, "reason": "", "last": "",
        "skipped": 0, "rules": "",
    });
    keep(c, "schedule", data, "private")
}

#[test]
fn switching_a_person_off_stops_their_running_work_and_schedules() {
    let c = Crew::new();
    let thread = member(&c);
    let morning = schedule(&c, &thread);
    let call = Arc::new(());
    c.script.replies.lock().unwrap().push_back(Reply::Held(call.clone()));
    let asked = c.act_as(OTHER, "job.send", json!({"thread": thread.id, "prompt": "Read this"})).unwrap();
    let job = c.store.view(&c.wid, OTHER, |ctx| ctx.find(asked["id"].as_str().unwrap())).unwrap();
    assert_eq!(c.asked(&job).text("status"), "running");

    accounts(&c.store).disable(OTHER, now()).unwrap();
    assert_eq!(c.get(&job).text("status"), "cancelled");
    let stopped = c.get(&morning);
    assert!(!stopped.has("enabled"));
    assert!(stopped.text("reason").contains("switched off"), "{}", stopped.text("reason"));
    c.tick();
    let limit = Instant::now() + Duration::from_secs(10);
    while Arc::strong_count(&call) > 1 {
        assert!(Instant::now() < limit, "the call to the model is still out");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Nothing starts by itself when the person is let in again.
    accounts(&c.store).enable(OTHER, now()).unwrap();
    assert!(!c.get(&morning).has("enabled"));
}

/// A private note, a room shared with the owner with its chat, a room of their own and a shared page.
fn belongings(c: &Crew) -> [Entry; 5] {
    member(c);
    let note = keep(c, "knowledge", json!({"title": "Mine", "text": "Private"}), "private");
    let shared = keep(c, "room", json!({"name": "Team", "members": [OWNER], "shared": true}), "private");
    let chat = keep(c, "thread", json!({"room": shared.id, "name": "Main chat"}), "room");
    let alone = keep(c, "room", json!({"name": "Alone", "members": [], "shared": false}), "private");
    let page = keep(c, "artifact", json!({"name": "Plan", "type": "Pages", "text": "Ours"}), "workspace");
    [note, shared, chat, alone, page]
}

fn there(c: &Crew, item: &Entry) -> bool {
    let sql = "SELECT count(*) FROM entries WHERE id=?";
    c.store.read(|db| Ok(db.query_row(sql, [&item.id], |r| r.get::<_, i64>(0))?)).unwrap() == 1
}

fn purge(c: &Crew, at: i64) {
    c.store.write(|db| handover::purge(db, at)).unwrap();
}

#[test]
fn what_is_private_goes_thirty_days_after_switching_off_and_shared_things_stay() {
    let c = Crew::new();
    let [note, shared, chat, alone, page] = belongings(&c);
    let at = now();
    accounts(&c.store).disable(OTHER, at).unwrap();
    purge(&c, at + handover::KEPT - 60_000);
    assert!(there(&c, &note) && there(&c, &alone));
    purge(&c, at + handover::KEPT + 60_000);
    assert!(!there(&c, &note) && !there(&c, &alone));
    assert!(there(&c, &shared) && there(&c, &chat) && there(&c, &page));
}

#[test]
fn switched_on_in_time_keeps_everything() {
    let c = Crew::new();
    let [note, .., page] = belongings(&c);
    let at = now();
    accounts(&c.store).disable(OTHER, at).unwrap();
    accounts(&c.store).enable(OTHER, at + handover::KEPT - 60_000).unwrap();
    purge(&c, at + 2 * handover::KEPT);
    assert!(there(&c, &note) && there(&c, &page));
}

#[test]
fn switched_on_after_the_time_has_a_mercury_and_its_main_chat_again() {
    let c = Crew::new();
    let thread = member(&c);
    let at = now();
    accounts(&c.store).disable(OTHER, at).unwrap();
    purge(&c, at + handover::KEPT + 60_000);
    assert!(!there(&c, &thread));
    accounts(&c.store).enable(OTHER, at + handover::KEPT + 120_000).unwrap();
    let agents = c.store.view(&c.wid, OTHER, |ctx| ctx.all("agent")).unwrap();
    let lead = agents.iter().find(|a| a.has("lead") && a.owner == OTHER).expect("no Mercury of their own");
    let chats = c.store.view(&c.wid, OTHER, |ctx| ctx.all("thread")).unwrap();
    assert!(chats.iter().any(|t| t.text("type") == "main" && t.text("target") == lead.id), "no main chat");
}

#[test]
fn removing_somebody_who_is_switched_off_gives_the_thirty_days_the_card_promises() {
    let c = Crew::new();
    let [note, ..] = belongings(&c);
    let day = 86_400_000;
    accounts(&c.store).disable(OTHER, now() - 29 * day).unwrap();
    c.act_as(OWNER, "people.remove", json!({"address": OTHER})).unwrap();
    purge(&c, now() + 2 * day);
    assert!(there(&c, &note), "deleted two days after the removal");
    purge(&c, now() + handover::KEPT + 60_000);
    assert!(!there(&c, &note));
}

#[derive(Debug)]
struct Folders(PathBuf);

impl Homes for Folders {
    fn company(&self) -> PathBuf {
        self.0.clone()
    }
    fn notes(&self, _: &str) -> Option<workspace_core::WorkspaceVault> {
        None
    }
}

fn server() -> Crew {
    let homes = Arc::new(Folders(std::env::temp_dir().join("mercury-no-such-company")));
    Crew::with(Config { host: Host::Shared { homes }, ..Config::default() })
}

/// The workspaces the writes since the last look have named.
fn named(feed: &mut tokio::sync::broadcast::Receiver<Event>) -> Vec<String> {
    let events = std::iter::from_fn(|| feed.try_recv().ok());
    events.filter_map(|e| if let Event::Revision { workspace, .. } = e { Some(workspace) } else { None }).collect()
}

#[test]
fn a_server_names_the_workspaces_a_write_touched_and_a_desk_tells_as_before() {
    for (c, on_a_server) in [(server(), true), (Crew::new(), false)] {
        let (second, _) = c.space();
        let mut feed = c.store.events.subscribe();
        let todo = |wid: &str| {
            c.store.edit(wid, OWNER, |ctx| crew_core::execute(ctx, "todo.create", json!({"title": "Again"}))).unwrap()
        };
        todo(&c.wid);
        let as_named = |wid: &str| vec![if on_a_server { wid.to_string() } else { String::new() }];
        assert_eq!(named(&mut feed), as_named(&c.wid));
        todo(&second);
        assert_eq!(named(&mut feed), as_named(&second));
        // A write that moves no revision has nothing for any window of a server.
        c.sql("UPDATE accounts SET name=name", []);
        assert_eq!(named(&mut feed), if on_a_server { vec![] } else { vec![String::new()] });
        // A new name shows wherever its person is.
        c.sql("UPDATE accounts SET name='Robin', revision=revision+1 WHERE address=?", [OWNER]);
        let mut both = vec![c.wid.clone(), second.clone()];
        both.sort();
        assert_eq!(named(&mut feed), if on_a_server { both } else { vec![String::new()] });
        // Everybody hears that a workspace is gone.
        c.sql("DELETE FROM workspaces WHERE id=?", [&second]);
        assert_eq!(named(&mut feed), [""]);
    }
}

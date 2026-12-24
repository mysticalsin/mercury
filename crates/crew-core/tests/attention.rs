//! A person can rank only their own outstanding decisions, without deciding them.

use crate::jobs_base;

use crew_core::{Entry, now};
use jobs_base::{Crew, OTHER, OWNER, rev, status};
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;

/// Three drafts waiting for review, oldest first. The second belongs to another agent.
fn waiting() -> (Crew, [Entry; 3], Entry) {
    let c = Crew::new();
    let (_, writer) = c.hire("Writer", json!({}));
    let threads = [c.main.clone(), writer, c.main.clone()];
    let names = ["First", "Second", "Third"];
    let jobs = std::array::from_fn(|i| draft(&c, names[i], &threads[i]));
    // A fixed order, whatever the clock resolution.
    for (i, job) in jobs.iter().enumerate() {
        c.sql("UPDATE entries SET updated=? WHERE id=?", (now() - 3000 + i as i64 * 100, &job.id));
    }
    let writer = threads[1].clone();
    (c, jobs, writer)
}

fn draft(c: &Crew, name: &str, thread: &Entry) -> Entry {
    c.advance(&c.send_with(&format!("/draft {name} | Text"), json!({"thread": thread.id})))
}

fn ids(items: &[&Entry]) -> Value {
    items.iter().map(|i| i.id.as_str()).collect()
}

fn weights(c: &Crew) -> Value {
    let read = |db: &rusqlite::Connection| Ok(db.query_row("SELECT weights FROM attention_order", [], |r| r.get(0))?);
    let text: String = c.store.read(read).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn move_to(c: &Crew, item: &Entry, position: usize, seen: &Value) -> crew_core::Result<Value> {
    let data = json!({"id": item.id, "position": position, "previous": seen["ids"], "version": seen["version"]});
    c.act("attention.move", data)
}

#[test]
fn positions_last_a_day_and_the_preference_survives_until_reset() {
    let (c, [a, b, third], _) = waiting();
    assert_eq!(c.inbox(OWNER)["ids"], ids(&[&third, &b, &a]));
    move_to(&c, &b, 0, &c.inbox(OWNER)).unwrap();
    let later = draft(&c, "Fourth", &c.main);
    let pinned = c.inbox(OWNER);
    assert_eq!(pinned["ids"], ids(&[&b, &third, &a, &later]));
    assert_eq!(pinned["learned"], true);
    let expires = pinned["expires"].as_i64().unwrap();
    assert!(expires > now() + DAY - 5000);
    c.worker.tick(expires + 1).unwrap();
    let current = c.inbox(OWNER);
    assert_eq!(current["expires"], 0);
    assert_eq!(current["version"], pinned["version"].as_i64().unwrap() + 1);
    assert_eq!(current["ids"], ids(&[&b, &later, &third, &a]));
    c.act("attention.reset", json!({"version": current["version"]})).unwrap();
    let reset = c.inbox(OWNER);
    assert_eq!(reset["ids"], ids(&[&later, &third, &b, &a]));
    assert_eq!(reset["learned"], false);
    assert!([a, b, third, later].iter().all(|job| c.get(job).text("wait") == "approval"));
}

#[test]
fn stale_and_foreign_moves_change_nothing() {
    let (c, [a, b, third], _) = waiting();
    c.join();
    let origin = c.inbox(OWNER);
    assert_eq!(c.inbox(OTHER)["ids"], json!([]));
    let foreign = json!({"id": a.id, "position": 0, "previous": [], "version": 0});
    assert_eq!(status(c.act_as(OTHER, "attention.move", foreign)), 422);
    move_to(&c, &a, 0, &origin).unwrap();
    assert_eq!(status(move_to(&c, &third, 1, &origin)), 409);
    let seen = c.inbox(OWNER);
    c.respond(&c.get(&third), "deny", json!({})).unwrap();
    assert_eq!(status(move_to(&c, &a, 1, &seen)), 409);
    let seen = c.inbox(OWNER);
    assert_eq!(seen["ids"], ids(&[&a, &b]));
    assert_eq!(status(move_to(&c, &a, 2, &seen)), 422);
    assert_eq!(status(c.act("attention.reset", json!({"version": origin["version"]}))), 409);
    assert_eq!(c.get(&a).version, a.version);
    assert_eq!(c.inbox(OTHER)["version"], 0);
}

#[test]
fn a_source_preference_is_bounded_and_direct_requests_come_before_scheduled_ones() {
    let (c, [a, b, third], _) = waiting();
    // Third and First share an agent, so swapping them raises the same source every time.
    for _ in 0..5 {
        let seen = c.inbox(OWNER);
        let ids: Vec<&str> = seen["ids"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        let at = |job: &Entry| ids.iter().position(|id| *id == job.id).unwrap();
        let (upper, lower) = if at(&a) < at(&third) { (&a, &third) } else { (&third, &a) };
        move_to(&c, lower, at(upper), &seen).unwrap();
    }
    assert_eq!(weights(&c), json!({third.text("agent"): 3}));
    c.act("attention.reset", json!({"version": c.inbox(OWNER)["version"]})).unwrap();
    move_to(&c, &b, 0, &c.inbox(OWNER)).unwrap();
    c.sql("UPDATE attention_order SET positions='[]'", []);
    assert_eq!(weights(&c), json!({b.text("agent"): 1}));
    let schedule = c.schedule("/draft Weekly | Review");
    let routine = c.advance(&c.occurrence(&schedule, None));
    c.sql("UPDATE entries SET created=created-? WHERE id=?", (DAY + 1000, &b.id));
    assert_eq!(c.inbox(OWNER)["ids"], ids(&[&third, &a, &b, &routine]));
}

#[test]
fn a_room_gate_moves_from_the_owner_to_the_requester() {
    let c = Crew::new();
    c.join();
    let (a, _) = c.hire("Reader", json!({"shared": true}));
    let (_, thread) = c.room(&[&a]);
    let data = json!({"thread": thread.id, "prompt": "/page Summary | Text"});
    let gate = c.entry(c.act_as(OTHER, "job.send", data));
    assert_eq!((c.inbox(OWNER)["ids"].clone(), c.inbox(OTHER)["ids"].clone()), (ids(&[&gate]), json!([])));
    let brief = c.advance(&c.send("/needs"));
    assert_eq!(brief.text("result"), "1 waiting on you\n\n1. Room access · Reader");
    c.act("job.respond", rev(&gate, json!({"choice": "approve"}))).unwrap();
    c.advance(&gate);
    assert_eq!((c.inbox(OWNER)["ids"].clone(), c.inbox(OTHER)["ids"].clone()), (json!([]), ids(&[&gate])));
}

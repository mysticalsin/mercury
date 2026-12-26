//! The local limit belongs to the person running the work on this database.

use crate::jobs_base;

use crew_core::{Entry, jobs, queueing};
use jobs_base::{Crew, OTHER, OWNER, rev};
use serde_json::{Value, json};

fn threads(c: &Crew, count: usize) -> Vec<Entry> {
    (0..count).map(|i| c.hire(&format!("Analyst {i}"), json!({})).1).collect()
}

fn today(c: &Crew, thread: &Entry) -> Entry {
    c.send_with("/today", json!({"thread": thread.id}))
}

fn statuses(c: &Crew, jobs: &[Entry]) -> Vec<String> {
    jobs.iter().map(|job| c.get(job).text("status").to_string()).collect()
}

fn queued(snapshot: &Value) -> Vec<(String, String)> {
    let jobs = snapshot["entries"].as_array().unwrap().iter().filter(|e| e["kind"] == "job");
    jobs.filter_map(|j| Some((j["id"].as_str()?.into(), j["queuedFor"].as_str()?.into()))).collect()
}

#[test]
fn three_run_across_workspaces_beside_an_independent_peer() {
    let mut c = Crew::new();
    let peer_thread = c.join();
    let (space, elsewhere) = c.space();
    let mut first = vec![today(&c, &c.main)];
    first.extend(threads(&c, 2).iter().map(|t| today(&c, t)));
    let send = jobs::Send { thread: elsewhere.id.clone(), prompt: "/today".into(), ..Default::default() };
    let fourth = c.store.edit(&space, OWNER, |ctx| jobs::submit(ctx, send, Default::default())).unwrap();
    let data = json!({"thread": peer_thread.id, "prompt": "/today"});
    let peer = c.act_as(OTHER, "job.send", data).unwrap();
    let peer = c.store.view(&c.wid, OTHER, |ctx| ctx.find(peer["id"].as_str().unwrap())).unwrap();
    c.tick();
    assert_eq!(statuses(&c, &first), ["running"; 3]);
    assert_eq!(c.get(&peer).text("status"), "running");
    assert_eq!(queued(&c.snapshot(&space, OWNER)), [(fourth.id.clone(), "capacity".into())]);
    assert!(!c.get(&fourth).has("queuedFor"));
    c.restart();
    c.tick();
    assert_eq!(c.get(&fourth).text("status"), "running");
    assert_eq!(statuses(&c, &first), ["completed"; 3]);
    assert_eq!(c.get(&peer).text("status"), "completed");
}

#[test]
fn the_oldest_eligible_job_starts_and_a_waiting_decision_frees_its_slot() {
    let c = Crew::new();
    let first = c.send("/page Notes | Please review");
    let second = c.send("/today");
    let others: Vec<Entry> = threads(&c, 5).iter().map(|t| today(&c, t)).collect();
    c.tick();
    assert_eq!(statuses(&c, &[first.clone(), second.clone()]), ["running", "queued"]);
    assert_eq!(statuses(&c, &others), ["running", "running", "queued", "queued", "queued"]);
    let reasons = queued(&c.snapshot(&c.wid, OWNER));
    assert!(reasons.contains(&(second.id.clone(), "chat".into())));
    assert!(reasons.contains(&(others[4].id.clone(), "capacity".into())));
    c.tick();
    assert_eq!(statuses(&c, &[first.clone(), second.clone()]), ["waiting", "running"]);
    assert_eq!(statuses(&c, &others), ["completed", "completed", "running", "running", "queued"]);
    c.act("job.stop", rev(&c.get(&others[4]), json!({}))).unwrap();
    assert_eq!(c.get(&others[4]).text("status"), "cancelled");
    c.tick();
    assert_eq!(c.get(&first).text("status"), "waiting");
    assert!(c.items("artifact").is_empty());
}

#[test]
fn a_local_room_uses_its_hosts_capacity_and_keeps_the_requester_as_owner() {
    let c = Crew::new();
    c.join();
    let (reader, _) = c.hire("Reader", json!({"shared": true}));
    let (_, thread) = c.room(&[&reader]);
    let busy: Vec<Entry> = threads(&c, 3).iter().map(|t| today(&c, t)).collect();
    let job = c.entry(c.act_as(OTHER, "job.send", json!({"thread": thread.id, "prompt": "/today"})));
    c.act("job.respond", rev(&job, json!({"choice": "approve"}))).unwrap();
    c.tick();
    assert_eq!(c.get(&job).text("status"), "queued");
    let seen = c.snapshot(&c.wid, OTHER);
    assert_eq!(queued(&seen), [(job.id.clone(), "room".into())]);
    let ids: Vec<&str> = seen["entries"].as_array().unwrap().iter().filter_map(|e| e["id"].as_str()).collect();
    assert!(busy.iter().all(|hidden| !ids.contains(&hidden.id.as_str())));
    let done = c.advance(&job);
    assert_eq!((done.text("status"), done.owner.as_str()), ("completed", OTHER));
}

#[test]
fn one_chat_accepts_a_long_queue_and_each_turn_can_be_stopped() {
    let c = Crew::new();
    let queue: Vec<Entry> = (0..23).map(|_| c.send("/today")).collect();
    c.tick();
    c.act("job.stop", rev(&queue[1], json!({}))).unwrap();
    c.tick();
    assert_eq!(statuses(&c, &queue[..4]), ["completed", "cancelled", "running", "queued"]);
    assert_eq!(c.get(&queue[1]).int("started"), 0);
    queue.iter().for_each(|_| c.tick());
    assert_eq!(statuses(&c, &queue).iter().filter(|s| *s == "completed").count(), 22);
}

#[test]
fn a_lower_saved_ceiling_holds_until_it_is_reset() {
    let c = Crew::new();
    c.sql("UPDATE workspaces SET options=? WHERE id=?", (r#"{"parallel":1}"#, &c.wid));
    let tasks: Vec<Entry> = threads(&c, 4).iter().map(|t| today(&c, t)).collect();
    c.tick();
    assert_eq!(statuses(&c, &tasks), ["running", "queued", "queued", "queued"]);
    c.sql("UPDATE workspaces SET options=? WHERE id=?", (r#"{"parallel":3}"#, &c.wid));
    c.tick();
    assert_eq!(statuses(&c, &tasks), ["completed", "running", "running", "running"]);
}

#[test]
fn a_card_fails_when_its_coordinator_is_gone() {
    let c = Crew::new();
    let parent = c.change(&c.send("/today"), json!({"status": "completed"}));
    let card = c.change(&c.send("/today"), json!({"parentJob": parent.id}));
    c.tick();
    let card = c.get(&card);
    assert_eq!((card.text("status"), card.text("result")), ("failed", "The room stopped working on this card."));
}

#[test]
fn a_coordinator_holds_its_chat_for_its_own_cards_without_using_a_slot() {
    let c = Crew::new();
    let parent = c.send("/today");
    let parent = c.change(&parent, json!({"status": "running", "phase": "coordinate"}));
    let next = c.send("/today");
    let cards: Vec<Entry> = (0..4).map(|_| c.change(&c.send("/today"), json!({"parentJob": parent.id}))).collect();
    let all = cards.iter().chain([&next]).map(|job| job.id.clone()).collect();
    let start = || c.store.write(|db| queueing::start(db, &c.store.config, &all)).unwrap();
    start();
    assert_eq!(statuses(&c, &cards), ["running", "running", "running", "queued"]);
    assert_eq!(c.get(&next).text("status"), "queued");
    assert_eq!(queued(&c.snapshot(&c.wid, OWNER)), [(next.id.clone(), "chat".into())]);
    for job in [&parent, &cards[0], &cards[1], &cards[2]] {
        c.change(job, json!({"status": "completed"}));
    }
    start();
    assert_eq!(c.get(&cards[3]).text("result"), "The room stopped working on this card.");
    assert_eq!(c.get(&next).text("status"), "running");
}

#[test]
fn tenant_concurrent_job_quota_caps_running_across_users_without_dropping_queue() {
    let c = Crew::new();
    let peer_thread = c.join();
    c.sql("UPDATE tenant_quotas SET max_concurrent_jobs=2 WHERE tenant_id='tnt_local'", ());
    let mut own = vec![today(&c, &c.main)];
    own.extend(threads(&c, 1).iter().map(|t| today(&c, t)));
    let peer_res = c.act_as(OTHER, "job.send", json!({"thread": peer_thread.id, "prompt": "/today"})).unwrap();
    let peer = c.store.view(&c.wid, OTHER, |ctx| ctx.find(peer_res["id"].as_str().unwrap())).unwrap();
    c.tick();
    assert_eq!(statuses(&c, &own), ["running", "running"]);
    assert_eq!(c.get(&peer).text("status"), "queued");
    c.tick();
    assert_eq!(statuses(&c, &own), ["completed", "completed"]);
    assert_eq!(c.get(&peer).text("status"), "running");
}

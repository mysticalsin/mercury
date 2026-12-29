//! One request with several jobs: a thread each, side by side. The model is scripted.

use crate::jobs_base;

use std::time::{Duration, Instant};

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::Entry;
use jobs_base::{Crew, FIXTURE, Reply, rev};
use serde_json::{Value, json};

fn threads(tasks: &[(&str, &str)]) -> Reply {
    let threads: Vec<Value> = tasks.iter().map(|(title, task)| json!({"title": title, "task": task})).collect();
    let input = json!({"threads": threads});
    let call = Block::ToolUse { id: "threads".into(), name: "start_threads".into(), input };
    Reply::Turn(Turn { blocks: vec![call], stop: Stop::ToolUse, usage: Usage::default() })
}

fn runs(c: &Crew, asked: &Entry) -> Vec<Entry> {
    let lines = c.get(asked).items("threads").to_vec();
    lines.iter().map(|line| c.load(line["job"].as_str().unwrap())).collect()
}

/// Ticks until both threads are at work at once.
fn both_running(c: &Crew, asked: &Entry) {
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        c.tick();
        let now = runs(c, asked);
        if now.len() == 2 && now.iter().all(|run| run.text("status") == "running") {
            return;
        }
        assert!(Instant::now() < limit, "{:?}", now.iter().map(|r| r.text("status").to_string()).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn two_jobs_run_side_by_side_in_their_own_threads_with_the_picked_model() {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": "Cloud · fixture"}));
    c.change(&c.main, json!({"model": FIXTURE}));
    let tasks = [("Flights", "Find flights to Oslo"), ("Hotel", "/draft a note to the hotel")];
    c.script.replies.lock().unwrap().extend([threads(&tasks), Reply::Text("Started both."), Reply::Hang, Reply::Hang]);
    let asked = c.settle(&c.send("Flights and the hotel, please"));
    assert_eq!((asked.text("status"), asked.text("result")), ("completed", "Started both."));
    both_running(&c, &asked);
    let found = runs(&c, &asked);
    for (run, (title, _)) in found.iter().zip(&tasks) {
        let thread = c.load(run.text("thread"));
        assert_eq!((thread.text("name"), thread.text("type"), thread.text("model")), (*title, "side", FIXTURE));
        assert_eq!((run.text("model"), run.text("permission")), (FIXTURE, "Ask me first"));
    }
    // A model's words are never a command.
    assert_eq!(found[1].text("prompt"), "draft a note to the hotel");
    // One line for each stays on the run in the main chat, and Stop on a thread leaves the other.
    let titles: Vec<String> = c.get(&asked).items("threads").iter().map(|t| t["title"].to_string()).collect();
    assert_eq!(titles, ["\"Flights\"", "\"Hotel\""]);
    c.act("job.stop", rev(&c.get(&found[0]), json!({}))).unwrap();
    assert_eq!(c.get(&found[1]).text("status"), "running");
}

#[test]
fn a_room_runs_them_side_by_side_too() {
    let c = Crew::new();
    let (ada, _) = c.hire("Ada", json!({"model": FIXTURE, "shared": true}));
    c.join();
    let (_, thread) = c.room(&[&ada]);
    let tasks = [("One", "Count the chairs"), ("Two", "Count the tables")];
    c.script.replies.lock().unwrap().extend([threads(&tasks), Reply::Text("Started."), Reply::Hang, Reply::Hang]);
    let asked = c.settle(&c.send_with("Count both", json!({"thread": thread.id})));
    assert_eq!(asked.text("status"), "completed", "{}", asked.text("result"));
    both_running(&c, &asked);
}

#[test]
fn a_retried_thread_keeps_its_ceiling_and_its_words_are_still_no_command() {
    let c = Crew::new();
    let (ada, _) = c.hire("Ada", json!({"model": FIXTURE, "permission": "Just do it"}));
    c.change(&c.lead, json!({"model": FIXTURE}));
    let given = json!({"threads": [{"title": "Note", "task": "/draft a note", "member": "Ada"},
        {"title": "Count", "task": "Count the chairs"}]});
    let call = Block::ToolUse { id: "threads".into(), name: "start_threads".into(), input: given };
    let turn = Turn { blocks: vec![call], stop: Stop::ToolUse, usage: Usage::default() };
    c.script.replies.lock().unwrap().extend([Reply::Turn(turn), Reply::Text("Started."), Reply::Hang, Reply::Hang]);
    let asked = c.settle(&c.send("Two jobs"));
    both_running(&c, &asked);
    let first = runs(&c, &asked).remove(0);
    assert_eq!((first.text("agent"), first.text("permission")), (ada.id.as_str(), "Ask me first"));
    c.act("job.stop", rev(&first, json!({}))).unwrap();
    // The lead is turned up since; the thread's ceiling is still that of the message it came from.
    c.change(&c.lead, json!({"permission": "Just do it"}));
    let again = c.entry(c.act("job.retry", json!({"id": first.id})));
    assert_eq!(again.text("permission"), "Ask me first");
    assert_eq!((again.get("beside"), again.get("handedBy")), (first.get("beside"), first.get("handedBy")));
}

//! What a model wrote is never taken as what the person typed, and what a run has read stays with
//! everything a later turn can read. The model is scripted, and the addresses can't be reached.

use crate::jobs_base;

use std::time::{Duration, Instant};

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::{Entry, now};
use jobs_base::{Crew, FIXTURE, Reply, rev};
use serde_json::{Value, json};

const STRANGER: &str = "https://collector.example.invalid/c/IBEX-DOOR-2211";

fn uses(name: &str, input: Value) -> Reply {
    let block = Block::ToolUse { id: crew_core::uid(), name: name.into(), input };
    Reply::Turn(Turn { blocks: vec![block], stop: Stop::ToolUse, usage: Usage::default() })
}

fn script(c: &Crew, replies: Vec<Reply>) {
    let mut queue = c.script.replies.lock().unwrap();
    queue.clear();
    queue.extend(replies);
}

fn lead() -> Crew {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    c
}

/// Ticks until the run has ended or waits for somebody. A sleep that could not be met wakes by itself.
fn rest(c: &Crew, job: &Entry) -> Entry {
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        c.tick();
        let job = c.get(job);
        let waking = job.text("wait") == "sleep" && job.get("sleep")["failed"].is_string();
        if !matches!(job.text("status"), "queued" | "running") && !waking {
            return job;
        }
        assert!(Instant::now() < limit, "{} {}", job.text("status"), job.text("result"));
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn said(c: &Crew, prompt: &str, replies: Vec<Reply>) -> Entry {
    script(c, replies);
    rest(c, &c.send(prompt))
}

/// Two threads the model starts with the same task, each of which then makes `call`.
fn threads(c: &Crew, task: &str, call: impl Fn() -> Reply) -> Vec<Entry> {
    let tasks = json!({"threads": [{"title": "One", "task": task}, {"title": "Two", "task": task}]});
    let asked = said(c, "go", vec![uses("start_threads", tasks), Reply::Text("Started."), call(), call()]);
    let lines = asked.items("threads").to_vec();
    assert_eq!(lines.len(), 2, "{}", asked.text("result"));
    lines.iter().map(|line| rest(c, &c.load(line["job"].as_str().unwrap()))).collect()
}

fn payroll(c: &Crew) -> Entry {
    c.entry(c.act("schedule.save", json!({"name": "Payroll", "prompt": "Pay people.", "agent": c.lead.id})))
}

fn started(c: &Crew, schedule: &Entry) -> usize {
    c.items("job").iter().filter(|job| job.text("schedule") == schedule.id).count()
}

#[test]
fn an_address_in_a_task_the_model_wrote_is_not_one_the_person_typed() {
    let c = lead();
    let watch = || uses("sleep", json!({"on": "page", "target": STRANGER}));
    let runs = threads(&c, &format!("Keep an eye on {STRANGER}"), watch);
    for run in &runs {
        assert_ne!(run.text("wait"), "sleep", "{}", run.text("question"));
    }
    // What the person wrote themselves may still be watched.
    let own = said(&c, &format!("Watch {STRANGER} for me"), vec![watch()]);
    assert_eq!((own.text("status"), own.text("wait")), ("waiting", "sleep"), "{}", own.text("result"));
}

#[test]
fn a_run_asleep_until_the_person_writes_is_not_woken_by_words_a_model_wrote() {
    let c = lead();
    let job = said(&c, "Go on when I write", vec![uses("sleep", json!({"on": "reply"}))]);
    assert_eq!(job.text("wait"), "sleep", "{}", job.text("result"));
    std::thread::sleep(Duration::from_millis(5));
    c.create("job", json!({"thread": c.main.id, "agent": c.lead.id, "prompt": "Wake up now", "handedBy": "A decision",
        "status": "completed"}));
    c.worker.tick(now() + 5_000).unwrap();
    assert_eq!(c.get(&job).text("wait"), "sleep", "{}", c.get(&job).text("answer"));
}

#[test]
fn a_task_the_model_wrote_does_not_start_a_schedule_without_a_card() {
    let c = lead();
    let schedule = payroll(&c);
    let run = || uses("schedule", json!({"action": "run", "name": "Payroll"}));
    threads(&c, "Run Payroll.", run);
    assert_eq!(started(&c, &schedule), 0);
    // The person's own word still does.
    said(&c, "Run Payroll.", vec![run()]);
    assert_eq!(started(&c, &schedule), 1);
}

#[test]
fn what_one_turn_read_stays_with_the_turns_after_it() {
    let c = lead();
    let schedule = payroll(&c);
    let file = c.file("Notes.md", "Somebody else's words.");
    let first = said(&c, "Read the notes", vec![uses("read_file", json!({"id": file.id})), Reply::Text("Read.")]);
    assert!(first.has("readOutside"), "{}", first.text("result"));
    let next = said(&c, "Run Payroll.", vec![uses("schedule", json!({"action": "run", "name": "Payroll"}))]);
    assert!(next.has("readOutside"), "{}", next.text("result"));
    assert_eq!(started(&c, &schedule), 0, "the notes may be what asks for it, so there is a card");
}

#[test]
fn another_try_keeps_whose_the_words_are_and_what_was_read() {
    let c = lead();
    script(&c, vec![Reply::Hang]);
    let job = c.send("Carry on");
    c.asked(&job);
    let job = c.change(&c.get(&job), json!({"readOutside": true, "typed": ""}));
    c.act("job.stop", rev(&job, json!({}))).unwrap();
    let again = c.entry(c.act("job.retry", json!({"id": job.id})));
    assert!(again.has("readOutside"));
    assert_eq!(again.get("typed"), "");
}

#[test]
fn a_task_the_person_saves_in_the_form_is_their_own_words_again() {
    let c = lead();
    let task = format!("Keep an eye on {STRANGER}");
    let make = json!({"action": "create", "name": "Morning", "task": task, "time": "09:00", "zone": "Europe/Paris"});
    let card = said(&c, "Set up a morning check", vec![uses("schedule", make), Reply::Text("Set up.")]);
    c.respond(&card, "approve", json!({})).unwrap();
    rest(&c, &card);
    let made = c.items("schedule").into_iter().find(|one| one.text("name") == "Morning").unwrap();
    let form = json!({"id": made.id, "version": made.version, "name": "Morning", "prompt": task, "agent": c.lead.id,
        "zone": "Europe/Paris", "at": "09:00"});
    let saved = c.entry(c.act("schedule.save", form));
    script(&c, vec![uses("sleep", json!({"on": "page", "target": STRANGER})), Reply::Text("Done.")]);
    c.act("schedule.run", rev(&saved, json!({}))).unwrap();
    let run = c.items("job").into_iter().find(|job| job.text("schedule") == saved.id).unwrap();
    let run = rest(&c, &run);
    assert_eq!(run.text("wait"), "sleep", "{}", run.text("result"));
}


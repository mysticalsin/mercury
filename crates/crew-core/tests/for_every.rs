//! "Do this for every ...": the list, the ticks, one example, then the rest. The model is scripted.

use crate::jobs_base;

use std::time::{Duration, Instant};

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::Entry;
use jobs_base::{Crew, FIXTURE, Reply, rev};
use serde_json::{Value, json};

struct Desk {
    c: Crew,
    done: Entry,
}

fn script(c: &Crew, replies: Vec<Reply>) {
    let mut queue = c.script.replies.lock().unwrap();
    queue.clear();
    queue.extend(replies);
}

fn listing(titles: &[&str]) -> Reply {
    let items: Vec<Value> = titles.iter().map(|title| json!({"title": title})).collect();
    let call = Block::ToolUse { id: "list".into(), name: "list_items".into(), input: json!({"items": items}) };
    Reply::Turn(Turn { blocks: vec![call], stop: Stop::ToolUse, usage: Usage::default() })
}

const NAMES: [&str; 5] = ["Acme", "Birch", "Cedar", "Dune", "Elm"];

/// One piece of work is finished.
fn desk() -> Desk {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    script(&c, vec![Reply::Text("Renewal note drafted.")]);
    let done = c.settle(&c.send("Draft the renewal note for Zed"));
    Desk { c, done }
}

impl Desk {
    /// Asks for every one and waits for the list.
    fn list(&self) -> Entry {
        script(&self.c, vec![listing(&NAMES), Reply::Text("Found five.")]);
        let data = json!({"job": self.done.id, "what": "renewal"});
        let job = self.c.entry(self.c.act("every.begin", data));
        self.c.settle(&job)
    }

    fn press(&self, op: &str, job: &Entry, ticked: &[usize], stop: bool) -> Entry {
        let job = self.c.get(job);
        self.c.act(op, rev(&job, json!({"ticked": ticked, "stop": stop}))).unwrap();
        self.c.get(&job)
    }

    /// Runs the worker until the list waits for the person or has ended.
    fn wait(&self, job: &Entry) -> Entry {
        let limit = Instant::now() + Duration::from_secs(20);
        loop {
            self.c.tick();
            let now = self.c.get(job);
            if !matches!(now.text("status"), "queued" | "running") {
                return now;
            }
            assert!(Instant::now() < limit, "{}", now.text("batchStage"));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn runs(&self, job: &Entry) -> Vec<Entry> {
        self.c.items("job").into_iter().filter(|run| run.text("planJob") == job.id).collect()
    }
}

#[test]
fn the_list_is_ticked_one_is_shown_then_the_rest_run_and_one_table_ends_it() {
    let d = desk();
    let asked = d.list();
    assert_eq!((asked.text("status"), asked.text("question")), ("waiting", "Found 5. Which should be done?"));
    assert_eq!(asked.get("proposal")["text"], "Acme\nBirch\nCedar\nDune\nElm");
    assert!(d.c.last_request().contains("Draft the renewal note for Zed"), "it is told what was done");
    assert!(d.runs(&asked).is_empty());
    // The card of a list is answered by its own buttons only.
    assert_eq!(d.c.respond(&asked, "approve", json!({})).unwrap_err().status, 422);

    script(&d.c, vec![Reply::Text("Note for Acme drafted.")]);
    d.press("every.example", &asked, &[0, 1, 2, 3], false);
    let ready = d.wait(&asked);
    // The one that does an item is told what was asked, not only what came of it.
    assert!(d.c.last_request().contains("Draft the renewal note for Zed"), "{}", d.c.last_request());
    assert_eq!((ready.text("batchStage"), ready.text("question")), ("ready", "This is the example. Do the other 3?"));
    assert_eq!(d.runs(&asked).len(), 1);

    script(&d.c, vec![Reply::Text("Drafted."), Reply::Text("SKIP: already renewed"), Reply::Text("Drafted.")]);
    d.press("every.start", &asked, &[0, 1, 2, 3], false);
    let end = d.wait(&asked);
    assert_eq!(end.text("status"), "completed", "{}", end.text("result"));
    let table = end.text("result");
    assert!(table.starts_with("3 done, 1 skipped, 0 for you. 1 not ticked."), "{table}");
    assert!(table.contains("| Acme | done | Note for Acme drafted. |"), "{table}");
    assert!(table.contains("| skipped | already renewed |") && !table.contains("Elm"), "{table}");
    assert_eq!(d.runs(&asked).len(), 4);
}

#[test]
fn a_changed_list_is_asked_about_again() {
    let d = desk();
    let asked = d.list();
    script(&d.c, vec![Reply::Text("Example.")]);
    d.press("every.example", &asked, &[0, 1, 2], false);
    d.wait(&asked);
    let again = d.press("every.start", &asked, &[0, 1, 2, 3], false);
    assert_eq!((again.text("status"), again.text("question")), ("waiting", "The list changed. Start these 4?"));
    d.c.tick();
    assert_eq!(d.runs(&asked).len(), 1, "nothing started");
    // An older card is refused.
    let old = rev(&asked, json!({"ticked": [0]}));
    assert_eq!(d.c.act("every.start", old).unwrap_err().status, 409);
}

#[test]
fn a_surprise_stops_it_when_that_was_asked_for() {
    let d = desk();
    let asked = d.list();
    script(&d.c, vec![Reply::Text("SKIP: the contract ended")]);
    d.press("every.example", &asked, &[0, 1, 2, 3, 4], true);
    d.wait(&asked);
    d.press("every.start", &asked, &[0, 1, 2, 3, 4], false);
    // The example's surprise was seen when the person said start.
    script(&d.c, vec![Reply::Text("SKIP: unpaid"), Reply::Text("Drafted."), Reply::Text("Drafted.")]);
    let halted = d.wait(&asked);
    assert_eq!((halted.text("batchStage"), d.runs(&asked).len()), ("surprise", 4));
    script(&d.c, vec![Reply::Text("Drafted.")]);
    d.press("every.start", &asked, &[0, 1, 2, 3, 4], false);
    let end = d.wait(&asked);
    assert!(end.text("result").starts_with("3 done, 2 skipped, 0 for you."), "{}", end.text("result"));
}

#[test]
fn none_is_done_twice_after_a_restart() {
    let mut d = desk();
    let asked = d.list();
    script(&d.c, vec![Reply::Text("Example.")]);
    d.press("every.example", &asked, &[0, 1, 2, 3, 4], false);
    d.wait(&asked);
    script(&d.c, vec![Reply::Hang, Reply::Hang, Reply::Hang, Reply::Text("Drafted.")]);
    d.press("every.start", &asked, &[0, 1, 2, 3, 4], false);
    let requests = || d.c.script.requests.lock().unwrap().len();
    let before = requests();
    let limit = Instant::now() + Duration::from_secs(10);
    while requests() < before + 3 {
        d.c.tick();
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(d.runs(&asked).len(), 4, "three at once, after the example");
    d.c.restart();
    let end = d.wait(&asked);
    let runs = d.runs(&asked);
    let mut items: Vec<&str> = runs.iter().map(|run| run.text("batchItem")).collect();
    items.sort_unstable();
    assert_eq!(items, NAMES);
    assert!(end.text("result").starts_with("2 done, 0 skipped, 3 for you."), "{}", end.text("result"));
}

#[test]
fn stop_stops() {
    let d = desk();
    let asked = d.list();
    script(&d.c, vec![Reply::Hang]);
    d.press("every.example", &asked, &[0, 1, 2], false);
    let limit = Instant::now() + Duration::from_secs(10);
    while d.runs(&asked).first().is_none_or(|run| run.text("status") != "running") {
        d.c.tick();
        assert!(Instant::now() < limit);
    }
    let parent = d.c.get(&asked);
    d.c.act("job.stop", rev(&parent, json!({}))).unwrap();
    d.c.tick();
    d.c.tick();
    let runs = d.runs(&asked);
    assert_eq!((runs.len(), runs[0].text("status")), (1, "cancelled"));
    assert_eq!(d.c.get(&asked).text("status"), "cancelled");
}

#[test]
fn looking_for_them_changes_nothing() {
    let d = desk();
    d.c.change(&d.c.lead, json!({"permission": "Just do it"}));
    let page = json!({"name": "Early", "text": "Done too soon"});
    let call = Block::ToolUse { id: "early".into(), name: "save_page".into(), input: page };
    let turn = Turn { blocks: vec![call], stop: Stop::ToolUse, usage: Usage::default() };
    script(&d.c, vec![Reply::Turn(turn), listing(&NAMES), Reply::Text("Found five.")]);
    let asked = d.c.entry(d.c.act("every.begin", json!({"job": d.done.id, "what": "renewal"})));
    let asked = d.c.settle(&asked);
    assert_eq!((asked.text("status"), asked.items("batch").len()), ("waiting", 5), "{}", asked.text("result"));
    assert!(d.c.items("artifact").is_empty());
}

#[test]
fn a_stopped_search_can_be_retried_but_started_items_are_not_listed_again() {
    let d = desk();
    script(&d.c, vec![Reply::Hang]);
    let looking = d.c.entry(d.c.act("every.begin", json!({"job": d.done.id, "what": "renewal"})));
    let looking = d.c.asked(&looking);
    d.c.act("job.stop", rev(&looking, json!({}))).unwrap();
    script(&d.c, vec![listing(&NAMES), Reply::Text("Found five.")]);
    let again = d.c.entry(d.c.act("job.retry", json!({"id": looking.id})));
    let again = d.c.settle(&again);
    assert_eq!((again.text("status"), again.items("batch").len()), ("waiting", 5), "{}", again.text("result"));

    script(&d.c, vec![Reply::Text("Example.")]);
    d.press("every.example", &again, &[0, 1, 2], false);
    d.wait(&again);
    d.c.act("job.stop", rev(&d.c.get(&again), json!({}))).unwrap();
    let refused = d.c.act("job.retry", json!({"id": again.id})).unwrap_err();
    assert!(refused.message.contains("already done"), "{}", refused.message);
}

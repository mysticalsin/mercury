//! Two real processes share one database. Killing one during a call neither loses nor repeats work.

use crate::jobs_base;

use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crew_core::{Config, Entry, Store, Worker};
use jobs_base::{Crew, FIXTURE, Reply, Script, Scripted};
use serde_json::json;

const DATABASE: &str = "MERCURY_TEST_DATABASE";

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn until(done: impl Fn() -> bool, what: &str) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < limit, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "the second process of the test below"]
fn dispatch_until_killed() {
    let Ok(path) = std::env::var(DATABASE) else { return };
    let config = Config::default();
    *config.models.write().unwrap() = vec!["Local tools".into(), FIXTURE.into()];
    let store = Store::open(path, Arc::new(config)).unwrap();
    let script = Arc::new(Script::default());
    script.replies.lock().unwrap().push_back(Reply::Hang);
    let worker = Worker::new(store, Arc::new(Scripted(script)));
    worker.start();
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn a_killed_process_hands_over_without_repeating_its_call() {
    let c = Crew::new();
    let (_, thread) = c.hire("Reader", json!({"model": FIXTURE}));
    let mut other = Command::new(std::env::current_exe().unwrap());
    other.args(["--exact", "processes::dispatch_until_killed", "--ignored"]).env(DATABASE, c.store.path());
    let mut other = Process(other.stdout(Stdio::null()).spawn().unwrap());
    let ended = |job: &Entry| c.get(job).has("ended");
    let first = c.send("/today");
    until(|| ended(&first), "the other process did not dispatch");
    c.worker.start();
    let call = c.send_with("Hello", json!({"thread": thread.id}));
    until(|| c.get(&call).has("claim"), "no call");
    let second = c.send("/today");
    until(|| ended(&second), "the other process stopped dispatching");
    // This process has waited for longer than it takes to try the lock again.
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(c.get(&call).text("status"), "running");
    other.0.kill().unwrap();
    until(|| ended(&call), "nobody took over");
    assert_eq!(c.get(&call).text("result"), "Partial\n\nThe model connection was interrupted by restart. Review and retry.");
    assert!(c.script.requests.lock().unwrap().is_empty());
    let again = c.entry(c.act("job.retry", json!({"id": call.id})));
    until(|| ended(&again), "the retry did not run");
    assert_eq!(c.get(&again).text("result"), "Test fixture answer");
}

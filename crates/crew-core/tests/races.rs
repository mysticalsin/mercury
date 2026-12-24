//! Several windows act at random while jobs run and the dispatcher restarts.

use crate::jobs_base;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crew_core::{Entry, Worker, jobs};
use jobs_base::{Crew, FIXTURE, Reply, Scripted, rev};
use serde_json::{Value, json};

/// A repeatable sequence, different for every window.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

struct Studio {
    c: Crew,
    threads: Vec<Entry>,
    names: AtomicU64,
    /// The exact proposal on the card each approval answered.
    approved: Mutex<HashMap<String, Value>>,
    done: AtomicBool,
}

impl Studio {
    /// One random step of a window that shows `seen`, which may be out of date. A refusal is then right.
    fn act(&self, dice: &mut Dice, seen: &[Entry]) {
        let c = &self.c;
        let pick = |dice: &mut Dice, wanted: &dyn Fn(&Entry) -> bool| {
            let found: Vec<&Entry> = seen.iter().filter(|job| wanted(job)).collect();
            (!found.is_empty()).then(|| found[dice.roll(found.len())].clone())
        };
        let card = |job: &Entry| job.text("status") == "waiting";
        match dice.roll(10) {
            0..=4 => {
                let n = self.names.fetch_add(1, Ordering::SeqCst);
                let prompts =
                    ["/today".into(), "Hello".into(), format!("/page Page {n} | {n}"), format!("/file {n}.txt | {n}")];
                let thread = &self.threads[dice.roll(self.threads.len())];
                c.send_with(&prompts[dice.roll(prompts.len())], json!({"thread": thread.id}));
            }
            5 => {
                if let Some(job) = pick(dice, &jobs::is_active) {
                    let _ = c.act("job.stop", rev(&job, json!({})));
                }
            }
            6 => {
                if let Some(job) = pick(dice, &|job| matches!(job.text("status"), "failed" | "cancelled")) {
                    c.act("job.retry", json!({"id": job.id})).unwrap();
                }
            }
            7 => {
                if let Some(job) = pick(dice, &card) {
                    let text = json!({"name": job.get("proposal")["name"], "text": format!("Edited {}", job.version)});
                    let _ = c.respond(&job, "edit", text);
                }
            }
            _ => {
                if let Some(job) = pick(dice, &card) {
                    self.approve(&job);
                }
            }
        }
    }

    fn approve(&self, seen: &Entry) -> bool {
        let done = self.c.respond(seen, "approve", json!({})).is_ok();
        if done {
            let before = self.approved.lock().unwrap().insert(seen.id.clone(), seen.get("proposal").clone());
            assert!(before.is_none(), "two approvals of one card");
        }
        done
    }

    /// Reads one moment after another and checks what must always hold.
    fn watch(&self) {
        let mut ended: HashMap<String, Entry> = HashMap::new();
        while !self.done.load(Ordering::SeqCst) {
            let jobs = self.c.items("job");
            let running: Vec<&Entry> = jobs.iter().filter(|job| job.text("status") == "running").collect();
            let mut chats: Vec<&str> = running.iter().map(|job| job.text("thread")).collect();
            chats.sort_unstable();
            chats.dedup();
            assert_eq!(chats.len(), running.len(), "two runs in one chat");
            assert!(running.len() <= 3, "{} runs at once", running.len());
            for job in jobs.into_iter().filter(|job| !jobs::is_active(job)) {
                assert!(!job.has("claim"));
                if let Some(before) = ended.insert(job.id.clone(), job.clone()) {
                    assert_eq!(before, job, "a finished run changed");
                }
            }
        }
    }
}

#[test]
fn random_decisions_stops_and_restarts_only_ever_apply_what_was_approved() {
    let c = Crew::new();
    let mut threads = vec![c.main.clone()];
    threads.extend((0..5).map(|n| c.hire(&format!("Analyst {n}"), json!({"model": FIXTURE})).1));
    let studio =
        Studio { c, threads, names: AtomicU64::new(0), approved: Mutex::default(), done: AtomicBool::new(false) };
    let c = &studio.c;
    // Every other call stays out until it is stopped or the dispatcher restarts.
    let replies = (0..200).map(|n| if n % 2 == 0 { Reply::Hang } else { Reply::Text("Done") });
    c.script.replies.lock().unwrap().extend(replies);
    let mut worker = c.worker.clone();
    worker.start();
    std::thread::scope(|scope| {
        let watcher = scope.spawn(|| studio.watch());
        let windows: Vec<_> = (1..=4)
            .map(|seed| {
                let studio = &studio;
                scope.spawn(move || {
                    let mut dice = Dice(seed);
                    for _ in 0..15 {
                        let seen = studio.c.items("job");
                        (0..4).for_each(|_| studio.act(&mut dice, &seen));
                    }
                })
            })
            .collect();
        let mut last = false;
        while !last {
            std::thread::sleep(Duration::from_millis(150));
            last = windows.iter().all(|window| window.is_finished());
            if last {
                c.script.replies.lock().unwrap().clear();
            }
            worker.stop();
            worker = Worker::new(c.store.clone(), Arc::new(Scripted(c.script.clone())));
            worker.start();
        }
        let limit = Instant::now() + Duration::from_secs(40);
        let busy = || c.items("job").iter().any(|job| matches!(job.text("status"), "queued" | "running"));
        let settle = || {
            while busy() && Instant::now() < limit && !watcher.is_finished() {
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        settle();
        // Cards still open are approved as they stand, so every run compares many saved files.
        for card in c.items("job").iter().filter(|job| job.text("status") == "waiting") {
            assert!(studio.approve(card), "a current card was refused");
        }
        settle();
        studio.done.store(true, Ordering::SeqCst);
        assert!(!busy(), "the queue never emptied");
    });
    let approved = studio.approved.lock().unwrap();
    let files = c.items("artifact");
    assert!(files.len() >= 20 && approved.len() >= files.len(), "{} files, {} approvals", files.len(), approved.len());
    for file in files {
        let job = c.load(file.text("job"));
        assert_eq!((job.text("status"), job.text("output")), ("completed", file.id.as_str()));
        let shown = &approved[&job.id];
        assert_eq!((&shown["name"], &shown["text"]), (file.get("name"), file.get("text")));
    }
    worker.stop();
}

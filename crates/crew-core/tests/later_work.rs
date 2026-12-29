//! Work that waits: a look before a run, a run that sleeps, and what Needs you does with an entry.

use crate::jobs_base;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agent_engine::{Block, Stop, Turn, Usage};
use chrono::{SecondsFormat, Utc};
use crew_core::{Config, Entry, now};
use jobs_base::{Crew, FIXTURE, OWNER, Reply, rev};
use serde_json::{Value, json};

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

fn schedule(c: &Crew, more: Value) -> Entry {
    let mut data = json!({"agent": c.lead.id, "name": "Rounds", "prompt": "/today", "frequency": "Hourly",
        "at": "00:00", "endHour": 23});
    data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    c.entry(c.act("schedule.save", data))
}

/// Runs the schedule's next time and waits for its look and its run to end.
fn due(c: &Crew, id: &str, at: Option<i64>) -> Entry {
    let at = at.unwrap_or_else(|| c.load(id).int("next"));
    let limit = Instant::now() + Duration::from_secs(10);
    // Modules act at most once a second, so each tick is a later second.
    for step in 0.. {
        c.worker.tick(at + step * 1001).unwrap();
        let item = c.load(id);
        let busy = c.items("job").iter().any(|job| matches!(job.text("status"), "queued" | "running"));
        if step > 0 && item.int("looking") == 0 && !busy {
            break;
        }
        assert!(Instant::now() < limit, "the look never ended");
        std::thread::sleep(Duration::from_millis(5));
    }
    c.load(id)
}

#[test]
fn a_look_that_finds_nothing_new_skips_the_run() {
    let c = Crew::new();
    let file = c.file("Prices.md", "one");
    let item = schedule(&c, json!({"look": true, "sources": [{"kind": "file", "id": file.id}]}));
    due(&c, &item.id, None);
    assert_eq!(c.items("job").len(), 1);
    let item = due(&c, &item.id, None);
    assert_eq!(c.items("job").len(), 1, "it ran although nothing changed");
    assert!(item.text("reason").starts_with("Nothing new since "), "{}", item.text("reason"));
    c.change(&file, json!({"text": "two"}));
    due(&c, &item.id, None);
    assert_eq!(c.items("job").len(), 2);
}

#[test]
fn one_full_run_a_day_and_a_daily_limit_are_kept() {
    let c = Crew::new();
    let file = c.file("Prices.md", "one");
    let look = json!({"look": true, "sources": [{"kind": "file", "id": file.id}], "fullDaily": true});
    let item = schedule(&c, look);
    let first = item.int("next");
    due(&c, &item.id, None);
    let next_day = (first / DAY + 1) * DAY + HOUR;
    due(&c, &item.id, Some(next_day));
    assert_eq!(c.items("job").len(), 2, "a new day runs once without news");

    let other = schedule(&c, json!({"name": "Once a day", "perDay": 1}));
    let day = (next_day / DAY + 2) * DAY;
    due(&c, &other.id, Some(day));
    let after = due(&c, &other.id, Some(day + 2 * HOUR));
    assert_eq!(after.text("reason"), "Its one run for today is used.");
}

fn sleeps(input: Value) -> Reply {
    Reply::Turn(Turn {
        blocks: vec![Block::ToolUse { id: "nap".into(), name: "sleep".into(), input }],
        stop: Stop::ToolUse,
        usage: Usage { input: 10, output: 5, cached: 0 },
    })
}

fn asleep(input: Value) -> (Crew, Entry) {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    c.script.replies.lock().unwrap().extend([sleeps(input), Reply::Text("Done after the wait.")]);
    let job = c.settle(&c.send("Check again later"));
    (c, job)
}

fn date(at: i64) -> String {
    chrono::DateTime::<Utc>::from_timestamp_millis(at).unwrap().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Lets the clock of the modules pass `at`, then runs the job to its end.
fn wakes(c: &Crew, job: &Entry, at: i64) -> Entry {
    c.worker.tick(at).unwrap();
    c.settle(job)
}

#[test]
fn a_run_sleeps_over_a_restart_and_goes_on_with_what_it_knew() {
    let until = now() + 2 * DAY;
    let (mut c, job) = asleep(json!({"on": "date", "until": date(until)}));
    assert_eq!((job.text("status"), job.text("wait")), ("waiting", "sleep"));
    assert_eq!(c.inbox(OWNER)["ids"], json!([]), "sleeping is not something to answer");
    assert!(c.script.requests.lock().unwrap()[0].tools.iter().any(|tool| tool.name == "sleep"));
    // It holds no place: another request in the same chat runs.
    let today = c.settle(&c.send("/today"));
    assert_eq!(today.text("status"), "completed");
    assert!(today.text("result").contains("0 waiting for a decision."), "{}", today.text("result"));
    c.restart();
    c.worker.tick(until - HOUR).unwrap();
    assert_eq!(c.get(&job).text("status"), "waiting");
    let done = wakes(&c, &job, until + HOUR);
    assert_eq!((done.text("status"), done.text("result")), ("completed", "Done after the wait."));
    let requests = c.script.requests.lock().unwrap();
    let told = format!("{:?}", requests.last().unwrap().messages);
    assert!(told.contains("Check again later") && told.contains("You slept."), "{told}");
}

#[test]
fn right_after_a_start_a_run_waits_until_its_model_was_looked_for() {
    let until = now() + 2 * DAY;
    let (mut c, sleeping) = asleep(json!({"on": "date", "until": date(until)}));
    let sent = c.send("And tomorrow?");
    let of_mercury = c.send("/today");
    c.restart();
    let config = &c.store.config;
    let known = std::mem::replace(&mut *config.models.write().unwrap(), vec!["Local tools".into()]);
    config.looking_until.store(i64::MAX, Ordering::Relaxed);
    for step in 0..5 {
        c.worker.tick(until + HOUR + step * 1001).unwrap();
    }
    for job in [&sleeping, &sent] {
        let job = c.get(job);
        assert!(["queued", "running"].contains(&job.text("status")), "{}: {}", job.text("status"), job.text("result"));
    }
    assert_eq!(c.script.requests.lock().unwrap().len(), 1, "nothing is asked of a model that was not found yet");

    *c.store.config.models.write().unwrap() = known;
    c.store.config.looking_until.store(0, Ordering::Relaxed);
    c.script.replies.lock().unwrap().push_back(Reply::Text("Also tomorrow."));
    for job in [&sleeping, &sent, &of_mercury] {
        let job = c.settle(job);
        assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
    }
}

#[test]
fn a_model_that_was_looked_for_and_not_found_ends_the_run_that_needs_it() {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    let sent = c.send("Hello");
    *c.store.config.models.write().unwrap() = vec!["Local tools".into()];
    c.store.config.looking_until.store(now() - 1, Ordering::Relaxed);
    let job = c.settle(&sent);
    assert_eq!((job.text("status"), job.text("result")), ("failed", "The configured model is unavailable."));
}

#[test]
fn a_sleeping_run_wakes_on_a_reply_a_changed_file_or_wake_now() {
    let (c, job) = asleep(json!({"on": "reply"}));
    std::thread::sleep(Duration::from_millis(5));
    c.send("/today");
    assert_eq!(wakes(&c, &job, now() + 2000).text("status"), "completed");

    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    let file = c.file("Prices.md", "one");
    let input = json!({"on": "file", "target": file.id});
    c.script.replies.lock().unwrap().extend([sleeps(input), Reply::Text("It changed.")]);
    let job = c.settle(&c.send("Watch the file"));
    c.worker.tick(now() + 2000).unwrap();
    assert_eq!(c.get(&job).text("wait"), "sleep");
    c.change(&file, json!({"text": "two"}));
    assert_eq!(wakes(&c, &job, now() + 4000).text("result"), "It changed.");

    let (c, job) = asleep(json!({"on": "date", "until": date(now() + DAY)}));
    c.act("job.wake", rev(&job, json!({}))).unwrap();
    assert_eq!(c.settle(&job).text("status"), "completed");
}

#[test]
fn a_run_can_be_stopped_while_it_sleeps_and_never_sleeps_past_31_days() {
    let (c, job) = asleep(json!({"on": "date", "until": date(now() + DAY)}));
    c.act("job.stop", rev(&job, json!({}))).unwrap();
    assert_eq!(c.get(&job).text("status"), "cancelled");

    let (c, job) = asleep(json!({"on": "date", "until": date(now() + 60 * DAY)}));
    let done = if job.text("status") == "completed" { job } else { wakes(&c, &job, now() + 2000) };
    assert_eq!(done.text("status"), "completed");
    let told = format!("{:?}", c.script.requests.lock().unwrap().last().unwrap().messages);
    assert!(told.contains("You did not sleep. A run can sleep for at most 31 days."), "{told}");
}

#[test]
fn a_run_only_watches_a_page_whose_address_the_person_wrote() {
    // Reading an address sends it, so an agent must not make one up.
    let (c, job) = asleep(json!({"on": "page", "target": "https://site.invalid/taken/secret-value"}));
    let done = if job.text("status") == "completed" { job } else { wakes(&c, &job, now() + 2000) };
    assert_eq!(done.text("status"), "completed");
    let told = format!("{:?}", c.script.requests.lock().unwrap().last().unwrap().messages);
    assert!(told.contains("You did not sleep. Only a page whose address the person wrote"), "{told}");
}

#[test]
fn a_page_is_not_slept_on_when_this_mac_may_not_read_it() {
    let vault = tempfile::tempdir().unwrap();
    guard::policy::set_for_test(vault.path(), guard::policy::Policy { on_device_only: true, ..Default::default() });
    let c = Crew::with(Config { vault: Some(vault.path().to_path_buf()), ..Config::default() });
    c.change(&c.lead, json!({"model": FIXTURE}));
    let input = json!({"on": "page", "target": "https://site.invalid/news"});
    c.script.replies.lock().unwrap().extend([sleeps(input), Reply::Text("I could not wait for it.")]);
    let job = c.settle(&c.send("Tell me when https://site.invalid/news changes"));
    let done = if job.text("status") == "completed" { job } else { wakes(&c, &job, now() + 2000) };
    assert_eq!(done.text("status"), "completed");
    let told = format!("{:?}", c.script.requests.lock().unwrap().last().unwrap().messages);
    assert!(told.contains("You did not sleep.") && told.contains("on-device only"), "{told}");
}

#[test]
fn a_page_that_was_never_read_is_not_called_unchanged() {
    for (seen, unread, told) in [("", true, "could never be read"), ("abc", true, "at the last look")] {
        let (c, job) = asleep(json!({"on": "date", "until": date(now() + DAY)}));
        let sleep = json!({"on": "page", "until": now() - 1, "since": now() - DAY, "seen": seen, "unread": unread,
            "target": "https://site.invalid/news", "checked": now()});
        let job = c.change(&job, json!({"sleep": sleep}));
        wakes(&c, &job, now() + 2000);
        let asked = format!("{:?}", c.script.requests.lock().unwrap().last().unwrap().messages);
        assert!(asked.contains(told) && !asked.contains("nothing changed"), "{asked}");
    }
}

fn ids(c: &Crew) -> Vec<String> {
    let inbox = c.inbox(OWNER);
    inbox["ids"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_string()).collect()
}

fn set(c: &Crew, id: &str, choice: &str) {
    let sent = c.act("attention.set", json!({"id": id, "choice": choice, "zone": "UTC"}));
    sent.unwrap_or_else(|why| panic!("{choice}: {why:?}"));
}

/// A schedule whose last run failed a moment ago.
fn failed(c: &Crew) -> (Entry, String) {
    let item = c.schedule("/today");
    let run = c.occurrence(&item, None);
    c.change(&run, json!({"status": "failed", "ended": now()}));
    // Paused, so that moving the clock does not start a newer run.
    c.change(&item, json!({"last": run.id, "enabled": false}));
    (item, format!("failed:{}", run.id))
}

#[test]
fn failed_stopped_and_stuck_work_is_listed() {
    let c = Crew::new();
    let (_, lost) = failed(&c);
    assert_eq!(ids(&c), std::slice::from_ref(&lost));
    let job = c.send("/today");
    c.change(&job, json!({"status": "running", "steps": [{"at": now() - HOUR, "text": "Thinking", "tool": ""}]}));
    assert!(ids(&c).contains(&format!("stuck:{}", job.id)));
    // A time that cannot be run switches the schedule off by itself.
    let item = schedule(&c, json!({"name": "Sweep"}));
    let item = c.change(&item, json!({"agent": "gone"}));
    c.worker.tick(item.int("next")).unwrap();
    assert!(ids(&c).contains(&format!("stopped:{}", item.id)));
    // Resumed and then paused by the person, it did not stop by itself.
    let item = c.change(&c.load(&item.id), json!({"agent": c.lead.id}));
    c.act("schedule.enable", rev(&item, json!({"enabled": true}))).unwrap();
    c.act("schedule.enable", rev(&c.load(&item.id), json!({"enabled": false}))).unwrap();
    assert!(!ids(&c).contains(&format!("stopped:{}", item.id)));
    // Three days later the failed run is old news.
    c.sql("UPDATE entries SET data=json_set(data,'$.ended',?) WHERE id=?", (now() - 4 * DAY, &lost[7..]));
    assert!(!ids(&c).contains(&lost));
}

#[test]
fn a_schedule_the_person_paused_is_not_listed_as_stopped() {
    let c = Crew::new();
    // Any skipped time leaves its reason on the schedule.
    let item = c.change(&c.schedule("/today"), json!({"reason": "Its one run for today is used."}));
    c.act("schedule.enable", rev(&item, json!({"enabled": false}))).unwrap();
    assert_eq!(ids(&c), Vec::<String>::new());
}

#[test]
fn an_entry_is_put_off_pinned_closed_and_brought_back() {
    let c = Crew::new();
    let (_, lost) = failed(&c);
    set(&c, &lost, "tomorrow");
    assert!(ids(&c).is_empty());
    assert_eq!(c.inbox(OWNER)["marks"]["hidden"][0]["state"], "later");
    c.worker.tick(now() + 2 * DAY).unwrap();
    assert_eq!(c.inbox(OWNER)["marks"]["hidden"], json!([]), "a put-off entry comes back");
    for choice in ["done", "dismiss", "week"] {
        set(&c, &lost, choice);
        assert!(ids(&c).is_empty(), "{choice}");
        set(&c, &lost, "restore");
        assert_eq!(ids(&c), std::slice::from_ref(&lost), "{choice}");
    }
    let job = c.advance(&c.send("/draft Note | Text"));
    assert_eq!(ids(&c)[0], job.id);
    set(&c, &lost, "pin");
    assert_eq!(ids(&c)[0], lost);
    set(&c, &lost, "unpin");
    assert_eq!(ids(&c)[0], job.id);
    // A request is closed only on its own card.
    assert!(c.act("attention.set", json!({"id": job.id, "choice": "done"})).is_err());
}

#[test]
fn an_entry_is_handed_to_an_agent_with_the_persons_note() {
    let c = Crew::new();
    let (_, lost) = failed(&c);
    let (writer, thread) = c.hire("Writer", json!({}));
    let data = json!({"id": lost, "agent": writer.id, "note": "Find out why."});
    let job = c.entry(c.act("attention.hand", data));
    assert_eq!(job.text("thread"), thread.id);
    assert!(job.text("prompt").starts_with("Find out why.") && job.text("prompt").contains("Repeat failed"));
    assert!(!ids(&c).contains(&lost));
}

#[test]
fn a_folder_or_file_that_cannot_be_looked_at_any_more_is_not_called_unchanged() {
    for kind in ["folder", "file"] {
        let c = Crew::new();
        c.change(&c.lead, json!({"model": FIXTURE}));
        let watched = match kind {
            "folder" => c.create("folder", json!({"name": "Offers", "manifest": []})),
            _ => c.file("Prices.md", "one"),
        };
        let target = if kind == "folder" { "Offers" } else { watched.id.as_str() };
        c.script.replies.lock().unwrap().extend([sleeps(json!({"on": kind, "target": target})), Reply::Text("I could not tell.")]);
        let job = c.settle(&c.send("Watch it"));
        assert_eq!(job.text("wait"), "sleep", "{}", job.text("result"));
        if kind == "folder" {
            c.change(&watched, json!({"paused": true}));
        } else {
            c.store.edit(&c.wid, OWNER, |ctx| ctx.delete(&watched)).unwrap();
        }
        wakes(&c, &job, job.get("sleep")["until"].as_i64().unwrap() + HOUR);
        let told = format!("{:?}", c.script.requests.lock().unwrap().last().unwrap().messages);
        assert!(told.contains(&format!("The {kind} could not be looked at")) && !told.contains("nothing changed"), "{told}");
    }
}

#[test]
fn a_schedule_stops_when_its_owner_may_no_longer_see_what_it_watches() {
    let c = Crew::new();
    c.join();
    let file = c.file("Prices.md", "one");
    c.sql("UPDATE entries SET owner=?, scope='workspace' WHERE id=?", [jobs_base::OTHER, &file.id]);
    let item = schedule(&c, json!({"look": true, "sources": [{"kind": "file", "id": file.id}]}));
    due(&c, &item.id, None);
    assert_eq!(c.items("job").len(), 1);
    // The share is taken back, and the file then changes.
    let changed = "UPDATE entries SET scope='private', version=version+1 WHERE id=?";
    c.sql(changed, [&file.id]);
    let item = due(&c, &item.id, None);
    assert_eq!(c.items("job").len(), 1, "a change nobody may see started a run");
    assert!(!item.has("enabled"), "{}", item.text("reason"));
    assert!(item.text("reason").contains("you can no longer open"), "{}", item.text("reason"));
}

#[test]
fn after_a_restore_no_schedule_starts_until_the_owner_starts_them() {
    let c = Crew::new();
    let item = schedule(&c, json!({}));
    let next = item.int("next");
    let revision = || c.store.read(|db| Ok(db.query_row("SELECT revision FROM workspaces LIMIT 1", [], |r| r.get::<_, i64>(0))?)).unwrap();
    let rest = "INSERT INTO server_settings VALUES('resting','1')";
    c.store.write(|db| Ok(db.execute_batch(rest)?)).unwrap();
    c.worker.tick(next + HOUR).unwrap();
    assert_eq!(c.items("job").len(), 0, "a schedule started on a server that rests");
    let before = revision();
    c.store.write(crew_core::keep::server::start_schedules).unwrap();
    assert_eq!(revision(), before + 1, "windows that are open are told");
    // The worker looks at most once a second, by its own clock, so this is a later time again.
    due(&c, &item.id, Some(next + 2 * HOUR));
    assert_eq!(c.items("job").len(), 1);
}

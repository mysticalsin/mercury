//! A web page as something a schedule looks at first, and as something a run sleeps on.

use serde_json::{Value, json};

use crate::case::Case;

const DAY: i64 = 86_400_000;

/// Moves time on until the look has come back.
fn looked(case: &mut Case, id: &str) {
    for _ in 0..100 {
        case.step();
        let busy = case.items("job").iter().any(|job| matches!(job.text("status"), "queued" | "running"));
        if case.get(id).int("looking") == 0 && !busy {
            return;
        }
    }
    panic!("the look never came back");
}

#[test]
fn a_look_at_a_page_skips_until_the_page_changes() {
    let mut case = Case::new();
    let plan = json!({"agent": case.lead.id, "name": "Rounds", "prompt": "/today", "frequency": "Daily", "at": "00:00",
        "look": true, "sources": [{"kind": "page", "address": case.site.url("/bulletin")}]});
    let item = case.entry(&case.act("schedule.save", plan));
    let due = |case: &mut Case, id: &str| {
        case.clock = case.get(id).int("next");
        case.tick(case.clock);
        looked(case, id);
    };
    due(&mut case, &item.id);
    assert_eq!(case.items("job").len(), 1, "the first look has nothing to compare with");
    due(&mut case, &item.id);
    assert_eq!(case.items("job").len(), 1, "it ran although the page did not change");
    assert!(case.get(&item.id).text("reason").starts_with("Nothing new since "));
    case.site.note("Ridge is closed.");
    due(&mut case, &item.id);
    assert_eq!(case.items("job").len(), 2);
    assert!(case.site.paths().iter().all(|path| path != "/second"), "the look follows no link");
}

#[test]
fn a_run_asleep_on_a_page_wakes_when_it_changes() {
    let mut case = Case::new();
    let job = case.send("/today", json!({}));
    let sleep: Value = json!({"on": "page", "until": case.clock + 20 * DAY, "since": case.clock,
        "target": case.site.url("/bulletin"), "seen": "", "checked": 0});
    case.open(crate::case::OWNER, |ctx| {
        let mut job = ctx.find(&job.id)?;
        job.set("status", "waiting").set("wait", "sleep").set("sleep", sleep);
        ctx.save(&mut job)
    })
    .unwrap();
    for _ in 0..100 {
        case.step();
        if !case.get(&job.id).get("sleep")["seen"].as_str().unwrap_or("").is_empty() {
            break;
        }
    }
    assert_eq!(case.get(&job.id).text("wait"), "sleep");
    case.site.note("Ridge is closed.");
    // A watched page is read again only after a quarter of an hour.
    let reads = case.site.count();
    case.step();
    assert_eq!(case.site.count(), reads);
    case.clock += 15 * 60_000;
    for _ in 0..100 {
        case.step();
        if case.get(&job.id).text("wait") != "sleep" {
            break;
        }
    }
    assert_ne!(case.get(&job.id).text("wait"), "sleep");
}

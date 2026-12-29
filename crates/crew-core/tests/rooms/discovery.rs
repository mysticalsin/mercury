use crew_core::discovery::{LIFETIME, WEEK};
use crew_core::Entry;
use serde_json::{Value, json};

use crate::case::{OTHER, OWNER};
use crate::run::{Run, edit, rev};

const SEARCH: &str = "Research partner";
const WRITER: &str = "Company writer";
const TEAM: &str = "Finance team";
const WEEKLY: &str = "Weekly numbers";

fn hit(template: &str, count: i64, more: Value) -> Value {
    let mut data = json!({"template": template, "count": count});
    data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    data
}

fn rows() -> Vec<Value> {
    vec![
        hit(WRITER, 4, json!({"rules": ["short", "plain"], "cadence": "weekly"})),
        hit(SEARCH, 9, json!({"rules": ["sources"]})),
        hit(TEAM, 3, json!({})),
        hit(WEEKLY, 3, json!({})),
    ]
}

fn start() -> Run {
    let run = Run::new();
    run.join(OTHER, "member");
    run
}

fn save(run: &Run, more: Value) -> Entry {
    let mut data = json!({"total": 12, "rows": rows()});
    data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    run.does(OWNER, "discovery.save", data)
}

fn add(run: &Run, record: &Entry, choices: &[Value]) -> Entry {
    run.does(OWNER, "discovery.hire", edit(record, json!({ "choices": choices })))
}

fn refuse(run: &Run, code: u16, record: &Entry, choices: &[Value]) {
    run.fails(code, OWNER, "discovery.hire", edit(record, json!({ "choices": choices })));
}

fn update(run: &Run, record: &Entry, template: &str, operation: &str) -> Entry {
    run.does(OWNER, "discovery.update", edit(record, json!({"template": template, "operation": operation})))
}

#[test]
fn input_carries_no_free_text_and_needs_distinct_supported_values() {
    let run = start();
    for row in [
        hit(SEARCH, 2, json!({})),
        hit("text", 3, json!({})),
        hit(WRITER, 13, json!({})),
        hit(SEARCH, 3, json!({"content": "Unused"})),
        hit(SEARCH, 3, json!({"rules": ["type sentences"]})),
        hit(WRITER, 3, json!({"rules": ["plain", "plain"]})),
        hit(TEAM, 3, json!({"rules": ["sources"]})),
        hit(WRITER, 3, json!({"cadence": "every time"})),
        hit(WEEKLY, 3, json!({"owner": OTHER})),
    ] {
        run.fails(422, OWNER, "discovery.save", json!({"total": 12, "rows": [row]}));
    }
    let twice = [rows().remove(0), rows().remove(0)];
    run.fails(422, OWNER, "discovery.save", json!({"total": 12, "rows": twice}));
    run.fails(422, OWNER, "discovery.save", json!({"total": 500_001, "rows": rows()}));
    assert!(run.items("discovery").is_empty());
}

#[test]
fn results_are_private_versioned_and_removed_with_the_membership() {
    let run = start();
    let record = save(&run, json!({}));
    assert!(run.items_as(OTHER, "discovery").is_empty());
    run.fails(404, OTHER, "discovery.clear", rev(&record));
    run.fails(404, OTHER, "discovery.hire", edit(&record, json!({"choices": [{"template": SEARCH}]})));
    let ready = update(&run, &record, WRITER, "skip");
    refuse(&run, 422, &ready, &[json!({"template": WRITER})]);
    let stale = json!({"total": 12, "rows": rows(), "previous": record.id, "version": record.version});
    run.fails(409, OWNER, "discovery.save", stale);
    let active = update(&run, &ready, WRITER, "undo");
    let new = save(&run, json!({"previous": active.id, "version": active.version, "rows": []}));
    assert_eq!(run.items("discovery"), std::slice::from_ref(&new));
    run.act_as(OTHER, "discovery.save", json!({"total": 6, "rows": rows()[..1]}));
    run.act("people.remove", json!({"address": OTHER}));
    run.join(OTHER, "member");
    assert!(run.items_as(OTHER, "discovery").is_empty());
    run.act("discovery.clear", rev(&new));
    assert!(run.items("discovery").is_empty());
}

#[test]
fn bulk_hiring_is_atomic_with_unique_names_accepted_rules_and_a_paused_schedule() {
    let run = start();
    run.hire(&SEARCH.to_lowercase(), json!({}));
    let record = save(&run, json!({}));
    let choose = json!({"template": SEARCH, "rules": ["sources"]});
    let author = json!({"template": WRITER, "rules": ["short"], "pausedSchedule": true});
    let mut unknown = author.clone();
    unknown["zone"] = "No/Such".into();
    for bad in [
        json!({"template": TEAM}),
        json!({"template": WEEKLY}),
        json!({"template": SEARCH}),
        json!({"template": WRITER, "rules": ["sources"]}),
        unknown,
    ] {
        refuse(&run, 422, &record, &[choose.clone(), bad]);
        assert_eq!(run.items("agent").len(), 2);
    }
    let hired = add(&run, &record, &[choose.clone(), author]);
    let target = |i: usize| run.get(hired.items("rows")[i]["target"].as_str().unwrap());
    let (scout, writer) = (target(0), target(1));
    assert_eq!(scout.text("name"), format!("{SEARCH} 2"));
    // The accepted rule joins the listed job's own rules.
    let rules = writer.text("rules");
    assert!(rules.ends_with("\nKeep the answer concise.") && rules.lines().count() > 1, "{rules}");
    assert_eq!(hired.items("rows")[1]["rules"], json!(["short"]));
    assert_eq!(writer.text("permission"), "Ask me first");
    let schedules = run.items("schedule");
    assert_eq!(schedules.len(), 1);
    assert_eq!(*schedules[0].get("days"), json!([0]));
    assert!(!schedules[0].has("enabled"));
    assert!(run.items("job").is_empty());
    refuse(&run, 409, &record, std::slice::from_ref(&choose));
    let fresh = save(&run, json!({"previous": hired.id, "version": hired.version}));
    assert_eq!(fresh.items("rows")[0]["target"], scout.id.as_str());
    refuse(&run, 422, &fresh, &[choose]);
    run.act("discovery.clear", rev(&fresh));
    assert_eq!(run.fresh(&scout), scout);
}

#[test]
fn a_hired_team_is_private_and_results_expire() {
    let run = start();
    run.hire("Ledger", json!({}));
    let record = add(&run, &save(&run, json!({})), &[json!({"template": TEAM})]);
    let rooms = run.items("room");
    assert_eq!(rooms.len(), 1);
    let room = &rooms[0];
    assert!(!room.has("shared"));
    assert_eq!(room.strings("agents").len(), 4);
    assert_eq!(run.get(room.get("roster")["Ledger"].as_str().unwrap()).text("name"), "Ledger 2");
    assert!(run.items_as(OTHER, "room").is_empty());
    assert!(run.items("schedule").is_empty());
    run.worker.tick(record.int("expires")).unwrap();
    assert!(run.items("discovery").is_empty());
    assert_eq!(run.fresh(room).text("name"), TEAM);
    assert_eq!(run.items("agent").len(), 6);
}

#[test]
fn one_suggestion_a_week_even_after_downtime_skipping_what_is_taken() {
    let mut run = start();
    let record = save(&run, json!({}));
    let begin = record.int("readAt");
    let skipped = update(&run, &record, TEAM, "skip");
    run.worker.tick(begin + WEEK - 1).unwrap();
    assert_eq!(run.fresh(&record), skipped);
    let late = begin + 2 * WEEK;
    run.restart();
    run.worker.tick(late).unwrap();
    let first = run.fresh(&record);
    assert_eq!(first.text("reminder"), SEARCH);
    assert_eq!(first.strings("shown"), [SEARCH]);
    let later = update(&run, &first, SEARCH, "later");
    assert_eq!(later.text("reminder"), "");
    run.restart();
    run.worker.tick(late + WEEK - 1).unwrap();
    assert_eq!(run.fresh(&later), later);
    run.act("catalog.hire", json!({"template": WRITER}));
    run.restart();
    run.worker.tick(late + WEEK).unwrap();
    let other = run.fresh(&later);
    assert_eq!(other.text("reminder"), WEEKLY);
    assert_eq!(other.strings("shown"), [SEARCH, WEEKLY]);
    let hired = add(&run, &other, &[json!({"template": WEEKLY})]);
    assert_eq!(hired.text("reminder"), "");
    run.restart();
    run.worker.tick(begin + LIFETIME).unwrap();
    assert!(run.items("discovery").is_empty());
}

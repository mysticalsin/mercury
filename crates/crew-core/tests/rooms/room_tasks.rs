//! Shared status, private attention, reminder recovery and membership changes.

use crew_core::Entry;
use serde_json::{Value, json};

use crate::case::{ADMIN, OTHER, OWNER};
use crate::run::{Team, edit, rev};

const HOUR: i64 = 3_600_000;

fn data(team: &Team, actor: &str, assignee: &str, more: Value) -> Value {
    let room = team.try_get(actor, &team.room.id).unwrap();
    let mut data = json!({"assignee": assignee, "title": "Check the board deck",
        "text": "Compare the totals with the ledger."});
    data.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    edit(&room, data)
}

fn assign(team: &Team, actor: &str, assignee: &str, more: Value) -> Entry {
    team.does(actor, "room.assign", data(team, actor, assignee, more))
}

fn update(team: &Team, task: &Entry, operation: &str, actor: &str, more: Value) -> Entry {
    let mut fields = more;
    fields["operation"] = operation.into();
    team.does(actor, "room.task", edit(task, fields))
}

fn refuse(team: &Team, code: u16, task: &Entry, operation: &str, actor: &str, more: Value) {
    let mut fields = more;
    fields["operation"] = operation.into();
    team.fails(code, actor, "room.task", edit(task, fields));
}

#[test]
fn only_the_assignee_records_progress_and_the_outcome() {
    let mut team = Team::new();
    team.join(ADMIN, "admin");
    let task = assign(&team, OWNER, OTHER, json!({}));
    assert_eq!(task.text("thread"), team.thread.id);
    assert_eq!(team.needs(OTHER), std::slice::from_ref(&task.id));
    assert!(team.needs(OWNER).is_empty() && team.needs(ADMIN).is_empty());
    assert_eq!(task.int("next"), 0);
    crate::case::denied(404, team.try_get(ADMIN, &task.id));
    refuse(&team, 403, &task, "complete", OWNER, json!({"note": "Do not allow."}));
    refuse(&team, 422, &task, "complete", OTHER, json!({}));
    let blocked = update(&team, &task, "block", OTHER, json!({"note": "Need October totals."}));
    assert_eq!(team.needs(OWNER), std::slice::from_ref(&blocked.id));
    refuse(&team, 409, &task, "resume", OTHER, json!({}));
    let resumed = update(&team, &blocked, "resume", OTHER, json!({}));
    assert!(team.needs(OWNER).is_empty());
    let changed = update(&team, &resumed, "progress", OTHER, json!({"note": "Found them."}));
    let done = update(&team, &changed, "complete", OTHER, json!({"note": "Totals match."}));
    team.run.restart();
    assert_eq!(team.fresh(&task).items("events").last().unwrap()["note"], "Totals match.");
    assert!(team.needs(OTHER).is_empty() && team.needs(OWNER).is_empty());
    refuse(&team, 422, &done, "cancel", OWNER, json!({}));
}

#[test]
fn follow_ups_are_opt_in_recover_once_and_block_after_three() {
    let mut team = Team::new();
    let task = assign(&team, OWNER, OTHER, json!({"cadence": "Hourly"}));
    let quiet = assign(&team, OWNER, OTHER, json!({}));
    let late = task.int("next") + 9 * HOUR;
    team.worker.tick(late).unwrap();
    team.run.restart();
    team.worker.tick(late).unwrap();
    let first = team.fresh(&task);
    assert_eq!((first.int("next"), first.int("nudges")), (late + HOUR, 1));
    let new = update(&team, &first, "progress", OTHER, json!({"note": "Part one checked."}));
    assert_eq!(new.int("nudges"), 0);
    team.run.restart();
    let mut refreshed = new.clone();
    for n in 1..=3 {
        team.worker.tick(new.int("next") + (n - 1) * HOUR).unwrap();
        refreshed = team.fresh(&task);
        assert_eq!(refreshed.int("nudges"), n);
        assert_eq!(refreshed.text("state"), if n == 3 { "blocked" } else { "open" });
    }
    let counts: Vec<i64> = refreshed
        .items("events")
        .iter()
        .filter(|e| e["event"] == "Follow-up")
        .map(|e| e["count"].as_i64().unwrap())
        .collect();
    assert_eq!(counts, [1, 1, 2, 3]);
    assert_eq!(refreshed.int("next"), 0);
    team.worker.tick(late + 100 * HOUR).unwrap();
    assert_eq!(team.fresh(&task), refreshed);
    assert_eq!(team.fresh(&quiet), quiet);
    assert_eq!(team.needs(OWNER), std::slice::from_ref(&task.id));
    let assigned = update(&team, &refreshed, "reassign", OWNER, json!({"assignee": OWNER}));
    assert_eq!((assigned.int("nudges"), assigned.text("state")), (0, "open"));
    assert_eq!(team.needs(OTHER), std::slice::from_ref(&quiet.id));
}

#[test]
fn private_tasks_and_assignments_do_not_follow_a_departing_member() {
    let mut team = Team::new();
    team.join(ADMIN, "member");
    team.fails(422, OWNER, "room.assign", data(&team, OWNER, ADMIN, json!({})));
    let cross = edit(&team.room, json!({"title": "Cross-room", "assignee": ADMIN}));
    team.fails(404, ADMIN, "room.assign", cross);
    let task = assign(&team, OWNER, OTHER, json!({"cadence": "Daily"}));
    let reverse = assign(&team, OTHER, OWNER, json!({}));
    let other = assign(&team, OWNER, OWNER, json!({}));
    refuse(&team, 403, &task, "reassign", OTHER, json!({"assignee": OWNER}));
    refuse(&team, 403, &task, "cancel", OTHER, json!({}));
    team.change(json!({"members": []}));
    assert_eq!(team.fresh(&task).text("state"), "cancelled");
    assert_eq!(team.try_get(OWNER, &reverse.id).unwrap().text("state"), "cancelled");
    assert_eq!(team.needs(OWNER), std::slice::from_ref(&other.id));
    refuse(&team, 404, &task, "progress", OTHER, json!({"note": "Now private."}));
    team.change(json!({"members": [OTHER]}));
    assert!(team.needs(OTHER).is_empty());
    let stale = json!({"id": team.room.id, "version": 1, "title": "Stale", "assignee": OTHER});
    team.fails(409, OWNER, "room.assign", stale);
}

#[test]
fn leaving_removal_and_room_deletion_stop_reminders() {
    let mut team = Team::new();
    let task = assign(&team, OWNER, OTHER, json!({"cadence": "Every three days"}));
    team.act_as(OTHER, "room.leave", rev(&team.fresh(&team.room)));
    assert_eq!(team.fresh(&task).int("next"), 0);
    team.change(json!({"members": [OTHER]}));
    let replacement = assign(&team, OWNER, OTHER, json!({"cadence": "Daily"}));
    team.act("people.remove", json!({"address": OTHER}));
    assert_eq!(team.fresh(&replacement).text("state"), "cancelled");
    team.worker.tick(replacement.int("next") + 500).unwrap();
    assert!(team.needs(OWNER).is_empty());
    let room = team.fresh(&team.room);
    team.act("room.delete", edit(&room, json!({"name": room.text("name")})));
    assert!(team.items("roomTask").is_empty());
}

#[test]
fn only_the_author_and_room_owner_change_another_persons_task() {
    let mut team = Team::new();
    team.join(ADMIN, "admin");
    team.change(json!({"members": [ADMIN, OTHER]}));
    let item = assign(&team, OTHER, OTHER, json!({}));
    refuse(&team, 403, &item, "cancel", ADMIN, json!({}));
    let changed = update(&team, &item, "reassign", OWNER, json!({"assignee": ADMIN}));
    assert_eq!(team.needs(ADMIN), std::slice::from_ref(&item.id));
    assert!(team.needs(OTHER).is_empty());
    update(&team, &changed, "cancel", OTHER, json!({}));
    assert!(team.needs(ADMIN).is_empty());
}

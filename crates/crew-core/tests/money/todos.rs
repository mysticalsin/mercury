//! Triage uses separate private records. A decision cannot become a to-do.

use chrono::{Days, NaiveDate, Utc};
use chrono_tz::America::Los_Angeles;
use crew_core::{Entry, todos};
use serde_json::{Value, json};

use crate::jobs_base::{Crew, OTHER, rev};
use crate::{act, at, queue, refused};

fn add(c: &Crew, fields: Value) -> Entry {
    act(c, "todo.create", fields)
}

fn decide(c: &Crew, item: &Entry, choice: &str) -> Entry {
    act(c, "todo.decide", at(item, json!({"choice": choice})))
}

fn promise(c: &Crew, kind: &str, note: &Entry, due: &str) -> Entry {
    add(c, json!({"title": "Trail update", "type": kind, "note": rev(note, json!({})), "due": due}))
}

fn note(c: &Crew, text: &str) -> Entry {
    c.note(text, "")
}

fn wake(c: &Crew, at: i64) {
    let tick = todos::MODULE.tick.unwrap();
    c.store.write(|db| tick(db, &c.store.config, at)).unwrap();
}

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

#[test]
fn calendar_days_and_snoozes_survive_a_spring_forward_and_a_restart() {
    let mut c = Crew::new();
    c.act("settings", json!({"group": "personal", "values": {"zone": "America/Los_Angeles"}})).unwrap();
    let la = |d: &str, hour| todos::stamp(day(d), hour, Los_Angeles);
    let task = add(&c, json!({"title": "Team review", "due": "2099-03-12"}));
    let mine = promise(&c, "mine", &note(&c, "Agreed to check."), "2099-03-08");
    assert_eq!([task.int("wake"), mine.int("wake")], [la("2099-03-10", 0), la("2099-03-09", 0)]);
    assert_eq!(la("2099-03-09", 0) - la("2099-03-08", 0), 23 * 60 * 60 * 1000);
    assert!(queue(&c, crate::OWNER).is_empty());
    let meeting = add(&c, json!({"title": "Meeting"}));
    let later = decide(&c, &meeting, "tomorrow");
    let tomorrow = Utc::now().with_timezone(&Los_Angeles).date_naive().checked_add_days(Days::new(1)).unwrap();
    assert_eq!(later.int("wake"), todos::stamp(tomorrow, 9, Los_Angeles));
    c.restart();
    for (tick, expected) in [
        (later.int("wake") - 1, vec![]),
        (later.int("wake"), vec![&later]),
        (la("2099-03-09", 0), vec![&later, &mine]),
        (la("2099-03-10", 0), vec![&later, &mine, &task]),
    ] {
        wake(&c, tick);
        let mut found = queue(&c, crate::OWNER);
        let mut wanted: Vec<String> = expected.iter().map(|item| item.id.clone()).collect();
        found.sort();
        wanted.sort();
        assert_eq!(found, wanted);
    }
    refused(409, c.act("todo.decide", rev(&later, json!({"choice": "done"}))));
    let snoozed = decide(&c, &c.load(&meeting.id), "week");
    assert!(!queue(&c, crate::OWNER).contains(&meeting.id));
    decide(&c, &snoozed, "restore");
    assert!(queue(&c, crate::OWNER).contains(&meeting.id));
}

#[test]
fn a_bulk_clear_is_bound_to_the_reviewed_set_and_leaves_everything_else() {
    let c = Crew::new();
    c.join();
    let one = add(&c, json!({"title": "First"}));
    let two = add(&c, json!({"title": "Second"}));
    let kept = promise(&c, "mine", &note(&c, "Agreed."), "2000-01-01");
    let draft = act(&c, "mail.prepare", json!({"thread": c.main.id, "to": ["reader@example.invalid"],
        "subject": "Subject", "text": "Review please"}));
    let question = c.advance(&c.send("/page Map"));
    let approval = c.advance(&c.send("/file Guide.txt | Reviewed"));
    let mut protected: Vec<String> =
        [&kept, &draft, &question, &approval].iter().map(|item| item.id.clone()).collect();
    protected.sort();
    let mut all = protected.clone();
    all.extend([one.id.clone(), two.id.clone()]);
    all.sort();
    let mut found = queue(&c, crate::OWNER);
    found.sort();
    assert_eq!(found, all);
    for invalid in [vec![&one], vec![&one, &two, &draft], vec![&one, &one], vec![&one, &kept]] {
        let items: Vec<Value> = invalid.iter().map(|item| rev(item, json!({}))).collect();
        refused(409, c.act("todo.clear", json!({"items": items})));
    }
    refused(404, c.act("todo.decide", rev(&approval, json!({"choice": "done"}))));
    let revised = act(&c, "todo.edit", at(&one, json!({"title": "New first"})));
    refused(409, c.act("todo.clear", json!({"items": [rev(&one, json!({})), rev(&two, json!({}))]})));
    let cleared = c.act("todo.clear", json!({"items": [rev(&revised, json!({})), rev(&two, json!({}))]}));
    assert_eq!(cleared.unwrap(), json!({"count": 2}));
    let mut found = queue(&c, crate::OWNER);
    found.sort();
    assert_eq!(found, protected);
    assert!(queue(&c, OTHER).is_empty());
    refused(404, c.act_as(OTHER, "todo.decide", rev(&one, json!({"choice": "restore"}))));
    decide(&c, &c.load(&one.id), "restore");
    assert!(queue(&c, crate::OWNER).contains(&one.id));
}

#[test]
fn a_promise_tracks_one_approved_source_and_follows_up_privately() {
    let c = Crew::new();
    c.join();
    let unreviewed = note(&c, "Unreviewed");
    c.change(&unreviewed, json!({"state": "pending"}));
    let data = serde_json::Value::Object(note(&c, "Shared").data);
    let shared = c.store.edit(&c.wid, crate::OWNER, |ctx| ctx.create("knowledge", data, "workspace"));
    let (specialist, _) = c.hire("Specialist", json!({}));
    for wrong in [c.load(&unreviewed.id), shared.unwrap(), c.note("Private to specialist", &specialist.id)] {
        let data = json!({"title": "x", "type": "mine", "due": "2000-01-01", "note": rev(&wrong, json!({}))});
        refused(422, c.act("todo.create", data));
    }
    let source_note = note(&c, "Rae promised to check the path");
    let item = promise(&c, "theirs", &source_note, "2000-01-01");
    assert!(c.items_of(OTHER).is_empty());
    let again = json!({"title": "x", "type": "theirs", "due": "2000-01-01", "note": rev(&source_note, json!({}))});
    refused(422, c.act("todo.create", again));
    refused(422, c.act("todo.decide", rev(&item, json!({"choice": "done"}))));
    let spec = json!({"to": ["reader@example.invalid"], "subject": "Path", "text": "How is the work going?"});
    let job = act(&c, "todo.followup", at(&item, spec.clone()));
    assert_eq!(job.text("wait"), "draft");
    refused(422, c.act("todo.followup", at(&c.load(&item.id), spec.clone())));
    assert!(c.items("artifact").is_empty());
    c.respond(&job, "deny", json!({})).unwrap();
    assert!(queue(&c, crate::OWNER).contains(&item.id));
    let source = c.load(source_note.text("source"));
    let off = c.change(&source, json!({"enabled": false}));
    assert!(queue(&c, crate::OWNER).is_empty());
    refused(422, c.act("todo.followup", at(&c.load(&item.id), spec.clone())));
    c.change(&off, json!({"enabled": true}));
    assert!(queue(&c, crate::OWNER).contains(&item.id));
    c.change(&c.load(&source_note.id), json!({"text": "Updated", "title": "Changed"}));
    assert!(queue(&c, crate::OWNER).is_empty());
    refused(422, c.act("todo.decide", rev(&c.load(&item.id), json!({"choice": "not-promise"}))));
    decide(&c, &c.load(&item.id), "dismiss");
}

trait Others {
    fn items_of(&self, actor: &str) -> Vec<Entry>;
}

impl Others for Crew {
    fn items_of(&self, actor: &str) -> Vec<Entry> {
        self.store.view(&self.wid, actor, |ctx| ctx.all("todo")).unwrap()
    }
}

#[test]
fn delegation_stop_retry_denial_and_an_approved_page() {
    let c = Crew::new();
    let task = add(&c, json!({"title": "Check the route", "text": "Verify the bridge."}));
    let hand = |item: &Entry| act(&c, "todo.delegate", at(item, json!({"instructions": "/page Checklist"})));
    let run = hand(&task);
    assert!(queue(&c, crate::OWNER).is_empty());
    refused(422, c.act("todo.decide", rev(&c.load(&task.id), json!({"choice": "done"}))));
    let stopped = act(&c, "job.stop", at(&run, json!({})));
    assert_eq!(queue(&c, crate::OWNER), std::slice::from_ref(&task.id));
    let request = c.advance(&act(&c, "job.retry", json!({"id": stopped.id})));
    assert_eq!(request.get("proposal")["text"], "Check the route\nVerify the bridge.");
    assert_eq!(queue(&c, crate::OWNER), std::slice::from_ref(&request.id));
    c.respond(&request, "deny", json!({})).unwrap();
    assert_eq!(queue(&c, crate::OWNER), std::slice::from_ref(&task.id));
    let updated = act(&c, "todo.edit", at(&c.load(&task.id), json!({"title": "New plan"})));
    refused(422, c.act("job.retry", json!({"id": request.id})));
    let request = c.advance(&hand(&updated));
    c.respond(&request, "approve", json!({})).unwrap();
    let saved = c.advance(&request);
    assert_eq!(c.load(saved.text("output")).text("text").trim(), "New plan");
    assert_eq!(c.load(&task.id).text("state"), "delegated");
    assert_eq!(decide(&c, &c.load(&task.id), "done").text("state"), "done");
}

#[test]
fn a_changed_replacement_or_source_revokes_an_old_follow_up() {
    let c = Crew::new();
    let item = promise(&c, "theirs", &note(&c, "Handover"), "2000-01-01");
    let spec = json!({"to": ["team@example.invalid"], "subject": "Handover", "text": "Please share the notes."});
    let old = act(&c, "todo.followup", at(&item, spec.clone()));
    let next = act(&c, "mail.replace", at(&old, spec.clone()));
    assert_eq!(c.load(&item.id).text("followup"), next.id);
    assert_eq!(next.text("followupFor"), item.id);
    c.respond(&next, "deny", json!({})).unwrap();
    let newer = act(&c, "job.retry", json!({"id": next.id}));
    assert_eq!(c.load(&item.id).text("followup"), newer.id);
    let source = c.items("source").remove(0);
    c.change(&source, json!({"enabled": false}));
    refused(422, c.respond(&newer, "approve", json!({})));
    refused(422, c.act("mail.replace", at(&newer, spec)));
    c.respond(&newer, "deny", json!({})).unwrap();
    assert!(c.items("artifact").is_empty());
}

#[test]
fn the_brief_is_personal_and_dates_are_strict() {
    let c = Crew::new();
    let first = add(&c, json!({"title": "Remember the route"}));
    let answer = c.advance(&c.send("What needs me?"));
    assert!(answer.text("result").contains(first.text("title")));
    let (agent, _) = c.hire("Specialist", json!({}));
    refused(422, c.try_send("Inspect", json!({"handoff": answer.id, "delegate": agent.id})));
    let run = c.advance(&c.send_with("/needs", json!({"delegate": agent.id})));
    assert_eq!(run.text("status"), "failed");
    for bad in ["2025/04/05", "2025-02-30", "1000-03-02", "20251215"] {
        refused(422, c.act("todo.create", json!({"title": "No", "due": bad})));
    }
    refused(422, c.act("todo.create", json!({"title": "No", "type": "mine"})));
    refused(422, c.act("todo.create", json!({"title": "No", "priority": 1})));
    refused(422, c.act("todo.create", json!({"title": "  "})));
    refused(422, c.act("todo.create", json!({"title": "Zone", "due": "2099-01-01", "zone": "Mars/Base"})));
}

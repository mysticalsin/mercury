//! Review cards: edits, redirects and the replacement or expiry of scheduled requests.

use crate::jobs_base;

use crew_core::now;
use jobs_base::{Crew, rev, status};
use serde_json::json;

const WEEK: i64 = 7 * 24 * 60 * 60 * 1000;

#[test]
fn an_edit_in_another_window_makes_the_shown_card_stale() {
    let c = Crew::new();
    let body = (0..80).map(|n| format!("Station {n}: safe")).collect::<Vec<_>>().join("\n");
    let card = c.advance(&c.send(&format!("/file Notes.txt | {body}")));
    assert_eq!(card.get("proposal")["text"], body.as_str());
    let text = format!("Correction\n{body}");
    let revised = c.entry(c.respond(&card, "edit", json!({"name": "Revised.txt", "text": text})));
    assert!(revised.has("edited"));
    assert_eq!(status(c.respond(&card, "approve", json!({}))), 409);
    for bad in [json!({"name": "../x.txt", "text": "a"}), json!({"name": "x.txt"}), json!({"text": "a"})] {
        assert_eq!(status(c.respond(&revised, "edit", bad)), 422);
    }
    assert_eq!(status(c.respond(&revised, "approve", json!({"text": "Sneaked in"}))), 422);
    assert_eq!(status(c.respond(&revised, "forget", json!({}))), 422);
    assert_eq!(status(c.respond(&revised, "maybe", json!({}))), 422);
    let done = c.approve(&revised);
    assert_eq!(done.text("result"), "Saved Revised.txt in Text and code.");
    assert_eq!(c.items("artifact")[0].text("text"), text);
}

#[test]
fn a_redirect_is_one_off_and_never_approves_the_old_request() {
    let c = Crew::new();
    let schedule = c.schedule("/draft First | Draft");
    let first = c.advance(&c.occurrence(&schedule, None));
    assert_eq!(status(c.act("job.redirect", rev(&first, json!({"text": " "})))), 422);
    assert_eq!(c.get(&first).text("status"), "waiting");
    let old = c.entry(c.act("job.redirect", rev(&first, json!({"text": "/page Instead | Second"}))));
    assert_eq!(status(c.respond(&first, "approve", json!({}))), 409);
    assert_eq!((old.text("status"), old.text("decision")), ("cancelled", "redirected"));
    assert_eq!(old.text("result"), "Replaced by your new request. This proposal was not saved.");
    let change = c.advance(&c.load(old.text("replacedBy")));
    assert_eq!(
        (change.text("revises"), change.text("wait"), change.text("schedule")),
        (old.id.as_str(), "approval", "")
    );
    assert_eq!(c.get(&schedule).text("prompt"), "/draft First | Draft");
    assert!(c.items("artifact").is_empty());
    c.approve(&change);
    let names: Vec<String> = c.items("artifact").iter().map(|a| a.text("name").into()).collect();
    assert_eq!(names, ["Instead"]);
}

#[test]
fn a_redirect_still_asks_under_just_do_it() {
    let c = Crew::new();
    let first = c.advance(&c.send("/draft First | Draft"));
    assert_eq!(status(c.act("job.redirect", rev(&c.advance(&c.send("/today")), json!({"text": "x"})))), 422);
    c.change(&c.main, json!({"closed": true}));
    assert_eq!(status(c.act("job.redirect", rev(&first, json!({"text": "/page New | Text"})))), 422);
    assert_eq!(c.get(&first), first);
    c.change(&c.main, json!({"closed": false}));
    let trusted = c.change(&c.lead, json!({"permission": "Just do it"}));
    let first = c.change(&first, json!({"configVersion": trusted.version, "senderVersion": trusted.version}));
    let old = c.entry(c.act("job.redirect", rev(&first, json!({"text": "/page New | Text"}))));
    let follow = c.advance(&c.load(old.text("replacedBy")));
    assert_eq!((follow.text("permission"), follow.text("wait")), ("Ask me first", "approval"));
}

#[test]
fn a_question_on_a_schedule_is_answered_in_place() {
    let c = Crew::new();
    let schedule = c.schedule("/page Journal");
    let question = c.advance(&c.occurrence(&schedule, None));
    assert_eq!((question.text("wait"), question.has("askUntil")), ("question", false));
    c.respond(&question, "answer", json!({"text": "Clear skies today"})).unwrap();
    let approval = c.advance(&question);
    assert_eq!(approval.text("question"), "Save Journal?");
    assert!(approval.int("askUntil") > now() + WEEK - 60_000);
    let done = c.approve(&approval);
    assert_eq!(done.text("result"), "Saved Journal in Pages.");
    let output = c.load(done.text("output"));
    assert_eq!((output.text("text"), output.text("job")), ("Clear skies today", done.id.as_str()));
    assert_eq!(done.text("schedule"), schedule.id);
}

#[test]
fn an_identical_scheduled_request_replaces_the_old_card_once_it_is_ready() {
    let mut c = Crew::new();
    let schedule = c.schedule("/draft Note | Review");
    let first = c.advance(&c.occurrence(&schedule, None));
    c.restart();
    let second = c.occurrence(&schedule, Some(&first));
    c.tick();
    assert_eq!(c.get(&first).text("status"), "waiting");
    let second = c.advance(&second);
    assert_eq!((second.text("supersedes"), second.text("wait")), (first.id.as_str(), "approval"));
    let older = c.get(&first);
    assert_eq!((older.text("decision"), older.text("replacedBy")), ("superseded", second.id.as_str()));
    assert_eq!(older.text("result"), "A more recent run asks for the same thing. Review that run instead.");
    assert_eq!(status(c.respond(&first, "approve", json!({}))), 409);
    c.approve(&second);
    assert_eq!(c.items("artifact").len(), 1);
}

#[test]
fn an_edited_or_different_card_is_never_replaced() {
    let c = Crew::new();
    let schedule = c.schedule("/draft Note | Review");
    let first = c.advance(&c.occurrence(&schedule, None));
    // Saved unchanged, so only the edit itself shows that a person is working on it.
    let edited = c.entry(c.respond(&first, "edit", json!({"name": "Note", "text": "Review"})));
    assert_eq!(edited.get("proposal"), first.get("proposal"));
    assert!(!crew_core::schedule_review::eligible(&edited, &schedule));
    assert!(crew_core::schedule_review::eligible(&first, &schedule));
    let second = c.advance(&c.occurrence(&schedule, Some(&edited)));
    assert_eq!((second.text("wait"), second.has("supersedes")), ("approval", false));
    assert_eq!(c.get(&first).text("status"), "waiting");
}

#[test]
fn a_scheduled_request_expires_after_a_week_and_a_manual_one_stays() {
    let mut c = Crew::new();
    let schedule = c.schedule("/page Expiry | Needs review");
    let automatic = c.advance(&c.occurrence(&schedule, None));
    let manual = c.advance(&c.send("/page Current | Notes"));
    let late = c.change(&automatic, json!({"askUntil": now()}));
    let refused = c.respond(&late, "approve", json!({})).unwrap_err();
    assert_eq!(refused.message, "This request expired. Open a recent run instead.");
    let until = now() + WEEK;
    let automatic = c.change(&late, json!({"askUntil": until}));
    c.restart();
    c.worker.tick(until - 1001).unwrap();
    assert_eq!(c.get(&automatic).text("status"), "waiting");
    c.worker.tick(until).unwrap();
    let ended = c.get(&automatic);
    assert_eq!((ended.text("decision"), ended.text("status")), ("expired", "cancelled"));
    assert_eq!(ended.text("result"), "The scheduled request expired after 7 days. Nothing was saved.");
    assert_eq!(c.get(&manual).text("status"), "waiting");
    assert!(c.items("artifact").is_empty());
}

#[test]
fn a_decision_no_feature_can_apply_is_refused_instead_of_saved_as_a_page() {
    let c = Crew::new();
    for tool in ["forget", "save", "email"] {
        let card = c.advance(&c.send("/page Trail | Text"));
        let card = c.change(&card, json!({"proposal": {"tool": tool, "name": "Trail", "text": "Text"}}));
        let done = c.approve(&card);
        assert_eq!(
            (done.text("status"), done.text("result")),
            ("failed", "This version of Mercury cannot continue this run.")
        );
    }
    assert!(c.items("artifact").is_empty());
}

#[test]
fn a_save_needs_the_decision_that_its_permission_asks_for() {
    let c = Crew::new();
    for (permission, decision) in
        [("Ask me first", ""), ("Ask me first", "policy"), ("Ask me first", "denied"), ("Read only", "approved")]
    {
        let card = c.advance(&c.send("/page Trail | Text"));
        let fields = json!({"permission": permission, "decision": decision, "phase": "apply", "status": "running"});
        let done = c.advance(&c.change(&card, fields));
        assert_eq!((done.text("status"), done.text("result")), ("failed", "Approval required."));
    }
    assert!(c.items("artifact").is_empty());
}

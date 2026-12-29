//! A notification can change visibility without authorizing or changing the work.

use crate::jobs_base;

use jobs_base::{Crew, OTHER, OWNER, rev, status};
use serde_json::{Value, json};

fn notch(c: &Crew, actor: &str) -> Value {
    c.snapshot(&c.wid, actor)["notch"].take()
}

#[test]
fn a_dismissal_survives_restart_but_not_an_edit_or_decision() {
    let mut c = Crew::new();
    let pending = c.advance(&c.send("/page Trail | First"));
    c.act("notch.dismiss", rev(&pending, json!({}))).unwrap();
    c.act("notch.dismiss", rev(&pending, json!({}))).unwrap();
    c.restart();
    let snapshot = c.snapshot(&c.wid, OWNER);
    assert_eq!(snapshot["notch"]["dismissed"], json!([pending.id]));
    assert_eq!(snapshot["inbox"]["ids"], json!([pending.id]));
    assert_eq!(c.get(&pending), pending);
    c.act("notch.restore", rev(&pending, json!({}))).unwrap();
    assert_eq!(notch(&c, OWNER)["dismissed"], json!([]));
    c.act("notch.dismiss", rev(&pending, json!({}))).unwrap();
    let updated = c.entry(c.respond(&pending, "edit", json!({"name": "Notes", "text": "Second"})));
    assert_eq!(status(c.act("notch.dismiss", rev(&pending, json!({})))), 409);
    assert_eq!(notch(&c, OWNER)["dismissed"], json!([]));
    c.act("notch.dismiss", rev(&updated, json!({}))).unwrap();
    c.respond(&updated, "deny", json!({})).unwrap();
    assert_eq!(status(c.act("notch.restore", rev(&c.get(&updated), json!({})))), 403);
    let left: i64 = c.store.read(|db| Ok(db.query_row("SELECT count(*) FROM notch_cards", [], |r| r.get(0))?)).unwrap();
    assert_eq!(left, 0);
    assert!(c.items("artifact").is_empty());
}

#[test]
fn a_reminder_is_claimed_once_and_only_when_banners_are_allowed() {
    let mut c = Crew::new();
    let question = c.advance(&c.send("/file Cabin.txt"));
    assert_eq!(status(c.act("notch.dismiss", rev(&question, json!({})))), 422);
    let prefs =
        |c: &Crew, value: Value| c.sql("UPDATE accounts SET prefs=? WHERE address=?", (value.to_string(), OWNER));
    let claim = |c: &Crew| c.act("notch.remind", rev(&question, json!({}))).unwrap();
    prefs(&c, json!({"notch": true, "banners": true}));
    let early = claim(&c);
    let left = early["remaining"].as_i64().unwrap();
    assert!(early["claimed"] == false && left > 110_000 && left <= 120_000, "{early}");
    c.sql("UPDATE entries SET updated=updated-120000 WHERE id=?", [&question.id]);
    for refused in [
        json!({"notch": false, "banners": true}),
        json!({"notch": true, "banners": false}),
        json!({"notch": true, "banners": true, "discreet": true}),
        json!({"notch": true, "banners": true, "notify": "Nothing"}),
        json!({"notch": true, "banners": true, "pause": crew_core::now() + 60_000}),
    ] {
        prefs(&c, refused);
        assert_eq!(claim(&c), json!({"claimed": false, "remaining": 0}));
    }
    prefs(&c, json!({"notch": true, "banners": true, "notify": "Everything"}));
    let muted = json!({"notifyAgents": {c.lead.id.clone(): "Nothing"}}).to_string();
    c.sql("UPDATE members SET prefs=? WHERE address=?", (muted, OWNER));
    assert_eq!(claim(&c)["claimed"], false);
    c.sql("UPDATE members SET prefs='{}' WHERE address=?", [OWNER]);
    assert_eq!(claim(&c)["claimed"], true);
    c.restart();
    assert_eq!(claim(&c)["claimed"], false);
    assert_eq!(notch(&c, OWNER)["reminded"], json!([question.id]));
    c.respond(&question, "answer", json!({"text": "Meet at noon."})).unwrap();
    let approval = c.advance(&question);
    assert_eq!(notch(&c, OWNER)["reminded"], json!([]));
    assert_eq!(status(c.act("notch.remind", rev(&approval, json!({})))), 422);
}

#[test]
fn cards_are_private_to_the_person_who_decides() {
    let c = Crew::new();
    c.join();
    let item = c.advance(&c.send("/page Travel | Updated."));
    for op in ["notch.dismiss", "notch.restore", "notch.remind"] {
        assert_eq!(status(c.act_as(OTHER, op, rev(&item, json!({})))), 404);
    }
    assert_eq!(notch(&c, OTHER)["dismissed"], json!([]));
}

#[test]
fn a_room_host_and_a_requester_have_separate_cards() {
    let c = Crew::new();
    c.join();
    let (a, _) = c.hire("Reader", json!({"shared": true}));
    let (_, thread) = c.room(&[&a]);
    let gate = c.entry(c.act_as(OTHER, "job.send", json!({"thread": thread.id, "prompt": "/page Team | Draft"})));
    assert_eq!(status(c.act_as(OTHER, "notch.dismiss", rev(&gate, json!({})))), 403);
    c.act("notch.dismiss", rev(&gate, json!({}))).unwrap();
    assert_eq!(notch(&c, OWNER)["dismissed"], json!([gate.id]));
    assert_eq!(notch(&c, OTHER)["dismissed"], json!([]));
    c.act("job.respond", rev(&gate, json!({"choice": "approve"}))).unwrap();
    let decision = c.advance(&gate);
    assert_eq!(notch(&c, OWNER)["dismissed"], json!([]));
    assert_eq!(status(c.act("notch.dismiss", rev(&decision, json!({})))), 403);
    c.act_as(OTHER, "notch.dismiss", rev(&decision, json!({}))).unwrap();
    assert_eq!(notch(&c, OWNER)["dismissed"], json!([]));
    assert_eq!(c.inbox(OTHER)["ids"], json!([gate.id]));
    assert_eq!(notch(&c, OTHER)["dismissed"], json!([gate.id]));
}

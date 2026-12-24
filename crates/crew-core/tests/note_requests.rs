//! Correcting or forgetting one personal note from chat.

use crate::jobs_base;

use crew_core::Entry;
use jobs_base::{Crew, OTHER, rev, status};
use serde_json::{Value, json};

struct Notes {
    crew: Crew,
    venue: Entry,
}

impl std::ops::Deref for Notes {
    type Target = Crew;
    fn deref(&self) -> &Crew {
        &self.crew
    }
}

fn setup() -> Notes {
    let crew = Crew::new();
    let data = json!({"title": "Venue", "text": "The Cedar Fair is in the south hall."});
    let venue = crew.entry(crew.act("brain.add", data));
    Notes { crew, venue }
}

impl Notes {
    fn say(&self, prompt: &str) -> Entry {
        self.settle(&self.send(prompt))
    }

    fn add(&self, data: Value) -> Entry {
        self.entry(self.act("brain.add", data))
    }

    fn approved(&self, job: &Entry, choice: &str) -> Entry {
        self.respond(job, choice, json!({})).unwrap();
        self.settle(job)
    }

    fn missing(&self, id: &str) -> bool {
        self.store.view(&self.wid, jobs_base::OWNER, |ctx| ctx.load(id)).unwrap().is_none()
    }
}

#[test]
fn that_is_wrong_targets_only_the_last_citation_and_keeps_history() {
    let mut n = setup();
    assert_eq!(n.say("That’s wrong, it’s the east hall.").text("status"), "failed");
    assert_eq!(n.say("/search Cedar").items("citations").len(), 1);
    let target = n.say("That’s wrong, it’s the east hall.");
    assert_eq!(target.text("wait"), "approval");
    assert_eq!(target.get("noteTarget")["id"], n.venue.id);
    assert!(!serde_json::to_string(&target.data).unwrap().contains("south hall"));
    assert_eq!(n.say("yes").text("status"), "failed");
    assert_eq!(n.get(&n.venue).text("text"), n.venue.text("text"));
    let other_name = json!({"name": "Another title", "text": "Elsewhere"});
    assert_eq!(status(n.respond(&target, "edit", other_name)), 422);
    let edit = json!({"name": "Personal note", "text": "Cedar Fair uses the east hall."});
    n.respond(&target, "edit", edit).unwrap();
    let updated = n.get(&target);
    assert_eq!(status(n.respond(&target, "approve", json!({}))), 409);
    n.respond(&updated, "approve", json!({})).unwrap();
    n.crew.restart();
    let done = n.settle(&updated);
    assert_eq!(done.text("output"), n.venue.id, "{}", done.text("result"));
    assert_eq!(n.get(&n.venue).text("text"), "Cedar Fair uses the east hall.");
    let history = n.store.view(&n.wid, jobs_base::OWNER, |ctx| crew_core::library::versions(ctx, &n.venue.id)).unwrap();
    assert_eq!(serde_json::to_value(history).unwrap()[0]["values"]["text"], n.venue.text("text"));
    let handoff = json!({"thread": n.main.id, "prompt": "/today", "handoff": done.id});
    assert_eq!(status(n.act("job.send", handoff)), 422);
    assert!(n.say("/search Venue").text("result").contains("east hall"));
}

#[test]
fn a_retry_keeps_the_same_note_and_forgetting_needs_its_own_choice() {
    let mut n = setup();
    n.change(&n.lead, json!({"permission": "Just do it"}));
    n.say("/search Cedar");
    let original = n.say("That's wrong, it's the north hall.");
    assert_eq!(original.text("status"), "waiting");
    n.respond(&original, "deny", json!({})).unwrap();
    let other = n.add(json!({"title": "Bike shed", "text": "Iron lock"}));
    n.say("/search Iron");
    let retry = n.entry(n.act("job.retry", json!({"id": original.id})));
    let retry = n.settle(&retry);
    assert_eq!(retry.get("noteTarget"), original.get("noteTarget"));
    assert_eq!(n.approved(&retry, "approve").text("status"), "completed");
    assert_eq!(n.get(&other).text("text"), "Iron lock");
    let forget = n.say("forget Venue");
    assert_eq!(forget.text("wait"), "approval", "{}", forget.text("result"));
    for choice in ["answer", "approve", "edit"] {
        assert_eq!(status(n.respond(&forget, choice, json!({}))), 422, "{choice}");
    }
    assert_eq!(n.get(&n.venue).text("text"), "the north hall.");
    n.respond(&forget, "forget", json!({})).unwrap();
    n.crew.restart();
    assert_eq!(n.settle(&forget).text("status"), "completed");
    assert!(n.missing(&n.venue.id) && n.missing(n.venue.text("source")));
    let history: i64 = n
        .store
        .read(|db| Ok(db.query_row("SELECT count(*) FROM revisions WHERE entry=?", [&n.venue.id], |r| r.get(0))?))
        .unwrap();
    assert_eq!(history, 0);
}

#[test]
fn ambiguous_shared_other_pending_and_unrelated_exchanges_stop() {
    let n = setup();
    let (scout, _) = n.hire("Scout", json!({}));
    n.add(json!({"title": "Shared", "text": "Cedar", "scope": "workspace"}));
    n.add(json!({"title": "Other", "text": "Cedar", "agent": scout.id}));
    n.add(json!({"title": "Hidden", "text": "Cedar", "sourceType": "Imported"}));
    n.add(json!({"title": "venue", "text": "Cedar"}));
    for title in ["Venue", "Shared", "Other", "Hidden", "Cedar"] {
        assert_eq!(n.say(&format!("/forget {title}")).text("status"), "failed", "{title}");
    }
    n.say("/search Cedar");
    assert_eq!(n.say("That's wrong, it's one.").text("status"), "failed");
    n.say("/today");
    assert_eq!(n.say("That's wrong, it's two.").text("status"), "failed");
    let delegated = n.send_with("/forget Other", json!({"delegate": scout.id}));
    assert_eq!(n.settle(&delegated).text("status"), "failed");
    assert_eq!(n.items("knowledge").len(), 5);
}

#[test]
fn read_only_or_a_changed_note_stops_before_and_after_the_answer() {
    let n = setup();
    let lead = n.change(&n.lead, json!({"permission": "Read only"}));
    assert_eq!(n.say("/forget Venue").text("status"), "failed");
    n.change(&lead, json!({"permission": "Ask me first"}));
    let edit = n.say("/correct Venue");
    assert_eq!(edit.text("wait"), "question");
    n.respond(&edit, "answer", json!({"text": "New venue"})).unwrap();
    let approval = n.settle(&edit);
    assert_eq!(approval.text("wait"), "approval");
    let source = n.load(n.venue.text("source"));
    let off = n.entry(n.act("source.toggle", rev(&source, json!({"enabled": false}))));
    n.act("source.toggle", rev(&off, json!({"enabled": true}))).unwrap();
    assert_eq!(status(n.respond(&approval, "approve", json!({}))), 409);
    n.act("job.stop", rev(&approval, json!({}))).unwrap();
    let deleted = n.say("/forget Venue");
    n.respond(&deleted, "forget", json!({})).unwrap();
    let change = json!({"title": "Venue", "text": "From another window"});
    n.act("brain.edit", rev(&n.venue, change)).unwrap();
    assert_eq!(n.settle(&deleted).text("status"), "failed");
    assert_eq!(n.get(&n.venue).text("text"), "From another window");
}

#[test]
fn only_the_requester_decides_and_an_inferred_note_waits_for_review_again() {
    let n = setup();
    n.join();
    let job = n.say("/remember Bicycle workshop");
    let item = n.load(n.approved(&job, "approve").text("output"));
    n.act("brain.review", rev(&item, json!({"decision": "approved"}))).unwrap();
    let change = n.say("/correct Bicycle workshop | Garden workshop");
    let theirs = rev(&change, json!({"choice": "approve"}));
    assert_eq!(status(n.act_as(OTHER, "job.respond", theirs)), 404);
    let done = n.approved(&change, "approve");
    let edited = n.load(done.text("output"));
    let now = (edited.text("title"), edited.text("text"), edited.text("state"));
    assert_eq!(now, ("Garden workshop", "Garden workshop", "pending"), "{}", done.text("result"));
    assert!(n.say("/search Garden").items("citations").is_empty());
}

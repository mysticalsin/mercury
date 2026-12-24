//! Before and after a meeting: the brief from the person's own records, the follow-up that waits
//! for a press, sharing chosen parts for review, and who of a meeting has a page.

use crate::jobs_base;

use std::sync::{Arc, RwLock};

use crew_core::{Config, Store};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, status};
use serde_json::{Value, json};
use workspace_core::{CreateMeetingInput, MeetingEdit, MeetingRecord, NoteEdit, WorkspaceVault};

fn with_notes() -> (Crew, WorkspaceVault) {
    let mut c = Crew::new();
    let vault = WorkspaceVault::open_or_init(c.dir.path().join("vault"), "Notes").unwrap();
    let notebook = Arc::new(RwLock::new(vault.clone()));
    let config = Config { user: OWNER.into(), notebook: Some(notebook), ..Config::default() };
    *config.models.write().unwrap() = vec!["Local tools".into(), FIXTURE.into()];
    c.store = Store::open(c.store.path(), Arc::new(config)).unwrap();
    c.restart();
    (c, vault)
}

fn meet(vault: &WorkspaceVault, title: &str, people: &[&str], transcript: &str) -> MeetingRecord {
    let input = json!({ "title": title, "date": "2026-12-01", "attendees": people, "transcript": transcript });
    vault.create_meeting(serde_json::from_value::<CreateMeetingInput>(input).unwrap()).unwrap()
}

const SAID: &str = "Claire Dubois: Quietly, the harbour.\nDecision: Dredge in May.\nAction: Claire Dubois will send the survey by Friday.";

fn said(c: &Crew, title: &str, people: &[&str]) -> Value {
    c.act("meeting.brief", json!({"title": title, "people": people})).unwrap()
}

fn texts(list: &Value) -> String {
    list.as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect::<Vec<_>>().join(" | ")
}

#[test]
fn a_brief_needs_no_calendar_and_links_every_line_to_its_source() {
    let (c, vault) = with_notes();
    let nothing = said(&c, "Harbour works", &[]);
    for part in ["earlier", "mine", "theirs", "decisions", "notes"] {
        assert_eq!(nothing[part], json!([]), "{part}");
    }
    let meeting = meet(&vault, "Harbour works", &["Claire Dubois"], SAID);
    let note = vault.save_note(workspace_core::NoteEdit { title: Some("Claire".into()), body: Some("Claire Dubois likes charts.".into()), ..NoteEdit::default() }).unwrap();

    let brief = said(&c, "Harbour works", &["Claire Dubois"]);
    assert_eq!(brief["earlier"][0]["id"], meeting.id.as_str(), "{brief}");
    assert_eq!(brief["notes"][0]["id"], note.id.as_str(), "{brief}");
    assert!(texts(&brief["decisions"]).contains("Dredge in May"), "{brief}");
    assert!(texts(&brief["theirs"]).contains("send the survey"), "{brief}");
    assert_eq!((brief["theirs"][0]["store"].as_str(), brief["theirs"][0]["source"].as_str()), (Some("meeting"), Some(meeting.id.as_str())));
    assert_eq!(brief["mine"], json!([]), "{brief}");
}

#[test]
fn a_brief_tells_nobody_else_what_is_private() {
    let (c, vault) = with_notes();
    meet(&vault, "Harbour works", &["Claire Dubois"], SAID);
    c.join();
    let theirs = c.act_as(OTHER, "meeting.brief", json!({"title": "Harbour works", "people": ["Claire Dubois"]})).unwrap();
    assert_eq!(theirs["earlier"], json!([]), "{theirs}");
    assert_eq!(theirs["decisions"], json!([]), "{theirs}");
    assert_eq!(theirs["theirs"], json!([]), "{theirs}");
}

#[test]
fn the_follow_up_is_a_mail_card_that_waits_and_has_no_transcript() {
    let (c, vault) = with_notes();
    let meeting = meet(&vault, "Harbour works", &["Claire Dubois"], SAID);
    // The rules' summary quotes the first lines, so the person's own summary stands in its place.
    vault.update_meeting(&meeting.id, MeetingEdit { summary: Some("We agreed on the works.".into()), ..MeetingEdit::default() }).unwrap();
    let made = c.act("meeting.followup", json!({"id": meeting.id, "to": ["claire@acme.example"]})).unwrap();
    let job = c.load(made["job"]["id"].as_str().unwrap());
    let card = job.view().to_string();
    assert!(card.contains("claire@acme.example") && card.contains("Follow-up: Harbour works") && card.contains("Dredge in May"), "{card}");
    assert!(!card.contains("Quietly"), "the transcript went in: {card}");
    assert!(card.contains("waiting"), "it must wait for a press: {card}");
    assert_eq!(job.text("thread"), made["thread"].as_str().unwrap());
    // Somebody else's meeting is not there to write about.
    c.join();
    assert_eq!(status(c.act_as(OTHER, "meeting.followup", json!({"id": meeting.id, "to": ["x@acme.example"]}))), 404);
}

#[test]
fn chosen_parts_wait_for_review_leave_the_transcript_out_and_can_be_taken_back() {
    let (c, vault) = with_notes();
    let meeting = meet(&vault, "Harbour works", &["Claire Dubois"], SAID);
    let parts = json!(["summary", "decisions"]);
    let shown = c.act("meeting.preview", json!({"id": meeting.id, "parts": parts})).unwrap();
    let text = shown["text"].as_str().unwrap();
    assert!(text.contains("Dredge in May") && !text.contains("## Transcript") && !text.contains("## Actions"), "{text}");
    // Only the words that were looked at go.
    assert_eq!(status(c.act("meeting.share", json!({"id": meeting.id, "parts": parts, "seen": "other words"}))), 422);
    // The title goes too, so words seen without it are not enough.
    assert_eq!(status(c.act("meeting.share", json!({"id": meeting.id, "parts": parts, "seen": text}))), 422);
    let seen = format!("{}\n\n{text}", shown["title"].as_str().unwrap());
    assert!(c.items_of_everyone("knowledge").is_empty());

    let source = c.act("meeting.share", json!({"id": meeting.id, "parts": parts, "seen": seen})).unwrap()["source"].as_str().unwrap().to_string();
    let item = c.items_of_everyone("knowledge").remove(0);
    // Also from an administrator it waits for review.
    assert_eq!((item.scope.as_str(), item.text("state"), item.text("text")), ("workspace", "pending", text));
    let listed = c.act("meeting.shared", json!({"id": meeting.id})).unwrap();
    assert_eq!((listed["shared"][0]["source"].as_str(), listed["shared"][0]["state"].as_str()), (Some(source.as_str()), Some("pending")));

    c.join();
    assert_eq!(status(c.act_as(OTHER, "meeting.unshare", json!({"source": source}))), 403);
    c.act("meeting.unshare", json!({"source": source})).unwrap();
    assert!(c.items_of_everyone("knowledge").is_empty() && c.items_of_everyone("source").is_empty());
    let rows: i64 = c.store.read(|db| Ok(db.query_row("SELECT count(*) FROM action_record WHERE destination='company Brain'", [], |r| r.get(0))?)).unwrap();
    assert_eq!(rows, 2, "sharing and taking back are both written down");
}

#[test]
fn a_locked_meeting_is_in_no_brief_follow_up_or_share_and_what_was_shared_can_be_taken_back() {
    let (c, vault) = with_notes();
    let meeting = meet(&vault, "Harbour works", &["Claire Dubois"], SAID);
    let parts = json!(["decisions"]);
    let shown = c.act("meeting.preview", json!({"id": meeting.id, "parts": parts})).unwrap();
    let seen = format!("{}\n\n{}", shown["title"].as_str().unwrap(), shown["text"].as_str().unwrap());
    c.act("meeting.share", json!({"id": meeting.id, "parts": parts, "seen": seen})).unwrap();
    assert!(texts(&said(&c, "Harbour works", &["Claire Dubois"])["theirs"]).contains("survey"));

    vault.lock_meeting(&meeting.id, "four grey herons", None).unwrap();
    let brief = said(&c, "Harbour works", &["Claire Dubois"]);
    for part in ["earlier", "mine", "theirs", "notes"] {
        assert_eq!(brief[part], json!([]), "{part}: {brief}");
    }
    // Only the decision that was shared on purpose is still there, from the Brain.
    for line in brief["decisions"].as_array().unwrap() {
        assert_eq!(line["store"], "knowledge", "{brief}");
    }
    for (op, data) in [
        ("meeting.followup", json!({"id": meeting.id, "to": ["claire@acme.example"]})),
        ("meeting.preview", json!({"id": meeting.id, "parts": parts})),
        ("meeting.share", json!({"id": meeting.id, "parts": parts, "seen": seen})),
        ("meeting.people", json!({"id": meeting.id})),
    ] {
        assert_eq!(status(c.act(op, data)), 404, "{op}");
    }
    let left = c.act("meeting.shared", json!({})).unwrap();
    c.act("meeting.unshare", json!({"source": left["shared"][0]["source"]})).unwrap();
    assert!(c.items_of_everyone("knowledge").is_empty());
}

#[test]
fn a_person_of_a_meeting_is_linked_to_their_page_only_after_a_press() {
    let (c, vault) = with_notes();
    let meeting = meet(&vault, "Harbour works", &["Claire Dubois <claire@acme.example>"], SAID);
    let of = |c: &Crew| c.act("meeting.people", json!({"id": meeting.id})).unwrap()["people"][0].clone();
    let person = of(&c);
    assert_eq!((person["name"].as_str(), &person["page"]), (Some("Claire Dubois"), &Value::Null), "{person}");
    let page = person["offered"][0]["id"].as_str().expect("a page to offer").to_string();
    c.act("meeting.link", json!({"id": meeting.id, "name": "Claire Dubois", "page": page})).unwrap();
    assert_eq!(of(&c)["page"]["name"], "Claire Dubois");
    c.act("meeting.link", json!({"id": meeting.id, "name": "Claire Dubois"})).unwrap();
    assert_eq!(of(&c)["page"], Value::Null);
    assert_eq!(status(c.act("meeting.link", json!({"id": meeting.id, "name": "Nobody", "page": page}))), 422);
}

#[test]
fn what_the_person_said_they_would_do_in_a_recorded_meeting_is_still_owed() {
    let (c, vault) = with_notes();
    let said = "You: I will send the deck by Friday.\nOthers: I will book the room.\n[00:05] You: Action: I'll draft the budget.";
    meet(&vault, "Harbour works", &[], said);
    let brief = self::said(&c, "Harbour works", &[]);
    let mine = texts(&brief["mine"]);
    assert!(mine.contains("send the deck") && mine.contains("draft the budget"), "{brief}");
    // The other side's "I will" is nobody Mercury can name.
    assert!(!mine.contains("book the room") && brief["theirs"] == json!([]), "{brief}");
}

#[test]
fn a_brief_from_the_title_alone_has_what_others_of_the_series_still_owe() {
    let (c, vault) = with_notes();
    meet(&vault, "Harbour works", &["Claire Dubois"], SAID);
    let brief = said(&c, "Harbour works", &[]);
    assert!(texts(&brief["theirs"]).contains("send the survey"), "{brief}");
    assert_eq!(brief["mine"], json!([]), "{brief}");
}

#[test]
fn what_was_shared_of_a_deleted_meeting_can_still_be_taken_back() {
    let (c, vault) = with_notes();
    let meeting = meet(&vault, "Harbour works", &["Claire Dubois"], SAID);
    let parts = json!(["decisions"]);
    let shown = c.act("meeting.preview", json!({"id": meeting.id, "parts": parts})).unwrap();
    let seen = format!("{}\n\n{}", shown["title"].as_str().unwrap(), shown["text"].as_str().unwrap());
    c.act("meeting.share", json!({"id": meeting.id, "parts": parts, "seen": seen})).unwrap();
    // While the meeting is there, its own page lists it.
    assert_eq!(c.act("meeting.shared", json!({})).unwrap()["shared"], json!([]));
    assert!(vault.delete_meeting(&meeting.id).unwrap());
    let left = c.act("meeting.shared", json!({})).unwrap();
    let source = left["shared"][0]["source"].as_str().expect("still listed").to_string();
    c.join();
    assert_eq!(c.act_as(OTHER, "meeting.shared", json!({})).unwrap()["shared"], json!([]));
    c.act("meeting.unshare", json!({"source": source})).unwrap();
    assert!(c.items_of_everyone("knowledge").is_empty());
}

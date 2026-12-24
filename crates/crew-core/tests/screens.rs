//! Screens on request: what a model may show, what is kept, and what a screen can never do. The
//! model is scripted.

use crate::jobs_base;

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::Entry;
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply};
use serde_json::{Value, json};

fn crew() -> Crew {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE, "tools": ["Brain", "Artifacts", "Drafts"]}));
    c
}

fn call(name: &str, input: Value) -> Reply {
    let call = Block::ToolUse { id: crew_core::uid(), name: name.into(), input };
    Reply::Turn(Turn { blocks: vec![call], stop: Stop::ToolUse, usage: Usage::default() })
}

/// Asks, and lets the model make these calls before it says its sentence.
fn ask(c: &Crew, prompt: &str, calls: Vec<Reply>) -> Entry {
    let mut replies = c.script.replies.lock().unwrap();
    replies.clear();
    replies.extend(calls);
    replies.push_back(Reply::Text("Here it is."));
    drop(replies);
    c.settle(&c.send(prompt))
}

fn show(c: &Crew, blocks: Value) -> Entry {
    ask(c, "Show me", vec![call("show_screen", json!({"title": "My week", "blocks": blocks}))])
}

/// What the model was told its calls came to.
fn told(c: &Crew) -> String {
    let requests = c.script.requests.lock().unwrap();
    format!("{:?}", requests.last().unwrap().messages)
}

fn offered(c: &Crew) -> bool {
    c.script.requests.lock().unwrap().last().unwrap().tools.iter().any(|tool| tool.name == "show_screen")
}

#[test]
fn a_screen_is_kept_on_its_run_with_each_figure_sourced_or_marked() {
    let c = crew();
    c.note("The hull offer is 4000 euros", "");
    let form = json!({"title": "Offers", "blocks": [
        {"type": "number", "label": "Hull", "value": 4000, "unit": "EUR", "source": 1},
        {"type": "number", "label": "Guess", "value": 12},
        {"type": "sources"}]});
    let done = ask(&c, "Compare these offers",
        vec![call("search_brain", json!({"query": "hull offer"})), call("show_screen", form)]);
    assert_eq!((done.text("status"), done.text("result")), ("completed", "Here it is."), "{}", told(&c));
    let screen = done.get("screen");
    assert_eq!(screen["title"], "Offers");
    assert_eq!((&screen["blocks"][0]["source"], &screen["blocks"][0]["bare"]), (&json!(1), &json!(false)));
    assert_eq!(screen["blocks"][1]["bare"], true);
    assert_eq!(done.items("citations").len(), 1);
}

#[test]
fn a_wrong_or_hostile_form_leaves_the_plain_answer_and_no_screen() {
    let c = crew();
    for blocks in [
        json!([{"type": "html", "html": "<img src=x onerror=alert(1)>"}]),
        json!([{"type": "list", "items": [{"text": "a"}], "style": "position:fixed"}]),
        json!([{"type": "list", "items": [{"text": "go to https://bad.example/x"}]}]),
        json!([{"type": "number", "label": "Made up", "value": 9, "source": 3}]),
    ] {
        let done = show(&c, blocks.clone());
        assert_eq!((done.text("status"), done.text("result")), ("completed", "Here it is."), "{blocks}");
        assert!(!done.has("screen"), "{blocks}");
    }
    assert!(told(&c).contains("There is no source 3"), "{}", told(&c));
}

#[test]
fn a_mail_in_a_screen_waits_on_the_mail_card_and_is_never_sent_by_the_screen() {
    let c = crew();
    let mail = json!([{"type": "mail", "to": ["ana@example.invalid"], "subject": "Friday", "text": "Does Friday work?"}]);
    let done = show(&c, mail.clone());
    let cards: Vec<Entry> = c.items("job").into_iter().filter(|j| j.get("proposal")["tool"] == "email").collect();
    let [card] = &cards[..] else { panic!("one mail card: {}", told(&c)) };
    assert_eq!((card.text("status"), card.text("wait")), ("waiting", "draft"));
    assert_eq!(done.get("screen")["blocks"][0]["card"], card.id.as_str());

    // An agent that only reads shows the rest, and no mail card.
    c.change(&c.lead, json!({"permission": "Read only"}));
    let done = show(&c, mail);
    assert!(!done.has("screen"), "{}", told(&c));
    assert_eq!(c.items("job").iter().filter(|j| j.get("proposal")["tool"] == "email").count(), 1);
}

#[test]
fn the_run_that_only_lists_items_puts_no_mail_card() {
    let c = crew();
    let done = ask(&c, "Draft the renewal note for Zed", vec![]);
    let mail = json!([{"type": "mail", "to": ["ana@example.invalid"], "subject": "Friday", "text": "Does Friday work?"}]);
    let mut replies = c.script.replies.lock().unwrap();
    replies.clear();
    replies.push_back(call("show_screen", json!({"title": "Found", "blocks": mail})));
    replies.push_back(call("list_items", json!({"items": [{"title": "Acme"}]})));
    replies.push_back(Reply::Text("Found one."));
    drop(replies);
    let job = c.entry(c.act("every.begin", json!({"job": done.id, "what": "renewal"})));
    let job = c.settle(&job);
    assert_eq!(job.items("batch").len(), 1, "{}", told(&c));
    assert!(!job.has("screen"), "{}", told(&c));
    assert!(c.items("job").iter().all(|j| j.get("proposal")["tool"] != "email"), "{}", told(&c));
}

#[test]
fn a_screen_is_kept_on_the_canvas_only_by_its_own_person() {
    let c = crew();
    c.join();
    let done = show(&c, json!([{"type": "choice", "label": "Day", "options": ["Monday", "Friday"]}]));
    assert!(!done.has("screenKept"));
    let mut data = json!({"id": done.id, "version": done.version, "keep": true});
    assert_eq!(c.act_as(OTHER, "screen.keep", data.clone()).unwrap_err().status, 404);
    c.act("screen.keep", data.clone()).unwrap();
    let kept = c.get(&done);
    assert_eq!(kept.get("screenKept"), &json!(true));
    data["version"] = kept.version.into();
    data["keep"] = false.into();
    c.act("screen.keep", data).unwrap();
    assert!(!c.get(&done).has("screenKept"));

    let plain = ask(&c, "Just talk", vec![]);
    let refused = c.act_as(OWNER, "screen.keep", json!({"id": plain.id, "version": plain.version, "keep": true}));
    assert_eq!(refused.unwrap_err().status, 404);
}

#[test]
fn screens_are_offered_only_in_the_persons_own_chat() {
    let c = crew();
    ask(&c, "Hello", vec![]);
    assert!(offered(&c));
    let (shared, _) = c.hire("Writer", json!({"shared": true, "model": FIXTURE, "tools": ["Artifacts"]}));
    let (_, chat) = c.room(&[&shared]);
    c.script.replies.lock().unwrap().push_back(Reply::Text("Hi"));
    c.settle(&c.send_with("Hello room", json!({"thread": chat.id})));
    assert!(!offered(&c));
}

//! A recording model lets us check exactly which text would leave a chat.

use crate::jobs_base;

use agent_engine::Role;
use crew_core::{Entry, history, now};
use jobs_base::{Crew, FIXTURE, OWNER, Reply, status};
use serde_json::{Value, json};

struct Chat {
    c: Crew,
    scout: Entry,
}

impl Chat {
    fn new() -> Self {
        let c = Crew::new();
        c.change(&c.lead, json!({"model": FIXTURE}));
        let (scout, _) = c.hire("Scout", json!({"model": FIXTURE}));
        Self { c, scout }
    }

    fn done(&self, prompt: &str, options: Value) -> Entry {
        self.c.settle(&self.c.send_with(prompt, options))
    }

    /// A side or job thread that pins the turns it started from.
    fn branch(&self, kind: &str, fork: Vec<String>, job: &str) -> Entry {
        let fields = json!({"target": self.c.lead.id, "type": kind, "parent": self.c.main.id, "fork": fork,
            "cutoff": now(), "room": "", "name": "Side chat", "job": job, "model": "", "closed": false});
        self.c.create("thread", fields)
    }
}

#[test]
fn branches_copy_only_past_completed_turns_and_answers() {
    let chat = Chat::new();
    let c = &chat.c;
    let first = chat.done("/search\nBoreal", json!({}));
    let ask = chat.done("/page Winter", json!({}));
    c.respond(&ask, "answer", json!({"text": "Use a wool jacket"})).unwrap();
    let proposal = c.settle(&ask);
    c.respond(&proposal, "approve", json!({})).unwrap();
    c.settle(&proposal);
    // Rows made in the same millisecond still have an order.
    c.sql("UPDATE entries SET created=1, data=json_set(data,'$.ended',1) WHERE kind='job'", []);
    let recent = |ctx: &crew_core::Ctx| history::recent(ctx, &c.main.id, "", None);
    let past: Vec<String> = c.store.view(&c.wid, OWNER, recent).unwrap().into_iter().map(|j| j.id).collect();
    assert_eq!(past, [first.id.clone(), ask.id.clone()]);
    let branch = chat.branch("side", past, "");
    let direct = chat.branch("job", vec![first.id.clone()], &first.id);
    chat.done("/search spring", json!({}));
    let request = chat.done("Which clothes?", json!({"thread": branch.id}));
    assert_eq!(request.strings("historyIds"), [first.id.clone(), ask.id.clone()]);
    let sent = c.last_request();
    assert!(sent.contains("Use a wool jacket") && sent.contains("What text"), "{sent}");
    assert!(!sent.contains("spring"), "{sent}");
    chat.done("What is next?", json!({"thread": direct.id}));
    let sent = c.last_request();
    assert!(sent.contains("Boreal") && !sent.contains("wool jacket") && !sent.contains("Which clothes?"), "{sent}");
    chat.done("Main only", json!({}));
    let sent = c.last_request();
    assert!(sent.contains("spring") && !sent.contains("What is next?") && !sent.contains("Which clothes?"), "{sent}");
}

#[test]
fn a_handoff_and_a_delayed_save_keep_the_original_restrictions() {
    let chat = Chat::new();
    let c = &chat.c;
    let note = c.note("Birch is in season.", &c.lead.id);
    let first = chat.done("/search Birch", json!({}));
    assert!(first.text("result").contains("in season"));
    let to_scout = json!({"delegate": chat.scout.id, "handoff": first.id});
    assert_eq!(status(c.try_send("Read this", to_scout)), 422);
    chat.done("New job", json!({"delegate": chat.scout.id}));
    assert!(!c.last_request().contains("Birch"));
    let inherited = chat.done("/summary", json!({"handoff": first.id}));
    assert_eq!(status(c.try_send("Read this", json!({"delegate": chat.scout.id, "handoff": inherited.id}))), 422);
    let ask = chat.done("/page Brief", json!({"handoff": inherited.id}));
    assert!(ask.get("proposal")["text"].as_str().unwrap().contains("in season"));
    c.change(&c.load(note.text("source")), json!({"enabled": false}));
    c.respond(&ask, "approve", json!({})).unwrap();
    assert_eq!(c.settle(&ask).text("status"), "failed");
    assert!(c.items("artifact").is_empty());
    chat.done("Do you recall?", json!({}));
    assert!(!c.last_request().contains("in season"));
    assert_eq!(status(c.try_send("Read this", json!({"handoff": first.id}))), 422);
}

#[test]
fn evidence_is_checked_again_after_the_model_answers() {
    let chat = Chat::new();
    let c = &chat.c;
    let file = c.file("Field", "Evergreen passage.");
    let first = chat.done("/summary", json!({"attachments": [file.id]}));
    assert!(first.text("result").contains("Evergreen"));
    let flag = std::sync::Arc::new(tokio::sync::Notify::new());
    c.script.replies.lock().unwrap().push_back(Reply::Late(flag.clone()));
    let job = c.asked(&c.send("Follow up"));
    assert!(c.last_request().contains("Evergreen"));
    assert_eq!(job.get("evidence")[&file.id], file.version);
    c.change(&file, json!({"text": "Replaced content."}));
    flag.notify_one();
    let failed = c.settle(&job);
    assert_eq!(
        failed.text("result"),
        "An input from an earlier message changed or became unavailable. Start again with current inputs."
    );
    chat.done("Try again", json!({}));
    assert!(!c.last_request().contains("Evergreen"));
    assert_eq!(status(c.try_send("Pass it", json!({"handoff": first.id}))), 422);
}

#[test]
fn an_unreviewed_memory_never_returns_as_history() {
    let chat = Chat::new();
    let c = &chat.c;
    let ask = chat.done("/remember Woodpeckers nest in May.", json!({}));
    c.respond(&ask, "approve", json!({})).unwrap();
    let saved = c.settle(&ask);
    chat.done("When are nests occupied?", json!({}));
    assert!(!c.last_request().contains("Woodpeckers"));
    c.change(&c.load(saved.text("output")), json!({"state": "approved"}));
    chat.done("Tell me about woodpeckers", json!({}));
    let sent = c.last_request();
    assert!(sent.contains("Woodpeckers nest in May") && !sent.contains("/remember"), "{sent}");
}

#[test]
fn a_delegate_receives_only_the_chosen_result() {
    let chat = Chat::new();
    let c = &chat.c;
    chat.done("/search A separate topic", json!({}));
    c.note("Cedar trail is open", "");
    let found = chat.done("/search Cedar", json!({}));
    let next = chat.done("Build on it", json!({"handoff": found.id, "delegate": chat.scout.id}));
    let sent = c.last_request();
    assert!(sent.contains("Cedar trail") && !sent.contains("A separate topic"), "{sent}");
    let requests = c.script.requests.lock().unwrap();
    let request = requests.last().unwrap();
    assert_eq!((request.messages.len(), request.messages[0].role), (1, Role::User));
    assert!(request.system.starts_with("You are Scout, Assistant."));
    assert!(next.has("evidence"));
}

#[test]
fn only_the_last_seven_turns_are_replayed() {
    let chat = Chat::new();
    let turns: Vec<Entry> = (0..9).map(|n| chat.done(&format!("/search turn{n}x"), json!({}))).collect();
    let job = chat.done("And now?", json!({}));
    let expected: Vec<String> = turns[2..].iter().map(|t| t.id.clone()).collect();
    assert_eq!(job.strings("historyIds"), expected);
    assert!(!chat.c.last_request().contains("turn1x"));
}

#[test]
fn a_stopped_turn_returns_with_what_was_kept_and_a_failed_one_with_its_question() {
    let chat = Chat::new();
    let c = &chat.c;
    c.script.replies.lock().unwrap().push_back(Reply::Hang);
    let job = c.asked(&c.send("Tell me about herons"));
    c.act("job.stop", jobs_base::rev(&job, json!({}))).unwrap();
    c.script.replies.lock().unwrap().push_back(Reply::Text(""));
    chat.done("Then about cranes", json!({}));
    chat.done("Shorten that", json!({}));
    let requests = c.script.requests.lock().unwrap();
    let said: Vec<(Role, String)> = requests.last().unwrap().messages.iter()
        .map(|m| (m.role, format!("{:?}", m.blocks)))
        .collect();
    let roles: Vec<Role> = said.iter().map(|(role, _)| *role).collect();
    // Some providers refuse two messages of the person in a row.
    assert_eq!(roles, [Role::User, Role::Assistant, Role::User, Role::Assistant, Role::User], "{said:?}");
    assert!(said[0].1.contains("herons"), "{said:?}");
    assert!(said[1].1.contains("Partial") && said[1].1.contains("stopped this reply here"), "{said:?}");
    assert!(said[2].1.contains("cranes") && said[3].1.contains("This reply failed"), "{said:?}");
    assert!(said[4].1.contains("Shorten that"), "{said:?}");
}

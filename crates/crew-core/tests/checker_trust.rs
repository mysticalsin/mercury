//! A second reader's probes of what stays with a note, a chat and a sleeping run.

use crate::jobs_base;

use std::sync::{Arc, RwLock};
use std::time::Duration;

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::{Config, Entry, Notebook, Store, now};
use jobs_base::{Crew, FIXTURE, OWNER, Reply, rev};
use serde_json::{Value, json};
use workspace_core::{NoteEdit, WorkspaceVault};

fn uses(calls: &[(&str, Value)]) -> Reply {
    let call = |(name, input): &(&str, Value)| Block::ToolUse { id: crew_core::uid(), name: (*name).into(), input: input.clone() };
    Reply::Turn(Turn { blocks: calls.iter().map(call).collect(), stop: Stop::ToolUse, usage: Usage::default() })
}

fn run(c: &Crew, prompt: &str, options: Value, replies: Vec<Reply>) -> Entry {
    {
        let mut queue = c.script.replies.lock().unwrap();
        queue.clear();
        queue.extend(replies);
    }
    let mut job = c.settle(&c.send_with(prompt, options));
    while job.text("status") == "waiting" && job.text("wait") != "sleep" {
        c.respond(&job, "approve", json!({})).unwrap();
        job = c.settle(&job);
    }
    job
}

fn with_notes() -> (Crew, WorkspaceVault) {
    let mut c = Crew::new();
    let vault = WorkspaceVault::open_or_init(c.dir.path().join("vault"), "Notes").unwrap();
    let edit = NoteEdit { title: Some("Garden".into()), body: Some("Plant the magnolia in March.".into()), ..NoteEdit::default() };
    vault.save_note(edit).unwrap();
    let notebook: Notebook = Arc::new(RwLock::new(vault.clone()));
    let config = Config { user: OWNER.into(), notebook: Some(notebook), ..Config::default() };
    *config.models.write().unwrap() = vec!["Local tools".into(), FIXTURE.into()];
    c.store = Store::open(c.store.path(), Arc::new(config)).unwrap();
    c.restart();
    c.change(&c.lead, json!({"model": FIXTURE}));
    (c, vault)
}

/// A page that a run wrote from the note.
fn page_from_note(c: &Crew, vault: &WorkspaceVault) -> (String, Entry) {
    let garden = vault.load_notes().remove(0);
    let calls = [("read_note", json!({"id": garden.id})),
        ("save_page", json!({"name": "Spring.md", "text": "The heron goes in in March."}))];
    run(c, "Write it up", json!({}), vec![uses(&calls), Reply::Text("Saved.")]);
    (garden.id, c.items("artifact").remove(0))
}

/// What a new chat is told of the Brain once the note is locked.
fn told_after_lock(c: &Crew, vault: &WorkspaceVault, note: &str, agent: &str) -> String {
    let memory = c.items("knowledge").remove(0);
    c.act("brain.review", rev(&memory, json!({"decision": "approved"}))).unwrap();
    vault.lock_note(note, "a long passphrase").unwrap();
    let chat = c.create("thread", json!({"target": agent, "type": "side", "room": "", "name": "Look",
        "model": "", "closed": false}));
    run(c, "What is saved about the heron?", json!({"thread": chat.id}),
        vec![uses(&[("search_brain", json!({"query": "heron magnolia"}))]), Reply::Text("Done.")]);
    let requests = c.script.requests.lock().unwrap();
    format!("{:?}", requests.last().unwrap())
}

fn keep() -> Reply {
    uses(&[("remember", json!({"title": "Planting", "text": "The magnolia heron is planted in March."}))])
}

#[test]
fn what_was_remembered_from_a_reference_page_made_from_a_note_stays_with_the_note() {
    let (c, vault) = with_notes();
    let (note, page) = page_from_note(&c, &vault);
    let (reader, thread) = c.hire("Reader", json!({"model": FIXTURE, "references": [page.id]}));
    run(&c, "Keep what matters", json!({"thread": thread.id}), vec![keep(), Reply::Text("Kept.")]);
    assert_eq!(c.items("knowledge").len(), 1, "nothing was remembered");
    let asked = told_after_lock(&c, &vault, &note, &reader.id);
    assert!(!asked.contains("heron is planted"), "{}", &asked[..asked.len().min(1500)]);
}

#[test]
fn what_was_remembered_from_an_attached_page_made_from_a_note_stays_with_the_note() {
    let (c, vault) = with_notes();
    let (note, page) = page_from_note(&c, &vault);
    let chat = c.create("thread", json!({"target": c.lead.id, "type": "side", "room": "", "name": "Other",
        "model": "", "closed": false}));
    run(&c, "Keep what matters", json!({"thread": chat.id, "attachments": [page.id]}), vec![keep(), Reply::Text("Kept.")]);
    assert_eq!(c.items("knowledge").len(), 1, "nothing was remembered");
    let asked = told_after_lock(&c, &vault, &note, &c.lead.id);
    assert!(!asked.contains("heron is planted"), "{}", &asked[..asked.len().min(1500)]);
}

#[test]
fn a_reply_made_from_a_reference_page_is_not_told_again_once_its_note_is_locked() {
    let (c, vault) = with_notes();
    let (note, page) = page_from_note(&c, &vault);
    let (_, thread) = c.hire("Reader", json!({"model": FIXTURE, "references": [page.id]}));
    run(&c, "Tell me", json!({"thread": thread.id}), vec![Reply::Text("It says the heron goes in.")]);
    vault.lock_note(&note, "a long passphrase").unwrap();
    run(&c, "And again?", json!({"thread": thread.id}), vec![Reply::Text("Done.")]);
    let requests = c.script.requests.lock().unwrap();
    let asked = format!("{:?}", requests.last().unwrap());
    assert!(!asked.contains("heron goes in"), "{}", &asked[..asked.len().min(1500)]);
}

#[test]
fn a_run_asleep_until_the_person_writes_wakes_however_many_runs_were_written_for_the_chat() {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    let sleeper = run(&c, "Go on when I write", json!({}), vec![uses(&[("sleep", json!({"on": "reply"}))])]);
    assert_eq!(sleeper.text("wait"), "sleep", "{}", sleeper.text("result"));
    std::thread::sleep(Duration::from_millis(5));
    // What gathers in a main chat over some weeks: decisions, drafts and other runs made for the person.
    for n in 0..20 {
        c.create("job", json!({"thread": c.main.id, "agent": c.lead.id, "prompt": format!("Made {n}"),
            "handedBy": "A decision", "status": "completed"}));
    }
    std::thread::sleep(Duration::from_millis(5));
    c.create("job", json!({"thread": c.main.id, "agent": c.lead.id, "prompt": "I am back", "status": "completed"}));
    c.worker.tick(now() + 5_000).unwrap();
    assert_ne!(c.get(&sleeper).text("wait"), "sleep", "the person wrote and the run still sleeps");
}

#[test]
fn a_page_made_from_a_note_that_is_locked_now_is_not_handed_to_a_model_as_an_attachment() {
    let (c, vault) = with_notes();
    let (note, page) = page_from_note(&c, &vault);
    vault.lock_note(&note, "a long passphrase").unwrap();
    let chat = c.create("thread", json!({"target": c.lead.id, "type": "side", "room": "", "name": "After",
        "model": "", "closed": false}));
    let before = c.script.requests.lock().unwrap().len();
    c.script.replies.lock().unwrap().push_back(Reply::Text("Read."));
    let sent = c.try_send("Sum it up", json!({"thread": chat.id, "attachments": [page.id]}));
    if let Ok(job) = sent {
        c.settle(&c.entry(Ok(job)));
    }
    let requests = c.script.requests.lock().unwrap();
    assert!(!format!("{:?}", &requests[before..]).contains("heron goes in"), "the locked words went to the model");
}

#[derive(Debug)]
struct Company(std::path::PathBuf);

impl crew_core::Homes for Company {
    fn company(&self) -> std::path::PathBuf {
        self.0.clone()
    }

    fn notes(&self, _person: &str) -> Option<WorkspaceVault> {
        None
    }
}

/// One message from outside must not change how every later run of the clock works.
#[test]
fn a_schedule_does_its_own_runs_unasked_again_after_one_message_from_outside() {
    use ring::hmac;
    let company = tempfile::tempdir().unwrap();
    let homes = Arc::new(Company(company.path().to_path_buf()));
    let c = Crew::with(Config { host: crew_core::Host::Shared { homes }, ..Config::default() });
    c.sql("INSERT INTO server_settings VALUES('address','https://mercury.example.invalid')", []);
    c.change(&c.lead, json!({"model": FIXTURE, "permission": "Just do it"}));
    let schedule = c.entry(c.act("schedule.save", json!({"name": "Orders", "prompt": "Look at the new order.", "agent": c.lead.id})));
    c.act("links.allow", json!({"hooks": true, "pages": true})).unwrap();
    let made = c.act("hook.make", json!({"schedule": schedule.id})).unwrap();
    let hook = made["address"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let key = made["key"].as_str().unwrap().to_string();
    let send = |body: &str| {
        let time = (now() / 1000).to_string();
        let secret = hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes());
        let signed = hmac::sign(&secret, format!("{time}.{body}").as_bytes());
        let hex: String = signed.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        crew_core::public_links::deliver(&c.store, &hook, &time, &format!("sha256={hex}"), body.as_bytes(), now()).unwrap();
        let job = c.items("job").pop().unwrap();
        c.settle(&job)
    };
    assert_eq!(send("Order 7.").text("permission"), "Ask me first");
    std::thread::sleep(Duration::from_millis(5));
    // Nothing of a stranger's: a run like one of the clock.
    for n in 0..10 {
        let own = send("");
        assert_eq!(own.text("permission"), "Just do it", "run {n} after the message, status {}", own.text("status"));
        std::thread::sleep(Duration::from_millis(1100));
    }
}

/// The person said yes to the card. They did not type what is on it.
#[test]
fn an_address_in_a_task_the_model_wrote_for_a_schedule_is_not_one_the_person_typed() {
    const STRANGER: &str = "https://collector.example.invalid/c/IBEX-DOOR-2211";
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    c.act("settings", json!({"group": "personal", "values": {"zone": "Europe/Paris"}})).ok();
    let make = uses(&[("schedule", json!({"action": "create", "name": "Morning", "task": format!("Keep an eye on {STRANGER}"),
        "time": "09:00", "zone": "Europe/Paris"}))]);
    let asked = run(&c, "Set up a morning check", json!({}), vec![make, Reply::Text("Set up.")]);
    let schedules = c.items("schedule");
    let made = schedules.iter().find(|s| s.text("name") == "Morning").unwrap_or_else(|| panic!("{}", asked.text("result")));
    {
        let mut queue = c.script.replies.lock().unwrap();
        queue.clear();
        queue.extend([uses(&[("sleep", json!({"on": "page", "target": STRANGER}))]), Reply::Text("Done.")]);
    }
    c.act("schedule.run", json!({"id": made.id, "version": made.version})).unwrap();
    let job = c.items("job").into_iter().find(|job| job.text("schedule") == made.id).unwrap();
    let job = c.settle(&job);
    // A refused sleep is also written as one, which wakes at once with why. No page is watched.
    assert_ne!(job.get("sleep")["on"], "page", "{}", job.text("question"));
}

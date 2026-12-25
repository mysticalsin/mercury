//! The board of a room: nothing is done without proof, nobody checks their own work, and the third
//! return goes to a person. The model is scripted and everything is in a temporary folder.

use crate::jobs_base;

use agent_engine::{Block, ChatRequest, Stop, Turn, Usage};
use crew_core::Entry;
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply, rev};
use serde_json::{Value, json};

struct Studio {
    c: Crew,
    ada: Entry,
    nora: Entry,
    room: Entry,
}

impl Studio {
    fn new() -> Self {
        let c = Crew::new();
        let hire = |name: &str| c.hire(name, json!({"model": FIXTURE, "shared": true, "permission": "Just do it"})).0;
        let (ada, nora) = (hire("Ada"), hire("Nora"));
        c.join();
        let (room, _) = c.room(&[&ada, &nora]);
        Self { c, ada, nora, room }
    }

    fn script(&self, replies: Vec<Reply>) {
        let mut queue = self.c.script.replies.lock().unwrap();
        queue.clear();
        queue.extend(replies);
    }

    fn requests(&self) -> Vec<ChatRequest> {
        self.c.script.requests.lock().unwrap().clone()
    }

    fn add(&self, who: &str, proof: &str) -> Entry {
        let room = self.c.load(&self.room.id);
        let fields = json!({"title": "Write the launch note", "done": "it names the date", "who": who, "proof": proof});
        self.c.entry(self.c.act("card.add", rev(&room, fields)))
    }

    fn start(&self, who: &Entry, proof: &str) -> Entry {
        let card = self.add(&who.id, proof);
        self.c.entry(self.c.act("card.start", rev(&card, json!({}))))
    }

    /// Tick until the card is done, or waits for a person.
    fn settle(&self, card: &Entry) -> Entry {
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            self.c.tick();
            let card = self.c.load(&card.id);
            let waits = card.has("decide") || card.text("state") == "back" && !card.has("maker");
            if card.text("state") == "done" || waits {
                return card;
            }
            assert!(std::time::Instant::now() < limit, "{:?}", card.data);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn checks(&self) -> Vec<Entry> {
        self.c.items("job").into_iter().filter(|j| j.has("planCheck")).collect()
    }
}

fn file(title: &str, content: &str) -> Reply {
    let input = json!({"kind": "word", "title": title, "content": content});
    let block = Block::ToolUse { id: crew_core::uid(), name: "make_file".into(), input };
    Reply::Turn(Turn { blocks: vec![block], stop: Stop::ToolUse, usage: Usage::default() })
}

#[test]
fn a_result_is_done_after_another_agent_passes_it() {
    let s = Studio::new();
    s.script(vec![Reply::Text("The launch is on 3 May."), Reply::Text("PASS it names the date.")]);
    let card = s.start(&s.nora, "");
    let card = s.settle(&card);
    assert_eq!((card.text("state"), card.text("checker")), ("done", "Ada"), "{:?}", card.data);
    assert_eq!(card.get("proof")["kind"], "answer");
    let [check] = &s.checks()[..] else { panic!("one check") };
    assert_eq!((check.text("agent"), check.text("permission")), (s.ada.id.as_str(), "Read only"));
    let asked = &s.requests()[1];
    assert!(asked.tools.is_empty(), "a checker changes nothing: {:?}", asked.tools);
    assert!(s.c.last_request().contains("The launch is on 3 May."));
}

#[test]
fn no_proof_no_done_and_the_third_return_goes_to_a_person() {
    let s = Studio::new();
    s.script(vec![Reply::Text("I wrote it."), Reply::Text("Done now."), Reply::Text("Really done.")]);
    let card = s.start(&s.nora, "file");
    let card = s.settle(&card);
    assert_eq!((card.text("state"), card.int("returns"), card.has("decide")), ("back", 3, true), "{:?}", card.data);
    assert_eq!(card.text("reason"), "No proof: no file was made.");
    assert!(s.checks().is_empty(), "without proof there is nothing to check");
    let runs = s.c.items("job").len();
    for _ in 0..5 {
        s.c.tick();
    }
    assert_eq!(s.c.items("job").len(), runs, "no fourth attempt on its own");
    let accept = rev(&card, json!({"choice": "accept"}));
    let refused = s.c.act("card.decide", accept).unwrap_err();
    assert!(refused.to_string().contains("no proof"), "{refused}");
    let inbox = s.c.inbox(OWNER).to_string();
    assert!(inbox.contains(&card.id), "{inbox}");
    s.c.act("card.decide", rev(&card, json!({"choice": "drop"}))).unwrap();
    assert_eq!(s.c.load(&card.id).text("state"), "dropped");
}

#[test]
fn a_checker_sends_it_back_with_a_reason_and_it_is_done_again() {
    let s = Studio::new();
    s.script(vec![
        Reply::Text("The launch is soon."),
        Reply::Text("FAIL no date is named."),
        Reply::Text("The launch is on 3 May."),
        Reply::Text("PASS the date is there."),
    ]);
    let card = s.start(&s.nora, "");
    let card = s.settle(&card);
    assert_eq!((card.text("state"), card.int("returns")), ("done", 1), "{:?}", card.data);
    let again = &s.requests()[2];
    assert!(format!("{:?}", again.messages).contains("It came back: FAIL no date is named."));
}

#[test]
fn a_file_is_opened_again_and_the_checker_reads_it_not_what_the_maker_said() {
    let s = Studio::new();
    let room = s.c.load(&s.room.id);
    s.c.change(&room, json!({"shared": false, "members": [], "permission": "Just do it"}));
    s.script(vec![
        file("Note", "The launch is on 3 May."),
        Reply::Text("I am sure this is excellent work."),
        Reply::Text("PASS it names the date."),
    ]);
    let card = s.start(&s.nora, "file");
    let card = s.settle(&card);
    assert_eq!(card.text("state"), "done", "{:?}", card.data);
    assert_eq!(card.get("proof")["name"], "Note.docx opened again");
    let asked = s.c.last_request();
    assert!(asked.contains("The launch is on 3 May.") && !asked.contains("excellent work"), "{asked}");
}

#[test]
fn nobody_checks_their_own_work() {
    let s = Studio::new();
    let room = s.c.load(&s.room.id);
    s.c.change(&room, json!({"agents": [s.nora.id], "lead": s.nora.id}));
    s.script(vec![Reply::Text("The launch is on 3 May.")]);
    let card = s.start(&s.nora, "");
    let card = s.settle(&card);
    assert_eq!((card.text("state"), card.has("decide")), ("checking", true), "{:?}", card.data);
    assert_eq!(card.text("why"), "No other agent with a connected model can check this.");
    assert!(s.checks().is_empty());
    // A person looks instead.
    s.c.act("card.decide", rev(&card, json!({"choice": "accept"}))).unwrap();
    assert_eq!(s.c.load(&card.id).text("state"), "done");
}

#[test]
fn a_persons_card_is_checked_by_an_agent() {
    let s = Studio::new();
    let card = s.add(OWNER, "");
    s.script(vec![Reply::Text("FAIL there is no date.")]);
    let hand = |card: &Entry, note: &str| {
        s.c.entry(s.c.act("card.hand-in", rev(card, json!({"note": note}))))
    };
    assert!(s.c.act_as(OTHER, "card.hand-in", rev(&card, json!({"note": "x"}))).is_err(), "not theirs");
    let handed = hand(&card, "Sent it round.");
    let back = s.settle(&handed);
    assert_eq!((back.text("state"), back.int("returns")), ("back", 1), "{:?}", back.data);
    assert!(s.c.inbox(OWNER).to_string().contains(&back.id), "it waits for them again");
    s.script(vec![Reply::Text("PASS it names the date.")]);
    let again = hand(&back, "The launch is on 3 May.");
    assert_eq!(s.settle(&again).text("state"), "done");
}

#[test]
fn a_task_given_to_a_person_is_a_card_that_follows_it() {
    let s = Studio::new();
    let room = s.c.load(&s.room.id);
    let give = json!({"assignee": OTHER, "title": "Look at the figures"});
    s.c.act("room.assign", rev(&room, give)).unwrap();
    let [card] = &s.c.items("boardCard")[..] else { panic!("one card") };
    assert_eq!((card.text("state"), card.text("person")), ("todo", OTHER));
    s.script(vec![Reply::Text("PASS they were read.")]);
    let task = s.c.items("roomTask").pop().unwrap();
    let done = rev(&task, json!({"operation": "complete", "note": "All read"}));
    s.c.act_as(OTHER, "room.task", done).unwrap();
    assert_eq!(s.settle(card).text("state"), "done");
}

#[test]
fn a_card_of_a_private_chat_or_a_stranger_is_refused() {
    let s = Studio::new();
    let room = s.c.load(&s.room.id);
    let add = |who: &str, proof: &str| {
        let fields: Value = json!({"title": "t", "done": "d", "who": who, "proof": proof});
        s.c.act("card.add", rev(&room, fields))
    };
    assert!(add("nobody@example.invalid", "").is_err());
    assert!(add(&s.nora.id, "mail").is_err(), "an agent cannot send mail in a room");
    assert!(add(&s.nora.id, "page").is_err(), "a page needs its address");
}

#[test]
fn handing_in_on_a_task_card_closes_the_task_once_it_is_done() {
    let s = Studio::new();
    let room = s.c.load(&s.room.id);
    s.c.act("room.assign", rev(&room, json!({"assignee": OTHER, "title": "Look at the figures"}))).unwrap();
    let card = s.c.items("boardCard").pop().unwrap();
    s.script(vec![Reply::Text("FAIL not all of them."), Reply::Text("PASS they were read.")]);
    let hand = |card: &Entry, note: &str| {
        s.c.entry(s.c.act_as(OTHER, "card.hand-in", rev(card, json!({"note": note}))))
    };
    let back = s.settle(&hand(&card, "Read some."));
    assert_eq!(back.text("state"), "back", "{:?}", back.data);
    let task = s.c.items("roomTask").pop().unwrap();
    assert_eq!(task.text("state"), "open", "unfinished work stays open");
    let done = s.settle(&hand(&back, "All read."));
    assert_eq!(done.text("state"), "done", "{:?}", done.data);
    assert_eq!(s.c.items("roomTask").pop().unwrap().text("state"), "completed");
}

#[test]
fn a_task_finished_or_given_on_after_its_card_came_back_moves_the_card() {
    let s = Studio::new();
    let room = s.c.load(&s.room.id);
    let came_back = |title: &str| {
        let room = s.c.load(&room.id);
        s.c.act("room.assign", rev(&room, json!({"assignee": OTHER, "title": title}))).unwrap();
        let card = s.c.items("boardCard").pop().unwrap();
        s.script(vec![Reply::Text("FAIL not yet.")]);
        let fields = rev(&card, json!({"note": "Tried."}));
        let handed = s.c.entry(s.c.act_as(OTHER, "card.hand-in", fields));
        let back = s.settle(&handed);
        assert_eq!(back.text("state"), "back", "{:?}", back.data);
        (back, s.c.items("roomTask").pop().unwrap())
    };
    // The board is looked at once a second.
    let moved = |card: &Entry| {
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while s.c.load(&card.id).text("state") == "back" {
            s.c.tick();
            assert!(std::time::Instant::now() < limit, "{:?}", s.c.load(&card.id).data);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        s.c.load(&card.id)
    };
    let (card, task) = came_back("Finish it");
    s.script(vec![Reply::Text("PASS it is there.")]);
    s.c.act_as(OTHER, "room.task", rev(&task, json!({"operation": "complete", "note": "Done now"}))).unwrap();
    assert_eq!(s.settle(&moved(&card)).text("state"), "done");

    let (card, task) = came_back("Pass it on");
    s.c.act("room.task", rev(&task, json!({"operation": "reassign", "assignee": OWNER}))).unwrap();
    let card = moved(&card);
    assert_eq!((card.text("state"), card.text("person"), card.text("reason")), ("todo", OWNER, ""));
}

#[test]
fn cards_that_only_wait_never_keep_a_newer_one_from_moving() {
    let s = Studio::new();
    for i in 0..101 {
        let room = s.c.load(&s.room.id);
        s.c.act("room.assign", rev(&room, json!({"assignee": OTHER, "title": format!("Task {i}")}))).unwrap();
    }
    s.script(vec![Reply::Text("The launch is on 3 May."), Reply::Text("PASS it names the date.")]);
    let card = s.start(&s.nora, "");
    assert_eq!(s.settle(&card).text("state"), "done");
}

#[test]
fn a_checkers_yes_is_read_however_it_is_written() {
    for said in ["Pass. It names the date.", "**PASS** - it names the date.", "# pass"] {
        let s = Studio::new();
        s.script(vec![Reply::Text("The launch is on 3 May."), Reply::Text(said)]);
        let card = s.settle(&s.start(&s.nora, ""));
        assert_eq!((card.text("state"), card.int("returns")), ("done", 0), "{said}: {:?}", card.data);
    }
}

#[test]
fn an_answer_that_is_neither_is_asked_again_once_and_then_a_person_decides() {
    let s = Studio::new();
    s.script(vec![Reply::Text("The launch is on 3 May."), Reply::Text("Looks fine."), Reply::Text("PASS it does.")]);
    let card = s.settle(&s.start(&s.nora, ""));
    assert_eq!((card.text("state"), card.int("returns"), s.checks().len()), ("done", 0, 2), "{:?}", card.data);

    let s = Studio::new();
    s.script(vec![Reply::Text("The launch is on 3 May."), Reply::Text("Looks fine."), Reply::Text("Passable? no.")]);
    let card = s.settle(&s.start(&s.nora, ""));
    assert_eq!((card.has("decide"), card.int("returns"), s.checks().len()), (true, 0, 2), "{:?}", card.data);
}

#[test]
fn a_task_a_person_completed_is_done_and_no_model_judges_it() {
    let s = Studio::new();
    let room = s.c.load(&s.room.id);
    s.c.act("room.assign", rev(&room, json!({"assignee": OTHER, "title": "Look at the figures"}))).unwrap();
    s.script(vec![Reply::Text("FAIL never good enough.")]);
    let task = s.c.items("roomTask").pop().unwrap();
    s.c.act_as(OTHER, "room.task", rev(&task, json!({"operation": "complete", "note": "All read"}))).unwrap();
    let card = s.settle(&s.c.items("boardCard").pop().unwrap());
    assert_eq!((card.text("state"), card.int("returns")), ("done", 0), "{:?}", card.data);
    assert!(s.checks().is_empty());
    assert_eq!(s.c.items("roomTask").pop().unwrap().text("state"), "completed");
}

#[test]
fn a_task_whose_work_came_back_is_open_with_the_reason() {
    let s = Studio::new();
    let room = s.c.load(&s.room.id);
    s.c.act("room.assign", rev(&room, json!({"assignee": OTHER, "title": "Look at the figures"}))).unwrap();
    let card = s.c.items("boardCard").pop().unwrap();
    s.script(vec![Reply::Text("**FAIL**: not all of them.")]);
    let handed = s.c.entry(s.c.act_as(OTHER, "card.hand-in", rev(&card, json!({"note": "Read some."}))));
    assert_eq!(s.settle(&handed).text("state"), "back");
    let task = s.c.items("roomTask").pop().unwrap();
    let last = task.items("events").last().unwrap().clone();
    assert_eq!((task.text("state"), last["note"].as_str()), ("open", Some("Came back from the check: not all of them.")));
}

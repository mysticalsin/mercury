//! What can be asked of Mercury in a private chat: one card per request, nothing before a yes.

mod jobs_base;

use agent_engine::{Block, Stop, Turn, Usage};
use crew_core::{Entry, now};
use jobs_base::{Crew, FIXTURE, OWNER, Reply};
use serde_json::{Value, json};

fn crew() -> Crew {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    c
}

/// The model makes these calls in one turn, then says a sentence.
fn asks(c: &Crew, calls: &[(&str, Value)]) -> Entry {
    let call = |(i, (name, input)): (usize, &(&str, Value))| Block::ToolUse {
        id: format!("call-{i}"),
        name: (*name).into(),
        input: input.clone(),
    };
    let turn = Turn {
        blocks: calls.iter().enumerate().map(call).collect(),
        stop: Stop::ToolUse,
        usage: Usage { input: 1, output: 1, cached: 0 },
    };
    c.script.replies.lock().unwrap().extend([Reply::Turn(turn), Reply::Text("Here is the card.")]);
    c.settle(&c.send("Please do this for me"))
}

fn said(c: &Crew, prompt: &str, calls: &[(&str, Value)]) -> Entry {
    let call = |(i, (name, input)): (usize, &(&str, Value))| Block::ToolUse {
        id: format!("call-{i}"),
        name: (*name).into(),
        input: input.clone(),
    };
    let blocks = calls.iter().enumerate().map(call).collect();
    let turn = Turn { blocks, stop: Stop::ToolUse, usage: Usage { input: 1, output: 1, cached: 0 } };
    c.script.replies.lock().unwrap().extend([Reply::Turn(turn), Reply::Text("All right.")]);
    c.settle(&c.send(prompt))
}

/// What the tools answered to the model.
fn answers(c: &Crew) -> String {
    let requests = c.script.requests.lock().unwrap();
    let blocks = requests.last().unwrap().messages.iter().flat_map(|m| &m.blocks);
    let found = blocks.filter_map(|block| match block {
        Block::ToolResult { content, .. } => Some(content.clone()),
        _ => None,
    });
    found.collect::<Vec<_>>().join("\n")
}

fn yes(c: &Crew, job: &Entry) -> Entry {
    c.respond(job, "approve", json!({})).unwrap();
    c.settle(job)
}

fn card(job: &Entry) -> (&str, &str) {
    let proposal = job.get("proposal");
    (proposal["name"].as_str().unwrap_or(""), proposal["text"].as_str().unwrap_or(""))
}

fn named(c: &Crew, kind: &str, name: &str) -> Option<Entry> {
    c.items(kind).into_iter().find(|item| item.text("name") == name)
}

fn nora() -> (&'static str, Value) {
    ("propose_agent", json!({"name": "Nora", "job": "Watches renewals."}))
}

#[test]
fn an_agent_asked_for_in_chat_is_hired_only_after_the_yes() {
    let c = crew();
    let job = asks(&c, &[nora()]);
    assert_eq!((job.text("status"), job.text("wait"), job.text("question")), ("waiting", "approval", "Hire Nora?"));
    let (button, text) = card(&job);
    assert_eq!(button, "Hire Nora");
    assert!(text.contains("New agent · Nora · only you") && text.contains("Job · Watches renewals."), "{text}");
    assert!(named(&c, "agent", "Nora").is_none(), "hired before the yes");
    assert!(job.int("askUntil") > now() + 29 * 86_400_000);
    let done = yes(&c, &job);
    assert_eq!((done.text("status"), done.text("result")), ("completed", "Done: Hire Nora."));
    assert!(named(&c, "agent", "Nora").is_some());
}

#[test]
fn no_and_thirty_days_without_an_answer_change_nothing() {
    let c = crew();
    let job = asks(&c, &[nora()]);
    c.respond(&job, "deny", json!({})).unwrap();
    assert_eq!(c.get(&job).text("result"), "Declined. No changes were made.");
    let job = asks(&c, &[nora()]);
    c.worker.tick(now() + 31 * 86_400_000).unwrap();
    let ended = c.get(&job);
    assert_eq!(ended.text("status"), "cancelled");
    assert_eq!(ended.text("result"), "This proposal expired after 30 days without an answer. Nothing was changed.");
    assert!(named(&c, "agent", "Nora").is_none());
}

#[test]
fn a_change_to_an_agent_shows_before_and_after_and_a_stale_card_changes_nothing() {
    let c = crew();
    let (kim, _) = c.hire("Kim", json!({"rules": "Be brief."}));
    let change = ("change_agent", json!({"agent": "Kim", "rules": "Cite sources.", "name": "Kit"}));
    let job = asks(&c, &[change.clone()]);
    let (button, text) = card(&job);
    assert_eq!(button, "Change Kim");
    assert!(text.contains("Name · Kim → Kit") && text.contains("Rules · Be brief. → Cite sources."), "{text}");
    assert_eq!(c.get(&kim).text("name"), "Kim");
    c.change(&kim, json!({"purpose": "Something else now."}));
    let refused = c.respond(&job, "approve", json!({})).unwrap_err();
    assert_eq!(refused.status, 409);
    assert!(refused.message.contains("Nothing was changed"), "{}", refused.message);
    assert_eq!((c.get(&kim).text("name"), c.get(&job).text("status")), ("Kim", "waiting"));
    c.respond(&job, "deny", json!({})).unwrap();
    let again = asks(&c, &[change]);
    assert_eq!(yes(&c, &again).text("status"), "completed");
    assert_eq!((c.get(&kim).text("name"), c.get(&kim).text("rules")), ("Kit", "Cite sources."));
}

#[test]
fn archive_and_restore_go_through_a_card_and_mercury_stays() {
    let c = crew();
    let (kim, _) = c.hire("Kim", json!({}));
    let job = asks(&c, &[("archive_agent", json!({"agent": "Kim"}))]);
    assert_eq!(card(&job).0, "Archive Kim");
    yes(&c, &job);
    assert!(c.get(&kim).has("archived"));
    let job = asks(&c, &[("archive_agent", json!({"agent": "Kim", "restore": true}))]);
    yes(&c, &job);
    assert!(!c.get(&kim).has("archived"));
    let job = asks(&c, &[("archive_agent", json!({"agent": "Mercury"}))]);
    assert_eq!(job.text("status"), "completed");
    assert!(answers(&c).contains("Mercury can’t be archived."), "{}", answers(&c));
}

#[test]
fn a_room_with_new_agents_and_its_timed_job_is_one_card_and_all_or_nothing() {
    let c = crew();
    let room = ("propose_room", json!({"name": "Launch", "brief": "Plan the launch.", "lead": "Lee",
        "new_agents": [{"name": "Lee", "job": "Leads."}, {"name": "Ada", "job": "Writes."}]}));
    let timed = ("schedule", json!({"action": "create", "name": "Launch check", "task": "/today", "room": "Launch",
        "frequency": "Weekdays", "days": ["Monday", "Friday"], "time": "09:00", "zone": "Europe/Paris"}));
    let job = asks(&c, &[room, timed]);
    let (button, text) = card(&job);
    assert_eq!((job.text("status"), button), ("waiting", "Apply all 2 changes"), "{}", answers(&c));
    for wanted in [
        "New agent · Lee · only you",
        "Lead · Lee · ",
        "Brief, posted as you to the lead · Plan the launch.",
        "Monday, Friday at 09:00, Europe/Paris",
        "Agent and model · Lee · ",
        "Runs by itself · At most 1 a day",
        "Answers in room · Launch. Only you see it.",
    ] {
        assert!(text.contains(wanted), "no {wanted:?} in {text}");
    }
    assert!(c.items("room").is_empty() && c.items("schedule").is_empty());
    // One part can no longer be done, so none is.
    c.hire("Ada", json!({}));
    assert_eq!(c.respond(&job, "approve", json!({})).unwrap_err().status, 409);
    assert!(c.items("room").is_empty() && named(&c, "agent", "Lee").is_none());
    let ada = named(&c, "agent", "Ada").unwrap();
    c.change(&ada, json!({"name": "Someone"}));
    assert_eq!(yes(&c, &job).text("status"), "completed");
    let room = named(&c, "room", "Launch").unwrap();
    assert_eq!(room.items("agents").len(), 2);
    assert_eq!(room.text("lead"), named(&c, "agent", "Lee").unwrap().id);
    assert_eq!(c.items("schedule")[0].text("room"), room.id);
    assert!(c.items("job").iter().any(|j| j.text("room") == room.id && j.text("prompt") == "Plan the launch."));
}

#[test]
fn a_room_change_lists_every_difference_and_hires_into_it() {
    let c = crew();
    let (kim, _) = c.hire("Kim", json!({}));
    let made = c.act("room.save", json!({"name": "Desk", "agents": [kim.id], "goal": "Old goal"}));
    let room = c.entry(made);
    let job = asks(&c, &[("change_room", json!({"room": "Desk", "goal": "New goal",
        "new_agents": [{"name": "Sam", "job": "Checks."}], "lead": "Sam"}))]);
    let (button, text) = card(&job);
    assert_eq!(button, "Hire Sam", "{}", answers(&c));
    for wanted in ["Lead · Kim → Sam", "Agents · Kim → Kim, Sam", "Goal · Old goal → New goal", "New agent · Sam"] {
        assert!(text.contains(wanted), "no {wanted:?} in {text}");
    }
    assert_eq!(yes(&c, &job).text("status"), "completed");
    assert_eq!(c.get(&room).text("goal"), "New goal");
    assert_eq!(c.get(&room).items("agents").len(), 2);
}

fn daily(c: &Crew) -> Entry {
    c.entry(c.act("schedule.save", json!({"name": "Daily briefing", "prompt": "/today", "agent": c.lead.id,
        "zone": "Europe/Paris", "at": "08:00"})))
}

#[test]
fn a_schedule_is_changed_and_paused_by_asking() {
    let c = crew();
    let item = daily(&c);
    let job = asks(&c, &[("schedule", json!({"action": "change", "name": "daily briefing", "time": "10:30"}))]);
    let (button, text) = card(&job);
    assert_eq!(button, "Change schedule", "{}", answers(&c));
    assert!(text.contains("08:00, Europe/Paris") && text.contains("10:30, Europe/Paris"), "{text}");
    yes(&c, &job);
    assert_eq!(c.get(&item).text("at"), "10:30");
    let job = asks(&c, &[("schedule", json!({"action": "change", "name": "Daily briefing", "enabled": "false"}))]);
    assert_eq!(card(&job).0, "Pause schedule", "{}", answers(&c));
    yes(&c, &job);
    assert!(!c.get(&item).has("enabled"));
}

#[test]
fn running_a_schedule_needs_no_card_only_when_the_person_asked() {
    let c = crew();
    let item = daily(&c);
    let run = [("schedule", json!({"action": "run", "name": "Daily briefing"}))];
    let job = said(&c, "How is my briefing doing?", &run);
    assert_eq!((job.text("status"), card(&job).0), ("waiting", "Run Daily briefing now"));
    assert!(!c.get(&item).has("last"), "it ran without being asked");
    c.respond(&job, "deny", json!({})).unwrap();
    let job = said(&c, "Run the daily briefing now", &run);
    assert_eq!(job.text("status"), "completed", "{}", card(&job).1);
    assert!(answers(&c).contains("Started Daily briefing now"), "{}", answers(&c));
    assert!(c.get(&item).has("last"));
}

#[test]
fn a_memory_is_corrected_or_forgotten_through_a_card() {
    let c = crew();
    let note = c.note("The venue is the west hall.", "");
    let fix = json!({"title": "The venue is the west hall.", "text": "The venue is the east hall."});
    let job = asks(&c, &[("memory", fix)]);
    assert_eq!(card(&job).0, "Correct memory", "{}", answers(&c));
    assert!(card(&job).1.contains("west hall.") && card(&job).1.contains("east hall."));
    yes(&c, &job);
    assert_eq!(c.get(&note).text("text"), "The venue is the east hall.");
    let job = asks(&c, &[("memory", json!({"title": "The venue is the east hall."}))]);
    assert_eq!(card(&job).0, "Forget memory", "{}", answers(&c));
    yes(&c, &job);
    assert!(c.items("knowledge").is_empty());
}

#[test]
fn the_workflow_of_a_room_is_started_with_one_card() {
    let c = crew();
    let (kim, _) = c.hire("Kim", json!({}));
    let (lee, _) = c.hire("Lee", json!({}));
    let (max, _) = c.hire("Max", json!({}));
    c.entry(c.act("room.save", json!({"name": "Desk", "agents": [kim.id, lee.id, max.id]})));
    let flow = json!({"room": "Desk", "workers": ["Lee"], "reviewer": "Max", "task": "Summarize"});
    let job = asks(&c, &[("change_workflow", flow)]);
    let (button, text) = card(&job);
    assert_eq!(button, "Start workflow", "{}", answers(&c));
    assert!(text.contains("Workers · None → Lee") && text.contains("Reviewer · None → Max"), "{text}");
    assert!(c.items("workflow").is_empty() && c.items("workflowProposal").is_empty());
    yes(&c, &job);
    assert_eq!(c.items("workflow").len(), 1);
}

#[test]
fn only_mercury_alone_with_the_owner_gets_these_tools() {
    let c = crew();
    let offered = |c: &Crew| {
        let requests = c.script.requests.lock().unwrap();
        let tools = requests.last().unwrap().tools.iter();
        tools.map(|t| t.name.clone()).collect::<Vec<_>>()
    };
    c.settle(&c.send("Hello"));
    let all = ["look_around", "propose_agent", "propose_room", "change_agent", "archive_agent", "change_room",
        "schedule", "change_workflow", "memory"];
    assert!(all.iter().all(|name| offered(&c).contains(&name.to_string())), "{:?}", offered(&c));
    let (_, thread) = c.hire("Kim", json!({"model": FIXTURE}));
    c.settle(&c.send_with("Hello", json!({"thread": thread.id})));
    assert!(!offered(&c).iter().any(|name| all[..8].contains(&name.as_str())), "{:?}", offered(&c));
    let made = c.act("room.save", json!({"name": "Desk", "agents": [c.lead.id]}));
    let room = c.entry(made);
    let shared = c.items("thread").into_iter().find(|t| t.text("target") == room.id).unwrap();
    c.settle(&c.send_with("Hello", json!({"thread": shared.id})));
    assert!(!offered(&c).iter().any(|name| all.contains(&name.as_str())), "{:?}", offered(&c));
}

#[test]
fn looking_around_names_what_is_there() {
    let c = crew();
    c.hire("Kim", json!({}));
    daily(&c);
    let job = asks(&c, &[("look_around", json!({}))]);
    assert_eq!(job.text("status"), "completed");
    let seen = answers(&c);
    for wanted in ["Kim · Assistant", "Daily briefing · Every day at 08:00, Europe/Paris", FIXTURE] {
        assert!(seen.contains(wanted), "no {wanted:?} in {seen}");
    }
}

#[test]
fn asking_for_something_else_replaces_the_card_and_tells_mercury_what_it_was() {
    let c = crew();
    let job = asks(&c, &[nora()]);
    let next = json!({"id": job.id, "version": job.version, "text": "Call her Nina"});
    let old = c.entry(c.act("job.redirect", next));
    let follow = c.items("job").into_iter().find(|j| j.id == old.text("replacedBy")).unwrap();
    c.settle(&follow);
    let system = c.script.requests.lock().unwrap().last().unwrap().system.clone();
    assert!(system.contains("Watches renewals."), "{system}");
}

#[test]
fn mercury_and_every_agent_know_what_to_call_the_person_and_what_they_do() {
    let c = crew();
    c.sql("UPDATE accounts SET name='Dana Reyes' WHERE address=?", [OWNER]);
    c.settle(&c.send("Hello"));
    assert!(c.last_request().contains("Call the person you work for Dana."), "{}", c.last_request());
    c.sql("UPDATE accounts SET prefs=? WHERE address=?", [r#"{"nickname":"Dee","title":"Head of sales"}"#, OWNER]);
    c.settle(&c.send("Hello"));
    let sent = c.last_request();
    assert!(sent.contains("Call the person you work for Dee.") && sent.contains("Head of sales"), "{sent}");
}

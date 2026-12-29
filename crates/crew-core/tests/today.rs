//! One list of tasks over files, note checkboxes, meeting actions and to-dos, and the Today and
//! week pages made from what is there.

use crate::jobs_base;

use std::sync::{Arc, RwLock};

use chrono::{Days, NaiveDate, Utc};
use crew_core::{Config, Store};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER};
use serde_json::{Value, json};
use workspace_core::{ActionEdit, CreateMeetingInput, MeetingEdit, NoteEdit, TaskEdit, WorkspaceVault};

fn with_notes() -> (Crew, WorkspaceVault) {
    let mut c = Crew::new();
    // The person's day is the one of UTC, as everywhere in these tests, whatever this computer's clock says.
    let vault = WorkspaceVault::open_or_init(c.dir.path().join("vault"), "Notes").unwrap().on_day(Some(Utc::now().date_naive()));
    let notebook = Arc::new(RwLock::new(vault.clone()));
    let config = Config { user: OWNER.into(), notebook: Some(notebook), ..Config::default() };
    *config.models.write().unwrap() = vec!["Local tools".into(), FIXTURE.into()];
    c.store = Store::open(c.store.path(), Arc::new(config)).unwrap();
    c.restart();
    c.act("settings", json!({"group": "personal", "values": {"name": "Sam", "zone": "UTC"}})).unwrap();
    (c, vault)
}

fn day(ahead: i64) -> String {
    let today: NaiveDate = Utc::now().date_naive();
    let days = Days::new(ahead.unsigned_abs());
    let found = if ahead < 0 { today.checked_sub_days(days) } else { today.checked_add_days(days) };
    found.unwrap().to_string()
}

fn write(vault: &WorkspaceVault, title: &str, body: &str) -> String {
    let edit = NoteEdit { title: Some(title.into()), body: Some(body.into()), ..NoteEdit::default() };
    vault.save_note(edit).unwrap().id
}

fn meeting(vault: &WorkspaceVault, title: &str, actions: &[&str]) -> String {
    let input = serde_json::from_value::<CreateMeetingInput>(json!({"title": title, "transcript": "Weekly."})).unwrap();
    let made = vault.create_meeting(input).unwrap();
    let edit = MeetingEdit {
        action_items: Some(actions.iter().map(|text| ActionEdit { text: (*text).into(), done: false }).collect()),
        decisions: Some(vec!["We keep the old supplier".into()]),
        ..MeetingEdit::default()
    };
    vault.update_meeting(&made.id, edit).unwrap().id
}

fn todo(c: &Crew, title: &str, due: &str) -> String {
    c.act("todo.create", json!({"title": title, "due": due, "zone": "UTC"})).unwrap()["id"].as_str().unwrap().into()
}

fn tasks(c: &Crew) -> Vec<Value> {
    c.act("tasks.list", json!({})).unwrap()["tasks"].as_array().unwrap().clone()
}

fn find(c: &Crew, title: &str) -> Value {
    let found: Vec<Value> = tasks(c).into_iter().filter(|t| t["title"] == title).collect();
    assert_eq!(found.len(), 1, "{title}: {found:?}");
    found[0].clone()
}

fn set(c: &Crew, task: &Value, change: Value) -> crew_core::Result<Value> {
    let mut data = json!({"key": task["key"], "version": task["version"]});
    data.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    c.act("tasks.set", data)
}

/// A task file, a note with boxes, a meeting and a to-do, as they were written before there was one list.
fn old_things(c: &Crew, vault: &WorkspaceVault) -> (String, String) {
    std::fs::create_dir_all(vault.root().join("Tasks")).unwrap();
    std::fs::write(
        vault.root().join("Tasks/Order rope.md"),
        "---\nid: tsk_old\ntype: task\ntitle: Order rope\nstatus: todo\ndue: 2026-01-09\n---\n# Order rope\n",
    )
    .unwrap();
    let note = write(vault, "Yard", "- [ ] Paint the hull\n```\n- [ ] an example in code\n```\n- [x] Buy paint\n");
    let meeting = meeting(vault, "Review", &["Send the drawing", "Book the crane"]);
    vault.tasks_from_actions(&meeting).unwrap();
    todo(c, "Ring the harbour", "");
    (note, meeting)
}

#[test]
fn one_task_is_listed_once_with_its_owner_date_and_source() {
    let (c, vault) = with_notes();
    old_things(&c, &vault);
    meeting(&vault, "Loose", &["Check the anchor"]);
    let listed = tasks(&c);
    let titles: Vec<&str> = listed.iter().map(|t| t["title"].as_str().unwrap()).collect();
    for title in ["Order rope", "Paint the hull", "Buy paint", "Send the drawing", "Book the crane", "Check the anchor", "Ring the harbour"] {
        assert_eq!(titles.iter().filter(|t| **t == title).count(), 1, "{title} in {titles:?}");
    }
    assert!(!titles.contains(&"an example in code"));
    assert_eq!(find(&c, "Order rope")["due"], "2026-01-09");
    assert_eq!(find(&c, "Paint the hull")["sourceTitle"], "Yard");
    assert_eq!(find(&c, "Check the anchor")["from"], "meeting");
    assert_eq!(find(&c, "Send the drawing")["from"], "task");
    assert_eq!(find(&c, "Ring the harbour")["from"], "todo");
    // Somebody else of the same workspace sees none of the owner's.
    let theirs = c.act_as(OTHER, "tasks.list", json!({})).map(|v| v["tasks"].as_array().unwrap().len());
    assert!(matches!(theirs, Ok(0) | Err(_)), "{theirs:?}");
}

#[test]
fn a_locked_note_gives_no_task() {
    let (c, vault) = with_notes();
    let note = write(&vault, "Secret plan", "- [ ] Move the money");
    vault.lock_note(&note, "a long passphrase").unwrap();
    assert!(!json!(tasks(&c)).to_string().contains("Move the money"));
}

#[test]
fn ticking_and_dating_work_from_the_list_and_write_where_the_task_is() {
    let (c, vault) = with_notes();
    let (note, meeting_id) = old_things(&c, &vault);
    meeting(&vault, "Loose", &["Check the anchor"]);

    let hull = find(&c, "Paint the hull");
    set(&c, &hull, json!({"due": "2026-02-03"})).unwrap();
    set(&c, &find(&c, "Paint the hull"), json!({"status": "done"})).unwrap();
    let body = vault.note(&note).unwrap().body;
    assert!(body.contains("- [x] Paint the hull 📅 2026-02-03\n"), "{body}");
    assert!(body.contains("- [ ] an example in code") && body.contains("- [x] Buy paint"), "{body}");
    // The list the person saw is old by now.
    assert_eq!(set(&c, &hull, json!({"status": "todo"})).unwrap_err().status, 409);
    assert_eq!(set(&c, &find(&c, "Paint the hull"), json!({"status": "in-progress"})).unwrap_err().status, 422);

    set(&c, &find(&c, "Order rope"), json!({"status": "in-progress", "due": ""})).unwrap();
    let rope = vault.task("tsk_old").unwrap();
    assert_eq!((rope.status.as_str(), rope.due), ("in-progress", None));

    set(&c, &find(&c, "Check the anchor"), json!({"status": "done", "due": "2026-03-04"})).unwrap();
    let anchor = find(&c, "Check the anchor");
    assert_eq!((anchor["done"].clone(), anchor["due"].clone()), (json!(true), json!("2026-03-04")));

    set(&c, &find(&c, "Ring the harbour"), json!({"due": "2026-04-05", "zone": "UTC"})).unwrap();
    set(&c, &find(&c, "Ring the harbour"), json!({"status": "done"})).unwrap();
    let harbour = find(&c, "Ring the harbour");
    assert_eq!((harbour["done"].clone(), harbour["due"].clone()), (json!(true), json!("2026-04-05")));
    set(&c, &harbour, json!({"status": "todo"})).unwrap();
    assert_eq!(find(&c, "Ring the harbour")["done"], false);

    // And the other way round: what is ticked where it is written shows in the list.
    vault.toggle_note_checkbox(&note, 0).unwrap();
    assert_eq!(find(&c, "Paint the hull")["done"], false);
    let drawing = find(&c, "Send the drawing");
    let edit = TaskEdit { id: Some(drawing["source"].as_str().unwrap().into()), status: Some("done".into()), ..TaskEdit::default() };
    vault.save_task(edit).unwrap();
    assert_eq!(find(&c, "Send the drawing")["done"], true);
    assert!(vault.meeting(&meeting_id).unwrap().action_items.iter().any(|a| a.text == "Send the drawing" && a.done));
}

fn read(c: &Crew) -> Value {
    c.act("today.read", json!({"zone": "UTC"})).unwrap()
}

fn texts(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().map(|l| l["text"].as_str().unwrap()).collect()
}

#[test]
fn today_has_at_most_three_first_things_each_with_one_next_step_and_its_source() {
    let (c, vault) = with_notes();
    write(&vault, "Yard", &format!("- [ ] Late one 📅 {}\n- [ ] Due now 📅 {}\n- [ ] Later 📅 {}\n- [ ] Some day", day(-2), day(0), day(9)));
    write(&vault, "Contract", &format!("The Acme renewal falls on {}.", day(4)));
    write(&vault, "Call with Claire", "Claire Dubois is the CFO of Acme.\nClaire Dubois will send the signed offer.");
    meeting(&vault, "Today's review", &[]);
    let page = read(&c);
    let first = page["first"].as_array().unwrap();
    assert_eq!(first.len(), 3, "{page}");
    assert_eq!(texts(&page["first"])[..2], ["Late one", "Due now"], "{page}");
    for line in first {
        assert!(["decide", "finish", "ask", "add"].contains(&line["step"].as_str().unwrap()), "{line}");
        assert!(line["source"].as_str().is_some_and(|s| !s.is_empty()), "{line}");
    }
    assert_eq!(texts(&page["meetings"]), ["Today's review"]);
    let listed: Vec<&Value> = page["tasks"].as_array().unwrap().iter().map(|t| &t["title"]).collect();
    assert_eq!(listed, ["Late one", "Due now", "Some day"]);
    assert!(texts(&page["unattended"]).iter().any(|t| t.contains("renewal")), "{page}");
    let promise = &page["theirs"][0];
    assert!(promise["text"].as_str().unwrap().contains("signed offer"), "{page}");
    assert!(promise["draft"].as_str().unwrap().starts_with("Hello Claire Dubois,"), "{page}");
    assert_eq!(promise["askOn"], day(7));
    assert!(texts(&page["changed"]).contains(&"Yard"), "{page}");

    // The day to ask again is the person's to choose, and once it has come the promise is a first thing.
    c.act("today.ask", json!({"key": promise["key"], "day": day(0)})).unwrap();
    for line in ["Late one", "Due now"] {
        set(&c, &find(&c, line), json!({"status": "done"})).unwrap();
    }
    let page = read(&c);
    assert_eq!(page["theirs"][0]["askOn"], day(0));
    assert!(page["first"].as_array().unwrap().iter().any(|l| l["step"] == "ask"), "{page}");

    // Once somebody works on the date it is not listed as left alone.
    vault.save_task(TaskEdit { title: Some("Prepare the Acme renewal".into()), ..TaskEdit::default() }).unwrap();
    assert!(!texts(&read(&c)["unattended"]).iter().any(|t| t.contains("renewal")));
}

#[test]
fn what_is_set_aside_leaves_the_first_things_and_learning_stops_and_clears() {
    let (c, vault) = with_notes();
    write(&vault, "A", &format!("- [ ] Alpha 📅 {}", day(0)));
    write(&vault, "B", &format!("- [ ] Beta 📅 {}", day(0)));
    let order = |c: &Crew| texts(&read(c)["first"]).iter().map(|t| t.to_string()).collect::<Vec<_>>();
    assert_eq!(order(&c), ["Alpha", "Beta"]);
    let beta = read(&c)["first"][1].clone();
    let about = format!("{}:{}", beta["store"].as_str().unwrap(), beta["source"].as_str().unwrap());
    c.act("today.opened", json!({"about": about})).unwrap();
    assert_eq!(order(&c), ["Beta", "Alpha"]);
    c.act("today.clear", json!({})).unwrap();
    assert_eq!(order(&c), ["Alpha", "Beta"]);

    c.act("today.learning", json!({"on": false})).unwrap();
    c.act("today.opened", json!({"about": about})).unwrap();
    assert_eq!(order(&c), ["Alpha", "Beta"]);
    assert_eq!(read(&c)["learning"], json!({"on": false, "remembered": 0}));

    let alpha = read(&c)["first"][0].clone();
    c.act("today.aside", json!({"key": alpha["key"], "about": "note:x", "zone": "UTC"})).unwrap();
    assert_eq!(order(&c), ["Beta"]);
    // Setting aside only takes it off the first things.
    assert_eq!(find(&c, "Alpha")["done"], false);
    c.act("today.clear", json!({})).unwrap();
    assert_eq!(order(&c), ["Alpha", "Beta"]);
}

#[test]
fn every_line_of_the_week_has_a_source() {
    let (c, vault) = with_notes();
    old_things(&c, &vault);
    write(&vault, "Board", "We decided to open a second berth.\nI will send the plan.\nClaire Dubois will confirm the price.");
    let week = c.act("today.week", json!({"zone": "UTC"})).unwrap();
    for part in ["decided", "byYou", "toYou", "late", "new"] {
        let lines = week[part].as_array().unwrap();
        assert!(!lines.is_empty(), "{part}: {week}");
        for line in lines {
            assert!(line["store"].as_str().is_some_and(|s| !s.is_empty()) && line["source"].as_str().is_some_and(|s| !s.is_empty()), "{line}");
        }
    }
    assert!(texts(&week["late"]).contains(&"Order rope"), "{week}");
}

#[test]
fn the_week_shows_what_disagrees_until_a_person_decides() {
    let (c, vault) = with_notes();
    write(&vault, "First", "Project Falcon costs 40 euros.");
    write(&vault, "Second", "Project Falcon costs 55 euros.");
    let pairs = week(&c, OWNER)["disagreeing"].clone();
    assert_eq!(pairs.as_array().map(Vec::len), Some(1), "{pairs}");
    let mut said: Vec<&str> = pairs[0].as_array().unwrap().iter().map(|line| line["text"].as_str().unwrap()).collect();
    said.sort_unstable();
    assert_eq!(said, ["Project Falcon costs 40 euros.", "Project Falcon costs 55 euros."]);
    for line in pairs[0].as_array().unwrap() {
        assert!(line["store"] == "note" && !line["source"].as_str().unwrap().is_empty(), "{line}");
        assert_eq!(line["date"], day(0), "the day it was said");
    }
    let found = c.act("records.list", json!({})).unwrap()["disagreements"][0].clone();
    c.act("claims.choose", json!({"a": found["a"]["id"], "b": found["b"]["id"], "choice": "a"})).unwrap();
    assert_eq!(week(&c, OWNER)["disagreeing"], json!([]));
}

fn week(c: &Crew, who: &str) -> Value {
    c.act_as(who, "today.week", json!({"zone": "UTC"})).unwrap()
}

/// How many lines of a list hold these words.
fn holding(list: &Value, words: &str) -> usize {
    texts(list).iter().filter(|t| t.contains(words)).count()
}

#[test]
fn a_colleagues_i_will_is_not_your_promise() {
    let (c, _) = with_notes();
    c.join();
    let text = "I will send the budget by 2020-12-01.\nWe will book the room by 2020-12-02.";
    c.act("brain.add", json!({"title": "Plans", "text": text, "scope": "workspace"})).unwrap();
    let mine = week(&c, OWNER);
    assert_eq!((holding(&mine["byYou"], "budget"), holding(&mine["byYou"], "room")), (1, 1), "{mine}");
    let theirs = week(&c, OTHER);
    for part in ["byYou", "toYou", "late"] {
        assert_eq!((holding(&theirs[part], "budget"), holding(&theirs[part], "room")), (0, 0), "{part}: {theirs}");
    }
}

#[test]
fn a_ticked_promise_is_not_open() {
    let (c, vault) = with_notes();
    write(&vault, "Yard", "- [x] Claire Dubois will send the deck by 2020-12-01\n- [x] I will send the plan by 2020-12-01\n- [ ] Claire Dubois will send the price");
    let page = read(&c);
    assert_eq!((holding(&page["theirs"], "deck"), holding(&page["theirs"], "price")), (0, 1), "{page}");
    let week = week(&c, OWNER);
    for (part, words) in [("toYou", "deck"), ("byYou", "plan"), ("late", "deck"), ("late", "plan")] {
        assert_eq!(holding(&week[part], words), 0, "{part}: {week}");
    }
}

#[test]
fn one_commitment_is_in_a_list_only_once() {
    let (c, vault) = with_notes();
    meeting(&vault, "Loose", &["Claire will send the drawing (due 2020-12-01)"]);
    let filed = meeting(&vault, "Filed", &["Claire will send the anchor (due 2020-12-02)"]);
    vault.tasks_from_actions(&filed).unwrap();
    write(&vault, "Yard", "- [ ] I will send the plan 📅 2020-12-03");
    let late = week(&c, OWNER)["late"].clone();
    for words in ["drawing", "anchor", "plan"] {
        assert_eq!(holding(&late, words), 1, "{words}: {late}");
    }

    let note = c.act("brain.add", json!({"title": "Harbour", "text": "Claire Dubois will send the offer."})).unwrap();
    let made = c
        .act("todo.create", json!({"title": "Offer from Claire", "type": "theirs", "due": "2020-12-04", "zone": "UTC",
            "note": {"id": note["id"], "version": note["version"]}}))
        .unwrap();
    let page = read(&c);
    assert_eq!(page["theirs"].as_array().unwrap().iter().filter(|l| l["text"].as_str().unwrap().to_lowercase().contains("offer")).count(), 1, "{page}");
    c.act("todo.decide", json!({"id": made["id"], "version": made["version"], "choice": "dismiss", "zone": "UTC"})).unwrap();
    assert_eq!(holding(&read(&c)["theirs"], "offer"), 0);
}

#[test]
fn a_promise_made_to_you_cannot_be_ticked_from_the_list() {
    let (c, _) = with_notes();
    let note = c.act("brain.add", json!({"title": "Harbour", "text": "Claire Dubois will send the offer."})).unwrap();
    c.act("todo.create", json!({"title": "Offer from Claire", "type": "theirs", "due": "2030-01-04", "zone": "UTC",
        "note": {"id": note["id"], "version": note["version"]}}))
        .unwrap();
    todo(&c, "Ring the harbour", "");
    assert_eq!(find(&c, "Offer from Claire")["fixed"], true);
    assert_ne!(find(&c, "Ring the harbour")["fixed"], true);
}

#[test]
fn the_words_of_a_line_are_not_kept_with_what_was_chosen_for_it() {
    let (c, vault) = with_notes();
    write(&vault, "Pay", "Claire Dubois will send the salary letter.");
    let line = read(&c)["theirs"][0].clone();
    c.act("today.ask", json!({"key": line["key"], "day": day(0)})).unwrap();
    assert_eq!(read(&c)["theirs"][0]["askOn"], day(0));
    c.act("today.aside", json!({"key": line["key"], "about": "note:x", "zone": "UTC"})).unwrap();
    for table in ["today_asks", "today_aside"] {
        let sql = format!("SELECT count(*) FROM {table} WHERE key LIKE '%salary%'");
        let found: i64 = c.store.write(|db| Ok(db.query_row(&sql, [], |r| r.get(0))?)).unwrap();
        assert_eq!(found, 0, "{table}");
    }
}

#[test]
fn a_day_that_is_part_of_the_words_is_not_cleared_silently() {
    let (c, vault) = with_notes();
    meeting(&vault, "Loose", &["Send the report 2030-12-30"]);
    let report = find(&c, "Send the report 2030-12-30");
    let refused = set(&c, &report, json!({"due": ""})).unwrap_err();
    assert_eq!(refused.status, 422, "{}", refused.message);
    set(&c, &report, json!({"due": "2031-01-05"})).unwrap();
    assert_eq!(find(&c, "Send the report 2030-12-30")["due"], "2031-01-05");
}

#[test]
fn a_half_typed_year_is_not_written() {
    let (c, vault) = with_notes();
    let (note, _) = old_things(&c, &vault);
    for title in ["Paint the hull", "Order rope"] {
        assert_eq!(set(&c, &find(&c, title), json!({"due": "0202-03-09"})).unwrap_err().status, 422, "{title}");
    }
    assert!(!vault.note(&note).unwrap().body.contains("0202"));
}

/// What the person wrote down, and what they would find on Today and in "/today".
#[test]
fn a_date_is_not_covered_by_an_unrelated_task_of_the_same_day() {
    let (c, vault) = with_notes();
    write(&vault, "Contract", &format!("The contract renews on {}.", day(3)));
    vault.save_task(TaskEdit { title: Some("Order the welcome kit".into()), due: Some(day(3)), ..TaskEdit::default() }).unwrap();
    let page = read(&c);
    assert!(json!(page["unattended"]).to_string().contains("contract renews"), "{page}");
}

#[test]
fn late_work_given_to_others_and_an_own_late_promise_stand_on_today_once() {
    let (c, vault) = with_notes();
    let give = |title: &str, owner: &str, due: String| {
        let edit = TaskEdit { title: Some(title.into()), assignee: Some(owner.into()), due: Some(due), ..TaskEdit::default() };
        vault.save_task(edit).unwrap();
    };
    give("Collect references", "Priya", day(-1));
    give("Send the signed NDA", "Maria", day(0));
    give("Book the room", "Marc", day(5));
    write(&vault, "Call", &format!("I will send the revised price by {}.", day(-2)));
    let page = read(&c);
    let given: Vec<&str> = page["given"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect();
    assert_eq!(given, ["Collect references", "Send the signed NDA"], "{page}");
    assert_eq!(page["given"][0]["owner"], "Priya");
    assert_eq!(page["given"][0]["priority"], "medium");
    assert_eq!(holding(&page["byYou"], "revised price"), 1, "{page}");
    assert_eq!(holding(&page["first"], "revised price"), 1, "{page}");
}

#[test]
fn a_meeting_of_a_calendar_today_is_listed_once() {
    let (c, vault) = with_notes();
    let event = |title: &str| {
        let body = format!("**Starts:** {} 17:00 UTC\n", day(0));
        let edit = NoteEdit {
            title: Some(title.into()),
            body: Some(body),
            category: Some("calendar".into()),
            source_app: Some("calendar_file".into()),
            ..NoteEdit::default()
        };
        vault.save_note(edit).unwrap();
    };
    event("Northwind quarterly review");
    event("Review");
    meeting(&vault, "Review", &[]);
    let page = read(&c);
    assert_eq!(holding(&page["meetings"], "17:00 · Northwind quarterly review"), 1, "{page}");
    assert_eq!(holding(&page["meetings"], "Review"), 1, "the event with a meeting note is not listed again: {page}");
    // The line that says when it starts is not a date that nobody is on.
    assert_eq!(holding(&page["unattended"], "Starts"), 0, "{page}");
}

#[test]
fn the_briefing_says_what_the_today_page_says() {
    let (c, vault) = with_notes();
    vault.save_task(TaskEdit { title: Some("Call the sponsor".into()), due: Some(day(-1)), ..TaskEdit::default() }).unwrap();
    meeting(&vault, "Steering", &[]);
    let closed = write(&vault, "Pay", "- [ ] Raise the pay of Kim");
    vault.set_note_closed(&closed, true).unwrap();
    let said = |c: &Crew| c.settle(&c.send("Brief me on today")).text("result").to_string();
    let first = said(&c);
    for part in ["Most pressing", "Call the sponsor", "Meetings today", "Steering"] {
        assert!(first.contains(part), "{first}");
    }
    // A chat may be read by a model later, so nothing of a note closed to agents goes into it.
    assert!(!first.contains("Raise the pay"), "{first}");
    let second = said(&c);
    assert!(!second.contains("• Brief me on today"), "{second}");
}

#[test]
fn a_meeting_action_that_names_an_attendee_is_theirs() {
    let (c, vault) = with_notes();
    let actions = ["Jonas to update the staffing plan", "Élodie réserve la salle avant vendredi", "Email to the client"];
    let made = meeting(&vault, "Staffing", &actions);
    let attendees = vec!["Jonas Berg".into(), "Élodie".into()];
    vault.update_meeting(&made, MeetingEdit { attendees: Some(attendees), ..MeetingEdit::default() }).unwrap();
    assert_eq!(find(&c, "Jonas to update the staffing plan")["owner"], "Jonas Berg");
    let french: Vec<Value> = tasks(&c).into_iter().filter(|t| t["title"].as_str().unwrap().starts_with("Élodie")).collect();
    assert_eq!(french[0]["owner"], "Élodie", "{french:?}");
    assert_eq!(find(&c, "Email to the client")["owner"], "");
}

#[test]
fn the_brief_before_a_meeting_counts_what_it_leaves_out() {
    let (c, vault) = with_notes();
    write(&vault, "Open", "Claire Dubois likes short decks.");
    let closed = write(&vault, "Closed", "Claire Dubois asked for a raise.");
    vault.set_note_closed(&closed, true).unwrap();
    let locked = write(&vault, "Locked", "Private.");
    vault.lock_note(&locked, "a long passphrase").unwrap();
    let brief = c.act("meeting.brief", json!({"title": "", "people": ["Claire Dubois"]})).unwrap();
    assert_eq!(brief["leftOut"], json!({"closed": 1, "locked": 1}), "{brief}");
    assert_eq!(brief["notes"].as_array().unwrap().len(), 1, "{brief}");
    assert!(!brief.to_string().contains("raise"), "{brief}");
}

fn said_on(vault: &WorkspaceVault, date: &str, decision: &str) {
    let input = serde_json::from_value::<CreateMeetingInput>(json!({"title": "Steering", "transcript": "Weekly.", "date": date})).unwrap();
    let made = vault.create_meeting(input).unwrap();
    let edit = MeetingEdit { decisions: Some(vec![decision.into()]), ..MeetingEdit::default() };
    vault.update_meeting(&made.id, edit).unwrap();
}

#[test]
fn a_day_without_a_year_is_the_next_one_after_it_was_said() {
    let (c, vault) = with_notes();
    said_on(&vault, "2031-12-24", "We move the go-live to January 11.");
    let found = c.act("records.list", json!({})).unwrap();
    assert_eq!(found["dates"][0]["value"], "2032-01-11", "{found}");
    assert!(!found.to_string().contains("--01"), "{found}");
    let decided = &found["decisions"][0];
    assert_eq!(decided["statedOn"].as_i64().unwrap() % 86_400_000, 43_200_000, "noon of the meeting's day");
}

#[test]
fn what_was_promised_to_me_can_be_marked_received_and_taken_back() {
    let (c, vault) = with_notes();
    write(&vault, "Call", &format!("Sofia will send the signed statement by {}.", day(-2)));
    let read = || c.act("today.read", json!({})).unwrap();
    let week = || c.act("today.week", json!({})).unwrap();
    let key = read()["theirs"][0]["key"].clone();
    assert!(!week()["late"].as_array().unwrap().is_empty());
    c.act("today.received", json!({"key": key, "received": true})).unwrap();
    let page = read();
    assert!(page["theirs"].as_array().unwrap().is_empty() && !page["first"].to_string().contains("Sofia"), "{page}");
    assert!(page["received"][0]["text"].as_str().unwrap().contains("Sofia"), "{page}");
    assert!(week()["toYou"].as_array().unwrap().is_empty() && week()["late"].as_array().unwrap().is_empty(), "{}", week());
    c.act("today.received", json!({"key": key, "received": false})).unwrap();
    assert_eq!(read()["theirs"][0]["key"], key);
}

#[test]
fn my_promise_in_an_uploaded_file_counts_once_i_say_i_wrote_it() {
    let (c, _vault) = with_notes();
    let text = format!("I will send the pricing sheet by {}.", day(3));
    let file = c.store.edit(&c.wid, OWNER, |ctx| {
        let details = crew_core::extract::inspect("offer.txt", text.as_bytes(), crew_core::extract::Purpose::Brain)?;
        let audience = crew_core::library::Audience { scope: "private".into(), ..Default::default() };
        crew_core::library::store_upload(ctx, &audience, "offer.txt", text.as_bytes(), &details, json!({}))
    });
    let item = c.act("brain.add", json!({"area": "Business", "sourceType": "File", "artifact": file.unwrap().id, "title": "Offer"})).unwrap();
    let review = json!({"id": item["id"], "version": item["version"], "decision": "approved"});
    let item = c.act("brain.review", review).unwrap();
    let page = c.act("today.read", json!({})).unwrap();
    assert!(page["unattended"].to_string().contains("pricing sheet"), "its date stays in sight: {page}");
    c.act("brain.wrote", json!({"id": item["id"], "version": item["version"], "wrote": true})).unwrap();
    let found = c.act("records.list", json!({})).unwrap();
    assert_eq!(found["promises"][0]["speaker"], "You", "{found}");
}

#[test]
fn what_was_marked_received_is_not_shown_after_its_note_is_locked_or_forgotten() {
    let (c, vault) = with_notes();
    let locked = write(&vault, "Call", &format!("Sofia will send the signed statement by {}.", day(-2)));
    write(&vault, "Visit", &format!("Marco will send the floor plan by {}.", day(-2)));
    let read = || c.act("today.read", json!({})).unwrap();
    for row in read()["theirs"].as_array().unwrap() {
        c.act("today.received", json!({"key": row["key"], "received": true})).unwrap();
    }
    vault.lock_note(&locked, "a long passphrase").unwrap();
    let page = read();
    assert!(!page.to_string().contains("signed statement"), "{page}");
    assert!(page["received"].to_string().contains("floor plan"), "{page}");

    let found = c.act("forget.find", json!({"about": "Marco"})).unwrap();
    let keys: Vec<Value> = found["places"].as_array().unwrap().iter().map(|p| p["key"].clone()).collect();
    c.act("forget.remove", json!({"about": "Marco", "keys": keys})).unwrap();
    let kept = c.store.edit(&c.wid, OWNER, |ctx| Ok(ctx.db.query_row("SELECT count(*) FROM today_received WHERE words LIKE '%Marco%'", [], |r| r.get::<_, i64>(0))?));
    assert_eq!(kept.unwrap(), 0);
}

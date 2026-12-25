//! A room where the lead passes work on, plans larger jobs and keeps the room's rules. The model is
//! scripted and everything is in a temporary folder.

use crate::jobs_base;

use agent_engine::{Block, ChatRequest, Stop, Turn, Usage};
use crew_core::Entry;
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply, rev};
use serde_json::{Value, json};

struct Studio {
    c: Crew,
    ada: Entry,
    nora: Entry,
    sam: Entry,
    room: Entry,
    thread: Entry,
}

impl Studio {
    fn new() -> Self {
        let c = Crew::new();
        let hire = |name: &str| {
            let fields = json!({"model": FIXTURE, "shared": true, "title": format!("{name} desk")});
            c.hire(name, fields).0
        };
        let (ada, nora, sam) = (hire("Ada"), hire("Nora"), hire("Sam"));
        c.join();
        let (room, thread) = c.room(&[&ada, &nora, &sam]);
        Self { c, ada, nora, sam, room, thread }
    }

    fn script(&self, replies: Vec<Reply>) {
        let mut queue = self.c.script.replies.lock().unwrap();
        queue.clear();
        queue.extend(replies);
    }

    fn send(&self, prompt: &str) -> Entry {
        self.c.send_with(prompt, json!({"thread": self.thread.id}))
    }

    fn runs(&self, agent: &Entry) -> Vec<Entry> {
        self.c.items("job").into_iter().filter(|j| j.text("agent") == agent.id).collect()
    }

    fn requests(&self) -> Vec<ChatRequest> {
        self.c.script.requests.lock().unwrap().clone()
    }

    fn room(&self) -> Entry {
        self.c.load(&self.room.id)
    }

    /// Tick until the run no longer waits for the worker.
    fn settle(&self, job: &Entry) -> Entry {
        self.c.settle(job)
    }
}

fn uses(name: &str, input: Value) -> Reply {
    let block = Block::ToolUse { id: crew_core::uid(), name: name.into(), input };
    Reply::Turn(Turn { blocks: vec![block], stop: Stop::ToolUse, usage: Usage::default() })
}

fn offered(request: &ChatRequest) -> Vec<String> {
    request.tools.iter().map(|t| t.name.clone()).collect()
}

fn description(request: &ChatRequest, name: &str) -> String {
    request.tools.iter().find(|t| t.name == name).map(|t| t.description.clone()).unwrap_or_default()
}

#[test]
fn the_lead_hands_an_unaddressed_message_to_the_member_who_fits() {
    let s = Studio::new();
    s.script(vec![uses("hand_over", json!({"member": "Nora"})), Reply::Text(""), Reply::Text("Here it is.")]);
    let asked = s.send("Draft the launch note");
    let asked = s.settle(&asked);
    assert_eq!(asked.text("agent"), s.ada.id);
    assert_eq!(asked.text("result"), "Ada asked Nora.");
    let list = description(&s.requests()[0], "hand_over");
    assert!(list.contains("Nora: Nora desk") && list.contains("can use: Brain"), "{list}");

    let [next] = &s.runs(&s.nora)[..] else { panic!("one run for Nora") };
    let next = s.settle(next);
    assert_eq!((next.text("status"), next.text("result")), ("completed", "Here it is."));
    assert_eq!(next.text("delegatedBy"), s.ada.id);
    assert_eq!(next.text("prompt"), "Draft the launch note");
    assert_eq!(next.text("permission"), "Ask me first");
    // Never back to someone who had it.
    let last = s.requests().pop().unwrap();
    let list = description(&last, "hand_over");
    assert!(list.contains("Sam:") && !list.contains("Ada:"), "{list}");
}

#[test]
fn a_name_the_person_wrote_wins() {
    let s = Studio::new();
    s.script(vec![Reply::Text("Fine.")]);
    let asked = s.send("Sam should look at this");
    s.settle(&asked);
    let list = description(&s.requests()[0], "hand_over");
    assert!(list.contains("Sam:") && !list.contains("Nora:"), "{list}");

    s.script(vec![Reply::Text("Mine.")]);
    let direct = s.send("@Nora check the date");
    let direct = s.settle(&direct);
    assert_eq!(direct.text("agent"), s.nora.id);
    assert!(!offered(s.requests().last().unwrap()).contains(&"hand_over".to_string()));
}

#[test]
fn handing_over_never_widens_and_stop_takes_it_along() {
    let s = Studio::new();
    s.c.change(&s.ada, json!({"permission": "Read only"}));
    s.c.change(&s.nora, json!({"permission": "Just do it"}));
    s.script(vec![uses("hand_over", json!({"member": "Nora", "task": "/remember it"})), Reply::Hang]);
    let asked = s.send("Keep a note");
    s.c.asked(&asked);
    let next = loop {
        s.c.tick();
        if let Some(next) = s.runs(&s.nora).pop() {
            break next;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(next.text("permission"), "Read only");
    // Words from the model are never a command.
    assert_eq!(next.text("prompt"), "remember it");
    s.c.act("job.stop", rev(&s.c.get(&asked), json!({}))).unwrap();
    assert_eq!(s.c.get(&next).text("status"), "cancelled");
}

#[test]
fn helpers_work_apart_read_only_and_only_four() {
    let s = Studio::new();
    s.script(vec![
        uses("start_helpers", json!({"parts": ["Read the notes", "List the dates"]})),
        Reply::Text("first report"),
        Reply::Text("second report"),
        uses("start_helpers", json!({"parts": ["c", "d", "e"]})),
        Reply::Text("Put together."),
    ]);
    let job = s.send("@Ada compare everything");
    let job = s.settle(&job);
    assert_eq!(job.text("result"), "Put together.");
    assert_eq!(job.int("helpers"), 2);
    assert_eq!(s.c.items("agent").len(), 4, "helpers are not agents");
    let requests = s.requests();
    let helper = &requests[1];
    assert!(helper.system.contains("temporary helper of Ada"), "{}", helper.system);
    assert_eq!(helper.messages.len(), 1, "a helper starts with its own part only");
    let tools = offered(helper);
    assert!(tools.contains(&"search_brain".into()) && !tools.contains(&"start_helpers".into()), "{tools:?}");
    assert!(!tools.contains(&"start_threads".into()), "a helper starts no work of its own: {tools:?}");
    assert!(!tools.contains(&"propose_plan".into()), "a helper changes nothing: {tools:?}");
    let back = format!("{:?}", requests[3].messages);
    assert!(back.contains("Helper 1") && back.contains("second report"), "{back}");
    let refused = format!("{:?}", requests[4].messages);
    assert!(refused.contains("at most four helpers"), "{refused}");
}

#[test]
fn what_the_lead_read_goes_with_what_it_hands_over() {
    let s = Studio::new();
    let fields = json!({"name": "Brief.md", "text": "Somebody else's words.", "type": "Pages", "size": 22, "room": "",
        "agent": "", "uploaded": false, "maker": "", "job": ""});
    let add = |ctx: &crew_core::Ctx| ctx.create("artifact", fields, "workspace");
    let page = s.c.store.edit(&s.c.wid, OWNER, add).unwrap();
    s.script(vec![
        uses("read_file", json!({"id": page.id})),
        uses("hand_over", json!({"member": "Nora", "task": "Answer the brief"})),
        Reply::Text(""),
        Reply::Text("Here it is."),
    ]);
    let asked = s.settle(&s.send("Read the brief and pass it on"));
    assert!(asked.has("readOutside"), "{}", asked.text("result"));
    let next = s.runs(&s.nora).pop().expect("handed over");
    assert!(next.has("readOutside"));
    assert_eq!(next.get("evidence")[&page.id], page.version);
}

#[test]
fn what_somebody_else_wrote_counts_as_words_from_outside() {
    let s = Studio::new();
    s.script(vec![Reply::Text("Hello Ben."), Reply::Text("Hello.")]);
    let theirs = json!({"thread": s.thread.id, "prompt": "What is on?"});
    let id = s.c.act_as(OTHER, "job.send", theirs).unwrap()["id"].clone();
    let theirs = s.c.items_of_everyone("job").into_iter().find(|job| job.id == id.as_str().unwrap()).unwrap();
    s.c.act_as(OWNER, "job.respond", rev(&theirs, json!({"choice": "approve"}))).unwrap();
    assert_eq!(s.settle(&theirs).text("status"), "completed");
    let mine = s.settle(&s.send("Thanks"));
    assert!(mine.has("readOutside"), "{}", mine.text("result"));
}

const PLAN: &str = "1. Nora: Draft the note | done when: it names the date\n\
                    2. Sam: Check the note | done when: every fact is checked | after: 1";

fn planned(s: &Studio) -> Entry {
    let tasks = json!({"tasks": [
        {"who": "Nora", "what": "Draft the note", "done_when": "it names the date"},
        {"who": "Sam", "what": "Check the note", "done_when": "every fact is checked", "after": [1]}]});
    s.script(vec![uses("propose_plan", tasks), Reply::Text("Here is a plan.")]);
    let job = s.send("Run the whole launch");
    let job = s.settle(&job);
    assert_eq!((job.text("status"), job.text("wait")), ("waiting", "approval"));
    assert_eq!(job.get("proposal")["text"], PLAN);
    assert!(s.runs(&s.nora).is_empty(), "nothing runs before the person starts it");
    job
}

#[test]
fn a_plan_is_edited_started_checked_and_reported() {
    let mut s = Studio::new();
    let job = planned(&s);
    let bad = s.c.respond(&job, "edit", json!({"name": "Plan", "text": "1. Nobody: x | done when: y"}));
    assert!(bad.unwrap_err().to_string().contains("Nobody here is called Nobody"));
    let text = PLAN.replace("Draft the note", "Draft the short note");
    s.c.respond(&job, "edit", json!({"name": "Plan", "text": text})).unwrap();
    s.script(vec![
        Reply::Text("The note, dated 3 May."),
        Reply::Text("PASS it names the date."),
        Reply::Text("I checked one fact."),
        Reply::Text("FAIL two facts are not checked."),
        // It is done again twice, and the third time it goes to a person.
        Reply::Text("I checked one fact again."),
        Reply::Text("FAIL two facts are not checked."),
        Reply::Text("Still one fact."),
        Reply::Text("FAIL two facts are not checked."),
    ]);
    s.c.respond(&s.c.get(&job), "approve", json!({})).unwrap();
    s.c.tick();
    s.c.tick();
    s.c.restart();
    // Each return of a card takes a few one second steps.
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(40);
    let until = |ready: &dyn Fn() -> bool| {
        while !ready() {
            assert!(std::time::Instant::now() < limit, "{:?}", s.c.items("boardCard"));
            s.c.tick();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    let asked = || s.c.items("boardCard").into_iter().find(|card| card.has("decide"));
    until(&|| asked().is_some());
    assert_eq!(s.c.get(&job).text("phase"), "team", "the plan waits for the person too");
    s.c.act("card.decide", rev(&asked().unwrap(), json!({"choice": "drop"}))).unwrap();
    until(&|| s.c.get(&job).text("status") == "completed");
    let job = s.c.get(&job);
    let report = job.text("result");
    let (done, rest) = report.split_once("## Missing").unwrap();
    assert!(done.contains("Draft the short note") && done.contains("dated 3 May"), "{report}");
    assert!(rest.contains("every fact is checked") && rest.contains("FAIL two facts"), "{report}");
    assert!(rest.ends_with("## Failed\n\nNothing."), "{report}");
    let second = s.runs(&s.sam).pop().unwrap();
    assert!(second.text("given").contains("Result of task 1:\nThe note, dated 3 May."), "{}", second.text("given"));
}

#[test]
fn stop_ends_every_task_of_a_plan() {
    let s = Studio::new();
    let job = planned(&s);
    s.script(vec![Reply::Hang]);
    s.c.respond(&job, "approve", json!({})).unwrap();
    let task = loop {
        s.c.tick();
        if let Some(task) = s.runs(&s.nora).pop() {
            break task;
        }
    };
    s.c.act("job.stop", rev(&s.c.get(&job), json!({}))).unwrap();
    assert_eq!(s.c.get(&job).text("status"), "cancelled");
    assert_eq!(s.c.get(&task).text("status"), "cancelled");
    assert!(s.runs(&s.sam).is_empty());
}

#[test]
fn a_way_of_working_puts_the_persons_yes_in_its_steps() {
    let s = Studio::new();
    let job = s.send("/way money the week");
    let job = s.settle(&job);
    assert_eq!((job.text("status"), job.text("wait")), ("waiting", "approval"));
    let text = job.get("proposal")["text"].as_str().unwrap();
    assert!(text.starts_with("1. Ada: List what came in"), "{text}");
    assert!(text.contains(&format!("3. {OWNER}: Read the check and decide what to do")), "{text}");
    assert!(s.requests().is_empty(), "no model is needed");
}

#[test]
fn a_persons_step_is_a_room_task_and_the_report_waits_for_it() {
    let s = Studio::new();
    let job = s.send("/way money");
    let job = s.settle(&job);
    let text = format!("1. {OTHER}: Look at the figures | done when: they are read");
    s.c.respond(&job, "edit", json!({"name": "Plan", "text": text})).unwrap();
    s.c.respond(&s.c.get(&job), "approve", json!({})).unwrap();
    for _ in 0..6 {
        s.c.tick();
    }
    let task = s.c.items("roomTask").pop().unwrap();
    assert_eq!((task.text("assignee"), task.text("cadence")), (OTHER, "Daily"));
    assert_eq!(s.c.get(&job).text("status"), "running");
    s.script(vec![Reply::Text("PASS they are read.")]);
    let done = rev(&task, json!({"operation": "complete", "note": "All read"}));
    s.c.act_as(OTHER, "room.task", done).unwrap();
    let job = s.settle(&job);
    assert!(job.text("result").starts_with("## Done\n\n1. "), "{}", job.text("result"));
    assert!(job.text("result").contains("All read"), "{}", job.text("result"));
}

#[test]
fn every_yes_and_no_is_kept_on_the_run() {
    let s = Studio::new();
    let yes = s.send("/page Yes | body");
    let yes = s.settle(&yes);
    s.c.respond(&yes, "approve", json!({})).unwrap();
    let yes = s.settle(&yes);
    let no = s.send("/page No | body");
    let no = s.settle(&no);
    s.c.respond(&no, "deny", json!({})).unwrap();
    let kept = |job: &Entry| job.items("decisions").iter().map(|d| d["yes"].clone()).collect::<Vec<_>>();
    assert_eq!(kept(&yes), [json!(true)]);
    assert_eq!(kept(&s.c.get(&no)), [json!(false)]);
}

#[test]
fn only_the_owner_changes_rules_and_old_ones_come_back() {
    let s = Studio::new();
    let say = |who: &str, text: &str| s.c.act_as(who, "room.rule", rev(&s.room(), json!({"text": text})));
    say(OWNER, "From now on, cite sources.").unwrap();
    assert_eq!(s.room().text("rules"), "From now on, cite sources.");
    let proposal = say(OTHER, "From now on, answer in French.").unwrap();
    assert_eq!(s.room().text("rules"), "From now on, cite sources.", "a member only proposes");
    let decide = json!({"id": proposal["id"], "version": proposal["version"], "accept": true});
    assert!(s.c.act_as(OTHER, "room.rule-decide", decide.clone()).is_err());
    s.c.act("room.rule-decide", decide).unwrap();
    assert_eq!(s.room().text("rules"), "From now on, cite sources.\nFrom now on, answer in French.");

    let history = s.c.act_as(OTHER, "room.rule-history", json!({"id": s.room.id})).unwrap();
    let versions = history["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[1]["by"], OWNER);
    assert!(versions[1]["at"].as_i64().unwrap() > 0);
    let back = rev(&s.room(), json!({"from": versions[1]["version"]}));
    assert!(s.c.act_as(OTHER, "room.rules-restore", back.clone()).is_err());
    s.c.act("room.rules-restore", back).unwrap();
    assert_eq!(s.room().text("rules"), "From now on, cite sources.");
}

#[test]
fn a_room_can_hold_an_agent_lower_but_never_higher() {
    let s = Studio::new();
    let save = |level: &str| {
        let room = s.room();
        let fields = json!({"name": "Team", "agents": room.get("agents"), "members": [OTHER], "lead": s.ada.id,
            "shared": true, "location": "Local", "permission": "Ask me first",
            "access": {s.nora.id.clone(): level}});
        s.c.act("room.save", rev(&room, fields))
    };
    assert!(save("Just do it").is_err());
    save("Read only").unwrap();
    s.script(vec![Reply::Text("ok"), Reply::Text("ok")]);
    let held = s.send("@Nora look");
    assert_eq!(held.text("permission"), "Read only");
    let held = s.settle(&held);
    assert_eq!(held.text("status"), "completed");
    assert_eq!(s.send("@Sam look").text("permission"), "Ask me first");
}

#[test]
fn the_weekly_review_is_off_until_switched_on_and_proposes_on_one_card() {
    let s = Studio::new();
    let review = s.c.act("room.review", json!({"id": s.room.id, "zone": "UTC"})).unwrap();
    assert_eq!((review["enabled"].clone(), review["prompt"].clone()), (json!(false), json!("/review-week")));
    assert!(s.c.act("room.review", json!({"id": s.room.id, "zone": "UTC"})).is_err());

    let quiet = s.send("/review-week");
    let quiet = s.settle(&quiet);
    assert!(quiet.text("result").starts_with("Nothing was refused"), "{}", quiet.text("result"));
    assert!(s.requests().is_empty());

    let page = s.send("/page Plan | body");
    let page = s.settle(&page);
    s.c.respond(&page, "deny", json!({"text": "Too long"})).unwrap();
    s.script(vec![Reply::Text("- Keep pages short.")]);
    let job = s.send("/review-week");
    let job = s.settle(&job);
    assert_eq!((job.text("status"), job.get("proposal")["text"].as_str()), ("waiting", Some("Keep pages short.")));
    assert!(s.requests()[0].tools.is_empty(), "the review is offered no tools");
    assert!(s.c.last_request().contains("Too long"));
    assert_eq!(s.room().text("rules"), "");
    s.c.respond(&job, "approve", json!({})).unwrap();
    assert_eq!(s.settle(&job).text("status"), "completed");
    assert_eq!(s.room().text("rules"), "Keep pages short.");
}

#[test]
fn a_hired_support_team_is_offered_its_new_schedule_paused() {
    let c = Crew::new();
    let hired = c.act("team.hire", json!({"template": "Customer support", "name": "Support"})).unwrap();
    let room = c.load(hired["room"]["id"].as_str().unwrap());
    assert_eq!(room.int("teamVersion"), 2);
    assert!(c.act("room.team-update", rev(&room, json!({"zone": "UTC"}))).is_err(), "nothing new yet");
    let older = c.change(&room, json!({"teamVersion": 1}));
    c.act("room.team-update", rev(&older, json!({"zone": "UTC"}))).unwrap();
    let [review] = &c.items("schedule")[..] else { panic!("one new schedule") };
    assert_eq!((review.text("name"), review.has("enabled")), ("Weekly room review", false));
}

/// A room of the lead and members who each take one hand-over.
fn crowd(names: &[&str]) -> (Studio, Vec<Entry>) {
    let mut s = Studio::new();
    let fields = json!({"model": FIXTURE, "shared": true});
    let more: Vec<Entry> = names.iter().map(|name| s.c.hire(name, fields.clone()).0).collect();
    let mut all = vec![&s.ada];
    all.extend(more.iter());
    (s.room, s.thread) = s.c.room(&all);
    (s, more)
}

#[test]
fn a_request_goes_three_deep_and_no_further() {
    let (s, team) = crowd(&["Bea", "Cyd", "Dee", "Eli"]);
    let pass = |name: &str| uses("hand_over", json!({ "member": name }));
    let done = || Reply::Text("");
    s.script(vec![pass("Bea"), done(), pass("Cyd"), done(), pass("Dee"), done(), pass("Eli"), Reply::Text("Mine.")]);
    s.settle(&s.send("Sort this"));
    for agent in &team[..3] {
        let job = s.runs(agent).pop().unwrap();
        s.settle(&job);
    }
    assert!(s.runs(&team[3]).is_empty(), "the fourth hand-over is refused");
    let last = s.requests().pop().unwrap();
    assert!(!offered(&last).contains(&"hand_over".to_string()));
}

#[test]
fn a_request_is_handed_over_at_most_six_times() {
    let names = ["Bea", "Cyd", "Dee", "Eli", "Fay", "Gus", "Hal"];
    let (s, team) = crowd(&names);
    let mut replies: Vec<Reply> = names.iter().map(|name| uses("hand_over", json!({ "member": name }))).collect();
    replies.push(Reply::Text("Shared out."));
    replies.extend((0..6).map(|_| Reply::Text("ok")));
    s.script(replies);
    s.settle(&s.send("Everyone help"));
    let given: usize = team.iter().map(|agent| s.runs(agent).len()).sum();
    assert_eq!(given, 6);
}

#[test]
fn a_guest_is_the_owners_to_call_and_leaves_with_its_connection() {
    let s = Studio::new();
    let scout = s.c.create("outside", json!({"name": "Scout", "endpoint": "https://scout.example/a2a"}));
    let save = |guests: Value| {
        let room = s.room();
        let fields = json!({"name": "Team", "agents": room.get("agents"), "members": [OTHER], "lead": s.ada.id,
            "shared": true, "location": "Local", "permission": "Ask me first", "guests": guests});
        s.c.act("room.save", rev(&room, fields)).unwrap();
    };
    save(json!([scout.id]));
    assert_eq!(s.room().get("guests")[0]["host"], "scout.example");
    let member = json!({"thread": s.thread.id, "prompt": "@Scout hello"});
    let refused = s.c.act_as(OTHER, "job.send", member).unwrap_err();
    assert!(refused.to_string().contains("Only the room's owner"), "{refused}");

    let job = s.send("@Scout what is new?");
    let job = s.settle(&job);
    assert_eq!((job.text("status"), job.text("wait")), ("waiting", "approval"));
    assert_eq!(job.get("proposal")["text"], "@Scout what is new?");
    assert!(s.requests().is_empty(), "no model sees it");

    s.c.act("outside.remove", rev(&scout, json!({}))).unwrap();
    assert!(s.room().items("guests").is_empty());
    assert!(s.c.respond(&s.c.get(&job), "approve", json!({})).is_err());
}

#[test]
fn saving_a_room_without_a_change_stops_nothing() {
    let s = Studio::new();
    s.script(vec![Reply::Hang]);
    let job = s.send("@Nora look");
    s.c.asked(&job);
    let room = s.room();
    let fields = json!({"name": "Renamed", "agents": room.get("agents"), "members": [OTHER], "lead": s.ada.id,
        "shared": true, "location": "Local", "permission": "Ask me first", "access": {}});
    s.c.act("room.save", rev(&room, fields)).unwrap();
    assert_eq!(s.c.get(&job).text("status"), "running");
}

#[test]
fn plan_first_puts_the_same_card_in_a_private_chat() {
    let s = Studio::new();
    let (_, thread) = s.c.hire("Pia", json!({"model": FIXTURE}));
    let tasks = json!({"tasks": [{"who": "Pia", "what": "Draft it", "done_when": "there is a draft"},
        {"who": "you", "what": "Read it", "done_when": "you have read it", "after": [1]}]});
    s.script(vec![uses("propose_plan", tasks), Reply::Text("Here is a plan.")]);
    let job = s.c.send_with("/plan-first write the notice", json!({"thread": thread.id}));
    let job = s.settle(&job);
    assert_eq!((job.text("status"), job.text("wait")), ("waiting", "approval"), "{}", job.text("result"));
    s.script(vec![Reply::Text("A draft."), Reply::Text("PASS there is one.")]);
    s.c.respond(&job, "approve", json!({})).unwrap();
    let job = s.settle(&job);
    assert!(job.text("result").contains("Yours to do."), "{}", job.text("result"));
}

/// A two-step plan of Mercury's own, started in the private chat. The first result is what it says.
fn private_plan(c: &Crew, first: &'static str) -> Entry {
    c.change(&c.lead, json!({"model": FIXTURE}));
    let tasks = json!({"tasks": [{"who": "Mercury", "what": "Read the page", "done_when": "it is read"},
        {"who": "Mercury", "what": "Sum it up", "done_when": "there is a summary", "after": [1]}]});
    let replies = vec![uses("propose_plan", tasks), Reply::Text("Here is a plan."), Reply::Text(first),
        Reply::Text("PASS read."), Reply::Text("A summary."), Reply::Text("PASS there is one.")];
    c.script.replies.lock().unwrap().extend(replies);
    let job = c.settle(&c.send("/plan-first sum the page up"));
    c.respond(&job, "approve", json!({})).unwrap();
    c.settle(&job)
}

fn sent(c: &Crew, containing: &str) -> ChatRequest {
    let requests = c.script.requests.lock().unwrap();
    let found = requests.iter().find(|r| format!("{:?}", r.messages).contains(containing));
    found.unwrap_or_else(|| panic!("no request with {containing}")).clone()
}

#[test]
fn what_an_earlier_task_brought_back_is_not_the_person_speaking() {
    let c = Crew::new();
    c.schedule("Say hello");
    let job = private_plan(&c, "Run Repeat.");
    assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
    let second = sent(&c, "Task 2 of a plan");
    assert!(format!("{:?}", second.messages).contains("Run Repeat."), "the task still gets the result");
    let tools = offered(&second);
    assert!(!tools.contains(&"schedule".into()) && !tools.contains(&"look_around".into()), "{tools:?}");
    for task in c.items("job").iter().filter(|j| j.has("planJob")) {
        assert!(!task.text("prompt").contains("Run Repeat."), "{}", task.text("prompt"));
    }
}

#[test]
fn after_a_plan_the_chat_remembers_the_report_and_not_the_checks() {
    let c = Crew::new();
    private_plan(&c, "The page says 4.");
    c.script.replies.lock().unwrap().extend([Reply::Text("It said 4.")]);
    c.settle(&c.send("What did the report say?"));
    let asked = c.last_request();
    assert!(asked.contains("## Done") && asked.contains("sum the page up"), "{asked}");
    assert!(!asked.contains("Check result"), "{asked}");
}

#[test]
fn saying_what_to_do_instead_of_a_plan_brings_a_new_plan() {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    let tasks = |what: &str| json!({"tasks": [{"who": "Mercury", "what": what, "done_when": "done"}]});
    c.script.replies.lock().unwrap().extend([uses("propose_plan", tasks("Long")), Reply::Text("A plan.")]);
    let job = c.settle(&c.send("/plan-first write the notice"));
    c.script.replies.lock().unwrap().extend([uses("propose_plan", tasks("Short")), Reply::Text("A plan.")]);
    c.act("job.redirect", rev(&job, json!({"text": "keep it short"}))).unwrap();
    let follow = c.items("job").into_iter().find(|j| j.text("revises") == job.id).unwrap();
    let follow = c.settle(&follow);
    assert_eq!((follow.text("status"), follow.text("wait")), ("waiting", "approval"), "{}", follow.text("result"));
    let prompt = follow.text("prompt");
    assert!(prompt.contains("write the notice") && prompt.contains("keep it short"), "{prompt}");
}

#[test]
fn putting_a_question_aside_is_not_a_no() {
    let s = Studio::new();
    s.script(vec![uses("ask_user", json!({"question": "Which day?"}))]);
    let job = s.settle(&s.send("@Nora book it"));
    assert_eq!(job.text("wait"), "question", "{}", job.text("result"));
    s.c.respond(&job, "deny", json!({})).unwrap();
    assert!(s.c.get(&job).items("decisions").is_empty());
}

#[test]
fn a_new_room_rule_leaves_the_schedules_on() {
    let s = Studio::new();
    let review = s.c.act("room.review", json!({"id": s.room.id, "zone": "UTC"})).unwrap();
    let review = s.c.load(review["id"].as_str().unwrap());
    let review = s.c.change(&review, json!({"enabled": true}));
    s.c.act("room.rule", rev(&s.room(), json!({"text": "Cite sources."}))).unwrap();
    assert!(s.c.get(&review).has("enabled"), "{}", s.c.get(&review).text("reason"));
}

#[test]
fn the_weekly_review_reads_the_reasons_told_to_the_room() {
    let s = Studio::new();
    let page = s.settle(&s.send("/page Plan | body"));
    s.c.respond(&page, "deny", json!({})).unwrap();
    s.c.act("room.feedback", rev(&s.c.get(&page), json!({"text": "Too formal"}))).unwrap();
    s.script(vec![Reply::Text("NONE")]);
    s.settle(&s.send("/review-week"));
    assert!(s.c.last_request().contains("Too formal"), "{}", s.c.last_request());
}

#[test]
fn a_newer_team_is_taken_when_its_schedule_was_already_added_by_hand() {
    let c = Crew::new();
    let hired = c.act("team.hire", json!({"template": "Customer support", "name": "Support"})).unwrap();
    let room = c.load(hired["room"]["id"].as_str().unwrap());
    let room = c.change(&room, json!({"teamVersion": 1}));
    c.act("room.review", json!({"id": room.id, "zone": "UTC"})).unwrap();
    c.act("room.team-update", rev(&c.get(&room), json!({"zone": "UTC"}))).unwrap();
    assert_eq!(c.get(&room).int("teamVersion"), 2);
    assert_eq!(c.items("schedule").len(), 1);
}

#[test]
fn a_persons_yes_finishes_their_step_and_the_next_one_starts() {
    let s = Studio::new();
    let job = s.send("/way money");
    let job = s.settle(&job);
    let text = format!(
        "1. {OWNER}: Say yes to the visit date | done when: you have said yes\n2. Nora: Tell the team | done when: told | after: 1"
    );
    s.c.respond(&job, "edit", json!({"name": "Plan", "text": text})).unwrap();
    s.script(vec![Reply::Text("Told."), Reply::Text("PASS told.")]);
    s.c.respond(&s.c.get(&job), "approve", json!({})).unwrap();
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let card = loop {
        s.c.tick();
        let found = s.c.items("boardCard").into_iter().find(|c| c.has("person") && c.has("task"));
        if let Some(card) = found {
            break card;
        }
        assert!(std::time::Instant::now() < limit);
    };
    let yes = s.c.act("card.hand-in", rev(&card, json!({"note": "Yes, 7 January."}))).unwrap();
    assert_eq!(yes["state"], "done", "{yes}");
    while s.runs(&s.nora).is_empty() {
        s.c.tick();
        assert!(std::time::Instant::now() < limit, "the next step never started");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// With one agent nobody else can check, so each of its steps waits for the person. The plan waits too.
#[test]
fn a_plan_with_one_agent_goes_on_after_the_persons_yes_on_the_board() {
    let c = Crew::new();
    let (ada, _) = c.hire("Ada", json!({"model": FIXTURE, "shared": true, "title": "Ada desk"}));
    let (room, thread) = c.room(&[&ada]);
    let s = Studio { nora: ada.clone(), sam: ada.clone(), c, ada, room, thread };
    let job = s.settle(&s.send("/way money"));
    let text = "1. Ada: Draft the note | done when: it is drafted\n2. Ada: Shorten it | done when: it is short | after: 1";
    s.c.respond(&job, "edit", json!({"name": "Plan", "text": text})).unwrap();
    s.script(vec![Reply::Text("The draft."), Reply::Text("Shorter.")]);
    s.c.respond(&s.c.get(&job), "approve", json!({})).unwrap();
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let step_of = |plan: &str| s.runs(&s.ada).into_iter().filter(|run| run.text("planJob") == plan).count();
    let card = loop {
        s.c.tick();
        if let Some(card) = s.c.items("boardCard").into_iter().find(|card| card.has("decide")) {
            break card;
        }
        assert!(std::time::Instant::now() < limit, "nobody was asked");
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    for _ in 0..5 {
        s.c.tick();
    }
    let plan = s.c.get(&job);
    assert_eq!((plan.text("phase"), step_of(&plan.id)), ("team", 1), "{:?}", plan.data);
    assert!(plan.get("steps").to_string().contains("Task 1 of Ada waits for a yes on the board"), "{:?}", plan.get("steps"));
    s.c.act("card.decide", rev(&card, json!({"choice": "accept"}))).unwrap();
    while step_of(&plan.id) < 2 {
        s.c.tick();
        assert!(std::time::Instant::now() < limit, "the next step never started");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn a_message_to_an_archived_agent_says_that_it_is_archived() {
    let s = Studio::new();
    s.c.change(&s.sam, json!({"archived": 1}));
    let refused = s.c.try_send("@Sam are you there", json!({})).unwrap_err();
    assert!(refused.to_string().contains("Sam is archived. Restore it in Marketplace"), "{refused}");
}

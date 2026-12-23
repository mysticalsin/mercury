//! A room where the lead passes work on, plans larger jobs and keeps the room's rules. The model is
//! scripted and everything is in a temporary folder.

mod jobs_base;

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
    let back = format!("{:?}", requests[3].messages);
    assert!(back.contains("Helper 1") && back.contains("second report"), "{back}");
    let refused = format!("{:?}", requests[4].messages);
    assert!(refused.contains("at most four helpers"), "{refused}");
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
    ]);
    s.c.respond(&s.c.get(&job), "approve", json!({})).unwrap();
    s.c.tick();
    s.c.tick();
    s.c.restart();
    let job = s.settle(&job);
    assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
    let report = job.text("result");
    let (done, rest) = report.split_once("## Missing").unwrap();
    assert!(done.contains("Draft the short note") && done.contains("dated 3 May"), "{report}");
    assert!(rest.contains("every fact is checked") && rest.contains("FAIL two facts"), "{report}");
    assert!(rest.ends_with("## Failed\n\nNothing."), "{report}");
    let second = s.runs(&s.sam).pop().unwrap();
    assert!(second.text("prompt").contains("Result of task 1:\nThe note, dated 3 May."), "{}", second.text("prompt"));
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

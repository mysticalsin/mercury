//! An agent in other apps: the plan first, a yes for every step, a tick only for what the window
//! showed, and what is never done. The Mac is a fake, so nothing real is read or pressed.

use crate::jobs_base;

use std::sync::{Arc, Mutex};

use agent_engine::{Block, Role, Stop, Turn, Usage};
use crew_core::browser_tools::Answer;
use crew_core::mac_tools::{Control, Done, Hands, Mac, Move, Seen, Who};
use crew_core::{Config, Entry};
use jobs_base::{Crew, FIXTURE, OWNER, Reply};
use serde_json::{Value, json};

#[derive(Default)]
struct Fake {
    off: Mutex<bool>,
    done: Mutex<Vec<Move>>,
    pointed: Mutex<Vec<(usize, String)>>,
    /// What the next steps come to.
    outcome: Mutex<Vec<Done>>,
}

fn window() -> Arc<Seen> {
    let control = |name: &str, role: &str, editable| Control { name: name.into(), role: role.into(), editable };
    Arc::new(Seen {
        look: "look-1".into(),
        app: "Mail".into(),
        title: "Draft to Ana".into(),
        controls: vec![
            control("Send Message", "button", false),
            control("Subject", "textfield", true),
            control("Delete Draft", "button", false),
            control("Empty Trash", "button", false),
            control("Font", "popupbutton", false),
            control("Paste", "button", false),
        ],
        pointed: Some(3),
        words: vec!["To: ana@example.com".into()],
    })
}

struct Host(Arc<Fake>);

impl Mac for Host {
    fn ready(&self) -> bool {
        !*self.0.off.lock().unwrap()
    }
    fn seen(&self, _: &str) -> Option<Arc<Seen>> {
        Some(window())
    }
    fn look(&self, _: &str) -> Answer<Arc<Seen>> {
        Box::pin(async { Ok(window()) })
    }
    fn act(&self, _: &str, step: Move, who: Who) -> Answer<Done> {
        assert!((who.still)(), "the run stands while it acts");
        self.0.done.lock().unwrap().push(step);
        let mut outcome = self.0.outcome.lock().unwrap();
        let next = if outcome.is_empty() { Done::Confirmed } else { outcome.remove(0) };
        Box::pin(async move { Ok(next) })
    }
    fn show(&self, _: &str, number: usize, caption: &str) -> Result<(), String> {
        self.0.pointed.lock().unwrap().push((number, caption.into()));
        Ok(())
    }
}

fn crew(fake: &Arc<Fake>, fields: Value) -> Crew {
    let config = Config { user: OWNER.into(), ..Config::default() };
    let _ = config.mac.set(Hands(Arc::new(Host(fake.clone()))));
    let c = Crew::with(config);
    let mut all = json!({"model": FIXTURE, "tools": ["Mac"]});
    all.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    c.change(&c.lead, all);
    c
}

fn uses(name: &str, input: Value) -> Reply {
    let id = format!("call-{name}-{input}");
    let block = Block::ToolUse { id, name: name.into(), input };
    Reply::Turn(Turn { blocks: vec![block], stop: Stop::ToolUse, usage: Usage { input: 1, output: 1, cached: 0 } })
}

fn run(c: &Crew, mut replies: Vec<Reply>) -> Entry {
    replies.push(Reply::Text("Done."));
    c.script.replies.lock().unwrap().extend(replies);
    c.settle(&c.send("Answer Ana in Mail"))
}

fn yes(c: &Crew, asked: &Entry) -> Entry {
    c.respond(asked, "approve", json!({})).unwrap();
    c.settle(asked)
}

fn card(job: &Entry) -> String {
    assert_eq!((job.text("status"), job.text("wait")), ("waiting", "approval"), "{}", job.text("result"));
    job.get("proposal")["text"].as_str().unwrap().to_string()
}

fn offered(c: &Crew) -> Vec<String> {
    let requests = c.script.requests.lock().unwrap();
    requests[0].tools.iter().map(|tool| tool.name.clone()).filter(|name| name.starts_with("mac_")).collect()
}

fn last(c: &Crew) -> (String, bool) {
    let requests = c.script.requests.lock().unwrap();
    let blocks = requests.last().unwrap().messages.iter().filter(|m| m.role == Role::User).flat_map(|m| &m.blocks);
    let result = |block: &Block| match block {
        Block::ToolResult { content, is_error, .. } => Some((content.clone(), *is_error)),
        _ => None,
    };
    blocks.filter_map(result).next_back().expect("a result")
}

fn plan() -> Reply {
    uses("mac_plan", json!({"steps": [{"text": "Type the subject"}, {"text": "Press Send Message"}]}))
}

fn steps(job: &Entry) -> Vec<String> {
    let mac = job.items("steps").iter().filter(|step| step["tool"] == "Mac");
    mac.map(|step| step["text"].as_str().unwrap().to_string()).collect()
}

#[test]
fn only_a_trusted_private_agent_on_a_mac_that_is_on_is_offered_the_mac() {
    let fake = Arc::new(Fake::default());
    let on = crew(&fake, json!({}));
    run(&on, vec![]);
    assert_eq!(offered(&on).len(), 9);
    let looking = crew(&fake, json!({"permission": "Read only"}));
    run(&looking, vec![]);
    assert_eq!(offered(&looking), ["mac_look", "mac_show"]);
    let untrusted = crew(&fake, json!({"tools": ["Brain"]}));
    run(&untrusted, vec![]);
    assert!(offered(&untrusted).is_empty());
    *fake.off.lock().unwrap() = true;
    let off = crew(&fake, json!({}));
    run(&off, vec![]);
    assert!(offered(&off).is_empty());
}

#[test]
fn the_plan_comes_first_every_step_asks_and_only_a_confirmed_one_is_ticked() {
    let fake = Arc::new(Fake::default());
    *fake.outcome.lock().unwrap() = vec![Done::Confirmed, Done::Unconfirmed];
    let c = crew(&fake, json!({"permission": "Just do it"}));
    let typed = uses("mac_type", json!({"step": 1, "number": 2, "text": "Friday"}));
    let pressed = uses("mac_press", json!({"step": 2, "number": 1}));
    let asked = run(&c, vec![plan(), typed, pressed]);
    let shown = card(&asked);
    assert!(shown.contains("1. Type the subject  [changes]\n2. Press Send Message  [sends]"), "{shown}");
    assert_eq!(asked.get("proposal")["verb"], "Start");

    let asked = yes(&c, &asked);
    let shown = card(&asked);
    assert!(shown.starts_with("Step 1 of 2: Type the subject\nType into: Subject\nFriday\nIn: Mail · Draft to Ana"), "{shown}");
    assert!(shown.contains("This moves your pointer to it."), "{shown}");
    assert_eq!(asked.get("proposal")["verb"], "One time");
    assert!(fake.done.lock().unwrap().is_empty(), "nothing before the yes");

    let asked = yes(&c, &asked);
    let shown = card(&asked);
    assert!(shown.contains("Press: Send Message (button)") && shown.contains("✓ 1. Type the subject"), "{shown}");
    assert!(!shown.contains("Not in the plan"), "{shown}");
    assert!(fake.pointed.lock().unwrap().iter().any(|(n, words)| *n == 1 && words == "Asking: Press Send Message"));

    let job = yes(&c, &asked);
    assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
    assert_eq!(
        *fake.done.lock().unwrap(),
        [Move::Type { number: 2, text: "Friday".into() }, Move::Press { number: 1, pointer: false }]
    );
    assert_eq!(steps(&job)[1..], ["✓ Step 1: Type in Subject", "Step 2: Press Send Message. Could not be confirmed."]);
    assert!(last(&c).0.contains("could not be confirmed"), "{:?}", last(&c));
}

#[test]
fn a_no_leaves_the_mac_alone() {
    let fake = Arc::new(Fake::default());
    let c = crew(&fake, json!({}));
    let asked = run(&c, vec![plan(), uses("mac_press", json!({"step": 2, "number": 1}))]);
    let asked = yes(&c, &asked);
    card(&asked);
    c.respond(&asked, "deny", json!({})).unwrap();
    c.settle(&asked);
    assert!(fake.done.lock().unwrap().is_empty());
}

#[test]
fn no_step_runs_without_a_plan() {
    let fake = Arc::new(Fake::default());
    let c = crew(&fake, json!({"permission": "Just do it"}));
    let job = run(&c, vec![uses("mac_press", json!({"step": 1, "number": 1}))]);
    assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
    assert!(last(&c).1 && last(&c).0.contains("mac_plan"), "{:?}", last(&c));
    assert!(fake.done.lock().unwrap().is_empty());
}

#[test]
fn a_risky_control_that_was_not_planned_is_named_on_its_card() {
    let fake = Arc::new(Fake::default());
    let c = crew(&fake, json!({}));
    let asked = run(&c, vec![plan(), uses("mac_press", json!({"step": 2, "number": 3}))]);
    let shown = card(&yes(&c, &asked));
    assert!(shown.contains("Not in the plan: “Delete Draft” deletes."), "{shown}");
}

#[test]
fn the_trash_is_never_emptied_apps_never_quit_and_secrets_never_typed_even_with_a_yes() {
    for call in [
        uses("mac_press", json!({"step": 1, "number": 4})),
        uses("mac_menu", json!({"step": 1, "path": ["Mail", "Quit Mail"]})),
        uses("mac_menu", json!({"step": 1, "path": ["Finder", "Empty Trash…"]})),
        uses("mac_menu", json!({"step": 1, "path": ["Apple", "Shut Down…"]})),
        uses("mac_menu", json!({"step": 1, "path": ["apple", "Restart…"]})),
        uses("mac_menu", json!({"step": 1, "path": ["APPLE", "Log Out Sam…"]})),
        uses("mac_menu", json!({"step": 1, "path": ["File", "Close"]})),
        uses("mac_menu", json!({"step": 1, "path": ["File", "Close Tab"]})),
        uses("mac_menu", json!({"step": 1, "path": ["Fichier", "Fermer l’onglet"]})),
        uses("mac_type", json!({"step": 1, "number": 2, "text": "4242 4242 4242 4242"})),
    ] {
        let fake = Arc::new(Fake::default());
        let c = crew(&fake, json!({"permission": "Just do it"}));
        let asked = run(&c, vec![plan(), call]);
        let job = yes(&c, &asked);
        assert_eq!(job.text("status"), "completed", "no card was made: {}", job.get("proposal"));
        assert!(last(&c).1 && last(&c).0.contains("Mercury never"), "{:?}", last(&c));
        assert!(fake.done.lock().unwrap().is_empty());
    }
}

#[test]
fn a_control_without_a_press_of_its_own_waits_for_a_yes_to_moving_the_pointer() {
    let fake = Arc::new(Fake::default());
    *fake.outcome.lock().unwrap() = vec![Done::NoPress];
    let c = crew(&fake, json!({}));
    let first = uses("mac_press", json!({"step": 2, "number": 1}));
    let again = uses("mac_press", json!({"step": 2, "number": 1, "pointer": true}));
    let asked = run(&c, vec![plan(), first, again]);
    let asked = yes(&c, &asked);
    assert!(!card(&asked).contains("moves your pointer"));
    let asked = yes(&c, &asked);
    assert!(card(&asked).contains("This moves your pointer to it."), "{}", card(&asked));
    assert!(steps(&asked).len() == 1, "nothing was ticked for the press that did not happen");
}

#[test]
fn showing_where_presses_nothing_and_asks_nothing() {
    let fake = Arc::new(Fake::default());
    let c = crew(&fake, json!({}));
    let replies = vec![uses("mac_look", json!({})), uses("mac_show", json!({"number": 1, "words": "Send is here"}))];
    let job = run(&c, replies);
    assert_eq!(job.text("status"), "completed", "{}", job.text("result"));
    assert_eq!(*fake.pointed.lock().unwrap(), [(1, "Send is here".to_string())]);
    assert!(fake.done.lock().unwrap().is_empty());
    assert_eq!(job.get("readPrivate"), &json!(true));
}

/// The result of one refused call: no card, nothing done.
fn refused(call: Reply) -> String {
    let fake = Arc::new(Fake::default());
    let c = crew(&fake, json!({"permission": "Just do it"}));
    let job = yes(&c, &run(&c, vec![plan(), call]));
    assert_eq!(job.text("status"), "completed", "no card was made: {}", job.get("proposal"));
    assert!(fake.done.lock().unwrap().is_empty());
    let (text, failed) = last(&c);
    assert!(failed, "{text}");
    text
}

#[test]
fn choosing_is_only_for_a_pop_up_list() {
    let why = refused(uses("mac_choose", json!({"step": 2, "number": 1, "option": "x"})));
    assert!(why.contains("not a pop-up list"), "{why}");
    let fake = Arc::new(Fake::default());
    let c = crew(&fake, json!({}));
    let asked = run(&c, vec![plan(), uses("mac_choose", json!({"step": 2, "number": 5, "option": "Delete All"}))]);
    let shown = card(&yes(&c, &asked));
    assert!(shown.contains("In the list: Font") && shown.contains("Not in the plan: “Delete All” deletes."), "{shown}");
}

#[test]
fn nothing_is_pasted_from_a_chat_because_no_card_can_show_the_clipboard() {
    for call in [
        uses("mac_menu", json!({"step": 1, "path": ["Edit", "Paste"]})),
        uses("mac_menu", json!({"step": 1, "path": ["Édition", "Coller et adapter le style"]})),
        uses("mac_press", json!({"step": 2, "number": 6})),
    ] {
        let why = refused(call);
        assert!(why.contains("does not paste"), "{why}");
    }
}

#[test]
fn typed_text_has_no_tab_and_a_new_line_is_said_on_the_card() {
    for text in ["a\tb", "ok\r", "ok\u{1b}"] {
        let why = refused(uses("mac_type", json!({"step": 1, "number": 2, "text": text})));
        assert!(why.contains("plain text"), "{why}");
    }
    for text in ["ok\n", "one\u{2028}two"] {
        let fake = Arc::new(Fake::default());
        let c = crew(&fake, json!({}));
        let asked = run(&c, vec![plan(), uses("mac_type", json!({"step": 1, "number": 2, "text": text}))]);
        let shown = card(&yes(&c, &asked));
        assert!(shown.contains("Includes Return, which may send"), "{shown}");
    }
}

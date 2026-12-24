//! Who decides what: rules about refunds, discounts and the like, with a connected app on this
//! computer. The model is scripted and everything is in a temporary folder.

use crate::jobs_base;
#[path = "../../app-directory/tests/common/mod.rs"]
mod vendor;

use std::time::{Duration, Instant};

use agent_engine::{Block, Stop, Turn, Usage};
use app_directory::Settings;
use app_directory::http::Limits;
use crew_core::apps::Hub;
use crew_core::{Config, Entry};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use vendor::{Era, Vendor, browse};

struct Shop {
    _runtime: Runtime,
    vendor: Vendor,
    c: Crew,
    _root: tempfile::TempDir,
}

/// Signed in to an app that can refund, give discounts and post. The lead may use it, and a second
/// member of the workspace is there to decide.
fn shop() -> Shop {
    let runtime = Runtime::new().unwrap();
    let vendor = runtime.block_on(Vendor::start(Era::Modern));
    vendor.mock().extra =
        vec!["create_refund", "apply_discount", "post_message", "publish_promo", "create_contract", "update_label"];
    let root = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(root.path(), || false);
    settings.catalog = vendor.catalog();
    settings.limits = Limits::new(3, 200_000);
    let hub = Hub::open(settings).unwrap();
    let config = Config { user: OWNER.into(), ..Config::default() };
    config.apps.set(hub.clone()).unwrap();
    let c = Crew::with(config);
    c.change(&c.lead, json!({"model": FIXTURE}));
    let id = runtime.block_on(async {
        let started = hub.connect(OWNER, "Acme Desk", "mcp", &Default::default()).await.unwrap();
        browse(started["signIn"]["url"].as_str().unwrap()).await;
        let done = hub.finish(OWNER, started["signIn"]["id"].as_str().unwrap()).await.unwrap();
        done["connection"]["id"].as_str().unwrap().to_string()
    });
    hub.set_agent(OWNER, &id, &c.lead, true).unwrap();
    let page = runtime.block_on(hub.detail(OWNER, &id)).unwrap();
    for tool in page["tools"].as_array().unwrap() {
        if tool["state"] == "new" {
            hub.set_tool(OWNER, &id, tool["name"].as_str().unwrap(), true, tool["pin"].as_str()).unwrap();
        }
    }
    c.join();
    c.sql("UPDATE accounts SET name='Ana' WHERE address=?", [OTHER]);
    c.sql("UPDATE accounts SET name='Olle' WHERE address=?", [OWNER]);
    Shop { _runtime: runtime, vendor, c, _root: root }
}

impl Shop {
    fn ask(&self, tool: &str, input: Value) -> Entry {
        let call = Block::ToolUse { id: crew_core::uid(), name: format!("acme_desk__{tool}"), input };
        let turn = Turn { blocks: vec![call], stop: Stop::ToolUse, usage: Usage::default() };
        let mut replies = self.c.script.replies.lock().unwrap();
        replies.clear();
        replies.extend([Reply::Turn(turn), Reply::Text("Done.")]);
        drop(replies);
        self.c.settle(&self.c.send("Please do it"))
    }

    fn refund(&self, amount: i64) -> Entry {
        self.ask("create_refund", json!({"amount": amount, "currency": "eur"}))
    }

    fn rule(&self, rule: Value) {
        self.c.act("decide.rule", rule).unwrap();
    }

    fn calls(&self) -> usize {
        self.vendor.mock().calls.len()
    }

    /// The cards `actor` is asked to decide for somebody else.
    fn cards(&self, actor: &str) -> Vec<Value> {
        let entries = self.c.snapshot(&self.c.wid, actor)["entries"].take();
        entries.as_array().unwrap().iter().filter(|e| e["kind"] == "decision").cloned().collect()
    }

    fn answer(&self, actor: &str, card: &Value, choice: &str) -> crew_core::Result<Value> {
        let data = json!({"id": card["job"], "version": card["jobVersion"], "choice": choice});
        self.c.act_as(actor, "decision.answer", data)
    }

    /// Runs the worker past the few seconds in which an approved call can still be taken back.
    fn run(&self, job: &Entry) -> Entry {
        let limit = Instant::now() + Duration::from_secs(20);
        loop {
            let now = self.c.settle(job);
            if !now.has("sendAt") {
                return now;
            }
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn refunds_are_anas() -> Value {
    json!({"of": "refund", "limit": 500, "unit": "EUR", "person": OTHER})
}

#[test]
fn the_card_goes_to_the_person_the_rule_names_and_says_why() {
    let s = shop();
    s.rule(refunds_are_anas());
    let asked = s.refund(40);
    assert_eq!((asked.text("status"), asked.text("wait")), ("waiting", "approval"));
    let refused = s.c.respond(&asked, "approve", json!({})).unwrap_err();
    assert_eq!((refused.status, refused.message.as_str()), (403, "Ana decides this. You can still say No."));
    let [card] = &s.cards(OTHER)[..] else { panic!("one card for Ana") };
    assert_eq!(card["why"], "A rule says Ana decides refunds up to 500 EUR.");
    assert_eq!((card["from"].as_str(), card["asked"].as_str()), (Some("Olle"), Some("Please do it")));
    assert_eq!(card["view"], json!([["amount", "40"], ["currency", "eur"]]));
    // It is in Ana's list and not in the owner's, and the owner sees who has it.
    assert_eq!(s.c.inbox(OTHER)["ids"], json!([card["id"]]));
    assert_eq!(s.c.inbox(OWNER)["ids"], json!([]));
    let mine = s.c.snapshot(&s.c.wid, OWNER)["entries"].take();
    let mine = mine.as_array().unwrap().iter().find(|e| e["id"] == asked.id.as_str()).unwrap().clone();
    assert_eq!(mine["decider"]["name"], "Ana");
    assert_eq!(s.calls(), 0);

    s.answer(OTHER, card, "approve").unwrap();
    let done = s.run(&asked);
    assert_eq!((done.text("status"), s.calls()), ("completed", 1), "{}", done.text("result"));
    assert!(s.cards(OTHER).is_empty());
    // The run does not say that its owner approved what a colleague did.
    let steps = done.get("steps").to_string();
    assert!(steps.contains("Ana decides this") && !steps.contains("Approved by the requester"), "{steps}");
}

#[test]
fn an_amount_over_every_limit_always_reaches_a_person() {
    let s = shop();
    s.rule(refunds_are_anas());
    let asked = s.refund(900);
    // Over Ana's limit: the workspace owner, who here also sent it.
    assert!(s.cards(OTHER).is_empty());
    let mine = s.c.snapshot(&s.c.wid, OWNER)["entries"].take();
    let mine = mine.as_array().unwrap().iter().find(|e| e["id"] == asked.id.as_str()).unwrap().clone();
    assert_eq!(mine["decider"]["why"], "900 EUR is over every limit set for refunds, so Olle decides.");
    s.c.respond(&asked, "approve", json!({})).unwrap();
    assert_eq!(s.run(&asked).text("status"), "completed");
}

#[test]
fn with_no_rule_the_owner_decides_as_before() {
    let s = shop();
    let asked = s.refund(40);
    assert!(s.cards(OTHER).is_empty());
    s.c.respond(&asked, "approve", json!({})).unwrap();
    assert_eq!(s.run(&asked).text("status"), "completed");
}

#[test]
fn a_rule_never_allows_more_than_the_agents_own_permission() {
    let s = shop();
    let discount = json!({"of": "discount", "limit": 10, "unit": "%", "agent": s.c.lead.id});
    // It asks first, so no rule can let it go ahead.
    let refused = s.c.act("decide.rule", discount.clone()).unwrap_err();
    assert_eq!(refused.status, 422);
    assert!(refused.message.contains("asks first"), "{}", refused.message);
    s.c.change(&s.c.lead, json!({"permission": "Just do it"}));
    let money = json!({"of": "refund", "limit": 10, "unit": "EUR", "agent": s.c.lead.id});
    assert!(s.c.act("decide.rule", money).unwrap_err().message.contains("never an agent"));
    s.rule(discount);

    let within = s.ask("apply_discount", json!({"percent_off": 5}));
    assert_eq!((within.text("status"), s.calls()), ("completed", 1));
    for input in [json!({"percent_off": 15}), json!({"code": "SPRING", "discount": "a lot"})] {
        let over = s.ask("apply_discount", input.clone());
        assert_eq!((over.text("status"), over.text("wait")), ("waiting", "approval"), "{input}");
        s.c.respond(&over, "deny", json!({})).unwrap();
    }
    assert_eq!(s.calls(), 1);
    // Turned back to asking, the rule gives it nothing.
    s.c.change(&s.c.lead, json!({"permission": "Ask me first"}));
    assert_eq!(s.ask("apply_discount", json!({"percent_off": 5})).text("status"), "waiting");
}

#[test]
fn a_person_the_rule_names_is_asked_even_where_the_agent_would_not_ask() {
    let s = shop();
    s.c.change(&s.c.lead, json!({"permission": "Just do it"}));
    s.rule(json!({"of": "publishing", "person": OTHER}));
    let asked = s.ask("post_message", json!({"text": "We are open"}));
    assert_eq!((asked.text("status"), s.calls()), ("waiting", 0));
    let [card] = &s.cards(OTHER)[..] else { panic!("one card") };
    s.answer(OTHER, card, "deny").unwrap();
    let ended = s.c.get(&asked);
    assert_eq!((ended.text("status"), ended.text("result")), ("denied", "Ana said no. Nothing was done."));
    assert_eq!(s.calls(), 0);
}

#[test]
fn the_backup_steps_in_and_a_yes_is_checked_again_before_the_call() {
    let s = shop();
    let mut rule = refunds_are_anas();
    rule["backup"] = OWNER.into();
    s.rule(rule);
    let later = crew_core::now() + 60_000;
    let away = |until: i64| s.c.act_as(OTHER, "decide.away", json!({"until": until})).unwrap();
    away(later);
    let asked = s.refund(40);
    assert!(s.cards(OTHER).is_empty(), "Ana is away");
    s.c.respond(&asked, "approve", json!({})).unwrap();
    assert_eq!(s.run(&asked).text("status"), "completed");

    // Ana says yes, and before the call leaves she is away: her yes no longer counts.
    away(0);
    let asked = s.refund(41);
    let [card] = &s.cards(OTHER)[..] else { panic!("one card") };
    s.answer(OTHER, card, "approve").unwrap();
    away(later);
    let again = s.run(&asked);
    assert_eq!((again.text("status"), again.text("wait"), s.calls()), ("waiting", "approval", 1));
}

#[test]
fn only_an_admin_sets_rules_and_a_colleague_answers_only_what_is_theirs() {
    let s = shop();
    assert_eq!(s.c.act_as(OTHER, "decide.rule", refunds_are_anas()).unwrap_err().status, 403);
    let asked = s.refund(40);
    let data = json!({"id": asked.id, "version": asked.version, "choice": "approve"});
    assert_eq!(s.c.act_as(OTHER, "decision.answer", data).unwrap_err().status, 404);
}

#[test]
fn a_rule_is_proposed_from_what_was_decided_and_never_set_by_itself() {
    let s = shop();
    let hints = || {
        let entries = s.c.snapshot(&s.c.wid, OWNER)["entries"].take();
        entries.as_array().unwrap().iter().filter(|e| e["kind"] == "decisionHint").cloned().collect::<Vec<_>>()
    };
    for amount in [20, 40, 30] {
        assert!(hints().is_empty(), "three times before it is worth a rule");
        let asked = s.refund(amount);
        s.c.respond(&asked, "approve", json!({})).unwrap();
        s.run(&asked);
    }
    let [hint] = &hints()[..] else { panic!("one proposal") };
    assert_eq!(
        (hint["of"].as_str(), hint["limit"].as_f64(), hint["unit"].as_str()),
        (Some("refund"), Some(40.0), Some("EUR"))
    );
    assert!(s.c.items("decisionRule").is_empty());
}

#[test]
fn a_call_that_is_two_kinds_of_thing_obeys_both_rules() {
    let s = shop();
    s.c.change(&s.c.lead, json!({"permission": "Just do it"}));
    s.rule(json!({"of": "discount", "limit": 10, "unit": "%", "agent": s.c.lead.id}));
    s.rule(json!({"of": "contract", "person": OTHER}));
    s.rule(json!({"of": "publishing", "person": OTHER}));
    for tool in ["create_contract", "publish_promo"] {
        let asked = s.ask(tool, json!({"percent_off": 5}));
        assert_eq!((asked.text("status"), s.calls()), ("waiting", 0), "{tool}");
        let refused = s.c.respond(&asked, "approve", json!({})).unwrap_err();
        assert_eq!(refused.message, "Ana decides this. You can still say No.", "{tool}");
        let [card] = &s.cards(OTHER)[..] else { panic!("one card for Ana: {tool}") };
        s.answer(OTHER, card, "deny").unwrap();
    }
    // Two people named for one call: neither alone may say yes, so the workspace owner does.
    s.rule(json!({"of": "discount", "person": OWNER}));
    let asked = s.ask("create_contract", json!({"percent_off": 50}));
    assert!(s.cards(OTHER).is_empty());
    s.c.respond(&asked, "approve", json!({})).unwrap();
}

#[test]
fn the_card_keeps_back_what_the_run_read_of_its_owners() {
    let s = shop();
    s.rule(refunds_are_anas());
    let asked = s.refund(40);
    s.c.create("artifact", json!({"name": "Reply.md", "text": "QUOTE from the file", "type": "Drafts", "size": 19,
        "room": "", "agent": "", "uploaded": false, "maker": "", "job": asked.id}));
    let [card] = &s.cards(OTHER)[..] else { panic!("one card") };
    assert_eq!(card["pieces"][0]["text"], "QUOTE from the file");
    for (key, value) in [("readPrivate", "true"), ("attachments", r#"["a"]"#), ("evidence", r#"{"a":1}"#),
        ("citations", r#"[{"id":"a"}]"#), ("sitesRead", r#"["mail.example"]"#)]
    {
        let sql = format!("UPDATE entries SET data=json_set(data,'$.{key}',json(?)) WHERE id=?");
        assert_eq!(s.c.sql(&sql, [value, &asked.id]), 1);
        let [card] = &s.cards(OTHER)[..] else { panic!("one card") };
        assert_eq!((card["asked"].as_str(), &card["pieces"]), (Some(""), &json!([])), "{key}");
        let sql = format!("UPDATE entries SET data=json_remove(data,'$.{key}') WHERE id=?");
        s.c.sql(&sql, [&asked.id]);
    }
}

#[test]
fn a_task_a_model_wrote_never_offers_to_stop_asking() {
    let s = shop();
    let asked = s.ask("update_label", json!({"label": "Blue"}));
    assert_eq!(asked.get("proposal")["chat"], true, "a person's own request may be remembered");
    s.c.respond(&asked, "deny", json!({})).unwrap();
    for key in ["beside", "handedBy"] {
        let call = Block::ToolUse { id: crew_core::uid(), name: "acme_desk__update_label".into(), input: json!({"label": "Red"}) };
        let turn = Turn { blocks: vec![call], stop: Stop::ToolUse, usage: Usage::default() };
        let mut replies = s.c.script.replies.lock().unwrap();
        replies.clear();
        replies.extend([Reply::Turn(turn), Reply::Text("Done.")]);
        drop(replies);
        let job = s.c.send("Please do it");
        s.c.sql(&format!("UPDATE entries SET data=json_set(data,'$.{key}','Mercury') WHERE id=?"), [&job.id]);
        let asked = s.c.settle(&job);
        assert_eq!((asked.text("status"), &asked.get("proposal")["chat"]), ("waiting", &json!(false)), "{key}");
        s.c.respond(&asked, "deny", json!({})).unwrap();
    }
}

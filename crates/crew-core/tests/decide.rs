//! Who decides what: rules about refunds, discounts and the like, with a connected app on this
//! computer. The model is scripted and everything is in a temporary folder.

use crate::jobs_base;
use crate::vendor;

use std::time::{Duration, Instant};

use agent_engine::{Block, EngineError, Stop, Turn, Usage};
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
    // Nothing of the private chat behind it.
    assert_eq!((card["from"].as_str(), card["asked"].as_str()), (Some("Olle"), Some("")));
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
fn a_card_from_a_private_chat_shows_nothing_of_the_chat() {
    let s = shop();
    s.rule(refunds_are_anas());
    let call = Block::ToolUse {
        id: crew_core::uid(),
        name: "acme_desk__create_refund".into(),
        input: json!({"amount": 40, "currency": "eur"}),
    };
    let words = Block::Text { text: "QSAID in the chat.".into() };
    let turn = Turn { blocks: vec![words, call], stop: Stop::ToolUse, usage: Usage::default() };
    s.c.script.replies.lock().unwrap().clear();
    s.c.script.replies.lock().unwrap().push_back(Reply::Turn(turn));
    let asked = s.c.settle(&s.c.send("QPROMPT: my private resignation letter"));
    s.c.create("artifact", json!({"name": "QPIECE.docx", "text": "QBODY", "type": "Drafts", "size": 5,
        "room": "", "agent": "", "uploaded": false, "maker": "", "job": asked.id}));
    let [card] = &s.cards(OTHER)[..] else { panic!("one card") };
    assert_eq!((card["asked"].as_str(), &card["pieces"]), (Some(""), &json!([])), "{card}");
    for private in ["QPROMPT", "QSAID", "QPIECE", "QBODY"] {
        assert!(!card.to_string().contains(private), "{private}: {card}");
    }
    // What would be done stays.
    assert_eq!(card["view"], json!([["amount", "40"], ["currency", "eur"]]));
}

#[test]
fn a_card_from_a_shared_room_keeps_back_what_the_run_read_of_its_owners() {
    let s = shop();
    s.rule(refunds_are_anas());
    let asked = s.refund(40);
    // As a run in a room that Ana is in is stored.
    let (room, _) = s.c.room(&[&s.c.lead]);
    let moved = "UPDATE entries SET scope='room', data=json_set(data,'$.room',?1) WHERE id=?2";
    s.c.sql(moved, [&room.id, &asked.id]);
    let piece = s.c.create("artifact", json!({"name": "Reply.md", "text": "QUOTE from the file", "type": "Drafts",
        "size": 19, "room": room.id, "agent": "", "uploaded": false, "maker": "", "job": asked.id}));
    s.c.sql("UPDATE entries SET scope='room' WHERE id=?", [&piece.id]);
    let [card] = &s.cards(OTHER)[..] else { panic!("one card") };
    assert_eq!(card["asked"], "Please do it", "{card}");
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

// ---- L8: one decision, well put ----

impl Shop {
    /// The weighing part of the card of `job`, as `actor` sees it.
    fn weigh(&self, actor: &str, job: &Entry) -> Value {
        let entries = self.c.snapshot(&self.c.wid, actor)["entries"].take();
        let found = entries.as_array().unwrap().iter().find(|e| {
            e["id"] == job.id.as_str() && e["owner"] == actor || e["kind"] == "decision" && e["job"] == job.id.as_str()
        });
        found.map_or(Value::Null, |card| card["weigh"].clone())
    }

    /// Runs every view that was asked for, each with its scripted answer.
    fn answer_views(&self, replies: &[&'static str]) -> Vec<Entry> {
        let runs: Vec<Entry> = self.c.items_of_everyone("job").into_iter().filter(|j| j.has("opinionOn")).collect();
        let mut script = self.c.script.replies.lock().unwrap();
        script.clear();
        script.extend(replies.iter().map(|reply| Reply::Text(reply)));
        drop(script);
        runs.iter().map(|run| self.c.settle(run)).collect()
    }
}

#[test]
fn others_say_what_speaks_for_and_against_under_their_own_names_and_decide_nothing() {
    let s = shop();
    s.rule(refunds_are_anas());
    let asked = s.refund(900);
    let before = s.weigh(OWNER, &asked);
    assert_eq!(before["ask"], json!([]), "nobody else to ask, so no button: {before}");
    s.c.hire("Writer", json!({"model": FIXTURE}));
    s.c.store.config.models.write().unwrap().push("Ollama · second".into());
    s.c.hire("Analyst", json!({"model": "Ollama · second"}));
    s.c.hire("Idle", json!({"model": "Local tools"}));
    let before = s.weigh(OWNER, &asked);
    assert_eq!(before["ask"], json!(["Analyst", "Writer"]), "one with another model first: {before}");
    assert_eq!(before["may"], Value::Null, "an agent never decides refunds");

    let data = json!({"id": asked.id, "version": asked.version});
    assert_eq!(s.c.act_as(OTHER, "decision.ask", data.clone()).unwrap_err().status, 404);
    s.c.act("decision.ask", data.clone()).unwrap();
    let again = s.c.act("decision.ask", data).unwrap_err();
    assert_eq!(again.message, "They were already asked.");
    assert_eq!(s.weigh(OWNER, &asked)["waiting"].as_array().unwrap().len(), 2);
    assert_eq!(s.weigh(OWNER, &asked)["suggestion"], "");

    s.c.script.requests.lock().unwrap().clear();
    let runs = s.answer_views(&["FOR: the order never arrived.", "Against. It is over the limit."]);
    for request in s.c.script.requests.lock().unwrap().iter() {
        assert!(request.tools.is_empty(), "a view changes nothing: {:?}", request.tools);
    }
    assert!(s.c.last_request().contains("900"), "they read what would be done: {}", s.c.last_request());
    let ended: Vec<&str> = runs.iter().map(|run| run.text("status")).collect();
    assert_eq!(ended, ["completed", "completed"], "{}", runs.iter().map(|r| r.text("result")).collect::<Vec<_>>().join(" / "));
    let weighed = s.weigh(OWNER, &asked);
    let mut stances: Vec<(&str, &str)> = weighed["views"].as_array().unwrap().iter()
        .map(|v| (v["stance"].as_str().unwrap(), v["text"].as_str().unwrap()))
        .collect();
    stances.sort();
    assert_eq!(stances, [("against", "It is over the limit."), ("for", "the order never arrived.")]);
    assert_eq!(weighed["suggestion"], "They do not agree.");
    assert_eq!(weighed["ask"], json!([]));
    // The card still waits for the person, and nothing was sent.
    assert_eq!((s.c.get(&asked).text("status"), s.calls()), ("waiting", 0));
}

#[test]
fn a_colleague_who_decides_asks_their_own_agents() {
    let s = shop();
    s.rule(refunds_are_anas());
    let asked = s.refund(40);
    s.c.hire("Writer", json!({"model": FIXTURE}));
    // Ana has her Mercury, which is not the agent that asks.
    let hers = "UPDATE entries SET data=json_set(data,'$.model',?) WHERE kind='agent' AND owner=?";
    s.c.sql(hers, [FIXTURE, OTHER]);
    let card = s.weigh(OTHER, &asked);
    assert_eq!(card["ask"], json!(["Mercury"]), "not the owner's private agents: {card}");
    s.c.act_as(OTHER, "decision.ask", json!({"id": asked.id, "version": asked.version})).unwrap();
    let runs = s.answer_views(&["FOR, small and clear."]);
    assert_eq!(runs.iter().map(|run| run.owner.as_str()).collect::<Vec<_>>(), [OTHER]);
    assert_eq!(s.weigh(OTHER, &asked)["suggestion"], "Mercury would say yes.");
    assert_eq!(s.weigh(OWNER, &asked)["views"], json!([]), "what Ana was told is hers");
}

#[test]
fn a_locked_note_takes_the_words_off_the_decision_card() {
    let s = shop();
    s.rule(refunds_are_anas());
    s.c.hire("Writer", json!({"model": FIXTURE}));
    let call = Block::ToolUse {
        id: crew_core::uid(),
        name: "acme_desk__create_refund".into(),
        input: json!({"amount": 900, "currency": "eur"}),
    };
    let words = Block::Text { text: "The note says the vault code is 4711.".into() };
    let turn = Turn { blocks: vec![words, call], stop: Stop::ToolUse, usage: Usage::default() };
    s.c.script.replies.lock().unwrap().clear();
    s.c.script.replies.lock().unwrap().push_back(Reply::Turn(turn));
    let asked = s.c.settle(&s.c.send("Please do it"));
    s.c.act("decision.ask", json!({"id": asked.id, "version": asked.version})).unwrap();
    s.answer_views(&["FOR: the code 4711 fits.", "FOR: fine."]);
    assert!(s.weigh(OWNER, &asked).to_string().contains("4711"));

    // As the run is stored once a note it read is locked, before the sweep has ended it.
    s.c.sql("UPDATE entries SET data=json_set(data,'$.locked',json('true')) WHERE id=?", [&asked.id]);
    let card = s.weigh(OWNER, &asked);
    assert!(!card.to_string().contains("4711"), "{card}");
    assert_eq!((&card["words"], &card["views"], &card["ask"]), (&json!(""), &json!([]), &json!([])));
}

#[test]
fn a_view_that_failed_is_asked_for_from_the_card_and_never_by_a_retry() {
    let s = shop();
    s.rule(refunds_are_anas());
    s.c.hire("Writer", json!({"model": FIXTURE}));
    let asked = s.refund(900);
    let data = json!({"id": asked.id, "version": asked.version});
    s.c.act("decision.ask", data.clone()).unwrap();
    s.c.script.replies.lock().unwrap().clear();
    let fail = || EngineError::Provider { provider: "Ollama".into(), message: "down".into(), retryable: false };
    let runs: Vec<Entry> = s.c.items_of_everyone("job").into_iter().filter(|j| j.has("opinionOn")).collect();
    for run in &runs {
        s.c.script.replies.lock().unwrap().push_back(Reply::Fail(fail()));
        assert_eq!(s.c.settle(run).text("status"), "failed");
    }
    let refused = s.c.act("job.retry", json!({"id": runs[0].id})).unwrap_err();
    assert_eq!(refused.message, "This was a view on a decision. Ask again from its card.");
    assert!(!s.weigh(OWNER, &asked)["ask"].as_array().unwrap().is_empty());
    s.c.act("decision.ask", data).unwrap();
    let card = s.weigh(OWNER, &asked);
    assert_eq!(card["views"], json!([]), "the failed ones are gone: {card}");
    assert_eq!(card["waiting"].as_array().unwrap().len(), runs.len());
}

#[test]
fn a_rule_for_next_time_is_offered_only_where_it_lets_the_agent_go_ahead() {
    let s = shop();
    s.c.change(&s.c.lead, json!({"permission": "Just do it"}));
    s.rule(json!({"of": "discount", "limit": 5, "unit": "%", "agent": s.c.lead.id}));
    let asked = s.ask("apply_discount", json!({"percent_off": 15}));
    assert_eq!(asked.text("status"), "waiting");
    let may = s.weigh(OWNER, &asked)["may"].clone();
    assert_eq!((may["of"].as_str(), may["limit"].as_f64(), may["unit"].as_str()), (Some("discount"), Some(15.0), Some("%")));
    // Writing the rule is the same action as in Settings, and then it really goes ahead.
    s.rule(json!({"of": may["of"], "limit": may["limit"], "unit": may["unit"], "agent": may["agent"]}));
    s.c.respond(&asked, "deny", json!({})).unwrap();
    let next = s.ask("apply_discount", json!({"percent_off": 12}));
    assert_eq!((next.text("status"), s.calls()), ("completed", 1), "{}", next.text("result"));

    // An agent that asks first gets no such offer, because no rule could let it.
    s.c.change(&s.c.lead, json!({"permission": "Ask me first"}));
    let asked = s.ask("apply_discount", json!({"percent_off": 8}));
    assert_eq!(s.weigh(OWNER, &asked)["may"], Value::Null);
}

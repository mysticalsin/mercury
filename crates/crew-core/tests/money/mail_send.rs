//! Sending a mail card, against a mail service on this computer that stands in for Google and
//! Microsoft. Nothing real is contacted.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent_engine::{Block, Stop, Turn, Usage};
use app_directory::{Catalog, Settings};
use app_directory::http::Limits;
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use crew_core::apps::Hub;
use crew_core::{Config, Entry};
use serde_json::{Value, json};
use tokio::runtime::Runtime;

use crate::jobs_base::{Crew, FIXTURE, OWNER, Reply};
use crate::{act, at, refused};

#[derive(Clone, Copy, Default, PartialEq)]
enum Way {
    #[default]
    Works,
    /// Turns the mail down.
    Refuses,
    /// Takes the mail, and the answer is lost.
    AnswerLost,
    /// Loses the mail and the answer.
    AllLost,
    /// Never answers.
    Silent,
}

#[derive(Default)]
struct Service {
    way: Way,
    /// Method, path with query, body.
    calls: Vec<(String, String, Value)>,
    /// Whether something is in Sent.
    sent: bool,
}

type Shared = Arc<Mutex<Service>>;

async fn serve(State(service): State<Shared>, method: Method, uri: Uri, body: Bytes) -> Response {
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let path = uri.path().to_string();
    let way = {
        let mut service = service.lock().unwrap();
        service.calls.push((method.to_string(), uri.to_string(), body));
        service.way
    };
    let ok = |value: Value| (StatusCode::OK, value.to_string()).into_response();
    let get = method == Method::GET;
    if path == "/me" {
        return ok(json!({"name": "lea@example.invalid"}));
    }
    let delivering = !get && (path.ends_with("/send") || path.ends_with("/sendMail"));
    if delivering {
        match way {
            Way::Silent => std::future::pending().await,
            Way::Refuses => {
                return (StatusCode::FORBIDDEN, json!({"error": {"message": "Daily limit reached"}}).to_string())
                    .into_response();
            }
            Way::AllLost => return StatusCode::BAD_GATEWAY.into_response(),
            Way::Works | Way::AnswerLost => service.lock().unwrap().sent = true,
        }
        return match way {
            Way::AnswerLost => StatusCode::BAD_GATEWAY.into_response(),
            _ if path.starts_with("/gmail") => ok(json!({"id": "18abc", "threadId": "t1"})),
            _ => StatusCode::ACCEPTED.into_response(),
        };
    }
    let sent = service.lock().unwrap().sent;
    match (get, path.as_str()) {
        (true, "/gmail/v1/users/me/messages") => {
            ok(if sent { json!({"messages": [{"id": "18abc"}]}) } else { json!({"resultSizeEstimate": 0}) })
        }
        (true, "/gmail/v1/users/me/messages/1f00") => ok(json!({"threadId": "t9",
            "payload": {"headers": [{"name": "Message-Id", "value": "<first@example.invalid>"}]}})),
        (true, "/me/mailFolders/sentitems/messages") => ok(if sent {
            json!({"value": [{"id": "S1", "webLink": "https://outlook.example/sent"}]})
        } else {
            json!({"value": []})
        }),
        (false, "/gmail/v1/users/me/drafts") => ok(json!({"id": "r1", "message": {"id": "18dr"}})),
        (false, _) if path.starts_with("/me/messages") => {
            ok(json!({"id": "AAMk=", "webLink": "https://outlook.example/draft"}))
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

struct Post {
    c: Crew,
    service: Shared,
    gmail: String,
    outlook: String,
    /// Keep the server and the connections alive.
    _runtime: Runtime,
    _root: tempfile::TempDir,
}

fn post() -> Post {
    let runtime = Runtime::new().unwrap();
    let service = Shared::default();
    let base = runtime.block_on(async {
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", tcp.local_addr().unwrap());
        let router = Router::new().fallback(serve).with_state(service.clone());
        tokio::spawn(async move { axum::serve(tcp, router).await.unwrap() });
        base
    });
    let app = |name: &str| {
        json!({"name": name, "category": "Email", "methods": [{"id": "key", "label": "key", "kind": "api", "url": base,
            "auth": {"type": "key", "headers": {"X-Key": "{token}"}}, "docs": "https://example.com/docs",
            "fields": [{"id": "token", "label": "key", "kind": "secret"}],
            "probe": {"path": "/me", "account": "/name"}}]})
    };
    let root = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(root.path(), || false);
    settings.catalog = serde_json::from_value::<Catalog>(json!({"apps": [app("Gmail"), app("Outlook")]})).unwrap();
    settings.limits = Limits::new(20, 200_000);
    let hub = Hub::open(settings).unwrap();
    let config = Config { user: OWNER.into(), ..Config::default() };
    config.apps.set(hub.clone()).unwrap();
    let c = Crew::with(config);
    c.change(&c.lead, json!({"model": FIXTURE, "permission": "Just do it"}));
    let connect = |app: &str| {
        let values = [("token".to_string(), "test-key".to_string())].into();
        let done = runtime.block_on(hub.connect(OWNER, app, "key", &values)).unwrap();
        done["connection"]["id"].as_str().unwrap().to_string()
    };
    let (gmail, outlook) = (connect("Gmail"), connect("Outlook"));
    service.lock().unwrap().calls.clear();
    Post { c, service, gmail, outlook, _runtime: runtime, _root: root }
}

fn uses(input: Value) -> Reply {
    Reply::Turn(Turn {
        blocks: vec![Block::ToolUse { id: "call-mail".into(), name: "write_email".into(), input }],
        stop: Stop::ToolUse,
        usage: Usage { input: 1, output: 1, cached: 0 },
    })
}

const WORDS: &str = "Hello Ana,\nthe plan is attached to nothing.";

fn letter() -> Value {
    json!({"to": ["ana@example.invalid"], "cc": "bo@example.invalid, cy@example.invalid",
        "bcc": ["dee@example.invalid"], "subject": "Plan", "text": WORDS})
}

impl Post {
    fn way(&self, way: Way) {
        self.service.lock().unwrap().way = way;
    }

    fn calls(&self) -> Vec<(String, String, Value)> {
        self.service.lock().unwrap().calls.clone()
    }

    fn deliveries(&self) -> usize {
        let calls = self.calls();
        calls.iter().filter(|(m, p, _)| m == "POST" && (p.ends_with("/send") || p.ends_with("/sendMail"))).count()
    }

    /// The person asks, and the agent writes a mail with `input`.
    fn write(&self, ask: &str, input: Value) -> Entry {
        self.c.script.replies.lock().unwrap().extend([uses(input), Reply::Text("It waits on the card.")]);
        let before = self.cards().len();
        self.c.settle(&self.c.send(ask));
        let cards = self.cards();
        assert_eq!(cards.len(), before + 1, "no card: {}", self.c.last_request());
        cards.last().unwrap().clone()
    }

    fn cards(&self) -> Vec<Entry> {
        self.c.items("job").into_iter().filter(|j| j.get("proposal")["tool"] == "email").collect()
    }

    fn press(&self, card: &Entry, account: &str, more: Value) -> Entry {
        let mut data = json!({"account": account});
        data.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        act(&self.c, "mail.send", at(card, data))
    }

    /// Tick until nothing is on its way.
    fn delivered(&self, card: &Entry) -> Entry {
        let limit = Instant::now() + Duration::from_secs(30);
        loop {
            self.c.tick();
            let card = self.c.get(card);
            let state = card.get("delivery")["state"].as_str().unwrap_or("").to_string();
            if !matches!(state.as_str(), "queued" | "sending" | "checking") {
                return card;
            }
            assert!(Instant::now() < limit, "still {state}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn record(&self) -> Vec<(String, String, String)> {
        self.c
            .store
            .read(|db| {
                let mut rows = db.prepare("SELECT kind,destination,outcome FROM action_record ORDER BY seq")?;
                let found = rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                Ok(found.collect::<rusqlite::Result<Vec<_>>>()?)
            })
            .unwrap()
    }
}

fn state(card: &Entry) -> String {
    card.get("delivery")["state"].as_str().unwrap_or("").into()
}

fn raw(body: &Value) -> String {
    String::from_utf8(URL_SAFE.decode(body["raw"].as_str().unwrap()).unwrap()).unwrap()
}

#[test]
fn an_agents_mail_waits_on_a_card_and_goes_once_after_the_press() {
    let p = post();
    let card = p.write("Write to Ana about the plan", letter());
    assert_eq!((card.text("status"), card.text("wait")), ("waiting", "draft"));
    let spec = card.get("proposal");
    assert_eq!(spec["to"], json!(["ana@example.invalid"]));
    assert_eq!(spec["cc"], json!(["bo@example.invalid", "cy@example.invalid"]));
    assert_eq!(spec["bcc"], json!(["dee@example.invalid"]));
    assert_eq!((spec["name"].as_str(), spec["text"].as_str()), (Some("Plan"), Some(WORDS)));
    for _ in 0..3 {
        p.c.tick();
    }
    assert!(p.calls().is_empty(), "nothing may leave before the press: {:?}", p.calls());
    // The card is told which accounts it can go from.
    let snapshot = p.c.snapshot(&p.c.wid, OWNER);
    let shown = snapshot["entries"].as_array().unwrap().iter().find(|e| e["id"] == card.id.as_str()).unwrap().clone();
    let senders: Vec<&str> = shown["senders"].as_array().unwrap().iter().map(|a| a["app"].as_str().unwrap()).collect();
    assert_eq!(senders, ["Gmail", "Outlook"]);

    let queued = p.press(&card, &p.gmail, json!({}));
    assert_eq!(state(&queued), "queued");
    // On record before anything leaves.
    assert_eq!(p.record().last().unwrap(), &("send".into(), "Gmail".into(), "started".into()));
    assert!(p.calls().is_empty());
    // A second press, on the card as it was and as it is now.
    for seen in [&card, &queued] {
        refused(409, p.c.act("mail.send", at(seen, json!({"account": p.gmail}))));
    }
    let done = p.delivered(&queued);
    assert_eq!((done.text("status"), state(&done).as_str()), ("completed", "sent"), "{}", done.get("delivery"));
    assert_eq!(done.text("result"), "Sent from lea@example.invalid.");
    let link = done.get("delivery")["link"].as_str().unwrap();
    assert!(link.starts_with("https://mail.google.com/") && link.ends_with("#all/18abc"), "{link}");
    assert_eq!(p.deliveries(), 1);
    let sent = raw(&p.calls()[0].2);
    let id = done.get("delivery")["id"].as_str().unwrap();
    for line in [format!("Message-ID: {id}"), "To: ana@example.invalid".into(), "Bcc: dee@example.invalid".into(),
        "Subject: Plan".into(), "Cc: bo@example.invalid,\r\n cy@example.invalid".into()]
    {
        assert!(sent.contains(&line), "{line} in {sent}");
    }
    assert!(sent.ends_with("Hello Ana,\r\nthe plan is attached to nothing.\r\n"), "{sent}");
    assert!(!sent.contains("X-Unsent"));
    refused(409, p.c.act("mail.send", at(&done, json!({"account": p.gmail}))));
    assert_eq!(p.record().last().unwrap(), &("send".into(), "Gmail".into(), "sent".into()));
    assert!(!format!("{:?}", p.record()).contains("Hello Ana"));
}

#[test]
fn what_the_person_changed_is_what_the_agent_sees_and_builds_on() {
    let p = post();
    let card = p.write("Write to Ana about the plan", letter());
    let edit = json!({"to": ["ana@example.invalid"], "subject": "Plan", "text": "Shorter words from me."});
    let edited = act(&p.c, "mail.edit", at(&card, edit));
    // A list the form did not send stays.
    assert_eq!(edited.get("proposal")["bcc"], json!(["dee@example.invalid"]));
    let newer = p.write("Make it friendlier", json!({"to": ["ana@example.invalid"], "subject": "Our plan",
        "text": "Shorter words from me. Thank you!", "replaces": card.id}));
    let seen = p.c.script.requests.lock().unwrap();
    let asked = format!("{:?}", seen[seen.len() - 2].messages);
    assert!(asked.contains("Shorter words from me.") && asked.contains(&card.id), "{asked}");
    drop(seen);
    let old = p.c.get(&edited);
    assert_eq!((old.text("status"), old.text("decision"), old.text("replacedBy")), ("cancelled", "replaced", newer.id.as_str()));
    assert_eq!(newer.get("proposal")["bcc"], json!(["dee@example.invalid"]));
    assert!(p.calls().is_empty());
}

#[test]
fn a_mail_that_was_turned_down_says_why_and_can_be_tried_again() {
    let p = post();
    let card = p.write("Write to Ana", letter());
    p.way(Way::Refuses);
    let failed = p.delivered(&p.press(&card, &p.gmail, json!({})));
    assert_eq!((failed.text("status"), state(&failed).as_str()), ("waiting", "failed"));
    assert_eq!(failed.get("delivery")["why"], "Gmail answered 403: Daily limit reached");
    p.way(Way::Works);
    let done = p.delivered(&p.press(&failed, &p.gmail, json!({})));
    assert_eq!(state(&done), "sent");
    assert_eq!(done.get("delivery")["id"], failed.get("delivery")["id"]);
}

#[test]
fn a_lost_answer_is_looked_up_in_sent_and_never_sent_again() {
    let p = post();
    let card = p.write("Write to Ana", letter());
    p.way(Way::AnswerLost);
    let done = p.delivered(&p.press(&card, &p.gmail, json!({})));
    assert_eq!((done.text("status"), state(&done).as_str()), ("completed", "sent"), "{}", done.get("delivery"));
    assert_eq!(p.deliveries(), 1);
    let id = done.get("delivery")["id"].as_str().unwrap().trim_matches(['<', '>']).replace('@', "%40");
    assert!(p.calls().iter().any(|(m, path, _)| m == "GET" && path.contains(&id)), "{:?}", p.calls());
}

#[test]
fn not_certain_holds_the_card_until_the_person_says() {
    let p = post();
    let card = p.write("Write to Ana", letter());
    p.way(Way::AllLost);
    let unsure = p.delivered(&p.press(&card, &p.gmail, json!({})));
    assert_eq!((unsure.text("status"), state(&unsure).as_str()), ("waiting", "unsure"));
    refused(409, p.c.respond(&unsure, "deny", json!({})));
    refused(409, p.c.respond(&unsure, "approve", json!({})));
    refused(409, p.c.act("job.stop", at(&unsure, json!({}))));
    refused(409, p.c.act("mail.defer", at(&unsure, json!({}))));
    refused(409, p.c.act("mail.send", at(&unsure, json!({"account": p.gmail}))));
    // Looking again does not find it, and does not claim it was not sent.
    let looked = p.delivered(&act(&p.c, "mail.check", at(&unsure, json!({}))));
    assert_eq!(state(&looked), "unsure");
    assert_eq!(p.deliveries(), 1);
    // Send again is a second press that says so.
    p.way(Way::Works);
    let done = p.delivered(&p.press(&looked, &p.gmail, json!({"again": true})));
    assert_eq!((done.text("status"), p.deliveries()), ("completed", 2));

    p.way(Way::AllLost);
    p.service.lock().unwrap().sent = false;
    let other = p.write("And to Bo", json!({"to": ["bo@example.invalid"], "subject": "Hi", "text": "Hi"}));
    let unsure = p.delivered(&p.press(&other, &p.gmail, json!({})));
    let marked = act(&p.c, "mail.sent", at(&unsure, json!({})));
    assert_eq!((marked.text("status"), state(&marked).as_str()), ("completed", "sent"));
    assert_eq!(marked.text("result"), "Sent. You confirmed it.");
}

#[test]
fn a_restart_in_the_middle_of_sending_only_looks() {
    let mut p = post();
    let card = p.write("Write to Ana", letter());
    p.way(Way::Silent);
    let queued = p.press(&card, &p.gmail, json!({}));
    let limit = Instant::now() + Duration::from_secs(10);
    while p.deliveries() == 0 {
        p.c.tick();
        std::thread::sleep(Duration::from_millis(20));
        assert!(Instant::now() < limit);
    }
    assert_eq!(state(&p.c.get(&queued)), "sending");
    p.c.restart();
    let after = p.delivered(&queued);
    assert_eq!((after.text("status"), state(&after).as_str()), ("waiting", "unsure"), "{}", after.get("delivery"));
    assert_eq!(p.deliveries(), 1, "a restart never sends again");
    assert!(p.calls().iter().any(|(m, path, _)| m == "GET" && path.contains("rfc822msgid")));
}

#[test]
fn a_reply_stays_in_its_thread() {
    let p = post();
    let mut reply = letter();
    reply["reply_to"] = "1f00".into();
    reply["account"] = "gmail".into();
    let card = p.write("Answer Ana", reply);
    let done = p.delivered(&p.press(&card, &p.gmail, json!({})));
    assert_eq!(state(&done), "sent", "{}", done.get("delivery"));
    let calls = p.calls();
    let send = &calls.iter().find(|(m, path, _)| m == "POST" && path.ends_with("/send")).unwrap().2;
    assert_eq!(send["threadId"], "t9");
    assert!(raw(send).contains("In-Reply-To: <first@example.invalid>"));
}

#[test]
fn outlook_replies_to_exactly_who_the_card_shows_and_gives_the_sent_link() {
    let p = post();
    let mut reply = json!({"to": ["ana@example.invalid"], "subject": "Re: Plan", "text": "Yes."});
    reply["reply_to"] = "AAQk=".into();
    reply["account"] = "Outlook".into();
    let card = p.write("Answer Ana", reply);
    let done = p.delivered(&p.press(&card, &p.outlook, json!({})));
    assert_eq!(state(&done), "sent", "{}", done.get("delivery"));
    assert_eq!(done.get("delivery")["link"], "https://outlook.example/sent");
    let calls = p.calls();
    let at = |method: &str, end: &str| calls.iter().find(|(m, path, _)| m == method && path.ends_with(end)).unwrap();
    at("POST", "/me/messages/AAQk=/createReply");
    let written = &at("PATCH", "/me/messages/AAMk=").2;
    assert_eq!(written["ccRecipients"], json!([]));
    assert_eq!(written["toRecipients"], json!([{"emailAddress": {"address": "ana@example.invalid"}}]));
    assert_eq!(written["internetMessageId"], done.get("delivery")["id"]);
    at("POST", "/me/messages/AAMk=/send");
}

#[test]
fn saving_it_there_as_a_draft_sends_nothing_and_links_to_it() {
    let p = post();
    let card = p.write("Write to Ana", letter());
    let done = p.delivered(&p.press(&card, &p.gmail, json!({"draft": true})));
    assert_eq!((done.text("status"), state(&done).as_str()), ("completed", "saved"), "{}", done.get("delivery"));
    assert_eq!(done.text("result"), "Saved in your Gmail drafts. Not sent.");
    assert!(done.get("delivery")["link"].as_str().unwrap().ends_with("#drafts/18dr"));
    assert_eq!(p.deliveries(), 0);
    let other = p.write("Again for Bo", json!({"to": ["bo@example.invalid"], "subject": "Hi", "text": "Hi"}));
    let done = p.delivered(&p.press(&other, &p.outlook, json!({"draft": true})));
    assert_eq!(done.get("delivery")["link"], "https://outlook.example/draft");
    assert_eq!(p.deliveries(), 0);
}

#[test]
fn a_saved_file_keeps_the_hidden_copy_and_contacts_nobody() {
    let p = post();
    let card = p.write("Write to Ana", letter());
    let done = p.c.settle(&p.c.approve(&card));
    assert_eq!(done.text("result"), "Saved locally in Drafts. Not sent.");
    let item = p.c.load(done.text("output"));
    let file = String::from_utf8(crew_core::mail::encode(&item)).unwrap();
    assert!(file.contains("Bcc: dee@example.invalid") && file.contains("X-Unsent: 1"), "{file}");
    assert!(p.calls().is_empty());
}

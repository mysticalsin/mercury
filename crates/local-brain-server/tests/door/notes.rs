//! A second brain for each person: their notes, meetings, tasks, graph, questions and agents work on
//! a server as on a Mac, with every browser closed and after a restart. The model is a server on this
//! computer. All people and words are made up.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Timelike;

use agent_engine::{Kind, ProviderInput, Registry};
use local_brain_server::crew::models::Providers;
use serde_json::{Value, json};

use crate::case::{Browser, Case, MEMBER, Start};

const MODEL: &str = "Office · m1";
const THEIRS: &str = "heron-by-the-lock-gate";

/// What the model was sent, one request after another.
type Asked = Arc<Mutex<Vec<String>>>;

/// Looks through the notes once, then answers with what the search gave it.
async fn provider(asked: Asked, slow: Arc<AtomicBool>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let chat = move |body: String| {
        let asked = asked.clone();
        async move {
            asked.lock().unwrap().push(body.clone());
            let request: Value = serde_json::from_str(&body).unwrap();
            let messages = request["messages"].as_array().unwrap();
            let searched = messages.iter().any(|message| message["role"] == "tool");
            let can = request["tools"].to_string().contains("search_notes");
            let (delta, stop) = if can && !searched {
                let call = json!({"index": 0, "id": "look", "type": "function",
                    "function": {"name": "search_notes", "arguments": "{\"query\":\"ferry\"}"}});
                (json!({"tool_calls": [call]}), "tool_calls")
            } else {
                (json!({"content": "The ferry leaves at seven [1]."}), "stop")
            };
            let events = [json!({"choices": [{"delta": delta}]}), json!({"choices": [{"delta": {}, "finish_reason": stop}]})];
            let text: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
            ([("content-type", "text/event-stream")], text + "data: [DONE]\n\n")
        }
    };
    let app = axum::Router::new()
        .route("/v1/models", axum::routing::get(move || async move {
            if slow.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
            r#"{"data":[{"id":"m1"}]}"#
        }))
        .route("/v1/chat/completions", axum::routing::post(chat));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

struct Office {
    _folder: tempfile::TempDir,
    registry: Arc<Registry>,
    asked: Asked,
    /// Whether it takes its time to say which models it has.
    slow: Arc<AtomicBool>,
}

impl Office {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let registry = Arc::new(Registry::open_with(folder.path(), Arc::new(|| false), vec![]).unwrap());
        let asked = Asked::default();
        let slow = Arc::<AtomicBool>::default();
        let endpoint = provider(asked.clone(), slow.clone()).await;
        guard::policy::allow_inside(&endpoint).unwrap();
        let saved = ProviderInput {
            kind: Some(Kind::Custom),
            name: Some("Office".into()),
            endpoint: Some(endpoint),
            ..ProviderInput::default()
        };
        registry.save(saved).await.unwrap();
        Self { _folder: folder, registry, asked, slow }
    }

    fn start(&self) -> Start {
        let kept = self.registry.clone();
        let providers = Providers::new(move || Ok((None, kept.clone())));
        Start { providers: Some(providers), real_rules: true, ..Start::default() }
    }

    fn sent(&self) -> String {
        self.asked.lock().unwrap().join("\n")
    }
}

async fn model_known(browser: &Browser) {
    for _ in 0..200 {
        if browser.get("/api/models").await.to_string().contains(MODEL) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the model never showed up");
}

/// The job once it has stopped running, read from the server's own database.
async fn ended(case: &Case, sql: &str, value: &str) -> Value {
    let store = case.store();
    for _ in 0..600 {
        let found: Option<String> = store.read(|db| Ok(db.query_row(sql, [value], |r| r.get(0)).ok())).unwrap();
        if let Some(job) = found.map(|data| serde_json::from_str::<Value>(&data).unwrap())
            && !matches!(job["status"].as_str(), Some("queued" | "running"))
        {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the run did not end");
}

async fn lead(browser: &Browser, wid: &str) -> String {
    let me = browser.get("/api/session").await["user"]["address"].clone();
    let state = browser.get(&format!("/api/w/{wid}")).await;
    let entries = state["entries"].as_array().unwrap();
    let lead = entries.iter().find(|e| e["kind"] == "agent" && e["owner"] == me && e["lead"] == true);
    lead.expect("a Mercury of their own")["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_member_keeps_notes_meetings_and_tasks_and_asks_about_them() {
    let office = Office::new().await;
    let case = Case::with(office.start()).await;
    let (owner, member, _) = case.two().await;
    owner.post("/api/notes", json!({"title": "Owner ferry", "body": THEIRS})).await;

    let note = json!({"title": "Ferry times", "body": "The ferry leaves at seven. See [[Harbour]]."});
    let note = member.post("/api/notes", note).await["note"]["id"].as_str().unwrap().to_string();
    let pasted = json!({"title": "Harbour", "transcript": "Decision: take the early ferry.\nAction: @sam books it."});
    let meeting = member.post("/api/meetings", pasted).await;
    assert!(meeting.to_string().contains("early ferry"), "{meeting}");
    member.post("/api/tasks", json!({"title": "Buy the ferry ticket"})).await;

    let found = member.get("/api/search?q=ferry").await["results"].to_string();
    for title in ["Ferry times", "Harbour", "Buy the ferry ticket"] {
        assert!(found.contains(title), "{title}: {found}");
    }
    assert!(!found.contains("Owner ferry"), "{found}");
    let graph = member.get("/api/hindsight/graph").await.to_string();
    assert!(graph.contains("Ferry times") && !graph.contains("Owner ferry"), "{graph}");

    // The owner chooses the model for everybody.
    let chosen = json!({"provider": "custom", "model": "m1"});
    owner.post("/api/connect/llm", chosen).await;
    let answered = member.post("/api/agent/ask", json!({"prompt": "When does the ferry leave?"})).await;
    let reply = answered["reply"].to_string();
    assert!(reply.contains("The ferry leaves at seven"), "{reply}");
    assert!(reply.contains("Ferry times"), "{reply}");
    assert!(!reply.contains("Owner ferry"), "{reply}");
    assert!(office.sent().contains("Ferry times") && !office.sent().contains(THEIRS), "{}", office.sent());

    // A picture, an attachment and the note itself are there for their person alone.
    let attached = json!({"filename": "chart.png", "contentBase64": "aGVyb24="});
    let attached = member.post(&format!("/api/notes/{note}/attachments"), attached).await;
    let file = attached["attachment"]["id"].as_str().unwrap();
    let picture = attached["attachment"]["path"].as_str().unwrap();
    let hidden = [format!("/api/notes/{note}"), format!("/api/notes/{note}/attachments/{file}"),
        format!("/api/notes/{note}/picture?name={picture}")];
    for path in hidden {
        assert!(member.try_get(&path).await.status().is_success(), "{path}");
        assert_eq!(owner.try_get(&path).await.status(), 404, "{path}");
    }

    // A locked note stays locked: no search, answer or graph holds it.
    member.post(&format!("/api/notes/{note}/lock"), json!({"passphrase": "seven words of my own"})).await;
    let found = member.get("/api/search?q=leaves").await["results"].to_string();
    assert!(!found.contains("seven"), "{found}");
    office.asked.lock().unwrap().clear();
    member.post("/api/agent/ask", json!({"prompt": "When does the ferry leave?"})).await;
    assert!(!office.sent().contains("leaves at seven. See"), "{}", office.sent());
}

#[tokio::test]
async fn a_schedule_reads_its_owners_notes_with_every_browser_closed_also_after_a_restart() {
    let office = Office::new().await;
    let case = Case::with(office.start()).await;
    let (owner, member, wid) = case.two().await;
    owner.post("/api/notes", json!({"title": "Owner ferry", "body": THEIRS})).await;
    member.post("/api/notes", json!({"title": "Ferry times", "body": "The ferry leaves at seven."})).await;
    model_known(&member).await;
    let agent = lead(&member, &wid).await;
    let timed = json!({"name": "Morning", "prompt": "When does the ferry leave?", "agent": agent, "model": MODEL,
        "zone": "Europe/Paris", "frequency": "Daily", "at": "07:00", "look": true,
        "sources": [{"kind": "notes"}]});
    let schedule = member.act(&wid, "schedule.save", timed).await["id"].as_str().unwrap().to_string();
    drop((owner, member));

    let case = case.restart(office.start()).await;
    // Its time has come.
    let due = "UPDATE entries SET data=json_set(data,'$.next',1) WHERE id=?";
    case.store().write(|db| Ok(db.execute(due, [&schedule])?)).unwrap();
    let sql = "SELECT data FROM entries WHERE kind='job' AND json_extract(data,'$.schedule')=?";
    let job = ended(&case, sql, &schedule).await;
    assert_eq!(job["status"], "completed", "{job}");
    let sent = office.sent();
    assert!(sent.contains("The ferry leaves at seven.") && !sent.contains(THEIRS), "{sent}");

    let mut member = case.browser();
    member.sign_in(MEMBER, "Phone").await;
    let kept = member.get("/api/search?q=ferry").await["results"].to_string();
    assert!(kept.contains("Ferry times"), "{kept}");
}

#[tokio::test]
async fn what_is_due_right_after_a_start_waits_until_the_models_are_found() {
    let office = Office::new().await;
    let case = Case::with(office.start()).await;
    let (owner, member, wid) = case.two().await;
    model_known(&member).await;
    let agent = lead(&member, &wid).await;
    let timed = json!({"name": "Morning", "prompt": "When does the ferry leave?", "agent": agent, "model": MODEL,
        "zone": "Europe/Paris", "frequency": "Daily", "at": "07:00"});
    let schedule = member.act(&wid, "schedule.save", timed).await["id"].as_str().unwrap().to_string();
    drop((owner, member));

    office.slow.store(true, Ordering::Relaxed);
    let case = case.restart(office.start()).await;
    let due = "UPDATE entries SET data=json_set(data,'$.next',1) WHERE id=?";
    case.store().write(|db| Ok(db.execute(due, [&schedule])?)).unwrap();
    let sql = "SELECT data FROM entries WHERE kind='job' AND json_extract(data,'$.schedule')=?";
    let job = ended(&case, sql, &schedule).await;
    assert_eq!(job["status"], "completed", "{job}");
}

#[tokio::test]
async fn an_automation_in_a_persons_notes_runs_with_nobody_there() {
    let start = || Start { real_rules: true, ..Start::default() };
    let case = Case::with(start()).await;
    let (owner, member, _) = case.two().await;
    let orb = json!({"name": "Tidy tasks", "instructions": "List the open tasks.", "tools": ["tasks__list"],
        "triggers": ["schedule */5 * * * *"]});
    member.post("/api/tasks", json!({"title": "Buy the ferry ticket"})).await;
    member.post("/api/orbs", orb).await;
    drop((owner, member));
    let case = case.restart(start()).await;
    // Its time comes while nobody is signed in. The clock first has to have seen the time before it.
    tokio::time::sleep(Duration::from_millis(500)).await;
    case.let_pass(6 * 60_000);
    tokio::time::sleep(Duration::from_secs(2)).await;
    let mut member = case.browser();
    member.sign_in(MEMBER, "Phone").await;
    let runs = member.get("/api/orbs").await["runs"].clone();
    assert!(runs.as_array().is_some_and(|runs| !runs.is_empty()), "{runs}");
}

/// A restored server rests until its owner says so, and that holds for these too.
#[tokio::test]
async fn an_automation_does_not_run_on_a_restored_server_that_rests() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (_, member, _) = case.two().await;
    let orb = json!({"name": "Tidy tasks", "instructions": "List the open tasks.", "tools": ["tasks__list"],
        "triggers": ["schedule */5 * * * *"]});
    member.post("/api/orbs", orb).await;
    let rest = "INSERT INTO server_settings VALUES('resting','1')";
    case.store().write(|db| Ok(db.execute_batch(rest)?)).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    case.let_pass(6 * 60_000);
    tokio::time::sleep(Duration::from_secs(2)).await;
    let runs = member.get("/api/orbs").await["runs"].clone();
    assert!(runs.as_array().is_some_and(Vec::is_empty), "{runs}");
    case.store().write(crew_core::keep::server::start_schedules).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    case.let_pass(6 * 60_000);
    tokio::time::sleep(Duration::from_secs(2)).await;
    let runs = member.get("/api/orbs").await["runs"].clone();
    assert!(runs.as_array().is_some_and(|runs| !runs.is_empty()), "{runs}");
}

#[tokio::test]
async fn an_automation_fires_at_the_time_of_the_zone_its_person_chose() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (_, member, wid) = case.two().await;
    let values = json!({"name": "Sam", "zone": "Asia/Kathmandu"});
    member.act(&wid, "settings", json!({"group": "personal", "values": values})).await;
    // Kathmandu is 5 hours and 45 minutes ahead all year.
    let there = chrono::FixedOffset::east_opt(20_700).unwrap();
    let due = chrono::Utc::now().with_timezone(&there) + chrono::Duration::minutes(3);
    let orb = json!({"name": "Morning tasks", "instructions": "List the open tasks.", "tools": ["tasks__list"],
        "triggers": [format!("schedule {} {} * * *", due.minute(), due.hour())]});
    member.post("/api/orbs", orb).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    case.let_pass(5 * 60_000);
    tokio::time::sleep(Duration::from_secs(2)).await;
    let runs = member.get("/api/orbs").await["runs"].clone();
    assert!(runs.as_array().is_some_and(|runs| !runs.is_empty()), "{runs}");
}

#[tokio::test]
async fn no_answer_tells_a_member_where_the_server_keeps_its_files() {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let (_, member, _) = case.two().await;
    member.post("/api/notes", json!({"title": "Garden", "body": "The magnolia goes by the gate."})).await;
    let folders = [case.data(), case.data().canonicalize().unwrap()].map(|folder| folder.display().to_string());
    let mut told = Vec::new();
    for rule in local_brain_server::door::rules::RULES.iter().filter(|rule| !rule.path.contains('{')) {
        // Some addresses are open streams. What matters is what arrives at once.
        let answer = async { member.try_get(rule.path).await.text().await.unwrap_or_default() };
        let answer = tokio::time::timeout(Duration::from_secs(3), answer).await.unwrap_or_default();
        if folders.iter().any(|folder| answer.contains(folder.as_str())) {
            told.push(rule.path);
        }
    }
    assert!(told.is_empty(), "{told:?}");
    // The window still gets a name for the notes, the same one every time.
    let first = member.get("/api/overview").await;
    let name = first["workspace_path"].as_str().unwrap();
    assert!(!name.is_empty() && !name.contains('/') && first["device_name"] == "", "{name}");
    assert_eq!(member.get("/api/overview").await["workspace_path"], name);
}

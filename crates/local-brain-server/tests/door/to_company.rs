//! A Mac sends things to a company's server, and moves a workspace there. The server is a real one
//! on this computer. All people and words are made up.

use std::sync::Arc;

use crew_core::{Config, Store, actions, extract, library, workspaces};
use local_brain_server::AppState;
use local_brain_server::company_link::sending::{self, Asked, Chosen};
use local_brain_server::company_link::{Companies, moving};
use serde_json::{Value, json};
use workspace_core::{NoteEdit, WorkspaceVault};

use crate::case::{Browser, Case, OWNER, Start};

const DESK: &str = "local@example.invalid";
const KEY: &str = "ghp_1234567890abcdefghijklmnop";

struct Mac {
    _folders: tempfile::TempDir,
    app: AppState,
    vault: WorkspaceVault,
    store: Arc<Store>,
    workspace: String,
    companies: Companies,
    company: String,
}

/// A server with its owner and one workspace, and a Mac that is connected to it.
async fn connected() -> (Case, Browser, String, Mac) {
    let case = Case::with(Start { real_rules: true, ..Start::default() }).await;
    let owner = case.owner().await;
    let made = owner.post("/api/workspaces", json!({"name": "Studio"})).await;
    let there = made["id"].as_str().unwrap().to_string();
    let code = owner.post("/api/door/device-code", json!({})).await["code"].as_str().unwrap().to_string();

    let folders = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(folders.path().join("vault"), "Mine").unwrap();
    let database = folders.path().join("mac.sqlite");
    let store = Store::open(&database, Arc::new(Config { user: DESK.into(), ..Config::default() })).unwrap();
    let workspace = store
        .write(|db| {
            workspaces::introduce(db, DESK)?;
            workspaces::create_workspace(db, &store.config, DESK, "Side project")
        })
        .unwrap();
    actions::follow(vault.root(), &database, DESK);
    let app = AppState::new(vault.clone(), String::new(), String::new());
    app.share_workspace(store.clone(), DESK);
    let companies = Companies::at(folders.path().join("companies"));
    std::fs::create_dir_all(folders.path().join("companies")).unwrap();
    // The Mac and the server are one program in this test, so the server's own address is named.
    guard::policy::allow_inside(&case.public).unwrap();
    let (company, _) = companies.connect(vault.root(), &case.public, &code, "My Mac").await.unwrap();
    let mac = Mac { _folders: folders, app, vault, store, workspace, companies, company: company.id };
    (case, owner, there, mac)
}

impl Mac {
    fn note(&self, title: &str, body: &str) -> String {
        let edit = NoteEdit { title: Some(title.into()), body: Some(body.into()), ..Default::default() };
        self.vault.save_note(edit).unwrap().id
    }

    fn asked(&self, id: &str, digest: &str, place: &str, cut: &[usize]) -> Asked {
        serde_json::from_value(json!({"kind": "note", "id": id, "digest": digest, "place": place, "cut": cut,
            "share": "workspace", "place_name": "Studio"}))
        .unwrap()
    }

    fn record(&self) -> Vec<String> {
        let found = self.store.read(|db| actions::list(db, DESK, &Default::default())).unwrap();
        let found = serde_json::to_value(found).unwrap();
        found["entries"].as_array().unwrap().iter().map(|row| row["outcome"].as_str().unwrap().to_string()).collect()
    }
}

fn chosen(id: &str) -> Chosen {
    serde_json::from_value(json!({"kind": "note", "id": id})).unwrap()
}

/// What the server holds in its Brain, as texts.
fn held(case: &Case, workspace: &str) -> Vec<String> {
    let all = case.store().view(workspace, OWNER, |ctx| ctx.all("knowledge")).unwrap();
    all.iter().map(|item| item.text("text").to_string()).collect()
}

fn shown(preview: &sending::Preview, cut: &[usize]) -> String {
    let preview = serde_json::to_value(preview).unwrap();
    let text = |line: &Value| line["segments"].as_array().unwrap().iter().map(|part| part["text"].as_str().unwrap()).collect::<String>();
    let kept = preview["lines"].as_array().unwrap().iter().filter(|line| line["cut"].is_null() && !cut.contains(&(line["n"].as_u64().unwrap() as usize)));
    kept.map(text).collect::<Vec<_>>().join("\n")
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_was_shown_is_sent_and_it_can_be_taken_back() {
    let (case, _owner, there, mac) = connected().await;
    let body = format!("Offer for Marie Dupont: €12,500\nPrivate: dentist on Friday\nKey {KEY}\nAn aside to drop");
    let id = mac.note("Offer", &body);
    let (preview, _) = sending::preview(&mac.app, &mac.vault, &chosen(&id)).unwrap();
    let whole = serde_json::to_string(&preview).unwrap();
    assert!(!whole.contains(KEY) && whole.contains("[REDACTED:GITHUB_TOKEN]"), "{whole}");
    assert!(whole.contains("About health"), "{whole}");
    assert!(whole.contains(r#"{"text":"Marie Dupont","what":"name"}"#) && whole.contains(r#"{"text":"€12,500","what":"amount"}"#), "{whole}");
    let aside = preview.lines.iter().find(|line| serde_json::to_string(line).unwrap().contains("aside")).unwrap().n;

    let asked = mac.asked(&id, &preview.digest, &there, &[aside]);
    let sent = sending::deliver(&mac.app, &mac.companies, &mac.company, asked).await.unwrap();
    assert_eq!(sent["outcome"], "new");
    assert_eq!(held(&case, &there), [shown(&preview, &[aside])], "byte for byte");
    assert!(!held(&case, &there)[0].contains("dentist"));
    assert!(mac.record().iter().any(|outcome| outcome == "Sending a note"));

    // Sent twice is one item.
    let again = mac.asked(&id, &preview.digest, &there, &[aside]);
    assert_eq!(sending::deliver(&mac.app, &mac.companies, &mac.company, again).await.unwrap()["outcome"], "same");
    assert_eq!(held(&case, &there).len(), 1);

    // It changes here: what was looked at no longer goes, and the list offers the new version.
    mac.vault.save_note(NoteEdit { id: Some(id.clone()), body: Some("A new offer".into()), ..Default::default() }).unwrap();
    let stale = mac.asked(&id, &preview.digest, &there, &[]);
    assert!(sending::deliver(&mac.app, &mac.companies, &mac.company, stale).await.unwrap_err().message.contains("has changed"));
    let list = sending::listed(&mac.app, &mac.vault, &mac.companies).unwrap();
    assert_eq!((list[0]["changed"].as_bool(), list[0]["title"].as_str()), (Some(true), Some("Offer")));

    let from = list[0]["from"].as_str().unwrap();
    let removed = sending::take_back(mac.vault.root(), &mac.companies, &mac.company, from, &there).await.unwrap();
    assert_eq!(removed["removed"], 1);
    assert!(held(&case, &there).is_empty());
    assert!(sending::listed(&mac.app, &mac.vault, &mac.companies).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_note_cannot_be_chosen_not_even_by_its_title() {
    let (case, _owner, there, mac) = connected().await;
    let secret = mac.note("Quiet merger", "The numbers");
    let other = mac.note("Agenda", "Talk about [[Quiet merger]] first");
    let (before, _) = sending::preview(&mac.app, &mac.vault, &chosen(&secret)).unwrap();
    mac.vault.lock_note(&secret, "a long passphrase here").unwrap();

    let why = sending::preview(&mac.app, &mac.vault, &chosen(&secret)).unwrap_err();
    assert!(why.message.contains("locked") && !why.message.contains("merger"), "{}", why.message);
    let asked = mac.asked(&secret, &before.digest, &there, &[]);
    assert!(sending::deliver(&mac.app, &mac.companies, &mac.company, asked).await.is_err());
    let (mention, _) = sending::preview(&mac.app, &mac.vault, &chosen(&other)).unwrap();
    assert!(!serde_json::to_string(&mention).unwrap().contains("Quiet merger"));
    assert!(held(&case, &there).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_network_it_is_said_at_once_and_nothing_waits() {
    let (case, _owner, there, mac) = connected().await;
    let id = mac.note("Plan", "Words");
    let (preview, _) = sending::preview(&mac.app, &mac.vault, &chosen(&id)).unwrap();
    case.unplug().await;
    let began = std::time::Instant::now();
    let asked = mac.asked(&id, &preview.digest, &there, &[]);
    let why = sending::deliver(&mac.app, &mac.companies, &mac.company, asked).await.unwrap_err();
    assert!(why.message.starts_with("Offline"), "{}", why.message);
    assert!(began.elapsed().as_secs() < 5);
    assert!(sending::listed(&mac.app, &mac.vault, &mac.companies).unwrap().is_empty());
    assert!(mac.record().iter().any(|outcome| outcome == "Not sent"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_workspace_moves_once_and_the_one_here_is_then_only_read() {
    let (case, owner, _there, mac) = connected().await;
    mac.store
        .edit(&mac.workspace, DESK, |ctx| ctx.create("todo", json!({"text": "Call back"}), "private"))
        .unwrap();
    let counts = moving::run(&mac.app, &mac.companies, &mac.company, &mac.workspace).await.unwrap();
    assert!(counts.records >= 2, "{counts:?}");
    let arrived = case.store().view(&mac.workspace, OWNER, |ctx| ctx.everything()).unwrap();
    assert_eq!(arrived.len(), counts.records);
    // It is a workspace of the server now, and opens there.
    assert_eq!(owner.get(&format!("/api/w/{}", mac.workspace)).await["name"], "Side project");
    let refused = mac.store.edit(&mac.workspace, DESK, |ctx| ctx.create("todo", json!({}), "private")).unwrap_err();
    assert!(refused.message.contains("moved"), "{}", refused.message);
    assert!(moving::run(&mac.app, &mac.companies, &mac.company, &mac.workspace).await.is_err());
    assert!(mac.record().iter().any(|outcome| outcome == "Moving a workspace"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_meeting_a_brain_record_and_files_go_too() {
    let (case, _owner, there, mac) = connected().await;
    let meeting = serde_json::from_value(json!({"title": "Kick off", "transcript": "Robin: we start Monday",
        "attendees": ["Robin"]}))
    .unwrap();
    let meeting = mac.vault.create_meeting(meeting).unwrap().id;
    let (record, text, binary) = mac
        .store
        .edit(&mac.workspace, DESK, |ctx| {
            let record = ctx.create("knowledge", json!({"title": "Terms", "text": "Thirty days"}), "private")?;
            let upload = |name: &str, data: &[u8]| {
                let details = extract::inspect(name, data, extract::Purpose::Library)?;
                let audience = library::Audience { scope: "private".into(), ..Default::default() };
                library::store_upload(ctx, &audience, name, data, &details, Value::Null)
            };
            let text = upload("plan.txt", b"Step one")?;
            let binary = upload("photo.bin", &[0, 159, 146, 150])?;
            Ok((record.id, text.id, binary.id))
        })
        .unwrap();

    let deliver = async |mut asked: Value| {
        let chosen: Chosen = serde_json::from_value(asked.clone()).unwrap();
        let (preview, _) = sending::preview(&mac.app, &mac.vault, &chosen).unwrap();
        asked["digest"] = preview.digest.clone().into();
        asked["place"] = there.as_str().into();
        let asked: Asked = serde_json::from_value(asked).unwrap();
        sending::deliver(&mac.app, &mac.companies, &mac.company, asked).await.unwrap();
        preview
    };
    let seen = deliver(json!({"kind": "meeting", "id": meeting})).await;
    let transcript = seen.parts.iter().find(|part| part.key == "transcript").unwrap();
    assert!(!transcript.on, "off at first");
    assert!(!held(&case, &there)[0].contains("## Transcript"));
    deliver(json!({"kind": "meeting", "id": meeting, "parts": ["transcript"]})).await;
    assert!(held(&case, &there)[0].contains("## Transcript\nRobin: we start Monday") && !held(&case, &there)[0].contains("Who was there"));

    let workspace = mac.workspace.as_str();
    deliver(json!({"kind": "brain", "id": record, "workspace": workspace})).await;
    assert!(held(&case, &there).contains(&"Thirty days".to_string()));
    deliver(json!({"kind": "file", "id": text, "workspace": workspace})).await;
    let whole = deliver(json!({"kind": "file", "id": binary, "workspace": workspace})).await;
    assert_eq!(whole.whole.unwrap().name, "photo.bin");

    let files = case.store().view(&there, OWNER, |ctx| {
        let mut files = Vec::new();
        for item in ctx.all("artifact")? {
            files.push((item.text("name").to_string(), library::content(ctx, &item.id)?));
        }
        files.sort();
        Ok(files)
    });
    let expected = [("photo.bin".to_string(), vec![0, 159, 146, 150]), ("plan.txt".to_string(), b"Step one".to_vec())];
    assert_eq!(files.unwrap(), expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_line_left_out_stays_unticked_in_a_new_version() {
    let (_case, _owner, there, mac) = connected().await;
    let id = mac.note("Offer", "For everyone\nOnly for me");
    let (preview, _) = sending::preview(&mac.app, &mac.vault, &chosen(&id)).unwrap();
    let asked = mac.asked(&id, &preview.digest, &there, &[2]);
    sending::deliver(&mac.app, &mac.companies, &mac.company, asked).await.unwrap();
    // A line is added above, so the numbers move.
    let edit = NoteEdit { id: Some(id.clone()), body: Some("A new first line\nFor everyone\nOnly for me".into()), ..Default::default() };
    mac.vault.save_note(edit).unwrap();
    let again = sending::previewed_for(&mac.app, &mac.vault, &mac.companies, &chosen(&id)).unwrap();
    let left: Vec<usize> = again.lines.iter().filter(|line| line.left).map(|line| line.n).collect();
    assert_eq!(left, [3]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_goes_whole_is_not_called_by_a_locked_title_or_a_private_one() {
    let (_case, _owner, _there, mac) = connected().await;
    let secret = mac.note("Quiet merger", "The numbers");
    mac.vault.lock_note(&secret, "a long passphrase here").unwrap();
    for name in ["Quiet merger.bin", "Private: blood test.bin"] {
        let file = mac
            .store
            .edit(&mac.workspace, DESK, |ctx| {
                let details = extract::inspect(name, &[0, 159, 146, 150], extract::Purpose::Library)?;
                let audience = library::Audience { scope: "private".into(), ..Default::default() };
                Ok(library::store_upload(ctx, &audience, name, &[0, 159, 146, 150], &details, Value::Null)?.id)
            })
            .unwrap();
        let chosen = serde_json::from_value(json!({"kind": "file", "id": file, "workspace": mac.workspace})).unwrap();
        let (preview, _) = sending::preview(&mac.app, &mac.vault, &chosen).unwrap();
        let sent_as = preview.whole.unwrap().name;
        assert!(!sent_as.contains("merger") && !sent_as.contains("blood") && sent_as.ends_with(".bin"), "{sent_as}");
    }
}

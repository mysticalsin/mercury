//! A file nobody can read, in a note and in a connected folder: the search and the sync go on.

use base64::Engine as _;
use local_brain_server::{AppState, build_router};
use serde_json::{Value, json};
use workspace_core::connectors::{ConnectorUpdateInput, sync_connector, update_connector};
use workspace_core::{NoteEdit, WorkspaceVault};

use crate::outside;

fn vault() -> (tempfile::TempDir, WorkspaceVault) {
    let dir = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    (dir, vault)
}

#[test]
fn a_note_keeps_a_file_that_draws_itself_and_search_goes_on() {
    let (_dir, vault) = vault();
    let edit = NoteEdit { title: Some("Parcel".into()), body: Some("carrier".into()), ..Default::default() };
    let note = vault.save_note(edit).unwrap();
    vault.add_note_attachment(&note.id, "circle.pdf", "application/pdf", &outside::draws_itself()).unwrap();
    vault.add_note_attachment(&note.id, "birds.pdf", "application/pdf", &outside::says("homing pigeon")).unwrap();
    assert_eq!(vault.search("carrier", 10).len(), 1);
    assert_eq!(vault.search("homing", 10).len(), 1);
}

#[test]
fn a_connected_folder_says_at_each_file_why_it_was_not_read() {
    let (dir, vault) = vault();
    let folder = dir.path().join("papers");
    std::fs::create_dir(&folder).unwrap();
    for (name, data) in [
        ("circle.pdf", outside::draws_itself()),
        ("flat.pdf", outside::unpacks_to(700)),
        ("locked.pdf", outside::locked_pdf()),
        ("birds.pdf", outside::says("homing pigeon")),
    ] {
        std::fs::write(folder.join(name), data).unwrap();
    }
    let choose = ConnectorUpdateInput {
        enabled: Some(true),
        paused: None,
        custom_path: None,
        watched_folders: Some(vec![folder.display().to_string()]),
        selected_chats: None,
    };
    update_connector(&vault, "local_folders", choose).unwrap();
    let report = sync_connector(&vault, "local_folders", None).unwrap();
    let why = |file: &str| {
        let problem = report.problems.iter().find(|problem| problem.path.ends_with(file));
        problem.map_or(String::new(), |problem| problem.reason.clone())
    };
    assert!(why("circle.pdf").contains("damaged"), "{:?}", report.problems);
    assert!(why("flat.pdf").contains("too large to read"), "{:?}", report.problems);
    assert!(why("locked.pdf").contains("password"), "{:?}", report.problems);
    assert_eq!((report.added, vault.search("homing", 10).len()), (1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_attached_to_a_note_says_at_once_that_search_cannot_read_it() {
    let (_dir, vault) = vault();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = build_router(AppState::new(vault.clone(), "local-brain".into(), base.clone()), None);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let note = vault.save_note(NoteEdit { title: Some("Offer".into()), ..Default::default() }).unwrap();
    let attach = |name: &str, data: Vec<u8>| {
        let body = json!({ "filename": name, "contentBase64": base64::engine::general_purpose::STANDARD.encode(data) });
        let url = format!("{base}/api/notes/{}/attachments", note.id);
        let request = reqwest::Client::new().post(url).header("X-Mercury", "local").json(&body);
        async move { request.send().await.unwrap().json::<Value>().await.unwrap() }
    };
    let kept = attach("locked.pdf", outside::locked_pdf()).await;
    assert!(kept["notice"].as_str().is_some_and(|why| why.contains("password")), "{kept}");
    let fine = attach("fine.pdf", outside::says("heron")).await;
    assert_eq!((&fine["ok"], &fine["notice"]), (&json!(true), &Value::Null), "{fine}");
}

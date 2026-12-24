//! A company server that answers a Mac with whatever it likes, while a folder is kept in step.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::{Body, Bytes};
use axum::routing::{get, post};
use axum::{Json, Router};
use local_brain_server::company_link::{CONNECT, Companies};
use serde_json::json;
use tokio::net::TcpListener;
use workspace_core::WorkspaceVault;

const MB: usize = 1024 * 1024;

#[tokio::test(flavor = "multi_thread")]
async fn a_file_without_end_is_stopped_while_it_arrives() {
    let served = Arc::new(AtomicUsize::new(0));
    let count = served.clone();
    let file = move || {
        let count = count.clone();
        async move {
            let part = Bytes::from(vec![b'a'; MB]);
            Body::from_stream(futures::stream::iter((0..300).map(move |_| {
                count.fetch_add(MB, Ordering::Relaxed);
                Ok::<_, std::io::Error>(part.clone())
            })))
        }
    };
    let listed = json!({"there": true, "files": {"projects/big.md": {"path": "Projects/big.md", "version": "1", "stamp": "1"}}});
    let app = Router::new()
        .route("/api/server", get(|| async { Json(json!({"name": "far", "version": "1", "connect": CONNECT})) }))
        .route("/api/door/device", post(|| async { Json(json!({"token": "a.b", "person": {"address": "a@example.invalid"}})) }))
        .route("/api/step/list", get(move || async move { Json(listed) }))
        .route("/api/step/file", get(file))
        .route("/api/step/folder", post(|| async { Json(json!({})) }))
        .route("/api/step/settle", post(|| async { Json(json!({})) }));
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    guard::policy::allow_inside(&base).unwrap();

    let folder = tempfile::tempdir().unwrap();
    let vault = WorkspaceVault::open_or_init(folder.path().join("notes"), "Mine").unwrap();
    let companies = Companies::at(folder.path().join("home"));
    let (company, _) = companies.connect(vault.root(), &base, "ABCD-EFGH", "Test Mac").await.unwrap();
    companies.choose_folder(vault.root(), &vault, &company.id, "Projects", true).unwrap();
    companies.step_now(vault.root(), &vault, &company.id, true).await.unwrap();

    let linked = companies.in_step(&vault, &company.id).unwrap();
    let problem = linked.folders["Projects"].problem.clone().unwrap_or_default();
    assert!(problem.contains("more than 25 MB"), "{linked:?}");
    assert!(served.load(Ordering::Relaxed) < 100 * MB, "{} MB were taken", served.load(Ordering::Relaxed) / MB);
    assert!(!vault.root().join("Projects/big.md").exists());
}

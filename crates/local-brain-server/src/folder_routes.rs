//! The folder as it is now: what another program changed in it, and a way to open a large one
//! without sending every text to the window.

use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use workspace_core::VaultOverview;

use crate::AppState;
use crate::reply::Answer;

/// With more notes than this, or more text in them, the overview holds only their beginnings.
const MOST_WHOLE: usize = 2_000;
const MOST_TEXT: usize = 4_000_000;
const BEGINNING: usize = 300;
/// How often the folder is looked at. The window asks every second what was found, so a change
/// made elsewhere is on the screen within two seconds.
const LOOK: Duration = Duration::from_millis(750);
/// A window that has not asked for this long is hidden or closed, and the folder is left alone.
/// Whatever reads it then reads it as it is.
const ASKED: Duration = Duration::from_secs(5);

pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/api/changes", get(changes)).route("/api/matching-notes", get(matching))
}

/// Looks at the folder for as long as a window asks what was found.
pub(crate) async fn watch(app: AppState) {
    loop {
        tokio::time::sleep(LOOK).await;
        if app.asked.lock().expect("last asked").is_none_or(|at| at.elapsed() > ASKED) {
            continue;
        }
        let vault = app.current_vault();
        let _ = tokio::task::spawn_blocking(move || vault.look()).await;
    }
}

async fn changes(State(app): State<AppState>) -> Answer {
    *app.asked.lock().expect("last asked") = Some(Instant::now());
    app.work(|v| Ok(Json(json!({ "revision": v.revision() })))).await
}

/// The overview as the window gets it. A note whose text was cut short says so with `partial`,
/// and is read whole when it is opened.
pub(crate) fn light(overview: VaultOverview) -> Value {
    let large = overview.notes.len() > MOST_WHOLE || overview.notes.iter().map(|n| n.body.len()).sum::<usize>() > MOST_TEXT;
    let mut value = json!(overview);
    // A server says nothing about its own folders or its machine. The window only needs a name for
    // the notes that stays the same.
    if guard::policy::on_server() {
        value["workspace_path"] = value["manifest"]["id"].clone();
        value["device_name"] = "".into();
    }
    let notes = value["notes"].as_array_mut().filter(|_| large).into_iter().flatten();
    for note in notes {
        let beginning: String = note["body"].as_str().unwrap_or_default().chars().take(BEGINNING).collect();
        note["body"] = beginning.into();
        note["raw_markdown"] = "".into();
        note["partial"] = true.into();
    }
    value
}

#[derive(Deserialize)]
struct Asked {
    #[serde(default)]
    words: String,
    #[serde(default)]
    checklist: bool,
}

/// The notes whose text holds these words, and a checkbox when one is asked for. For a window
/// that has only the beginnings. The text of a locked note is not looked at.
async fn matching(State(app): State<AppState>, Query(asked): Query<Asked>) -> Answer {
    app.work(move |v| {
        let words = asked.words.to_lowercase();
        let boxed = |body: &str| ["- [ ] ", "- [x] ", "- [X] "].iter().any(|mark| body.contains(mark));
        let notes = v.load_notes();
        let found = notes.iter().filter(|n| !n.locked && n.body.to_lowercase().contains(&words) && (!asked.checklist || boxed(&n.body)));
        Ok(Json(json!({ "ids": found.map(|n| &n.id).collect::<Vec<_>>() })))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use workspace_core::WorkspaceVault;

    #[test]
    fn twenty_thousand_notes_are_listed_without_their_texts() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Projects");
        std::fs::create_dir_all(&folder).unwrap();
        for n in 0..20_000 {
            std::fs::write(folder.join(format!("Note {n}.md")), format!("{}\nsentinel-at-the-end-{n}\n", "word ".repeat(100))).unwrap();
        }
        let vault = WorkspaceVault::open_or_init(dir.path(), "Large").unwrap();
        vault.look();
        let asked = std::time::Instant::now();
        vault.look();
        println!("an idle look at 20000 notes: {:?}", asked.elapsed());
        let sent = light(vault.overview(false));
        let notes = sent["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 20_000);
        assert!(notes.iter().all(|n| n["partial"] == true && n["body"].as_str().unwrap().len() <= BEGINNING));
        assert!(!sent["notes"].to_string().contains("sentinel-at-the-end"));
    }

    #[test]
    fn a_small_folder_is_sent_whole() {
        let dir = tempfile::tempdir().unwrap();
        let vault = WorkspaceVault::open_or_init(dir.path(), "Small").unwrap();
        let sent = light(vault.overview(false));
        assert!(sent["notes"][0].get("partial").is_none());
        assert!(sent["notes"][0]["body"].as_str().unwrap().contains("Deleted items"));
    }
}

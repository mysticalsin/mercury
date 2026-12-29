//! A meeting that is locked, sound that is kept for a time, and a delete that does what is ticked,
//! asked of the program over a real socket with invented sound.

use crate::speech as common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use common::{SPEECH, eventually, tone};
use local_brain_server::{AppState, build_router};
use reqwest::Client;
use serde_json::{Value, json};
use voice::{CancellationToken, Engine, Models, Options, Recognizer, Result, Span, Speaker, Voice};
use workspace_core::WorkspaceVault;

struct Says;

impl Engine for Says {
    fn choose(&self, _: Option<&str>, _: &str) -> Result<String> {
        Ok("says".into())
    }
    fn open(&self, _: &str, _: &str, _: CancellationToken) -> Result<Box<dyn Recognizer>> {
        Ok(Box::new(Saying))
    }
}

struct Saying;

impl Recognizer for Saying {
    fn hear(&mut self, audio: &[f32], _: bool) -> Result<Vec<Span>> {
        Ok(vec![Span { start: 0, end: audio.len() as u64 / 16, text: "Action: order the zephyr clay.".into() }])
    }
}

struct Server {
    base: String,
    voice: Arc<Voice>,
    vault: Arc<RwLock<WorkspaceVault>>,
}

async fn serve(dir: &Path) -> Server {
    let vault = WorkspaceVault::open_or_init(dir.join("vault"), "Test").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut state = AppState::new(vault, "local-brain".into(), base.clone());
    let voice = Voice::with(dir.join("voice"), Models::new(dir.join("models")), Arc::new(Says));
    state.voice = voice.clone();
    let vault = state.vault.clone();
    let router = build_router(state, None);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Server { base, voice, vault }
}

impl Server {
    async fn call(&self, method: &str, path: &str, body: Value) -> (u16, Vec<u8>) {
        let request = Client::new().request(method.parse().unwrap(), format!("{}/api/{path}", self.base));
        let request = request.header("X-Mercury", "local");
        let request = if body.is_null() { request } else { request.json(&body) };
        let answer = request.send().await.unwrap();
        (answer.status().as_u16(), answer.bytes().await.unwrap().to_vec())
    }

    async fn json(&self, method: &str, path: &str, body: Value) -> Value {
        let (status, bytes) = self.call(method, path, body).await;
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        assert_eq!(status, 200, "{path}: {value}");
        value
    }

    fn vault(&self) -> WorkspaceVault {
        self.vault.read().unwrap().clone()
    }

    /// A recording of five seconds, made into its note by the program.
    fn recorded(&self) -> String {
        let options = Options { title: "Glaze review".into(), keep_audio: false, ..Options::default() };
        let id = self.voice.meetings.start(options).unwrap().id;
        let said = [tone(16_000, 2.0, 0.2), tone(16_000, 3.0, 0.0)].concat();
        self.voice.meetings.append(&id, Speaker::You, SPEECH, &said, None).unwrap();
        self.voice.meetings.stop(&id).unwrap();
        eventually("the note", || !self.vault().load_meetings().is_empty() && self.voice.meetings.list().is_empty());
        self.vault().load_meetings()[0].id.clone()
    }
}

/// Every file under `dir`, with what it holds.
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.path() {
            path if path.is_dir() => found.extend(files(&path)),
            path => found.push((path.clone(), std::fs::read(&path).unwrap_or_default())),
        }
    }
    found
}

const PASSPHRASE: &str = "four grey herons";

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_meeting_is_found_nowhere_until_it_is_unlocked() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path()).await;
    server.json("PUT", "meetings/keep", json!({ "soundDays": 3 })).await;
    let id = server.recorded();
    server.json("POST", &format!("meetings/{id}/actions-to-tasks"), Value::Null).await;
    server.json("POST", "agent/ask", json!({ "prompt": "zephyr clay", "meeting": id })).await;
    assert_eq!(server.call("POST", &format!("meetings/{id}/lock"), json!({ "passphrase": "short" })).await.0, 422);
    assert_eq!(server.call("GET", &format!("meetings/{id}/sound"), Value::Null).await.0, 200);

    server.json("POST", &format!("meetings/{id}/lock"), json!({ "passphrase": PASSPHRASE })).await;
    let vault = server.vault();
    assert!(vault.load_meetings().is_empty() && vault.load_tasks().is_empty());
    assert!(vault.search("zephyr", 10).is_empty() && vault.search("Glaze", 10).is_empty(), "{:?}", vault.search("zephyr", 10));
    for (path, held) in files(&dir.path().join("vault")) {
        let held = String::from_utf8_lossy(&held).to_lowercase();
        assert!(!held.contains("zephyr") && !held.contains("glaze review"), "{}", path.display());
    }
    let listed = server.json("GET", "meetings", Value::Null).await;
    assert_eq!((listed["meetings"].as_array().unwrap().len(), listed["locked"][0]["id"].as_str()), (0, Some(id.as_str())));
    for path in [format!("meetings/{id}/places"), format!("meetings/{id}/sound")] {
        assert_eq!(server.call("GET", &path, Value::Null).await.0, 404, "{path}");
    }
    let asked = server.json("POST", "agent/ask", json!({ "prompt": "zephyr clay" })).await;
    assert!(!asked["reply"].to_string().contains("order the zephyr"), "{asked}");

    let wrong = json!({ "passphrase": "another passphrase" });
    assert_eq!(server.call("POST", &format!("meetings/{id}/unlock"), wrong).await.0, 401);
    server.json("POST", &format!("meetings/{id}/unlock"), json!({ "passphrase": PASSPHRASE })).await;
    assert_eq!((server.vault().load_meetings()[0].title.as_str(), server.vault().load_tasks().len()), ("Glaze review", 1));
    assert_eq!(server.call("GET", &format!("meetings/{id}/sound"), Value::Null).await.0, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_is_kept_closed_for_the_chosen_days_and_gone_after_them_also_when_mercury_was_closed() {
    let dir = tempfile::tempdir().unwrap();
    let kept = dir.path().join("voice/kept");
    let id = {
        let server = serve(dir.path()).await;
        server.json("PUT", "meetings/keep", json!({ "soundDays": 3 })).await;
        let id = server.recorded();
        let on_disk = files(&dir.path().join("voice"));
        assert!(!on_disk.iter().any(|(path, _)| path.extension().is_some_and(|e| e == "pcm")), "{on_disk:?}");
        let (status, wav) = server.call("GET", &format!("meetings/{id}/sound?from=1&seconds=2"), Value::Null).await;
        assert_eq!((status, &wav[..4], wav.len()), (200, &b"RIFF"[..], 44 + 2 * 32_000));
        server.voice.close();
        id
    };
    // The days pass while nothing runs.
    let about = kept.join(format!("{id}.json"));
    let mut sound: Value = serde_json::from_slice(&std::fs::read(&about).unwrap()).unwrap();
    sound["until"] = json!(1);
    std::fs::write(&about, sound.to_string()).unwrap();
    let server = serve(dir.path()).await;
    eventually("the sound to be deleted", || files(&kept).is_empty());
    assert_eq!(server.call("GET", &format!("meetings/{id}/sound"), Value::Null).await.0, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn without_chosen_days_no_sound_is_left_and_old_transcripts_go_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let old = {
        let server = serve(dir.path()).await;
        server.recorded();
        assert!(files(&dir.path().join("voice/kept")).is_empty());
        let input = json!({ "title": "Old", "date": "2020-01-06", "transcript": "Decision: keep the kiln." });
        let old = server.vault().create_meeting(serde_json::from_value(input).unwrap()).unwrap().id;
        // The person is told how many go at once, and nothing is saved before they agree.
        let limit = json!({ "transcriptDays": 30 });
        assert_eq!(server.json("PUT", "meetings/keep", limit).await, json!({ "removes": 1 }));
        assert_eq!(server.json("GET", "meetings/keep", Value::Null).await["transcriptDays"], 0);
        server.json("PUT", "meetings/keep", json!({ "transcriptDays": 30, "confirmed": true })).await;
        server.voice.close();
        old
    };
    let server = serve(dir.path()).await;
    eventually("the transcript to be removed", || server.vault().meeting(&old).unwrap().transcript.starts_with("(The transcript was removed"));
    let meeting = server.vault().meeting(&old).unwrap();
    assert_eq!(meeting.decisions, ["keep the kiln."], "what was decided stays");
    let recent = server.vault().load_meetings().into_iter().find(|m| m.id != old).unwrap();
    assert!(recent.transcript.contains("zephyr"));
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_lists_every_place_and_does_what_is_ticked() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path()).await;
    server.json("PUT", "meetings/keep", json!({ "soundDays": 3 })).await;
    let id = server.recorded();
    server.json("POST", &format!("meetings/{id}/actions-to-tasks"), Value::Null).await;
    let places = server.json("GET", &format!("meetings/{id}/places"), Value::Null).await;
    assert_eq!((places["transcript"].as_bool(), places["sound"]["seconds"].as_u64()), (Some(true), Some(5)), "{places}");
    assert_eq!(places["tasks"].as_array().unwrap().len(), 1, "{places}");

    server.json("POST", &format!("meetings/{id}/delete"), json!({ "transcript": true, "sound": true })).await;
    let meeting = server.vault().meeting(&id).unwrap();
    assert!(!meeting.transcript.contains("zephyr") && files(&dir.path().join("voice/kept")).is_empty());
    assert_eq!(server.vault().load_tasks().len(), 1, "what was not ticked stays");

    server.json("POST", &format!("meetings/{id}/delete"), json!({ "note": true, "tasks": true })).await;
    assert!(server.vault().load_meetings().is_empty() && server.vault().load_tasks().is_empty());
}

/// The recording folders that still hold sound anybody can read.
fn readable(dir: &Path) -> usize {
    files(&dir.join("voice")).iter().filter(|(path, held)| path.extension().is_some_and(|e| e == "pcm") && !held.is_empty()).count()
}

/// A recording whose note is made while the place for kept sound is blocked.
async fn unkept(server: &Server, dir: &Path) -> (String, String) {
    server.json("PUT", "meetings/keep", json!({ "soundDays": 3 })).await;
    std::fs::create_dir_all(dir.join("voice")).unwrap();
    std::fs::write(dir.join("voice/kept"), "in the way").unwrap();
    let options = Options { title: "Glaze review".into(), keep_audio: false, ..Options::default() };
    let recording = server.voice.meetings.start(options).unwrap().id;
    let said = [tone(16_000, 2.0, 0.2), tone(16_000, 3.0, 0.0)].concat();
    server.voice.meetings.append(&recording, Speaker::You, SPEECH, &said, None).unwrap();
    server.voice.meetings.stop(&recording).unwrap();
    eventually("the note", || server.voice.meetings.list().iter().any(|m| m.note.is_some()));
    (recording, server.vault().load_meetings()[0].id.clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_that_cannot_be_kept_stays_and_the_person_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path()).await;
    let (recording, id) = unkept(&server, dir.path()).await;
    let (status, answer) = server.call("POST", &format!("meetings/from-recording/{recording}"), Value::Null).await;
    let answer = String::from_utf8_lossy(&answer).into_owned();
    assert!(status == 409 && answer.contains("its sound could not be kept"), "{status} {answer}");
    assert!(readable(dir.path()) > 0, "the recording was deleted anyway");
    // A meeting is not locked while readable sound of it is left.
    let (status, _) = server.call("POST", &format!("meetings/{id}/lock"), json!({ "passphrase": PASSPHRASE })).await;
    assert!(status >= 400 && server.vault().load_meetings().len() == 1, "{status}");

    std::fs::remove_file(dir.path().join("voice/kept")).unwrap();
    server.json("POST", &format!("meetings/from-recording/{recording}"), Value::Null).await;
    assert_eq!(readable(dir.path()), 0);
    assert_eq!(server.call("GET", &format!("meetings/{id}/sound"), Value::Null).await.0, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_left_between_the_note_and_the_seal_is_put_away_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let server = serve(dir.path()).await;
        let (_, id) = unkept(&server, dir.path()).await;
        server.voice.close();
        id
    };
    std::fs::remove_file(dir.path().join("voice/kept")).unwrap();
    let server = serve(dir.path()).await;
    eventually("the recording to be put away", || readable(dir.path()) == 0 && server.voice.meetings.list().is_empty());
    assert_eq!(server.call("GET", &format!("meetings/{id}/sound"), Value::Null).await.0, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_written_by_hand_keeps_its_words_and_a_removed_transcript_leaves_no_quotes() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path()).await;
    let vault = server.vault();
    let by_hand = "---\nid: mtg_hand\ntitle: Kiln visit\ndate: 2020-01-06\n---\n\nWe walked round the kiln with Ada and agreed nothing yet.\n";
    std::fs::create_dir_all(vault.root().join("Meetings")).unwrap();
    std::fs::write(vault.root().join("Meetings/Kiln visit.md"), by_hand).unwrap();
    vault.sync_index().unwrap();
    let input = json!({ "title": "Old", "date": "2020-01-06", "transcript": "[00:01] You: We fire the plum glaze on Monday." });
    let old = vault.create_meeting(serde_json::from_value(input).unwrap()).unwrap().id;
    let draft = json!({ "model": "a", "minutes": { "decisions": [{ "text": "Fire it", "quote": "We fire the plum glaze on Monday." }] } });
    vault.set_minutes_draft(&old, Some(serde_json::from_value(draft).unwrap())).unwrap();
    assert_eq!(server.json("GET", "meetings/mtg_hand/places", Value::Null).await["transcript"], false);
    // Any change writes the note anew, under headings.
    server.json("PATCH", "meetings/mtg_hand", json!({ "series": "Visits" })).await;

    server.json("PUT", "meetings/keep", json!({ "transcriptDays": 30, "confirmed": true })).await;
    server.voice.close();
    let server = serve(dir.path()).await;
    eventually("the transcript to be removed", || server.vault().meeting(&old).unwrap().transcript.starts_with("(The transcript was removed"));
    let hand = server.vault().meeting("mtg_hand").unwrap();
    assert!(std::fs::read_to_string(vault.root().join(&hand.path)).unwrap().contains("We walked round the kiln"), "{}", hand.transcript);
    for (path, held) in files(vault.root()) {
        let held = String::from_utf8_lossy(&held).into_owned();
        assert!(!held.contains("\"quote\":\"We fire"), "{}: {held}", path.display());
    }
    assert!(server.vault().minutes_draft(&old).is_none());
}

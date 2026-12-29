//! The note of a meeting is made by the program, over a real socket, with invented sound and a
//! stand-in for the model.

use crate::speech as common;

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::{SPEECH, eventually, tone};
use guard::policy::{Policy, set_for_test};
use local_brain_server::{AppState, build_router};
use reqwest::Client;
use serde_json::{Value, json};
use voice::{CancellationToken, Engine, Models, Options, Recognizer, Result, Span, Speaker, Voice};
use workspace_core::{MeetingRecord, WorkspaceVault};

/// Hears the same decision in every sentence.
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
        Ok(vec![Span { start: 0, end: audio.len() as u64 / 16, text: "Decision: We ship on Monday.".into() }])
    }
}

struct Server {
    base: String,
    voice: Arc<Voice>,
    vault: Arc<RwLock<WorkspaceVault>>,
    http: Client,
}

/// Mercury over the recordings and the folder in `dir`, as after a start.
async fn serve(dir: PathBuf) -> Server {
    let vault = WorkspaceVault::open_or_init(dir.join("vault"), "Test").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut state = AppState::new(vault, "local-brain".into(), base.clone());
    let voice = Voice::with(dir.join("voice"), Models::new(dir.join("models")), Arc::new(Says));
    state.voice = voice.clone();
    let vault = state.vault.clone();
    let router = build_router(state, None);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Server { base, voice, vault, http: Client::new() }
}

impl Server {
    async fn call(&self, method: &str, path: &str, body: impl Into<reqwest::Body>) -> (u16, Value) {
        let request = self.http.request(method.parse().unwrap(), format!("{}/api/{path}", self.base));
        let request = request.header("X-Mercury", "local").header("content-type", "application/json");
        let answer = request.body(body).send().await.unwrap();
        (answer.status().as_u16(), answer.json().await.unwrap_or(Value::Null))
    }

    fn notes(&self) -> Vec<MeetingRecord> {
        self.vault.read().unwrap().load_meetings()
    }

    /// A recording with one sentence in it, still running.
    fn record(&self, options: Options) -> String {
        let id = self.voice.meetings.start(Options { keep_audio: false, ..options }).unwrap().id;
        let said = [tone(16_000, 2.0, 0.2), tone(16_000, 3.0, 0.0)].concat();
        self.voice.meetings.append(&id, Speaker::You, SPEECH, &said, None).unwrap();
        id
    }

    fn recordings(&self) -> usize {
        self.voice.meetings.list().len()
    }
}

/// Long enough for the program to have made a note, if it were going to.
async fn a_moment() {
    tokio::time::sleep(Duration::from_millis(700)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recording_that_ends_with_nobody_connected_gets_exactly_one_note() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path().into()).await;
    let options = Options {
        title: "Weekly".into(),
        attendees: vec!["Alex".into(), "Sam".into()],
        department: Some("Operations".into()),
        consent: true,
        ..Options::default()
    };
    let id = server.record(options);
    server.voice.meetings.stop(&id).unwrap();
    eventually("the note", || !server.notes().is_empty() && server.recordings() == 0);

    let note = server.notes().remove(0);
    assert_eq!((note.title.as_str(), note.department.as_deref()), ("Weekly", Some("Operations")));
    assert!(note.attendees.starts_with(&["Alex".into(), "Sam".into()]), "{:?}", note.attendees);
    // The microphone alone hears a whole room, so nobody is named.
    assert_eq!(note.transcript, "[00:00] Decision: We ship on Monday.");
    assert_eq!(note.decisions, ["We ship on Monday."]);
    let spoken = server.vault.read().unwrap().spoken(&note.id).unwrap();
    assert_eq!((spoken.meta.source.as_str(), spoken.meta.consent_at.is_some(), spoken.lines.len()), ("mic", true, 1));

    // Stopping and asking again, as a window that comes late does.
    let _ = server.voice.meetings.stop(&id);
    let (status, answer) = server.call("POST", &format!("meetings/from-recording/{id}"), "").await;
    assert_eq!((status, answer["meeting"]["id"].as_str()), (200, Some(note.id.as_str())), "{answer}");
    server.voice.close();
    let again = serve(dir.path().into()).await;
    a_moment().await;
    assert_eq!(again.notes().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recording_cut_off_by_the_end_of_mercury_is_finished_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let server = serve(dir.path().into()).await;
        let id = server.record(Options::default());
        server.voice.close();
        eventually("the recording to be let go", || !server.voice.meetings.recording());
        assert!(server.notes().is_empty());
        id
    };
    let server = serve(dir.path().into()).await;
    eventually("the note", || !server.notes().is_empty() && server.recordings() == 0);
    let note = server.notes().remove(0);
    assert!(note.transcript.contains("Mercury closed during this recording"), "{}", note.transcript);
    assert!(!note.transcript.contains("unexpectedly"), "a quit the person chose looks the same: {}", note.transcript);
    assert!(note.transcript.contains("We ship on Monday."), "no words are lost: {}", note.transcript);
    assert_eq!(server.vault.read().unwrap().meeting_of_recording(&id).unwrap().id, note.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_recording_is_written_out_at_the_start_when_the_organization_has_turned_speech_off() {
    let dir = tempfile::tempdir().unwrap();
    {
        let server = serve(dir.path().into()).await;
        server.record(Options::default());
        server.voice.close();
        eventually("the recording to be let go", || !server.voice.meetings.recording());
    }
    let vault = WorkspaceVault::open_or_init(dir.path().join("vault"), "Test").unwrap();
    set_for_test(vault.root(), Policy { no_dictation: true, ..Policy::default() });
    let server = serve(dir.path().into()).await;
    a_moment().await;
    assert!(server.notes().is_empty(), "{:?}", server.notes());
    let left = server.voice.meetings.list();
    assert_eq!((left.len(), left[0].status), (1, voice::meeting::Status::Interrupted), "it waits under Unfinished recordings");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_time_without_a_microphone_is_in_the_note() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path().into()).await;
    let id = server.record(Options::default());
    let (status, _) = server.call("POST", &format!("voice/meetings/{id}/gap"), r#"{"seconds":45}"#).await;
    assert_eq!(status, 200);
    server.voice.meetings.stop(&id).unwrap();
    eventually("the note", || !server.notes().is_empty());
    let transcript = server.notes().remove(0).transcript;
    assert!(transcript.contains("there was no microphone for 45 seconds"), "{transcript}");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_folder_gets_nothing_of_a_recording() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path().into()).await;
    let id = server.record(Options::default());
    let other = WorkspaceVault::open_or_init(dir.path().join("other"), "Other").unwrap();
    let first = std::mem::replace(&mut *server.vault.write().unwrap(), other);
    server.voice.meetings.stop(&id).unwrap();
    eventually("the transcript", || server.voice.meetings.get(&id).is_ok_and(|(s, _)| s.status == voice::meeting::Status::Done));
    a_moment().await;
    assert!(server.notes().is_empty() && first.load_meetings().is_empty());
    let (status, answer) = server.call("POST", &format!("meetings/from-recording/{id}"), "").await;
    assert_eq!(status, 409, "{answer}");
    assert!(answer.to_string().contains("started in another vault folder"), "{answer}");
    assert_eq!(server.recordings(), 1, "it waits under Unfinished recordings");

    *server.vault.write().unwrap() = first;
    let (status, answer) = server.call("POST", &format!("meetings/from-recording/{id}"), "").await;
    assert_eq!((status, server.notes().len()), (200, 1), "{answer}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_words_of_a_word_transcript_are_read_and_saved_with_names_and_times() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path().into()).await;
    let paragraph = |name: &str, time: &str, said: &str| {
        format!("<w:p><w:r><w:t>{name}   {time}</w:t><w:br/><w:t>{said}</w:t></w:r></w:p>")
    };
    let document = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{}{}</w:body></w:document>"#,
        paragraph("Marc Dupont", "0:01", "We decided to ship in May."),
        paragraph("Sarah Cole", "3:12", "Sarah will send the plan."),
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(document.as_bytes()).unwrap();
    let docx = zip.finish().unwrap().into_inner();

    let (status, answer) = server.call("POST", "meetings/words", docx).await;
    assert_eq!(status, 200, "{answer}");
    let words = answer["text"].as_str().unwrap();
    let input = json!({ "title": "Teams", "transcript": words }).to_string();
    let (status, answer) = server.call("POST", "meetings", input).await;
    assert_eq!(status, 201, "{answer}");
    assert_eq!(
        answer["meeting"]["transcript"],
        "[00:01] Marc Dupont: We decided to ship in May.\n[03:12] Sarah Cole: Sarah will send the plan."
    );
}

struct Silent;

impl voice::recorder::Device for Silent {
    fn microphone(&self, _: voice::recorder::Sink) -> std::result::Result<voice::recorder::Capture, String> {
        Ok(Box::new(()))
    }
    fn computer(&self, _: voice::recorder::Sink) -> std::result::Result<voice::recorder::Capture, String> {
        Ok(Box::new(()))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_starts_and_stops_the_recording_mercury_makes_itself() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path().into()).await;
    let (status, before) = server.call("GET", "voice/recorder", "").await;
    assert_eq!((status, &before["available"], &before["meeting"]), (200, &json!(false), &Value::Null));
    server.voice.recorder.device_is(Arc::new(Silent));
    let (status, refused) = server.call("POST", "voice/recorder/start", "{}").await;
    assert!(status >= 400 && refused["detail"].as_str().unwrap().contains("Say that everyone"), "{status} {refused}");
    let (status, started) = server.call("POST", "voice/recorder/start", json!({ "consent": true }).to_string()).await;
    assert_eq!((status, &started["status"]), (200, &json!("recording")), "{started}");
    let (_, now) = server.call("GET", "voice/recorder", "").await;
    assert_eq!((&now["meeting"]["id"], &now["computer"]), (&started["id"], &json!(true)));
    assert_eq!(server.call("POST", "voice/recorder/pause", "").await.1["status"], "paused");
    assert_eq!(server.call("POST", "voice/recorder/resume", "").await.1["status"], "recording");
    assert_eq!(server.call("POST", "voice/recorder/stop", "").await.0, 200);
    assert_eq!(server.call("GET", "voice/recorder", "").await.1["meeting"], Value::Null);
    assert_eq!(server.call("POST", "voice/recorder/shout", "").await.0, 404);
    let plain = server.http.post(format!("{}/api/voice/recorder/start", server.base)).body("{}").send().await.unwrap();
    assert_eq!(plain.status().as_u16(), 403, "a page elsewhere cannot start one");
}

#[tokio::test(flavor = "multi_thread")]
async fn points_left_open_are_questions_and_an_invited_person_is_neither_attendee_nor_speaker() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(dir.path().into()).await;
    let invite = workspace_core::SourceText {
        title: "Weekly".into(),
        folder: "In".into(),
        body: format!("**Starts:** {}  \n**With:** Claire Dubois  \n", chrono::Utc::now().format("%Y-%m-%d")),
        tags: vec![],
        category: "calendar",
        created: None,
        updated: None,
    };
    workspace_core::save_account_items(&server.vault.read().unwrap(), "google_calendar", "Calendar", vec![("1".into(), "1".into(), invite)], &[]).unwrap();
    let (status, coming) = server.call("GET", "meetings/upcoming", "").await;
    assert_eq!((status, &coming["events"][0]["invited"]), (200, &json!(["Claire Dubois"])), "{coming}");

    let options = Options { title: "Weekly".into(), agenda: vec!["Budget".into(), " ".into()], consent: true, ..Options::default() };
    let id = server.record(options);
    server.voice.meetings.stop(&id).unwrap();
    eventually("the note", || !server.notes().is_empty() && server.recordings() == 0);
    let note = server.notes().remove(0);
    assert_eq!(note.questions, ["Budget"]);
    assert!(!note.attendees.iter().any(|a| a.contains("Claire")), "{:?}", note.attendees);
    let spoken = server.vault.read().unwrap().spoken(&note.id).unwrap();
    assert!(!spoken.meta.speakers.values().any(|who| who.contains("Claire")), "{:?}", spoken.meta.speakers);

    let file = |format: &str, transcript: bool| format!("meetings/{}/export?format={format}&transcript={transcript}", note.id);
    let decoded = |answer: &Value| STANDARD.decode(answer["data"].as_str().unwrap()).unwrap();
    let (status, plain) = server.call("GET", &file("md", false), "").await;
    let words = String::from_utf8(decoded(&plain)).unwrap();
    assert!(status == 200 && words.starts_with("# Weekly") && words.contains("- Budget") && !words.contains("## Transcript"), "{words}");
    assert!(plain["name"].as_str().unwrap().ends_with("Weekly.md"));
    let (_, full) = server.call("GET", &file("md", true), "").await;
    assert!(String::from_utf8(decoded(&full)).unwrap().contains("## Transcript"));
    for (format, start) in [("docx", &b"PK"[..]), ("pdf", &b"%PDF"[..])] {
        let (status, made) = server.call("GET", &file(format, false), "").await;
        assert!(status == 200 && decoded(&made).starts_with(start), "{format}: {status}");
    }
    assert_ne!(server.call("GET", &file("exe", false), "").await.0, 200);
    // No model is chosen, so there is nobody to word a brief with.
    let (status, answer) = server.call("POST", "meetings/brief-words", json!({"title": "Weekly", "lines": ["x"]}).to_string()).await;
    assert!(status != 200 && answer.to_string().contains("Choose a model"), "{status} {answer}");
}

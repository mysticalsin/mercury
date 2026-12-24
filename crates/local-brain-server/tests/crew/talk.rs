//! Talking, over the real routes, with a made-up microphone and voice.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crew_core::Config;
use guard::policy::{Policy, set_for_test};
use local_brain_server::crew::talk::{Device, Ears, Heard, Mouth, VoiceName};
use serde_json::{Value, json};

use crate::case::{Case, OWNER, Server, config, refused};

type Sink = Box<dyn Fn(Heard) + Send + Sync>;

#[derive(Default)]
struct Played {
    ears: Mutex<Option<Sink>>,
    said: Mutex<Vec<(String, String, u32)>>,
    missing: Mutex<Option<String>>,
    /// What the voice was told to do, and whether it is going.
    voice: Mutex<Vec<&'static str>>,
    going: std::sync::atomic::AtomicBool,
    /// Asked once since `say` and not speaking yet, as a voice of the Mac is for a moment.
    warming: std::sync::atomic::AtomicBool,
}

#[derive(Clone, Default)]
struct Speech(Arc<Played>);

struct Listening(Arc<Played>);
impl Ears for Listening {
    fn finish(&mut self) {}
}
impl Drop for Listening {
    fn drop(&mut self) {
        self.0.ears.lock().unwrap().take();
    }
}

struct Voice(Arc<Played>);
impl Mouth for Voice {
    fn say(&mut self, text: &str, voice: &str, speed: u32) {
        self.0.said.lock().unwrap().push((text.into(), voice.into(), speed));
        self.0.going.store(true, Ordering::Relaxed);
        self.0.warming.store(true, Ordering::Relaxed);
    }
    fn speaking(&mut self) -> bool {
        // A conversation is not held up by its own voice here.
        !self.0.warming.swap(false, Ordering::Relaxed) && self.0.going.load(Ordering::Relaxed) && self.0.ears.lock().unwrap().is_none()
    }
    fn pause(&mut self) {
        self.0.voice.lock().unwrap().push("pause");
    }
    fn resume(&mut self) {
        self.0.voice.lock().unwrap().push("resume");
    }
    fn stop(&mut self) {
        self.0.voice.lock().unwrap().push("stop");
        self.0.going.store(false, Ordering::Relaxed);
    }
}

impl Device for Speech {
    fn languages(&self) -> Vec<String> {
        vec!["en-US".into()]
    }
    fn voices(&self) -> Vec<VoiceName> {
        vec![VoiceName { id: "test.voice".into(), name: "Test".into(), language: "en-US".into() }]
    }
    fn ready(&self, _: &str) -> Result<(), String> {
        self.0.missing.lock().unwrap().clone().map_or(Ok(()), Err)
    }
    fn listen(&self, _: &str, heard: Sink) -> Result<Box<dyn Ears>, String> {
        *self.0.ears.lock().unwrap() = Some(heard);
        Ok(Box::new(Listening(self.0.clone())))
    }
    fn mouth(&self) -> Result<Box<dyn Mouth>, String> {
        Ok(Box::new(Voice(self.0.clone())))
    }
}

async fn until(what: impl Fn() -> bool) {
    let by = Instant::now() + Duration::from_secs(20);
    while !what() {
        assert!(Instant::now() < by, "it did not happen");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn main_chat(me: &Server, wid: &str) -> String {
    let workspace = me.get(&format!("/api/w/{wid}")).await;
    let entries = workspace["entries"].as_array().unwrap();
    let lead = entries.iter().find(|e| e["kind"] == "agent" && e["lead"] == true).unwrap();
    let chat = entries.iter().find(|e| e["kind"] == "thread" && e["target"] == lead["id"]).unwrap();
    chat["id"].as_str().unwrap().to_string()
}

async fn runs(me: &Server, wid: &str) -> Vec<Value> {
    let workspace = me.get(&format!("/api/w/{wid}")).await;
    workspace["entries"].as_array().unwrap().iter().filter(|e| e["kind"] == "job").cloned().collect()
}

#[tokio::test]
async fn without_the_mac_app_talking_says_so() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let shown = me.get(&format!("/api/talk?workspace={wid}")).await;
    assert_eq!(shown["supported"], false);
    let thread = main_chat(&me, &wid).await;
    let reply = me.try_post("/api/talk/start", json!({"workspace": wid, "thread": thread})).await;
    assert_eq!(refused(reply, 422).await, "Talking needs Mercury for Mac.");
}

#[tokio::test]
async fn a_language_without_an_on_device_model_never_opens_the_microphone() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let speech = Speech::default();
    *speech.0.missing.lock().unwrap() = Some("This Mac cannot understand it by itself.".into());
    me.state.talk.connect(Arc::new(speech.clone()));
    let thread = main_chat(&me, &wid).await;
    let reply = me.try_post("/api/talk/start", json!({"workspace": wid, "thread": thread})).await;
    assert_eq!(refused(reply, 422).await, "This Mac cannot understand it by itself.");
    assert!(speech.0.ears.lock().unwrap().is_none());
}

#[tokio::test]
async fn spoken_words_become_a_chat_message_and_the_reply_is_read_in_the_chosen_voice() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let speech = Speech::default();
    me.state.talk.connect(Arc::new(speech.clone()));
    let values = json!({"talkVoice": "test.voice", "talkSpeed": 120});
    me.act(&wid, "settings", json!({"group": "personal", "values": values})).await;
    let thread = main_chat(&me, &wid).await;
    let shown = me.post("/api/talk/start", json!({"workspace": wid, "thread": thread})).await;
    assert_eq!(me.get(&format!("/api/talk?workspace={wid}")).await["state"]["live"], true, "{shown}");

    let words = Heard::Words { utterance: 0, text: "What is due today?".into(), last: true, sure: 0.9 };
    (speech.0.ears.lock().unwrap().as_ref().unwrap())(words);
    let mut sent = vec![];
    let by = Instant::now() + Duration::from_secs(20);
    while sent.is_empty() {
        assert!(Instant::now() < by, "nothing was sent");
        sent = runs(&me, &wid).await;
    }
    assert_eq!((sent[0]["prompt"].as_str(), sent[0]["thread"].as_str()), (Some("What is due today?"), Some(&*thread)));

    let run = sent[0]["id"].as_str().unwrap().to_string();
    case.open(&wid, crate::case::OWNER, |ctx| {
        let mut job = ctx.get(&run, "job")?;
        crew_core::jobs::finish(ctx, &mut job, "completed", "Two things are due.")
    });
    // The write went through another store, so the running one is told as a real worker would.
    me.state.store.events.send(crew_core::Event::Revision { workspace: String::new(), only: None }).unwrap();
    until(|| !speech.0.said.lock().unwrap().is_empty()).await;
    assert_eq!(speech.0.said.lock().unwrap()[0], ("Two things are due.".into(), "test.voice".into(), 120));

    me.post("/api/talk/end", json!({})).await;
    until(|| speech.0.ears.lock().unwrap().is_none()).await;
    assert_eq!(me.post("/api/talk/send", json!({})).await["live"], false);
}

#[tokio::test]
async fn the_organisation_can_switch_talking_off() {
    let (case, vault) = (Case::new(), tempfile::tempdir().unwrap());
    let me = case.serve_with(Config { vault: Some(vault.path().into()), ..config(OWNER) }, 0, None).await;
    let made = me.post("/api/workspaces", json!({"name": "Studio"})).await;
    let wid = made["id"].as_str().unwrap().to_string();
    let speech = Speech::default();
    me.state.talk.connect(Arc::new(speech.clone()));
    let start = json!({"workspace": wid, "thread": main_chat(&me, &wid).await});

    // Switched off during a conversation: the microphone is let go.
    me.post("/api/talk/start", start.clone()).await;
    assert!(speech.0.ears.lock().unwrap().is_some());
    set_for_test(vault.path(), Policy { no_dictation: true, ..Policy::default() });
    until(|| speech.0.ears.lock().unwrap().is_none()).await;

    let why = refused(me.try_post("/api/talk/start", start).await, 403).await;
    assert!(why.contains("organisation"), "{why}");
    assert!(speech.0.ears.lock().unwrap().is_none());
    let shown = me.get(&format!("/api/talk?workspace={wid}")).await;
    assert_eq!(shown["why"], why, "{shown}");
}

#[tokio::test]
async fn the_talk_key_is_only_taken_when_there_is_something_to_send() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    let speech = Speech::default();
    me.state.talk.connect(Arc::new(speech.clone()));
    let thread = main_chat(&me, &wid).await;
    me.post("/api/talk/start", json!({"workspace": wid, "thread": thread})).await;
    assert!(!me.state.talk.press(), "nothing is heard yet");
    let words = Heard::Words { utterance: 0, text: "call the bank".into(), last: false, sure: 0.0 };
    (speech.0.ears.lock().unwrap().as_ref().unwrap())(words);
    let by = Instant::now() + Duration::from_secs(20);
    while !me.state.talk.press() {
        assert!(Instant::now() < by, "the press was never taken");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    me.post("/api/talk/end", json!({})).await;
}

#[tokio::test]
async fn a_note_is_read_aloud_with_pause_and_stop_and_stop_is_silent_at_once() {
    let case = Case::new();
    let (me, wid) = case.studio().await;
    assert_eq!(me.get("/api/talk/read").await["available"], false);
    let speech = Speech::default();
    me.state.talk.connect(Arc::new(speech.clone()));
    me.act(&wid, "settings", json!({"group": "personal", "values": {"talkVoice": "test.voice", "talkSpeed": 120}})).await;

    let read = |step: &str| me.post("/api/talk/read", json!({"step": step, "text": "## Plan\nSee [the list](https://example.invalid). Ship it."}));
    let started = read("start").await;
    assert_eq!((&started["reading"], &started["paused"]), (&json!(true), &json!(false)), "{started}");
    assert_eq!(speech.0.said.lock().unwrap()[0], ("Plan See the list. Ship it.".into(), "test.voice".into(), 120));
    assert_eq!(read("pause").await["paused"], true);
    assert_eq!(read("resume").await["paused"], false);
    let stopped = read("stop").await;
    // Told to stop before the answer came back.
    assert_eq!(*speech.0.voice.lock().unwrap(), ["pause", "resume", "stop"]);
    assert_eq!(stopped["reading"], false);

    // A voice that has said everything is let go.
    read("start").await;
    assert_eq!(me.get("/api/talk/read").await["reading"], true);
    speech.0.going.store(false, Ordering::Relaxed);
    assert_eq!(me.get("/api/talk/read").await["reading"], false);
    // One that never starts is let go after about a second.
    read("start").await;
    speech.0.going.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(me.get("/api/talk/read").await["reading"], false);
    let empty = me.try_post("/api/talk/read", json!({"step": "start", "text": "```\ncode\n```"})).await;
    assert_eq!(refused(empty, 422).await, "There is nothing here to read aloud.");
}

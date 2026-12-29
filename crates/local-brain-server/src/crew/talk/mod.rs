//! Talking with Mercury. The microphone and the voice belong to the app around this server, which
//! connects them as a [`Device`]. What is heard becomes a message in the lead agent's chat, sent the
//! way a typed one is, so permissions, cards and the record are the same. No audio is kept here.

mod reading;
mod session;
mod speakable;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use crew_core::{Event, Store, execute, require, settings};
use guard::policy::Policy;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub use session::Heard;
use session::{Session, World};

use super::{Body, CrewState, Part, Reply};

/// A running microphone. Dropping it releases the microphone.
pub trait Ears: Send {
    /// Ends the message being heard. Its last words still arrive, and the next message starts.
    fn finish(&mut self);
}

/// A voice of this computer.
pub trait Mouth: Send {
    /// `voice` is empty for the usual one. `speed` is in percent of the usual pace.
    fn say(&mut self, text: &str, voice: &str, speed: u32);
    fn speaking(&mut self) -> bool;
    /// Holds the voice where it is, until [`Mouth::resume`].
    fn pause(&mut self);
    fn resume(&mut self);
    fn stop(&mut self);
}

#[derive(Clone, Debug, Serialize)]
pub struct VoiceName {
    pub id: String,
    pub name: String,
    pub language: String,
}

/// Speech of the computer. Nothing here may send audio or words anywhere.
pub trait Device: Send + Sync {
    /// Languages this computer may understand by itself.
    fn languages(&self) -> Vec<String>;
    fn voices(&self) -> Vec<VoiceName>;
    /// Whether `language` can be understood on this computer. Asks the person nothing.
    fn ready(&self, language: &str) -> Result<(), String>;
    /// Asks for the permissions if need be, then delivers what is heard.
    fn listen(&self, language: &str, heard: Box<dyn Fn(Heard) + Send + Sync>) -> Result<Box<dyn Ears>, String>;
    fn mouth(&self) -> Result<Box<dyn Mouth>, String>;
    /// A conversation started or ended.
    fn live(&self, _on: bool) {}
}

enum Message {
    Heard(Heard),
    Press,
    Mute(bool),
    Quiet,
    Held(u32, bool),
    Cancel(String),
    End,
}

#[derive(Default)]
pub struct Talk {
    device: OnceLock<Arc<dyn Device>>,
    /// The way to the conversation that is going on.
    live: Mutex<Option<Sender<Message>>>,
    view: Mutex<Option<Value>>,
    sample: Mutex<Option<Box<dyn Mouth>>>,
    reading: reading::Reader,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

const NO_DEVICE: &str = "Talking needs Mercury for Mac.";

/// Talking is dictation, so an organization that switched that off has switched this off too.
fn allowed(store: &Store) -> Result<(), String> {
    Policy::current(store.config.root().as_deref()).dictation().map_err(|refused| refused.message)
}

impl Talk {
    pub fn connect(&self, device: Arc<dyn Device>) {
        let _ = self.device.set(device);
    }

    fn device(&self) -> crew_core::Result<&Arc<dyn Device>> {
        self.device.get().ok_or_else(|| crew_core::Error::new(422, NO_DEVICE))
    }

    fn view(&self) -> Value {
        lock(&self.view).clone().unwrap_or_else(|| json!({"live": false}))
    }

    fn tell(&self, message: Message) -> bool {
        lock(&self.live).as_ref().is_some_and(|live| live.send(message).is_ok())
    }

    /// The talk key was pressed. `true` when a conversation took it, which it does only while there is
    /// something to send. Never waits for a conversation to start.
    pub fn press(&self) -> bool {
        match self.live.try_lock() {
            Ok(live) => live.as_ref().is_some_and(|live| {
                let view = self.view();
                let said = view["sending"] == true || view["heard"].as_str().is_some_and(|heard| !heard.is_empty());
                said && live.send(Message::Press).is_ok()
            }),
            // One is just starting.
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Poisoned(_)) => false,
        }
    }

    fn start(self: &Arc<Self>, chat: Chat, closing: CancellationToken) -> crew_core::Result<()> {
        let device = self.device()?.clone();
        let mut live = lock(&self.live);
        if live.is_some() {
            return Ok(());
        }
        lock(&self.sample).take();
        // It would be heard as the person's own words.
        self.reading.stop();
        allowed(&chat.store).map_err(|why| crew_core::Error::new(403, why))?;
        device.ready(&chat.setting("talkLanguage")?).map_err(|why| crew_core::Error::new(422, why))?;
        let (to, from) = mpsc::channel();
        let (started, start) = mpsc::channel();
        let (talk, heard) = (self.clone(), to.clone());
        std::thread::spawn(move || {
            let events = chat.store.events.subscribe();
            let mouth = match device.mouth() {
                Ok(mouth) => mouth,
                Err(why) => return drop(started.send(Err(why))),
            };
            let mut room = Room { device: device.clone(), chat, heard, ears: None, mouth };
            device.live(true);
            let session = Session::start(&mut room, 0);
            match session {
                Ok(session) => {
                    // Before the answer, so that it already shows a live conversation.
                    talk.publish(&room.chat.store, &room.chat.actor, session.view());
                    let _ = started.send(Ok(()));
                    drive(&talk, session, &mut room, &from, events, &closing);
                }
                Err(why) => drop(started.send(Err(why))),
            }
            room.deafen();
            room.hush();
            device.live(false);
        });
        let ended = || "Talking could not start.".to_string();
        start.recv().unwrap_or_else(|_| Err(ended())).map_err(|why| crew_core::Error::new(422, why))?;
        *live = Some(to);
        Ok(())
    }

    fn publish(&self, store: &Store, owner: &str, view: Value) {
        let mut last = lock(&self.view);
        if last.as_ref() == Some(&view) {
            return;
        }
        let _ = store.events.send(Event::Talk { owner: owner.into(), state: view.to_string() });
        *last = Some(view);
    }
}

/// The lead agent's chat, as this member.
struct Chat {
    store: Arc<Store>,
    actor: String,
    workspace: String,
    thread: String,
}

impl Chat {
    fn setting(&self, key: &str) -> crew_core::Result<String> {
        self.store.view(&self.workspace, &self.actor, |ctx| {
            let value = settings::personal(ctx)?.remove(key).unwrap_or_default();
            Ok(value.as_str().map_or_else(|| value.to_string(), str::to_string))
        })
    }

    fn send(&self, words: &str) -> crew_core::Result<String> {
        self.store.edit(&self.workspace, &self.actor, |ctx| {
            let run = execute(ctx, "job.send", json!({"thread": self.thread, "prompt": words}))?;
            Ok(run["id"].as_str().unwrap_or_default().to_string())
        })
    }

    fn cancel(&self, run: &str) -> crew_core::Result<()> {
        self.store.edit(&self.workspace, &self.actor, |ctx| {
            let job = ctx.get(run, "job")?;
            execute(ctx, "job.stop", json!({"id": job.id, "version": job.version})).map(drop)
        })
    }

    fn status(&self, run: &str) -> crew_core::Result<(String, String)> {
        self.store.view(&self.workspace, &self.actor, |ctx| {
            let job = ctx.get(run, "job")?;
            Ok((job.text("status").to_string(), job.text("result").to_string()))
        })
    }
}

struct Room {
    device: Arc<dyn Device>,
    chat: Chat,
    heard: Sender<Message>,
    ears: Option<Box<dyn Ears>>,
    mouth: Box<dyn Mouth>,
}

impl World for Room {
    fn listen(&mut self) -> Result<(), String> {
        allowed(&self.chat.store)?;
        let language = self.chat.setting("talkLanguage").map_err(|error| error.message)?;
        let heard = Mutex::new(self.heard.clone());
        let deliver = move |words| drop(lock(&heard).send(Message::Heard(words)));
        self.ears = Some(self.device.listen(&language, Box::new(deliver))?);
        Ok(())
    }

    fn deafen(&mut self) {
        self.ears = None;
    }

    fn finish(&mut self) {
        if let Some(ears) = &mut self.ears {
            ears.finish();
        }
    }

    // Read at every sentence, so that a change applies at the next pause.
    fn say(&mut self, sentence: &str) {
        let voice = self.chat.setting("talkVoice").unwrap_or_default();
        let speed = self.chat.setting("talkSpeed").ok().and_then(|speed| speed.parse().ok()).unwrap_or(100);
        self.mouth.say(sentence, &voice, speed);
    }

    fn speaking(&mut self) -> bool {
        self.mouth.speaking()
    }

    fn hush(&mut self) {
        self.mouth.stop();
    }

    fn send(&mut self, words: &str) -> Result<String, String> {
        allowed(&self.chat.store)?;
        self.chat.send(words).map_err(|error| error.message)
    }

    fn cancel(&mut self, run: &str) -> Result<(), String> {
        self.chat.cancel(run).map_err(|error| error.message)
    }
}

/// Runs one conversation until it ends. Only then is this thread busy at all.
fn drive(
    talk: &Talk,
    mut session: Session,
    room: &mut Room,
    messages: &Receiver<Message>,
    mut events: tokio::sync::broadcast::Receiver<Event>,
    closing: &CancellationToken,
) {
    use tokio::sync::broadcast::error::TryRecvError;

    let started = Instant::now();
    let now = || started.elapsed().as_millis() as u64;
    let (store, actor) = (room.chat.store.clone(), room.chat.actor.clone());
    let mut looked = 0;
    loop {
        let mut message = match messages.recv_timeout(Duration::from_millis(100)) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let mut over = closing.is_cancelled();
        while let Some(next) = message.take() {
            match next {
                Message::Heard(words) => session.heard(room, words, now()),
                Message::Press => session.press(room, now()),
                Message::Mute(muted) => session.mute(room, muted, now()),
                Message::Quiet => session.quiet(room),
                Message::Held(id, send) => session.held(room, id, send, now()),
                Message::Cancel(run) => session.cancel(room, &run),
                Message::End => over = true,
            }
            message = messages.try_recv().ok();
        }
        // Another member's words never reach this voice.
        let mut changed = now().saturating_sub(looked) > 2_000;
        loop {
            match events.try_recv() {
                Ok(Event::Delta { owner, job, thinking: false, text, .. }) if owner == actor => {
                    session.delta(&job, &text);
                }
                Ok(Event::Revision { .. }) | Err(TryRecvError::Lagged(_)) => changed = true,
                Ok(_) => {}
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
        if changed {
            looked = now();
            // The organization's rule applies at once, to a conversation that is going on too.
            over |= allowed(&store).is_err();
            for run in session.following() {
                match room.chat.status(&run) {
                    Ok((status, result)) => session.status(&run, &status, &result),
                    // Gone, or this session is over.
                    Err(error) => over |= error.status == 410,
                }
            }
        }
        if over || !session.tick(room, now()) {
            break;
        }
        talk.publish(&store, &actor, session.view());
    }
    // Forgotten before the windows hear of it, so that the next press starts afresh. `start` still
    // holds the lock when a conversation ends at once, so this waits for it.
    *lock(&talk.live) = None;
    talk.publish(&store, &actor, json!({"live": false}));
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Where {
    workspace: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    workspace: String,
    thread: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mute {
    muted: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Held {
    id: u32,
    send: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    run: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    workspace: String,
}

pub fn routes() -> Router<CrewState> {
    Router::new()
        .route("/api/talk", get(show))
        .route("/api/talk/start", post(start))
        .route("/api/talk/send", post(send))
        .route("/api/talk/mute", post(mute))
        .route("/api/talk/quiet", post(quiet))
        .route("/api/talk/held", post(held))
        .route("/api/talk/cancel", post(cancel))
        .route("/api/talk/end", post(end))
        .route("/api/talk/sample", post(sample))
        .route("/api/talk/read", get(reading::show).post(reading::change))
}

async fn show(State(state): State<CrewState>, Part(Query(at)): Part<Query<Where>>) -> Reply {
    state
        .run(move |s| {
            let chat = Chat { store: s.store.clone(), actor: s.actor.clone(), workspace: at.workspace, thread: String::new() };
            let language = chat.setting("talkLanguage")?;
            let Ok(device) = s.talk.device() else {
                return Ok(Json(json!({"supported": false, "why": NO_DEVICE, "state": s.talk.view()})));
            };
            let why = allowed(&s.store).err().or_else(|| device.ready(&language).err());
            Ok(Json(json!({
                "supported": true, "why": why, "languages": device.languages(), "voices": device.voices(),
                "state": s.talk.view(),
            })))
        })
        .await
}

async fn start(State(state): State<CrewState>, Body(at): Body<Start>) -> Reply {
    state
        .run(move |s| {
            s.store.view(&at.workspace, &s.actor, |ctx| {
                let thread = ctx.get(&at.thread, "thread")?;
                require(thread.text("type") == "main", 422, "Talk in the main chat.")
            })?;
            let chat = Chat { store: s.store.clone(), actor: s.actor.clone(), workspace: at.workspace, thread: at.thread };
            s.talk.start(chat, s.closing.clone())?;
            Ok(Json(s.talk.view()))
        })
        .await
}

async fn send(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    Ok(Json(json!({"live": state.talk.press()})))
}

/// Passes one thing on to the conversation.
async fn pass(state: CrewState, message: Message) -> Reply {
    state.run(|s| Ok(Json(json!({"live": s.talk.tell(message)})))).await
}

async fn mute(State(state): State<CrewState>, Body(p): Body<Mute>) -> Reply {
    pass(state, Message::Mute(p.muted)).await
}

async fn quiet(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    pass(state, Message::Quiet).await
}

async fn held(State(state): State<CrewState>, Body(p): Body<Held>) -> Reply {
    pass(state, Message::Held(p.id, p.send)).await
}

async fn cancel(State(state): State<CrewState>, Body(p): Body<Cancel>) -> Reply {
    pass(state, Message::Cancel(p.run)).await
}

async fn end(State(state): State<CrewState>, Body(_): Body<Nothing>) -> Reply {
    pass(state, Message::End).await
}

/// Reads one line in the chosen voice and speed.
async fn sample(State(state): State<CrewState>, Body(p): Body<Sample>) -> Reply {
    state
        .run(move |s| {
            let chat = Chat { store: s.store.clone(), actor: s.actor.clone(), workspace: p.workspace, thread: String::new() };
            let (voice, speed) = (chat.setting("talkVoice")?, chat.setting("talkSpeed")?);
            let device = s.talk.device()?;
            let mut held = lock(&s.talk.sample);
            if held.is_none() {
                *held = Some(device.mouth().map_err(|why| crew_core::Error::new(422, why))?);
            }
            if let Some(mouth) = held.as_mut() {
                mouth.stop();
                mouth.say("This is how I will sound when I answer you.", &voice, speed.parse().unwrap_or(100));
            }
            Ok(Json(json!({})))
        })
        .await
}

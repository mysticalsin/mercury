//! One spoken conversation, as rules alone: what is sent, what waits, what is read aloud and when it ends.
//! The microphone, the voice and the chat are behind [`World`], so the tests play all three.

use std::collections::VecDeque;

use serde_json::{Value, json};

use super::speakable::sentences;

/// Silence after which what was heard counts as one message.
pub const PAUSE: u64 = 1_500;
/// How long the recogniser may take over its last word on a message.
const LAST_WORD: u64 = 2_000;
/// A conversation in which nothing is said for this long ends.
pub const SILENT: u64 = 4 * 60_000;
const HELD_FOR: u64 = 10 * 60_000;
/// Characters of one reply that are read before the rest is left to the chat.
const SPOKEN: usize = 500;
/// Below this the recogniser is guessing. Zero means it did not say.
const SURE: f32 = 0.4;
const AT_ONCE: usize = 2;
const REST: &str = "The rest is in the chat.";

/// What the microphone delivers. Each message being heard has a number, counting up from zero.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Words { utterance: u32, text: String, last: bool, sure: f32 },
    /// How loud it is, from 0 to 1.
    Level(f32),
    /// The recogniser gave up on a message.
    Failed { utterance: u32, why: String },
    /// The microphone changed: nothing more arrives from the one that was opened.
    Lost,
}

pub trait World {
    fn listen(&mut self) -> Result<(), String>;
    fn deafen(&mut self);
    /// Ends the message being heard. Its last words still arrive, and the next message starts.
    fn finish(&mut self);
    fn say(&mut self, sentence: &str);
    fn speaking(&mut self) -> bool;
    fn hush(&mut self);
    /// Sends a message to the lead agent's chat, as a typed one is sent. Returns the run.
    fn send(&mut self, words: &str) -> Result<String, String>;
    fn cancel(&mut self, run: &str) -> Result<(), String>;
}

struct Request {
    run: String,
    words: String,
    status: String,
    /// The reply as far as it was streamed.
    reply: String,
    /// Sentences already queued or left out on purpose.
    said: Vec<String>,
    length: usize,
    /// The person stopped the voice, or the reply got too long to read.
    quiet: bool,
    waiting_told: bool,
}

impl Request {
    fn active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "running")
    }

    fn ended(&self) -> bool {
        matches!(self.status.as_str(), "completed" | "failed" | "cancelled" | "denied")
    }
}

struct Held {
    id: u32,
    words: String,
    why: &'static str,
    at: u64,
}

#[derive(Default)]
pub struct Session {
    muted: bool,
    /// The message being heard now, and when it last grew.
    heard: String,
    heard_at: u64,
    utterance: u32,
    /// Messages before this one are over.
    floor: u32,
    /// A message that was ended and waits for its last words.
    ending: VecDeque<(u32, String, u64)>,
    queue: VecDeque<(Option<String>, String)>,
    saying: String,
    said_at: u64,
    /// What Mercury said lately, so that hearing itself is not taken for the person.
    echoes: VecDeque<String>,
    /// The last time its voice was going.
    voiced_at: u64,
    requests: Vec<Request>,
    held: Vec<Held>,
    next_held: u32,
    level: f32,
    error: String,
    note: &'static str,
    told_cancel: bool,
    /// The last time anybody said anything.
    stirred: u64,
    failures: u32,
}

fn plain(text: &str) -> String {
    let kept: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

enum Command {
    Quiet,
    Cancel,
}

fn command(words: &str) -> Option<Command> {
    match plain(words).as_str() {
        "stop" | "stop talking" | "hold on" => Some(Command::Quiet),
        "cancel that" => Some(Command::Cancel),
        _ => None,
    }
}

impl Session {
    pub fn start(world: &mut impl World, now: u64) -> Result<Self, String> {
        world.listen()?;
        Ok(Self { stirred: now, ..Self::default() })
    }

    /// Whether these words are Mercury's own, picked up by the microphone.
    fn echo(&self, words: &str) -> bool {
        let heard = plain(words);
        if heard.is_empty() {
            return false;
        }
        let said: Vec<&str> = self.echoes.iter().map(String::as_str).collect();
        let said = format!(" {} ", said.join(" "));
        let count = heard.split(' ').count();
        let found = heard.split(' ').filter(|word| said.contains(&format!(" {word} "))).count();
        said.contains(&format!(" {heard} ")) || (count >= 4 && found * 5 >= count * 4)
    }

    pub fn heard(&mut self, world: &mut impl World, event: Heard, now: u64) {
        if self.muted {
            return;
        }
        match event {
            Heard::Lost => {
                self.stop_hearing(world, "The microphone changed before it was sent.", now);
                self.error = "The microphone changed. Press Unmute to use the new one.".into();
            }
            Heard::Level(level) => self.level = level.clamp(0.0, 1.0),
            Heard::Failed { utterance, why } => {
                if let Some(at) = self.ending.iter().position(|(number, ..)| *number == utterance) {
                    let (_, words, _) = self.ending.remove(at).expect("present");
                    self.deliver(world, &words, 0.0, now);
                } else if utterance >= self.floor {
                    // A quiet stretch ends a request with an error. Only a run of them means trouble.
                    self.failures += 1;
                    if self.failures > 5 {
                        self.error = why;
                        self.muted = true;
                        world.deafen();
                    } else {
                        self.close(world, utterance, now);
                    }
                }
            }
            Heard::Words { utterance, text, last, sure } => {
                let text = text.trim().to_string();
                if let Some(at) = self.ending.iter().position(|(number, ..)| *number == utterance) {
                    if last {
                        let (_, before, _) = self.ending.remove(at).expect("present");
                        self.deliver(world, if text.is_empty() { &before } else { &text }, sure, now);
                    }
                    return;
                }
                if utterance < self.floor {
                    return;
                }
                self.failures = 0;
                self.utterance = utterance;
                if last {
                    // The recogniser ended the message itself.
                    let words = if text.is_empty() { self.heard.clone() } else { text };
                    self.close(world, utterance, now);
                    self.ending.pop_back();
                    self.deliver(world, &words, sure, now);
                } else if !text.is_empty() && text != self.heard {
                    self.heard = text;
                    self.heard_at = now;
                    self.stirred = now;
                    let interrupts = command(&self.heard).is_some() || self.heard.split_whitespace().count() > 1;
                    if !self.saying.is_empty() && interrupts && !self.echo(&self.heard) {
                        self.quiet(world);
                    }
                }
            }
        }
    }

    fn close(&mut self, world: &mut impl World, utterance: u32, now: u64) {
        self.floor = utterance + 1;
        self.ending.push_back((utterance, std::mem::take(&mut self.heard), now));
        world.finish();
    }

    /// The talk key was pressed again: what was heard so far is the message.
    pub fn press(&mut self, world: &mut impl World, now: u64) {
        if !self.heard.is_empty() {
            self.close(world, self.utterance, now);
        }
    }

    fn deliver(&mut self, world: &mut impl World, words: &str, sure: f32, now: u64) {
        let words = words.trim();
        if words.is_empty() {
            return;
        }
        self.stirred = now;
        if self.echo(words) {
            return self.hold(words, "It sounded like my own voice.", now);
        }
        match command(words) {
            Some(Command::Quiet) => return self.quiet(world),
            Some(Command::Cancel) => {
                self.quiet(world);
                let run = self.requests.iter().rev().find(|r| !r.ended()).map(|r| r.run.clone());
                return match run {
                    Some(run) => self.cancel(world, &run),
                    None => self.queue.push_back((None, "There is nothing to cancel.".into())),
                };
            }
            None => {}
        }
        if sure > 0.0 && sure < SURE {
            return self.hold(words, "I am not sure I heard this right.", now);
        }
        self.send(world, words, now);
    }

    fn send(&mut self, world: &mut impl World, words: &str, now: u64) {
        if self.requests.iter().filter(|r| r.active()).count() >= AT_ONCE {
            self.queue.push_back((None, "Please wait. I am already working on two things.".into()));
            return self.hold(words, "Two requests are already running.", now);
        }
        match world.send(words) {
            Ok(run) => {
                self.error.clear();
                self.requests.push(Request {
                    run,
                    words: words.into(),
                    status: "queued".into(),
                    reply: String::new(),
                    said: Vec::new(),
                    length: 0,
                    quiet: false,
                    waiting_told: false,
                });
                if !self.told_cancel && self.requests.iter().filter(|r| r.active()).count() == AT_ONCE {
                    self.told_cancel = true;
                    self.note = "Say “cancel that” to stop the newest request.";
                }
            }
            Err(why) => {
                self.error = why;
                self.hold(words, "It could not be sent.", now);
            }
        }
    }

    fn hold(&mut self, words: &str, why: &'static str, now: u64) {
        self.next_held += 1;
        self.held.push(Held { id: self.next_held, words: words.into(), why, at: now });
        if self.held.len() > 4 {
            self.held.remove(0);
        }
    }

    /// Send or dismiss what was not sent.
    pub fn held(&mut self, world: &mut impl World, id: u32, send: bool, now: u64) {
        let Some(at) = self.held.iter().position(|held| held.id == id) else { return };
        let held = self.held.remove(at);
        if send {
            self.stirred = now;
            self.send(world, &held.words, now);
        }
    }

    pub fn cancel(&mut self, world: &mut impl World, run: &str) {
        let Some(request) = self.requests.iter_mut().find(|r| r.run == run && !r.ended()) else { return };
        request.quiet = true;
        match world.cancel(run) {
            Ok(()) => {
                request.status = "cancelled".into();
                self.queue.push_back((None, "Cancelled.".into()));
            }
            Err(why) => self.error = why,
        }
        self.queue.retain(|(of, _)| of.as_deref() != Some(run));
    }

    /// Stops the voice. Replies that are being read stay in the chat.
    pub fn quiet(&mut self, world: &mut impl World) {
        world.hush();
        for (run, _) in self.queue.drain(..) {
            if let Some(request) = self.requests.iter_mut().find(|r| Some(&r.run) == run.as_ref()) {
                request.quiet = true;
            }
        }
        if !self.saying.is_empty() {
            self.saying.clear();
            for request in self.requests.iter_mut().filter(|r| !r.said.is_empty()) {
                request.quiet = true;
            }
        }
    }

    pub fn mute(&mut self, world: &mut impl World, muted: bool, now: u64) {
        if muted {
            return self.stop_hearing(world, "You muted before it was sent.", now);
        }
        if self.muted {
            if let Err(why) = world.listen() {
                // Still muted, and the button says so, so the person can try again.
                self.error = why;
                return;
            }
            self.floor = 0;
            self.utterance = 0;
            self.failures = 0;
            self.note = "";
        }
        self.settle(false, now);
    }

    fn stop_hearing(&mut self, world: &mut impl World, unsent_why: &'static str, now: u64) {
        world.deafen();
        // What was said and not sent yet waits, so that nothing is lost without a trace.
        let unsent: Vec<String> = self.ending.drain(..).map(|(_, words, _)| words).chain([std::mem::take(&mut self.heard)]).collect();
        for words in unsent.iter().filter(|words| !words.is_empty() && command(words).is_none()) {
            let why = if self.echo(words) { "It sounded like my own voice." } else { unsent_why };
            self.hold(words, why, now);
        }
        self.settle(true, now);
    }

    fn settle(&mut self, muted: bool, now: u64) {
        self.muted = muted;
        self.error.clear();
        self.heard.clear();
        self.ending.clear();
        self.level = 0.0;
        self.stirred = now;
    }

    /// More of a reply, as the model writes it.
    pub fn delta(&mut self, run: &str, text: &str) {
        let Some(request) = self.requests.iter_mut().find(|r| r.run == run && !r.ended()) else { return };
        request.reply.push_str(text);
        read_out(&mut self.queue, request, &sentences(&request.reply, false));
    }

    /// Where a run stands now.
    pub fn status(&mut self, run: &str, status: &str, result: &str) {
        let Some(request) = self.requests.iter_mut().find(|r| r.run == run) else { return };
        if request.status == status || request.ended() {
            return;
        }
        request.status = status.into();
        let tell = |queue: &mut VecDeque<(Option<String>, String)>, text: &str| {
            queue.push_back((Some(run.into()), text.into()));
        };
        match status {
            "completed" => read_out(&mut self.queue, request, &sentences(result, true)),
            // An approval is never given by voice: the card in the chat is the only place.
            "waiting" if !request.waiting_told => {
                request.waiting_told = true;
                tell(&mut self.queue, "I need your answer for that. It is waiting in the chat.");
            }
            "failed" | "denied" => tell(&mut self.queue, "That did not work. The reason is in the chat."),
            _ => {}
        }
    }

    /// Runs the clock. `false` when the conversation is over.
    pub fn tick(&mut self, world: &mut impl World, now: u64) -> bool {
        if !self.saying.is_empty() && now.saturating_sub(self.said_at) > 400 && !world.speaking() {
            self.saying.clear();
        }
        if !self.saying.is_empty() {
            self.stirred = now;
            self.voiced_at = now;
        }
        // A message being heard may hold everything said since it began, so nothing is forgotten before it ends.
        let quiet = self.saying.is_empty() && self.heard.is_empty() && self.ending.is_empty();
        if quiet && now.saturating_sub(self.voiced_at) >= 5_000 {
            self.echoes.clear();
        }
        if !self.heard.is_empty() && now.saturating_sub(self.heard_at) >= PAUSE {
            self.close(world, self.utterance, now);
        }
        while self.ending.front().is_some_and(|(.., at)| now.saturating_sub(*at) >= LAST_WORD) {
            let (_, words, _) = self.ending.pop_front().expect("present");
            self.deliver(world, &words, 0.0, now);
        }
        // The next sentence waits for a pause: nobody else is talking.
        let talking = !self.heard.is_empty() && !self.echo(&self.heard);
        if self.saying.is_empty() && !talking
            && let Some((_, sentence)) = self.queue.pop_front()
        {
            self.echoes.push_back(plain(&sentence));
            self.voiced_at = now;
            world.say(&sentence);
            self.saying = sentence;
            self.said_at = now;
            self.stirred = now;
        }
        self.held.retain(|held| now.saturating_sub(held.at) < HELD_FOR);
        let ended = self.requests.len().saturating_sub(8);
        let mut drop = ended;
        self.requests.retain(|r| {
            let old = drop > 0 && r.ended() && !self.queue.iter().any(|(of, _)| of.as_deref() == Some(&r.run));
            drop -= usize::from(old);
            !old
        });
        // Work that is still running may yet have something to say.
        let going = now.saturating_sub(self.stirred) < SILENT || self.requests.iter().any(Request::active);
        // What was not sent still waits for an answer, but the microphone does not stay open for it.
        if !going && !self.muted && !self.held.is_empty() {
            world.deafen();
            self.muted = true;
            self.level = 0.0;
            self.note = "I stopped listening after four silent minutes.";
        }
        going || !self.held.is_empty()
    }

    /// Runs whose state the conversation still follows.
    pub fn following(&self) -> Vec<String> {
        self.requests.iter().filter(|r| !r.ended()).map(|r| r.run.clone()).collect()
    }

    /// What a window shows.
    pub fn view(&self) -> Value {
        let phase = if !self.saying.is_empty() {
            "speaking"
        } else if self.muted {
            "muted"
        } else {
            "listening"
        };
        let work: Vec<Value> = self
            .requests
            .iter()
            .filter(|r| !r.ended())
            .map(|r| json!({"run": r.run, "words": r.words, "status": r.status}))
            .collect();
        let held: Vec<Value> =
            self.held.iter().map(|h| json!({"id": h.id, "words": h.words, "why": h.why})).collect();
        json!({
            "live": true, "muted": self.muted, "phase": phase, "heard": self.heard, "saying": self.saying,
            // In steps, so that a window is not told of every flicker.
            "level": (self.level * 10.0).round() / 10.0, "error": self.error, "note": self.note,
            "work": work, "held": held,
            // Ended by a pause or a press, and waiting for the recogniser's last word.
            "sending": self.ending.iter().any(|(_, words, _)| !words.is_empty()),
        })
    }
}

/// Queues the sentences of one reply that were not read yet, up to what is worth listening to.
fn read_out(queue: &mut VecDeque<(Option<String>, String)>, request: &mut Request, found: &[String]) {
    for sentence in found {
        if request.quiet || request.said.contains(sentence) {
            continue;
        }
        let long = request.length > 0 && request.length + sentence.len() > SPOKEN;
        let text = if long { REST.to_string() } else { sentence.clone() };
        request.length += sentence.len();
        request.said.push(sentence.clone());
        request.quiet = long;
        queue.push_back((Some(request.run.clone()), text));
    }
}

#[cfg(test)]
mod tests;

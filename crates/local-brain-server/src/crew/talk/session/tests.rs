use super::*;

/// A listener, a voice and a chat that only remember what happened to them.
#[derive(Default)]
struct Fake {
    listening: bool,
    cannot_listen: Option<String>,
    finished: u32,
    said: Vec<String>,
    speaking: bool,
    hushed: u32,
    sent: Vec<String>,
    cancelled: Vec<String>,
}

impl World for Fake {
    fn listen(&mut self) -> Result<(), String> {
        match &self.cannot_listen {
            Some(why) => Err(why.clone()),
            None => {
                self.listening = true;
                Ok(())
            }
        }
    }
    fn deafen(&mut self) {
        self.listening = false;
    }
    fn finish(&mut self) {
        self.finished += 1;
    }
    fn say(&mut self, sentence: &str) {
        self.said.push(sentence.into());
        self.speaking = true;
    }
    fn speaking(&mut self) -> bool {
        self.speaking
    }
    fn hush(&mut self) {
        self.hushed += 1;
        self.speaking = false;
    }
    fn send(&mut self, words: &str) -> Result<String, String> {
        self.sent.push(words.into());
        Ok(format!("run{}", self.sent.len()))
    }
    fn cancel(&mut self, run: &str) -> Result<(), String> {
        self.cancelled.push(run.into());
        Ok(())
    }
}

struct Talking {
    fake: Fake,
    session: Session,
    now: u64,
    utterance: u32,
}

impl Talking {
    fn new() -> Self {
        let mut fake = Fake::default();
        let session = Session::start(&mut fake, 0).unwrap();
        Self { fake, session, now: 0, utterance: 0 }
    }

    fn words(&mut self, text: &str, last: bool, sure: f32) {
        let event = Heard::Words { utterance: self.utterance, text: text.into(), last, sure };
        self.session.heard(&mut self.fake, event, self.now);
    }

    fn wait(&mut self, ms: u64) -> bool {
        self.now += ms;
        self.session.tick(&mut self.fake, self.now)
    }

    /// The person says something and pauses, and the recogniser gives its last word on it.
    fn say(&mut self, text: &str, sure: f32) {
        self.words(text, false, 0.0);
        self.wait(PAUSE);
        self.words(text, true, sure);
        self.utterance += 1;
        self.wait(1);
    }

    /// Mercury's voice reads everything that waits.
    fn listen_to_the_end(&mut self) {
        for _ in 0..20 {
            self.fake.speaking = false;
            self.wait(500);
        }
    }

    fn view(&self) -> Value {
        self.session.view()
    }
}

#[test]
fn a_pause_sends_the_words_once_and_shows_them_until_then() {
    let mut t = Talking::new();
    t.words("what is", false, 0.0);
    t.wait(1_000);
    t.words("what is due today", false, 0.0);
    t.wait(1_000);
    assert_eq!(t.view()["heard"], "what is due today");
    assert!(t.fake.sent.is_empty());
    t.wait(500);
    assert_eq!(t.fake.finished, 1);
    t.words("What is due today?", true, 0.9);
    t.wait(5_000);
    assert_eq!(t.fake.sent, ["What is due today?"]);
}

#[test]
fn a_second_press_sends_at_once_even_without_a_last_word() {
    let mut t = Talking::new();
    t.words("call the bank", false, 0.0);
    t.session.press(&mut t.fake, 100);
    assert_eq!(t.fake.finished, 1);
    t.wait(LAST_WORD + 100);
    assert_eq!(t.fake.sent, ["call the bank"]);
}

#[test]
fn a_streamed_reply_is_read_sentence_by_sentence_and_not_twice() {
    let mut t = Talking::new();
    t.say("brief me", 0.9);
    t.session.status("run1", "running", "");
    t.session.delta("run1", "Two things are due. The rep");
    t.wait(1);
    assert_eq!(t.fake.said, ["Two things are due."]);
    t.session.delta("run1", "ort is one. ");
    t.listen_to_the_end();
    t.session.status("run1", "completed", "Two things are due. The report is one. The call is the other.");
    t.listen_to_the_end();
    assert_eq!(t.fake.said, ["Two things are due.", "The report is one.", "The call is the other."]);
}

#[test]
fn a_long_reply_is_cut_short_and_left_in_the_chat() {
    let mut t = Talking::new();
    t.say("tell me everything", 0.9);
    let long: String = (0..40).map(|n| format!("This is sentence number {n} of the report. ")).collect();
    t.session.status("run1", "completed", &long);
    t.listen_to_the_end();
    assert!(t.fake.said.len() < 15, "{}", t.fake.said.len());
    assert_eq!(t.fake.said.last().unwrap(), REST);
}

#[test]
fn speaking_over_the_voice_stops_it() {
    let mut t = Talking::new();
    t.say("brief me", 0.9);
    t.session.status("run1", "completed", "Here is the first thing. Here is the second thing.");
    t.wait(1);
    assert_eq!(t.view()["phase"], "speaking");
    t.words("actually wait a moment", false, 0.0);
    assert_eq!(t.fake.hushed, 1);
    t.listen_to_the_end();
    assert_eq!(t.fake.said, ["Here is the first thing."]);
}

#[test]
fn its_own_voice_and_doubtful_words_wait_as_not_sent() {
    let mut t = Talking::new();
    t.say("brief me", 0.9);
    t.session.status("run1", "completed", "Your contract with the supplier ends on Friday.");
    t.wait(1);
    t.say("contract with the supplier ends", 0.9);
    assert_eq!(t.fake.hushed, 0);
    t.listen_to_the_end();
    t.wait(10_000);
    t.say("mumble mumble", 0.2);
    assert_eq!(t.fake.sent, ["brief me"]);
    let held = t.view()["held"].clone();
    assert_eq!(held[0]["why"], "It sounded like my own voice.");
    assert_eq!(held[1]["words"], "mumble mumble");
    let (first, second) = (held[0]["id"].as_u64().unwrap() as u32, held[1]["id"].as_u64().unwrap() as u32);
    t.session.held(&mut t.fake, first, false, t.now);
    t.session.held(&mut t.fake, second, true, t.now);
    assert_eq!(t.fake.sent, ["brief me", "mumble mumble"]);
    assert_eq!(t.view()["held"], json!([]));
}

#[test]
fn what_was_not_sent_is_gone_after_ten_minutes() {
    let mut t = Talking::new();
    t.say("mumble", 0.1);
    t.session.requests.clear();
    t.wait(HELD_FOR);
    assert_eq!(t.view()["held"], json!([]));
}

#[test]
fn two_requests_run_at_once_and_a_third_is_told_to_wait() {
    let mut t = Talking::new();
    t.say("first job", 0.9);
    t.say("second job", 0.9);
    assert!(t.view()["note"].as_str().unwrap().contains("cancel that"));
    t.say("third job", 0.9);
    assert_eq!(t.fake.sent, ["first job", "second job"]);
    assert_eq!(t.view()["held"][0]["words"], "third job");
    assert_eq!(t.view()["work"].as_array().unwrap().len(), 2);
    t.listen_to_the_end();
    assert!(t.fake.said.iter().any(|s| s.contains("already working on two")));
}

#[test]
fn stop_hushes_and_cancel_that_stops_the_newest_request() {
    let mut t = Talking::new();
    t.say("first job", 0.9);
    t.say("second job", 0.9);
    t.say("Stop.", 0.9);
    assert_eq!((t.fake.hushed, t.fake.cancelled.len()), (1, 0));
    t.say("hold on", 0.9);
    t.say("Cancel that.", 0.9);
    assert_eq!(t.fake.cancelled, ["run2"]);
    assert_eq!(t.fake.sent, ["first job", "second job"]);
}

#[test]
fn an_approval_is_only_announced() {
    let mut t = Talking::new();
    t.say("send the mail", 0.9);
    t.session.status("run1", "waiting", "");
    t.listen_to_the_end();
    t.say("yes approve it", 0.9);
    // It goes to the chat as any message does. Nothing answers the card.
    assert_eq!(t.fake.sent, ["send the mail", "yes approve it"]);
    assert_eq!(t.fake.said, ["I need your answer for that. It is waiting in the chat."]);
    t.session.status("run1", "completed", "The mail was sent.");
    t.listen_to_the_end();
    assert_eq!(t.fake.said.last().unwrap(), "The mail was sent.");
}

#[test]
fn a_muted_microphone_hears_nothing_while_replies_go_on() {
    let mut t = Talking::new();
    t.say("first job", 0.9);
    t.session.mute(&mut t.fake, true, t.now);
    assert!(!t.fake.listening);
    t.say("not for you", 0.9);
    t.session.status("run1", "completed", "Done.");
    t.wait(1);
    assert_eq!((t.fake.sent.len(), t.fake.said.clone()), (1, vec!["Done.".to_string()]));
    t.fake.cannot_listen = Some("The microphone is in use.".into());
    t.session.mute(&mut t.fake, false, t.now);
    assert_eq!(t.view()["muted"], true);
    assert_eq!(t.view()["error"], "The microphone is in use.");
    t.fake.cannot_listen = None;
    t.session.mute(&mut t.fake, false, t.now);
    assert!(t.fake.listening);
}

#[test]
fn four_silent_minutes_end_it_but_not_while_work_runs() {
    let mut t = Talking::new();
    assert!(t.wait(SILENT - 1));
    assert!(!t.wait(1));
    let mut t = Talking::new();
    t.say("long job", 0.9);
    t.session.status("run1", "running", "");
    assert!(t.wait(SILENT * 2));
    t.session.status("run1", "completed", "Finished.");
    assert!(t.wait(1));
    t.listen_to_the_end();
    assert!(!t.wait(SILENT));
}

#[test]
fn a_recogniser_that_keeps_failing_is_shown_and_not_retried_for_ever() {
    let mut t = Talking::new();
    for utterance in 0..6 {
        let event = Heard::Failed { utterance, why: "No microphone.".into() };
        t.session.heard(&mut t.fake, event, 0);
        t.wait(LAST_WORD);
    }
    assert_eq!(t.view()["error"], "No microphone.");
    assert!(!t.fake.listening);
}

#[test]
fn a_reply_of_several_sentences_coming_back_through_the_speakers_is_not_the_person() {
    let mut t = Talking::new();
    t.say("brief me", 0.9);
    let sentences = [
        "The quarterly report is due on Friday morning.",
        "Your supplier contract ends at the start of March.",
        "Nobody has answered the invitation for the workshop yet.",
    ];
    t.session.status("run1", "completed", &sentences.join(" "));
    t.wait(1);
    // The microphone hears the voice without a pause, so it stays one message.
    let mut heard = String::new();
    for sentence in sentences {
        for word in sentence.split(' ') {
            heard = format!("{heard} {word}");
            t.words(&heard, false, 0.0);
            t.wait(500);
        }
        t.fake.speaking = false;
        t.wait(500);
    }
    t.wait(PAUSE);
    t.words(&heard, true, 0.9);
    t.wait(10_000);
    assert_eq!(t.fake.hushed, 0);
    assert_eq!(t.fake.said, sentences);
    assert_eq!(t.fake.sent, ["brief me"]);
}

#[test]
fn what_was_not_sent_still_waits_after_four_silent_minutes_with_the_microphone_off() {
    let mut t = Talking::new();
    t.say("mumble", 0.1);
    assert!(t.wait(SILENT));
    assert!(!t.fake.listening);
    assert_eq!((t.view()["muted"].clone(), t.view()["held"][0]["words"].clone()), (json!(true), json!("mumble")));
    assert!(!t.wait(HELD_FOR - SILENT));
}

#[test]
fn muting_right_after_speaking_keeps_the_words_as_not_sent() {
    let mut t = Talking::new();
    t.words("call the bank", false, 0.0);
    t.session.mute(&mut t.fake, true, 100);
    assert_eq!(t.view()["held"][0]["words"], "call the bank");
    t.session.mute(&mut t.fake, false, 200);
    t.words("and the landlord", false, 0.0);
    t.wait(PAUSE);
    // Ended by the pause, its last word not in yet.
    t.session.mute(&mut t.fake, true, t.now);
    assert_eq!(t.view()["held"][1]["words"], "and the landlord");
    assert!(t.fake.sent.is_empty());
}

#[test]
fn a_changed_microphone_mutes_with_the_reason_and_unmute_opens_the_new_one() {
    let mut t = Talking::new();
    t.words("call the", false, 0.0);
    t.session.heard(&mut t.fake, Heard::Lost, t.now);
    assert!(!t.fake.listening);
    let view = t.view();
    assert_eq!((view["muted"].clone(), view["phase"].clone()), (json!(true), json!("muted")));
    assert_eq!(view["error"], "The microphone changed. Press Unmute to use the new one.");
    assert_eq!(view["held"][0]["words"], "call the");
    assert_eq!(view["held"][0]["why"], "The microphone changed before it was sent.");
    t.session.mute(&mut t.fake, false, t.now);
    assert!(t.fake.listening);
    assert_eq!(t.view()["muted"], false);
    assert_eq!(t.view()["error"], "");
}

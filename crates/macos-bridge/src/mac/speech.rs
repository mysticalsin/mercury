//! Speech recognition and the voices of macOS. Recognition is always required to happen on this Mac.
//! Kept thin: what to do with the words is decided elsewhere.

use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};

use super::{PATIENCE, access, wait};
use crate::{Access, Error, Permission, Result, Spoken, SystemVoice};

#[link(name = "Speech", kind = "framework")]
unsafe extern "C" {}

#[link(name = "AVFAudio", kind = "framework")]
unsafe extern "C" {
    #[allow(non_upper_case_globals)]
    static AVAudioEngineConfigurationChangeNotification: &'static NSString;
}

type Object = Retained<AnyObject>;

/// `SFSpeechRecognizerAuthorizationStatus`.
const NOT_ASKED: isize = 0;
const AUTHORIZED: isize = 3;

/// macOS ends a process that asks for speech recognition without a reason in its Info.plist.
fn bundled() -> Result<()> {
    let reason = NSString::from_str("NSSpeechRecognitionUsageDescription");
    match NSBundle::mainBundle().objectForInfoDictionaryKey(&reason) {
        Some(_) => Ok(()),
        None => Err(Error::Failed("Speech recognition needs the installed app.".into())),
    }
}

/// Asks for the microphone and for speech recognition, where the person was not asked yet.
pub fn speech_allow() -> Result<()> {
    bundled()?;
    let denied = |what: &str| {
        Error::Failed(format!("Turn on {what} for Mercury in System Settings, under Privacy & Security."))
    };
    let mut microphone = access::access(Permission::Microphone)?;
    if microphone == Access::Missing {
        microphone = access::request(Permission::Microphone)?;
    }
    if microphone != Access::Granted {
        return Err(denied("the microphone"));
    }
    // SAFETY: a class method without arguments.
    let mut status: isize = unsafe { msg_send![class!(SFSpeechRecognizer), authorizationStatus] };
    if status == NOT_ASKED {
        let (send, answer) = mpsc::channel();
        let reply = RcBlock::new(move |status: isize| {
            let _ = send.send(status);
        });
        // SAFETY: the block takes the status as documented and owns what it captures.
        let _: () = unsafe { msg_send![class!(SFSpeechRecognizer), requestAuthorization: &*reply] };
        status = wait(answer, PATIENCE)?;
    }
    if status == AUTHORIZED { Ok(()) } else { Err(denied("speech recognition")) }
}

/// The recogniser of a language, refused when it would need Apple's servers.
fn recognizer(language: &str) -> Result<Object> {
    bundled()?;
    // SAFETY: documented initialisers and getters, on objects that live for their calls.
    unsafe {
        let locale: Object =
            msg_send![class!(NSLocale), localeWithLocaleIdentifier: &*NSString::from_str(language)];
        let made: Option<Object> = msg_send![msg_send![class!(SFSpeechRecognizer), alloc], initWithLocale: &*locale];
        let made = made.filter(|made| msg_send![&**made, supportsOnDeviceRecognition]);
        made.ok_or_else(|| {
            Error::Failed(
                "This Mac cannot understand this language by itself. Pick another language, or add its \
                 dictation in System Settings, under Keyboard."
                    .into(),
            )
        })
    }
}

pub fn speech_ready(language: &str) -> Result<()> {
    recognizer(language).map(drop)
}

/// The languages Apple's recogniser knows. Whether one works on this Mac is told by [`speech_ready`].
pub fn speech_languages() -> Result<Vec<String>> {
    bundled()?;
    // SAFETY: a class method returning a set of locales, each with an identifier.
    let mut names: Vec<String> = unsafe {
        let locales: Object = msg_send![class!(SFSpeechRecognizer), supportedLocales];
        let locales: Retained<NSArray<AnyObject>> = msg_send![&*locales, allObjects];
        locales
            .iter()
            .map(|locale| {
                let name: Retained<NSString> = msg_send![&*locale, localeIdentifier];
                name.to_string().replace('_', "-")
            })
            .collect()
    };
    names.sort();
    Ok(names)
}

/// The request that is taking sound now, with its recognition task.
struct Current {
    utterance: u32,
    request: Object,
    task: Option<Object>,
}

// SAFETY: Speech's request and task may be used from any thread. The mutex orders their use.
unsafe impl Send for Current {}

struct Shared {
    recognizer: Object,
    sink: Box<dyn Fn(Spoken) + Send + Sync>,
    current: Mutex<Current>,
    over: AtomicBool,
}

// SAFETY: the recogniser may be used from any thread.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

impl Shared {
    fn current(&self) -> MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn request() -> Object {
    // SAFETY: a plain initialiser and documented setters.
    unsafe {
        let request: Object = msg_send![class!(SFSpeechAudioBufferRecognitionRequest), new];
        let _: () = msg_send![&*request, setRequiresOnDeviceRecognition: true];
        let _: () = msg_send![&*request, setShouldReportPartialResults: true];
        let _: () = msg_send![&*request, setAddsPunctuation: true];
        request
    }
}

fn task(shared: &Arc<Shared>, request: &Object, utterance: u32) -> Option<Object> {
    let heard = shared.clone();
    let reply = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
        if heard.over.load(Ordering::Relaxed) {
            return;
        }
        // SAFETY: Speech passes null or live objects for the length of the call.
        unsafe {
            if let Some(result) = result.as_ref() {
                let best: Object = msg_send![result, bestTranscription];
                let text: Retained<NSString> = msg_send![&*best, formattedString];
                let last: bool = msg_send![result, isFinal];
                let segments: Retained<NSArray<AnyObject>> = msg_send![&*best, segments];
                let (mut total, mut count) = (0.0_f32, 0_u16);
                for segment in segments.iter() {
                    let confidence: f32 = msg_send![&*segment, confidence];
                    total += confidence;
                    count = count.saturating_add(1);
                }
                let sure = if count == 0 { 0.0 } else { total / f32::from(count) };
                (heard.sink)(Spoken::Words { utterance, text: text.to_string(), last, sure });
            } else if let Some(error) = error.as_ref() {
                let why = error.localizedDescription().to_string();
                (heard.sink)(Spoken::Failed { utterance, why });
            }
        }
    });
    // SAFETY: the recogniser and request are alive, and the block owns what it captures.
    unsafe { msg_send![&*shared.recognizer, recognitionTaskWithRequest: &**request, resultHandler: &*reply] }
}

/// Another headset or input device stops the engine by itself, with no sound and no error after it.
/// macOS only posts a notification, which is passed on. The engine must not be released from inside
/// it, so nothing is done here but telling.
fn watch(engine: &Object, shared: &Arc<Shared>) -> Object {
    let heard = shared.clone();
    let reply = RcBlock::new(move |note: NonNull<AnyObject>| {
        // SAFETY: the notification is alive for the call, and its object is the engine that was named.
        let running: bool = unsafe {
            let engine: *mut AnyObject = msg_send![note.as_ref(), object];
            engine.as_ref().is_some_and(|engine| msg_send![engine, isRunning])
        };
        if !running && !heard.over.load(Ordering::Relaxed) {
            (heard.sink)(Spoken::Lost);
        }
    });
    // SAFETY: a documented method. The centre keeps the block until the observer it returns is removed.
    unsafe {
        let centre: Object = msg_send![class!(NSNotificationCenter), defaultCenter];
        msg_send![
            &*centre,
            addObserverForName: AVAudioEngineConfigurationChangeNotification,
            object: &**engine,
            queue: None::<&AnyObject>,
            usingBlock: &*reply
        ]
    }
}

/// The microphone, being turned into words. Dropping it releases the microphone.
pub struct Recognizing {
    engine: Object,
    input: Object,
    shared: Arc<Shared>,
    /// Hears that the microphone changed under the engine.
    changes: Object,
}

// SAFETY: AVAudioEngine and its input node may be used from any one thread at a time.
unsafe impl Send for Recognizing {}

impl std::fmt::Debug for Recognizing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Recognizing")
    }
}

impl Recognizing {
    /// Call [`speech_allow`] first. Nothing of the sound is kept.
    pub fn start(language: &str, sink: impl Fn(Spoken) + Send + Sync + 'static) -> Result<Self> {
        let recognizer = recognizer(language)?;
        let first = request();
        let shared = Arc::new(Shared {
            recognizer,
            sink: Box::new(sink),
            current: Mutex::new(Current { utterance: 0, request: first.clone(), task: None }),
            over: AtomicBool::new(false),
        });
        let started = task(&shared, &first, 0);
        shared.current().task = started;
        // SAFETY: documented AVFAudio calls. A microphone without a usable format is refused before
        // the tap, which would otherwise raise an exception.
        unsafe {
            let engine: Object = msg_send![class!(AVAudioEngine), new];
            let input: Object = msg_send![&*engine, inputNode];
            let format: Object = msg_send![&*input, outputFormatForBus: 0_usize];
            let rate: f64 = msg_send![&*format, sampleRate];
            let channels: u32 = msg_send![&*format, channelCount];
            if rate <= 0.0 || channels == 0 {
                return Err(Error::Failed("No microphone is connected.".into()));
            }
            let fed = shared.clone();
            let tap = RcBlock::new(move |buffer: NonNull<AnyObject>, _: NonNull<AnyObject>| {
                let buffer = buffer.as_ref();
                let _: () = msg_send![&*fed.current().request, appendAudioPCMBuffer: buffer];
                (fed.sink)(Spoken::Level(level(buffer)));
            });
            let _: () = msg_send![&*input, installTapOnBus: 0_usize, bufferSize: 4096_u32, format: &*format, block: &*tap];
            let changes = watch(&engine, &shared);
            let made = Self { engine, input, shared, changes };
            let ran: std::result::Result<(), Retained<NSError>> = msg_send![&*made.engine, startAndReturnError: _];
            ran.map_err(|error| Error::Failed(error.localizedDescription().to_string()))?;
            Ok(made)
        }
    }

    /// Ends the message being heard. Its last words still arrive, and the next one starts.
    pub fn finish(&self) {
        let next = request();
        let number = self.shared.current().utterance + 1;
        let started = task(&self.shared, &next, number);
        let mut current = self.shared.current();
        let ended = std::mem::replace(&mut *current, Current { utterance: number, request: next, task: started });
        drop(current);
        // SAFETY: the request is alive. Its task delivers the last words and ends by itself.
        let _: () = unsafe { msg_send![&*ended.request, endAudio] };
    }
}

impl Drop for Recognizing {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::Relaxed);
        // SAFETY: removing the tap and stopping are safe in any state of the engine.
        unsafe {
            let centre: Object = msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![&*centre, removeObserver: &*self.changes];
            let _: () = msg_send![&*self.input, removeTapOnBus: 0_usize];
            let _: () = msg_send![&*self.engine, stop];
            if let Some(task) = self.shared.current().task.take() {
                let _: () = msg_send![&*task, cancel];
            }
        }
    }
}

/// How loud a buffer is, from 0 to 1, as a light can show it.
///
/// # Safety
/// `buffer` is a live `AVAudioPCMBuffer`.
unsafe fn level(buffer: &AnyObject) -> f32 {
    // SAFETY: promised by the caller. The channel data is null for formats other than float.
    unsafe {
        let channels: *const *const f32 = msg_send![buffer, floatChannelData];
        let frames: u32 = msg_send![buffer, frameLength];
        if channels.is_null() || frames == 0 || (*channels).is_null() {
            return 0.0;
        }
        let samples = std::slice::from_raw_parts(*channels, frames as usize);
        let power = samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
        (power.sqrt() * 8.0).min(1.0)
    }
}

pub fn voices() -> Result<Vec<SystemVoice>> {
    // SAFETY: a class method returning an array of voices, whose getters return strings.
    unsafe {
        let voices: Retained<NSArray<AnyObject>> = msg_send![class!(AVSpeechSynthesisVoice), speechVoices];
        Ok(voices
            .iter()
            .map(|voice| {
                let text = |value: Retained<NSString>| value.to_string();
                SystemVoice {
                    id: text(msg_send![&*voice, identifier]),
                    name: text(msg_send![&*voice, name]),
                    language: text(msg_send![&*voice, language]),
                }
            })
            .collect())
    }
}

/// Reads text aloud with the voices of this Mac.
pub struct Synthesizer(Object);

// SAFETY: AVSpeechSynthesizer may be used from any one thread at a time.
unsafe impl Send for Synthesizer {}

impl std::fmt::Debug for Synthesizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Synthesizer")
    }
}

impl Synthesizer {
    pub fn new() -> Result<Self> {
        // SAFETY: a plain initialiser.
        Ok(Self(unsafe { msg_send![class!(AVSpeechSynthesizer), new] }))
    }

    /// An unknown or empty `voice` means the usual one. `speed` is in percent.
    pub fn say(&self, text: &str, voice: &str, speed: u32) {
        // SAFETY: documented initialisers and setters on objects alive for their calls.
        unsafe {
            let utterance: Object =
                msg_send![class!(AVSpeechUtterance), speechUtteranceWithString: &*NSString::from_str(text)];
            if !voice.is_empty() {
                let chosen: Option<Object> =
                    msg_send![class!(AVSpeechSynthesisVoice), voiceWithIdentifier: &*NSString::from_str(voice)];
                if let Some(chosen) = chosen {
                    let _: () = msg_send![&*utterance, setVoice: &*chosen];
                }
            }
            // The usual pace is halfway on Apple's scale.
            let _: () = msg_send![&*utterance, setRate: speed as f32 / 200.0];
            let _: () = msg_send![&*self.0, speakUtterance: &*utterance];
        }
    }

    pub fn speaking(&self) -> bool {
        // SAFETY: a plain getter.
        unsafe { msg_send![&*self.0, isSpeaking] }
    }

    /// Holds the voice at once. Harmless when nothing is being said.
    pub fn pause(&self) {
        // SAFETY: zero is `AVSpeechBoundaryImmediate`.
        let _: Bool = unsafe { msg_send![&*self.0, pauseSpeakingAtBoundary: 0_isize] };
    }

    pub fn resume(&self) {
        // SAFETY: no arguments. Harmless when nothing is held.
        let _: Bool = unsafe { msg_send![&*self.0, continueSpeaking] };
    }

    pub fn stop(&self) {
        // SAFETY: zero is `AVSpeechBoundaryImmediate`. Harmless when nothing is being said.
        let _: Bool = unsafe { msg_send![&*self.0, stopSpeakingAtBoundary: 0_isize] };
    }
}

impl Drop for Synthesizer {
    fn drop(&mut self) {
        self.stop();
    }
}

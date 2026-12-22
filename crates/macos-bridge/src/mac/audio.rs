use std::ptr::{self, NonNull};
use std::sync::mpsc;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMBlockBuffer, CMSampleBuffer, CMTime};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput,
    SCStreamOutputType,
};

use super::{PROMPT, message, wait};
use crate::{Error, Result, Sound};

type Sink = Box<dyn Fn(Sound) + Send + Sync>;

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the sink may be called from any thread.
    #[unsafe(super(NSObject))]
    #[name = "MercurySystemAudio"]
    #[ivars = Sink]
    struct Listener;

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl SCStreamOutput for Listener {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _: &SCStream, buffer: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Audio {
                // SAFETY: ScreenCaptureKit passes a live sample buffer.
                unsafe { samples(buffer, |samples| (self.ivars())(Sound::Samples(samples))) };
            }
        }
    }

    unsafe impl SCStreamDelegate for Listener {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, error: &NSError) {
            (self.ivars())(Sound::Stopped(error.localizedDescription().to_string()));
        }
    }
);

/// Hands the first channel of a 32-bit float buffer to `read`. Skips a buffer in any other layout.
///
/// # Safety
/// `buffer` is alive.
unsafe fn samples(buffer: &CMSampleBuffer, read: impl FnOnce(&[f32])) {
    let empty = AudioBuffer { mNumberChannels: 0, mDataByteSize: 0, mData: ptr::null_mut() };
    let mut list = AudioBufferList { mNumberBuffers: 0, mBuffers: [empty] };
    let mut block: *mut CMBlockBuffer = ptr::null_mut();
    // SAFETY: `list` has room for the one buffer of a mono stream. More channels make the call fail.
    let status = unsafe {
        buffer.audio_buffer_list_with_retained_block_buffer(
            ptr::null_mut(),
            &mut list,
            size_of::<AudioBufferList>(),
            None,
            None,
            0,
            &mut block,
        )
    };
    // SAFETY: on success the call returns ownership of one reference, which keeps the samples alive.
    let owner = NonNull::new(block).map(|block| unsafe { CFRetained::from_raw(block) });
    let [channel] = list.mBuffers;
    if status == 0 && owner.is_some() && !channel.mData.is_null() && channel.mData.cast::<f32>().is_aligned() {
        let count = channel.mDataByteSize as usize / size_of::<f32>();
        // SAFETY: the buffer holds `mDataByteSize` bytes of samples and lives as long as `owner`.
        read(unsafe { std::slice::from_raw_parts(channel.mData.cast::<f32>(), count) });
    }
}

/// Everything the computer plays, except Mercury itself. Needs the screen recording permission.
/// Dropping it ends the capture.
pub struct SystemAudio {
    stream: Retained<SCStream>,
    _listener: Retained<Listener>,
}

// SAFETY: SCStream may be used from any thread, and the listener holds only a `Send + Sync` closure.
unsafe impl Send for SystemAudio {}

impl std::fmt::Debug for SystemAudio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SystemAudio")
    }
}

/// Moves an object from a completion handler to the thread that waits for it.
struct Handoff<T>(T);
// SAFETY: used only for `SCShareableContent`, an immutable snapshot.
unsafe impl<T> Send for Handoff<T> {}

impl SystemAudio {
    /// `rate` is 8000, 16000, 24000 or 48000 samples a second.
    pub fn start(rate: u32, sink: impl Fn(Sound) + Send + Sync + 'static) -> Result<Self> {
        let failed = |error: Retained<NSError>| Error::Failed(error.localizedDescription().to_string());
        let content = shareable()?;
        // SAFETY: every object below is alive for its call, and the stream retains the listener's queue.
        unsafe {
            let display = content
                .displays()
                .firstObject()
                .ok_or_else(|| Error::Failed("No display is available to capture sound from.".into()))?;
            let filter = SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &NSArray::new());

            let options = SCStreamConfiguration::new();
            options.setCapturesAudio(true);
            options.setExcludesCurrentProcessAudio(true);
            options.setSampleRate(rate as isize);
            options.setChannelCount(1);
            // A stream always has a picture. Nothing reads it, so make it as small and slow as allowed.
            options.setWidth(2);
            options.setHeight(2);
            options.setMinimumFrameInterval(CMTime::new(1, 1));

            let listener = Listener::alloc().set_ivars(Box::new(sink) as Sink);
            let listener: Retained<Listener> = msg_send![super(listener), init];
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &options,
                Some(ProtocolObject::from_ref(&*listener)),
            );
            let queue = DispatchQueue::new("dev.rain.mercury.audio", DispatchQueueAttr::SERIAL);
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*listener),
                    SCStreamOutputType::Audio,
                    Some(&queue),
                )
                .map_err(failed)?;

            let (send, answer) = mpsc::channel();
            let reply = RcBlock::new(move |error: *mut NSError| {
                let _ = send.send(message(error));
            });
            stream.startCaptureWithCompletionHandler(Some(&reply));
            if let Some(message) = wait(answer, PROMPT)? {
                return Err(Error::Failed(message));
            }
            Ok(Self { stream, _listener: listener })
        }
    }
}

impl Drop for SystemAudio {
    fn drop(&mut self) {
        // SAFETY: stopping a stream that already stopped reports an error to the absent handler.
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}

/// Fails when the screen recording permission is missing.
fn shareable() -> Result<Retained<SCShareableContent>> {
    let (send, answer) = mpsc::channel();
    let reply = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: macOS passes null or live objects for the length of the call.
        let result = unsafe { Retained::retain(content).ok_or_else(|| message(error).unwrap_or_default()) };
        let _ = send.send(Handoff(result));
    });
    // SAFETY: the block owns what it captures and may be called from any thread.
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&reply) };
    wait(answer, PROMPT)?.0.map_err(Error::Failed)
}

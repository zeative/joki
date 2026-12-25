//! Apple's speech recogniser.

use crate::os::Heard;
use block2::RcBlock;
use joki_core::t;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_avf_audio::{AVAudioFormat, AVAudioPCMBuffer};
use objc2_foundation::{NSError, NSLocale, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use std::cell::RefCell;
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;

struct Apple {
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    _recognizer: Retained<SFSpeechRecognizer>,
}

impl Drop for Apple {
    fn drop(&mut self) {
        unsafe {
            self.request.endAudio();
            self.task.cancel();
        }
    }
}

/// The request that is currently receiving sound. It is replaced for each sentence without turning
/// off the microphone.
struct Inlet(Mutex<Option<Retained<SFSpeechAudioBufferRecognitionRequest>>>);
// Adding audio to the request is allowed from any thread, and access goes through a Mutex.
unsafe impl Sync for Inlet {}
unsafe impl Send for Inlet {}
static INLET: Inlet = Inlet(Mutex::new(None));

thread_local! {
    // Only touched from the main thread.
    static APPLE: RefCell<Option<Apple>> = const { RefCell::new(None) };
}

/// Runs on the main thread, but never waits forever.
fn on_main<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .map_err(|e| e.to_string())?;
    rx.recv_timeout(Duration::from_secs(8)).map_err(|_| {
        t(
            "macOS lama banget ngerespons. Coba lagi.",
            "macOS took too long. Try again.",
        )
        .into()
    })
}

/// Asks for the permission if that was never done.
pub fn authorize(_locale: &str) -> Result<(), String> {
    use SFSpeechRecognizerAuthorizationStatus as S;
    let denied = || {
        Err(t(
            "Speech Recognition belum diizinkan. Buka Permissions di Joki.",
            "Speech Recognition is off. Open Permissions in Joki.",
        )
        .into())
    };
    match unsafe { SFSpeechRecognizer::authorizationStatus() } {
        S::Authorized => return Ok(()),
        S::NotDetermined => {}
        _ => return denied(),
    }
    let (tx, rx) = channel();
    let block = RcBlock::new(move |s: S| {
        let _ = tx.send(s);
    });
    unsafe { SFSpeechRecognizer::requestAuthorization(&block) };
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(S::Authorized) => Ok(()),
        _ => denied(),
    }
}

/// What it can listen for, on this Mac or through Apple's server.
pub fn languages() -> Vec<String> {
    objc2::rc::autoreleasepool(|_| {
        let all = unsafe { SFSpeechRecognizer::supportedLocales() };
        let mut all: Vec<String> = all
            .iter()
            .map(|l| l.localeIdentifier().to_string())
            .collect();
        all.sort();
        all
    })
}

/// Starts listening to one sentence. The previous one is closed after its replacement is ready.
pub fn start(app: &AppHandle, locale: &str, tx: Sender<Heard>) -> Result<(), String> {
    let locale = locale.to_string();
    on_main(app, move || recognize(&locale, tx)).and_then(|r| r)
}

fn recognize(locale: &str, tx: Sender<Heard>) -> Result<(), String> {
    unsafe {
        let locale =
            NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(locale));
        let recognizer = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
            .ok_or(t(
            "Bahasa ini nggak didukung pengenal suara macOS.",
            "macOS speech recognition doesn't support this language.",
        ))?;
        if !recognizer.isAvailable() {
            return Err(t(
                "Pengenal suara macOS lagi nggak tersedia.",
                "macOS speech recognition is unavailable right now.",
            )
            .into());
        }
        let request = SFSpeechAudioBufferRecognitionRequest::new();
        request.setShouldReportPartialResults(true);
        // If the language is not yet supported on-device, the audio is processed by Apple's server.
        request.setRequiresOnDeviceRecognition(recognizer.supportsOnDeviceRecognition());
        let results = RcBlock::new(move |r: *mut SFSpeechRecognitionResult, e: *mut NSError| {
            if let Some(r) = r.as_ref() {
                let text = r.bestTranscription().formattedString().to_string();
                let _ = tx.send(if r.isFinal() {
                    Heard::Final(text)
                } else {
                    Heard::Partial(text)
                });
            } else if let Some(e) = e.as_ref() {
                let _ = tx.send(Heard::Error(e.localizedDescription().to_string()));
            }
        });
        let task = recognizer.recognitionTaskWithRequest_resultHandler(&request, &results);
        if let Ok(mut inlet) = INLET.0.lock() {
            *inlet = Some(request.clone());
        }
        let new = Apple {
            request,
            task,
            _recognizer: recognizer,
        };
        APPLE.with(|a| *a.borrow_mut() = Some(new));
        Ok(())
    }
}

/// Its text follows the voice closely, so there is never something to wait for.
pub fn caught_up() -> bool {
    true
}

/// Apple is still finishing the sentence, and the next one takes its place.
pub fn end() {}

/// Adds sound to the request that is currently running.
pub fn feed(chunk: &[f32], rate: f64) {
    let Ok(inlet) = INLET.0.lock() else { return };
    let Some(request) = inlet.as_ref().filter(|_| !chunk.is_empty()) else {
        return;
    };
    unsafe {
        let format = AVAudioFormat::initStandardFormatWithSampleRate_channels(
            AVAudioFormat::alloc(),
            rate,
            1,
        );
        let Some(buf) = format.and_then(|f| {
            AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
                AVAudioPCMBuffer::alloc(),
                &f,
                chunk.len() as u32,
            )
        }) else {
            return;
        };
        let channels = buf.floatChannelData();
        if channels.is_null() {
            return;
        }
        std::ptr::copy_nonoverlapping(chunk.as_ptr(), (*channels).as_ptr(), chunk.len());
        buf.setFrameLength(chunk.len() as u32);
        request.appendAudioPCMBuffer(&buf);
    }
}

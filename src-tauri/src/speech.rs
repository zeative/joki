//! Mikrofon, pengenal suara Apple, dan semua yang bunyi dari Joki.

use block2::RcBlock;
use joki_core::{loudness, Cancel, Recorder};
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_avf_audio::{AVAudioEngine, AVAudioPCMBuffer, AVAudioTime};
use objc2_foundation::{NSError, NSLocale, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use std::cell::RefCell;
use std::process::Command;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tauri::AppHandle;

const SILENCE: Duration = Duration::from_millis(1100);
/// Perintah pendek yang sudah jelas nggak perlu ditunggu lama.
const QUICK_SILENCE: Duration = Duration::from_millis(650);
const NO_SPEECH: Duration = Duration::from_secs(8);
/// Apple membatasi satu sesi pengenalan sekitar semenit.
const MAX_SESSION: Duration = Duration::from_secs(55);

enum Heard {
    Partial(String),
    Final(String),
    Error(String),
}

struct Apple {
    request: Retained<SFSpeechAudioBufferRecognitionRequest>,
    task: Retained<SFSpeechRecognitionTask>,
    _recognizer: Retained<SFSpeechRecognizer>,
}

struct Session {
    engine: Retained<AVAudioEngine>,
    /// Kosong kalau suaranya cuma direkam.
    apple: Option<Apple>,
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            self.engine.inputNode().removeTapOnBus(0);
            self.engine.stop();
            if let Some(a) = &self.apple {
                a.request.endAudio();
                a.task.cancel();
            }
        }
    }
}

/// Sampel channel pertama, tanpa disalin.
unsafe fn samples(buf: &AVAudioPCMBuffer) -> &[f32] {
    let channels = buf.floatChannelData();
    if channels.is_null() {
        return &[];
    }
    std::slice::from_raw_parts((*channels).as_ptr(), buf.frameLength() as usize)
}

/// Nyalain mikrofon dan kirim tiap potongan suaranya ke `sink`.
unsafe fn microphone(
    sink: impl Fn(&AVAudioPCMBuffer) + 'static,
    apple: Option<Apple>,
    on_rate: impl FnOnce(f64),
) -> Result<Session, String> {
    let engine = AVAudioEngine::new();
    let input = engine.inputNode();
    let format = input.outputFormatForBus(0);
    if format.sampleRate() <= 0.0 || format.channelCount() == 0 {
        // installTap bakal melempar exception kalau formatnya kosong.
        return Err("Mikrofon nggak kebaca. Cek izin Microphone.".into());
    }
    on_rate(format.sampleRate());
    let tap = RcBlock::new(
        move |buf: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| sink(buf.as_ref()),
    );
    input.installTapOnBus_bufferSize_format_block(0, 1024, Some(&format), RcBlock::as_ptr(&tap));
    let session = Session { engine, apple };
    session.engine.prepare();
    session
        .engine
        .startAndReturnError()
        .map_err(|e| format!("Mikrofon gagal nyala: {}", e.localizedDescription()))?;
    Ok(session)
}

thread_local! {
    // Cuma disentuh dari main thread.
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

fn authorize() -> Result<(), String> {
    let (tx, rx) = channel();
    let block = RcBlock::new(move |s: SFSpeechRecognizerAuthorizationStatus| {
        let _ = tx.send(s);
    });
    unsafe { SFSpeechRecognizer::requestAuthorization(&block) };
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(SFSpeechRecognizerAuthorizationStatus::Authorized) => Ok(()),
        _ => Err("Izin Speech Recognition belum dikasih di System Settings.".into()),
    }
}

fn start(locale: &str, tx: Sender<Heard>, level: Sender<f32>) -> Result<Session, String> {
    unsafe {
        let locale =
            NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(locale));
        let recognizer = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
            .ok_or("Bahasa ini nggak didukung pengenal suara macOS.")?;
        if !recognizer.isAvailable() {
            return Err("Pengenal suara lagi nggak tersedia.".into());
        }
        let request = SFSpeechAudioBufferRecognitionRequest::new();
        request.setShouldReportPartialResults(true);
        // Kalau bahasanya belum didukung on-device, audio diproses server Apple.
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

        let sink = request.clone();
        let apple = Apple {
            request,
            task,
            _recognizer: recognizer,
        };
        microphone(
            move |buf| {
                sink.appendAudioPCMBuffer(buf);
                let _ = level.send(rms(samples(buf)));
            },
            Some(apple),
            |_| {},
        )
    }
}

fn rms(s: &[f32]) -> f32 {
    (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
}

fn close(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| {
        SESSION.with(|s| s.borrow_mut().take());
    });
}

/// Rekam sampai user diam, hasilnya WAV. Kosong berarti nggak ada yang ngomong.
/// Jangan dipanggil dari main thread.
pub fn record(app: &AppHandle, cancel: &Cancel, on_level: impl Fn(f32)) -> Result<Vec<u8>, String> {
    let (tx, rx) = channel::<Vec<f32>>();
    let (ready_tx, ready_rx) = channel();
    app.run_on_main_thread(move || {
        SESSION.with(|s| s.borrow_mut().take());
        let mut rate = 0.0;
        let sink = move |buf: &AVAudioPCMBuffer| {
            let _ = tx.send(unsafe { samples(buf) }.to_vec());
        };
        let r = unsafe { microphone(sink, None, |r| rate = r) };
        let _ = ready_tx.send(r.map(|new| {
            SESSION.with(|s| *s.borrow_mut() = Some(new));
            rate
        }));
    })
    .map_err(|e| e.to_string())?;
    let mut rec = Recorder::new(ready_rx.recv().map_err(|e| e.to_string())??);
    let begun = Instant::now();
    while !rec.finished() && begun.elapsed() < Duration::from_secs(65) {
        if cancel.is_cancelled() {
            break;
        }
        if let Ok(buf) = rx.recv_timeout(Duration::from_millis(30)) {
            on_level(rec.push(&buf));
        }
    }
    close(app);
    Ok(if rec.heard() && !cancel.is_cancelled() {
        rec.wav()
    } else {
        vec![]
    })
}

/// Dengerin sampai user diam. String kosong berarti nggak ada yang ngomong.
/// Jangan dipanggil dari main thread.
pub fn listen(
    app: &AppHandle,
    locale: &str,
    cancel: &Cancel,
    on_partial: impl Fn(&str),
    on_level: impl Fn(f32),
    is_complete: impl Fn(&str) -> bool,
) -> Result<String, String> {
    authorize()?;
    let (tx, rx) = channel();
    let (level_tx, level_rx) = channel();
    let (ready_tx, ready_rx) = channel();
    let locale = locale.to_string();
    app.run_on_main_thread(move || {
        SESSION.with(|s| s.borrow_mut().take());
        let r =
            start(&locale, tx, level_tx).map(|new| SESSION.with(|s| *s.borrow_mut() = Some(new)));
        let _ = ready_tx.send(r);
    })
    .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|e| e.to_string())??;

    let begun = Instant::now();
    let mut changed = Instant::now();
    let mut text = String::new();
    let mut quick = false;
    let result = loop {
        if cancel.is_cancelled() {
            break Ok(String::new());
        }
        if let Some(l) = level_rx.try_iter().last() {
            on_level(loudness(l));
        }
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(Heard::Partial(t)) if t != text => {
                text = t;
                changed = Instant::now();
                quick = is_complete(&text);
                on_partial(&text);
            }
            Ok(Heard::Partial(_)) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Heard::Final(t)) => break Ok(t),
            Ok(Heard::Error(e)) if text.is_empty() => break Err(e),
            Ok(Heard::Error(_)) | Err(RecvTimeoutError::Disconnected) => break Ok(text),
        }
        let limit = match text.is_empty() {
            true => NO_SPEECH,
            false if quick => QUICK_SILENCE,
            false => SILENCE,
        };
        if changed.elapsed() > limit || begun.elapsed() > MAX_SESSION {
            break Ok(text);
        }
    };
    close(app);
    result
}

/// Tunggu sampai selesai atau dibatalkan. `true` kalau prosesnya sukses.
fn wait(mut cmd: Command, cancel: &Cancel) -> bool {
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return true;
        }
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(_) => return false,
        }
    }
}

pub fn speak(text: &str, voice: &str, speed: f32, cancel: &Cancel) {
    // Voice bisa saja belum ke-download; ulangi pakai voice bawaan sistem.
    for voice in [Some(voice), None] {
        let mut cmd = Command::new("/usr/bin/say");
        if let Some(v) = voice.filter(|v| !v.is_empty()) {
            cmd.args(["-v", v]);
        }
        cmd.args(["-r", &format!("{:.0}", 180.0 * speed)]);
        cmd.arg("--").arg(text);
        if wait(cmd, cancel) {
            return;
        }
    }
}

/// (nama, bahasa) dari `say -v ?`, cuma Indonesia dan Inggris.
pub fn voices() -> Vec<(String, String)> {
    let Ok(out) = Command::new("/usr/bin/say").args(["-v", "?"]).output() else {
        return vec![];
    };
    // Contoh baris: `Bad News            en_US    # Hello! My name is Bad News.`
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let head = l.split('#').next()?.trim_end();
            let (name, lang) = head.rsplit_once(char::is_whitespace)?;
            (lang.starts_with("id") || lang.starts_with("en"))
                .then(|| (name.trim().to_string(), lang.replace('_', "-")))
        })
        .collect()
}

/// Putar isi file audio (WAV atau MP3).
pub fn play(bytes: &[u8], speed: f32, cancel: &Cancel) -> Result<(), String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    // Folder temp macOS privat per user; filenya langsung dihapus setelah diputar.
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("joki-{}-{n}.audio", std::process::id()));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("/usr/bin/afplay");
    cmd.args(["-r", &speed.to_string()]).arg(&path);
    let ok = wait(cmd, cancel);
    let _ = std::fs::remove_file(&path);
    ok.then_some(())
        .ok_or("Suaranya nggak bisa diputar.".into())
}

pub enum Sound {
    Start,
    Ask,
    Done,
    Error,
}

pub fn sound(s: Sound) {
    let bytes: &[u8] = match s {
        Sound::Start => include_bytes!("../sounds/start.wav"),
        Sound::Ask => include_bytes!("../sounds/ask.wav"),
        Sound::Done => include_bytes!("../sounds/done.wav"),
        Sound::Error => include_bytes!("../sounds/error.wav"),
    };
    let _ = play(bytes, 1.0, &Cancel::default());
}

//! Mikrofon, pengenal suara Apple, dan semua yang bunyi dari Joki.

use block2::RcBlock;
use joki_core::{loudness, Cancel, Gate, Recorder};
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_avf_audio::{AVAudioEngine, AVAudioFormat, AVAudioPCMBuffer, AVAudioTime};
use objc2_foundation::{NSError, NSLocale, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::process::Command;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

const SILENCE: Duration = Duration::from_millis(1000);
/// Perintah pendek yang sudah jelas nggak perlu ditunggu lama.
const QUICK_SILENCE: Duration = Duration::from_millis(550);
/// Apple membatasi satu sesi pengenalan sekitar semenit.
const MAX_SESSION: Duration = Duration::from_secs(50);
/// Mikrofon yang diam total selama ini berarti perangkatnya ganti atau dicabut.
const DEAD_AIR: Duration = Duration::from_secs(2);

enum Heard {
    Partial(String),
    Final(String),
    Error(String),
}

/// Nomor `Mic` pemiliknya ikut disimpan, supaya mikrofon lama nggak mematikan yang baru.
struct Engine(Retained<AVAudioEngine>, u32);

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            self.0.inputNode().removeTapOnBus(0);
            self.0.stop();
        }
    }
}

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

/// Request yang lagi nerima suara. Diganti tiap kalimat tanpa mematikan mikrofonnya.
struct Inlet(Mutex<Option<Retained<SFSpeechAudioBufferRecognitionRequest>>>);
// Menambah audio ke request boleh dari thread mana pun, dan aksesnya lewat Mutex.
unsafe impl Sync for Inlet {}
unsafe impl Send for Inlet {}
static INLET: Inlet = Inlet(Mutex::new(None));

thread_local! {
    // Cuma disentuh dari main thread.
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
    static APPLE: RefCell<Option<Apple>> = const { RefCell::new(None) };
}

/// Jalankan di main thread, tapi jangan pernah nunggu selamanya.
fn on_main<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .map_err(|e| e.to_string())?;
    rx.recv_timeout(Duration::from_secs(8))
        .map_err(|_| "macOS lama banget ngerespons. Coba lagi.".into())
}

/// Sampel channel pertama, tanpa disalin.
unsafe fn samples(buf: &AVAudioPCMBuffer) -> &[f32] {
    let channels = buf.floatChannelData();
    if channels.is_null() {
        return &[];
    }
    std::slice::from_raw_parts((*channels).as_ptr(), buf.frameLength() as usize)
}

/// Mikrofon yang nyala terus selama ngobrol, jadi nggak ada kata yang kepotong antar kalimat.
/// Jangan dipakai dari main thread.
pub struct Mic {
    app: AppHandle,
    id: u32,
    rx: Receiver<Vec<f32>>,
    pub rate: f64,
}

impl Mic {
    pub fn open(app: &AppHandle) -> Result<Self, String> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        let rate = on_main(app, move || {
            ENGINE.with(|e| e.borrow_mut().take());
            let (engine, rate) = unsafe { start_engine(tx, id) }?;
            ENGINE.with(|e| *e.borrow_mut() = Some(engine));
            Ok::<f64, String>(rate)
        })??;
        Ok(Self {
            app: app.clone(),
            id,
            rx,
            rate,
        })
    }

    /// `None` kalau belum ada suara baru.
    fn read(&self) -> Result<Option<Vec<f32>>, Trouble> {
        match self.rx.recv_timeout(Duration::from_millis(30)) {
            Ok(b) => Ok(Some(b)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(Trouble::Lost),
        }
    }

    /// Buang suara yang masuk selama Joki ngomong.
    pub fn skip(&self) {
        while self.rx.try_recv().is_ok() {}
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        let id = self.id;
        let _ = self.app.run_on_main_thread(move || {
            let mine = ENGINE.with(|e| e.borrow().as_ref().is_some_and(|e| e.1 == id));
            if mine {
                APPLE.with(|a| a.borrow_mut().take());
                ENGINE.with(|e| e.borrow_mut().take());
            }
        });
    }
}

unsafe fn start_engine(tx: Sender<Vec<f32>>, id: u32) -> Result<(Engine, f64), String> {
    let engine = AVAudioEngine::new();
    let input = engine.inputNode();
    let format = input.outputFormatForBus(0);
    let rate = format.sampleRate();
    if rate <= 0.0 || format.channelCount() == 0 {
        // installTap bakal melempar exception kalau formatnya kosong.
        return Err("Mikrofon nggak kebaca. Cek izin Mikrofon.".into());
    }
    let tap = RcBlock::new(
        move |buf: NonNull<AVAudioPCMBuffer>, _: NonNull<AVAudioTime>| {
            let _ = tx.send(samples(buf.as_ref()).to_vec());
        },
    );
    input.installTapOnBus_bufferSize_format_block(0, 1024, Some(&format), RcBlock::as_ptr(&tap));
    engine.prepare();
    let engine = Engine(engine, id);
    engine
        .0
        .startAndReturnError()
        .map_err(|e| format!("Mikrofon gagal nyala: {}", e.localizedDescription()))?;
    Ok((engine, rate))
}

pub fn authorize() -> Result<(), String> {
    use SFSpeechRecognizerAuthorizationStatus as S;
    let denied = || Err("Izin Speech Recognition belum dikasih. Buka halaman Izin di Joki.".into());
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

/// Buka satu request pengenalan. Yang lama ditutup setelah penggantinya siap.
fn recognize(locale: &str, tx: Sender<Heard>) -> Result<(), String> {
    unsafe {
        let locale =
            NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(locale));
        let recognizer = SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale)
            .ok_or("Bahasa ini nggak didukung pengenal suara macOS.")?;
        if !recognizer.isAvailable() {
            return Err("Pengenal suara macOS lagi nggak tersedia.".into());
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

pub enum Trouble {
    /// Mikrofonnya mati. Buka lagi.
    Lost,
    /// Pengenalnya gagal. Boleh dicoba lagi beberapa kali.
    Hiccup(String),
}

/// Yang perlu tahu selama user ngomong.
pub struct Hooks<'a> {
    /// `true` berarti stop dengerin: Joki mau ngomong, atau obrolannya ditutup.
    pub hush: &'a dyn Fn() -> bool,
    pub partial: &'a dyn Fn(&str),
    pub level: &'a dyn Fn(f32),
    /// Ucapannya sudah pasti utuh, jadi nggak usah nunggu lama.
    pub complete: &'a dyn Fn(&str) -> bool,
}

/// Tambahkan suara ke request yang lagi jalan.
fn feed(chunk: &[f32], rate: f64) {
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

/// Satu kalimat lewat pengenal suara Apple. `None` berarti nggak ada yang ngomong.
pub fn hear(mic: &Mic, locale: &str, h: &Hooks) -> Result<Option<String>, Trouble> {
    // Tunggu ada yang mulai ngomong. Sedikit suara sebelumnya disimpan supaya kata pertamanya utuh.
    let mut gate = Gate::default();
    let mut lead: VecDeque<f32> = VecDeque::new();
    let keep = (mic.rate * 0.7) as usize;
    let mut alive = Instant::now();
    loop {
        if (h.hush)() {
            return Ok(None);
        }
        let Some(buf) = mic.read()? else {
            if alive.elapsed() > DEAD_AIR {
                return Err(Trouble::Lost);
            }
            continue;
        };
        alive = Instant::now();
        let level = rms(&buf);
        (h.level)(loudness(level));
        lead.extend(&buf);
        lead.drain(..lead.len().saturating_sub(keep));
        if gate.push(level, buf.len() as f64 / mic.rate * 1000.0) {
            break;
        }
    }

    let (tx, rx) = channel();
    let lang = locale.to_string();
    on_main(&mic.app, move || recognize(&lang, tx))
        .and_then(|r| r)
        .map_err(Trouble::Hiccup)?;
    feed(lead.make_contiguous(), mic.rate);
    let begun = Instant::now();
    let mut changed = Instant::now();
    let mut loud = Instant::now();
    let mut text = String::new();
    let mut quick = false;
    let said = |t: String| Ok(Some(t).filter(|t| !t.trim().is_empty()));
    loop {
        if (h.hush)() {
            return Ok(None);
        }
        if let Some(buf) = mic.read()? {
            alive = Instant::now();
            let level = rms(&buf);
            if level > 0.008 {
                loud = Instant::now();
            }
            (h.level)(loudness(level));
            feed(&buf, mic.rate);
        } else if alive.elapsed() > DEAD_AIR {
            return Err(Trouble::Lost);
        }
        while let Ok(heard) = rx.try_recv() {
            match heard {
                Heard::Partial(t) if t != text && !t.is_empty() => {
                    text = t;
                    changed = Instant::now();
                    quick = (h.complete)(&text);
                    (h.partial)(&text);
                }
                Heard::Partial(_) => {}
                Heard::Final(t) => return said(t),
                Heard::Error(_) if !text.is_empty() => return said(text),
                // Bunyi yang bukan omongan. Itu bukan masalah.
                Heard::Error(_) if begun.elapsed() > Duration::from_millis(1500) => {
                    return Ok(None)
                }
                Heard::Error(e) => return Err(Trouble::Hiccup(e)),
            }
        }
        if text.is_empty() {
            // Ternyata cuma bunyi lewat.
            if loud.elapsed() > Duration::from_secs(3) || begun.elapsed() > MAX_SESSION {
                return Ok(None);
            }
        } else if changed.elapsed() > if quick { QUICK_SILENCE } else { SILENCE }
            || begun.elapsed() > MAX_SESSION
        {
            return said(text);
        }
    }
}

/// Satu kalimat jadi WAV, buat provider online. `None` berarti nggak ada yang ngomong.
pub fn record(mic: &Mic, talking: &dyn Fn(bool), h: &Hooks) -> Result<Option<Vec<u8>>, Trouble> {
    let mut rec = Recorder::new(mic.rate);
    let mut alive = Instant::now();
    while !rec.finished() {
        if (h.hush)() {
            return Ok(None);
        }
        if let Some(buf) = mic.read()? {
            alive = Instant::now();
            (h.level)(rec.push(&buf));
            talking(rec.talking());
        } else if alive.elapsed() > DEAD_AIR {
            return Err(Trouble::Lost);
        }
    }
    Ok(rec.heard().then(|| rec.wav()))
}

fn rms(s: &[f32]) -> f32 {
    (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
}

/// Tunggu sampai selesai, dibatalkan, atau kelamaan. `true` kalau prosesnya sukses.
fn wait(mut cmd: Command, most: Duration, cancel: &Cancel) -> bool {
    let begun = Instant::now();
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    loop {
        // Perangkat audio yang macet nggak boleh ikut bikin Joki macet.
        if cancel.is_cancelled() || begun.elapsed() > most {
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
        if wait(cmd, Duration::from_secs(60), cancel) {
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
pub fn play(bytes: &[u8], speed: f32, most: Duration, cancel: &Cancel) -> Result<(), String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    // Folder temp macOS privat per user; filenya langsung dihapus setelah diputar.
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("joki-{}-{n}.audio", std::process::id()));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("/usr/bin/afplay");
    cmd.args(["-r", &speed.to_string()]).arg(&path);
    let ok = wait(cmd, most, cancel);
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
    let _ = play(bytes, 1.0, Duration::from_secs(2), &Cancel::default());
}

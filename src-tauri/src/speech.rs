//! The microphone, Apple's speech recogniser, and everything that Joki plays aloud.

use crate::capture::{self, Grant, Speaker, Tape};
use crate::live::Line;
use block2::RcBlock;
use joki_core::{
    loudness, tidy, Cancel, Echo, Gate, Hark, LiveText, Recorder, Shrink, Sound, Utterance, STILL,
};
use joki_core::{t, tr};
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_avf_audio::{AVAudioFormat, AVAudioPCMBuffer, AVAudioPlayer};
use objc2_foundation::{NSData, NSError, NSLocale, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// Apple limits a recognition session to about a minute.
const MAX_SESSION: Duration = Duration::from_secs(50);
/// A microphone that is completely silent for this long means the device was changed or unplugged.
const DEAD_AIR: Duration = Duration::from_secs(2);
/// Below this the sentence is already certain, so the official version need not be waited for.
const SURE: Duration = Duration::from_millis(450);
/// A pause of this length is enough to ask for the official text.
const EARLY_MS: f64 = 330.0;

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

/// The microphone that stays on throughout the conversation, so no word is cut off between
/// sentences. The Mac's own sound has already been removed from the result.
pub struct Mic {
    tape: Tape,
    /// When the last chunk of sound that was read entered the microphone.
    at: Cell<f64>,
    device: u32,
    side: RefCell<Side>,
}

/// What is needed to recognise the Mac's own sound.
struct Side {
    /// The speaker currently in use, and whether it is a headphone.
    output: Option<(u32, bool)>,
    speaker: Option<(Speaker, Echo)>,
    coming: Option<Receiver<Result<Speaker, String>>>,
    checked: Instant,
    watch: Option<Watch>,
    hark: Hark,
}

/// The microphone, the speaker, and the sample rate of both.
type Pair = (u32, Option<u32>, u32, u32);
static KEPT: Mutex<Option<(Pair, Echo)>> = Mutex::new(None);

impl Drop for Mic {
    fn drop(&mut self) {
        let side = self.side.get_mut();
        let speaker = side.output.map(|(d, _)| d);
        if let Some((s, echo)) = side.speaker.take() {
            let key = (
                self.device,
                speaker,
                self.tape.rate as u32,
                s.tape.rate as u32,
            );
            *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, echo));
        }
    }
}

/// A note every half second for tests in CI, enabled through `JOKI_EAR`.
#[derive(Default)]
struct Watch {
    since: Option<Instant>,
    raw: f32,
    level: f32,
    samples: usize,
    rings: u32,
    state: (f32, f32, f32, bool),
}

impl Watch {
    fn note(&mut self, raw: f32, s: &Sound, state: Option<(f32, f32, f32, bool)>) {
        self.raw = self.raw.max(raw);
        self.level = self.level.max(s.level);
        self.samples += s.samples.len();
        if let Some(s) = state {
            self.rings += u32::from(s.3);
            if s.0 >= self.state.0 {
                self.state = s;
            }
        }
        let since = *self.since.get_or_insert_with(Instant::now);
        if since.elapsed() < Duration::from_millis(500) {
            return;
        }
        let (mic, gentle, strict, _) = self.state;
        crate::log::write(&format!(
            "ear: mic {:.3} (rms {mic:.3}, gentle {gentle:.3}, strict {strict:.3}), user {:.3}, \
             speaker {} times, {} samples in {} ms",
            self.raw,
            self.level,
            self.rings,
            self.samples,
            since.elapsed().as_millis()
        ));
        *self = Self {
            since: Some(Instant::now()),
            ..Self::default()
        };
    }
}

impl Mic {
    /// As fast as possible, so the user's first word is not missed.
    pub fn open() -> Result<Self, String> {
        let device = capture::default_mic()
            .ok_or(t("Nggak ada mikrofon yang kebaca.", "No microphone found."))?;
        let tape = Tape::start(device).map_err(|e| {
            tr!(
                "Mikrofonnya gagal nyala. {e}",
                "The microphone would not start. {e}"
            )
        })?;
        let tape_rate = tape.rate;
        let mic = Self {
            tape,
            at: Cell::new(capture::now()),
            device,
            side: RefCell::new(Side {
                output: None,
                speaker: None,
                coming: None,
                checked: Instant::now(),
                watch: std::env::var_os("JOKI_EAR").map(|_| Watch::default()),
                hark: Hark::new(tape_rate),
            }),
        };
        mic.follow_speaker(&mut mic.side.borrow_mut());
        Ok(mic)
    }

    pub fn rate(&self) -> f64 {
        self.tape.rate
    }

    /// Using headphones, so Joki's voice cannot possibly be heard here.
    pub fn private(&self) -> bool {
        let side = self.side.borrow();
        side.output.is_some_and(|(_, headphones)| headphones)
    }

    /// The filter that has already learned this room and speaker is used again in the next
    /// conversation.
    fn echo(&self, speaker: Option<u32>, rate: f64) -> Option<Echo> {
        let key = (self.device, speaker, self.rate() as u32, rate as u32);
        let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).take();
        kept.filter(|(k, _)| *k == key)
            .map(|(_, e)| e)
            .or_else(|| Echo::new(self.rate(), rate))
    }

    /// Sets up the filter for the speaker currently in use. It is opened in the background because
    /// it may wait for permission.
    fn follow_speaker(&self, side: &mut Side) {
        let now = capture::default_speaker().map(|d| (d, capture::is_headphones(d)));
        let changed = side.speaker.as_ref().is_some_and(|(s, _)| s.changed());
        if now == side.output && !changed {
            return;
        }
        side.output = now;
        side.speaker = None;
        side.coming = None;
        let Some((_, false)) = now else { return };
        let (tx, rx) = channel();
        side.coming = Some(rx);
        std::thread::spawn(move || {
            let allowed = match capture::granted() {
                Grant::Yes => true,
                Grant::No => false,
                Grant::Unasked => capture::ask(),
            };
            let _ = tx.send(match allowed {
                true => Speaker::open(),
                false => Err(t(
                    "izin suara laptop belum dikasih",
                    "laptop audio permission was not granted",
                )
                .into()),
            });
        });
    }

    fn look_around(&self) -> Result<(), Trouble> {
        let mut side = self.side.borrow_mut();
        if let Some(Ok(new)) = side.coming.as_ref().map(Receiver::try_recv) {
            side.coming = None;
            let ready = new.and_then(|s| {
                let speaker = side.output.map(|(d, _)| d);
                let echo = self.echo(speaker, s.tape.rate).ok_or(tr!(
                    "{} Hz nggak didukung",
                    "{} Hz is not supported",
                    s.tape.rate
                ))?;
                Ok((s, echo))
            });
            match ready {
                Ok(s) => {
                    crate::log::write(&format!("laptop audio filtered, {} Hz", s.0.tape.rate));
                    side.speaker = Some(s);
                }
                Err(e) => crate::log::write(&format!("laptop audio not filtered: {e}")),
            }
        }
        if side.checked.elapsed() > Duration::from_secs(1) {
            side.checked = Instant::now();
            self.follow_speaker(&mut side);
            let same = capture::default_mic() == Some(self.device);
            if !same || capture::rate(self.device) != Some(self.rate()) {
                return Err(Trouble::Lost);
            }
        }
        Ok(())
    }

    /// `None` if there is no new sound yet.
    fn read(&self) -> Result<Option<Sound>, Trouble> {
        self.look_around()?;
        let mut side = self.side.borrow_mut();
        let mut next = match self.tape.rx.recv_timeout(Duration::from_millis(30)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => return Ok(None),
            Err(RecvTimeoutError::Disconnected) => return Err(Trouble::Lost),
        };
        if let Some((s, echo)) = &mut side.speaker {
            for c in s.tape.rx.try_iter() {
                echo.speaker(c.at, &c.samples);
            }
        }
        let mut out = Sound::default();
        let mut raw = 0.0f32;
        while let Some(c) = next {
            self.at.set(c.at);
            raw = c.samples.iter().fold(raw, |m, s| m.max(s.abs()));
            let s = match &mut side.speaker {
                Some((_, echo)) => echo.clean(c.at, &c.samples),
                None => {
                    let mut s = Sound::raw(c.samples);
                    s.probe.clone_from(&s.samples);
                    s
                }
            };
            out.probe.extend(s.probe);
            out.level = out.level.max(s.level);
            out.ringing |= s.ringing;
            out.samples.extend(s.samples);
            let short = (out.samples.len() as f64) < self.rate() * 0.02;
            next = short.then(|| self.tape.rx.try_recv().ok()).flatten();
        }
        let voice = side.hark.hear(&out.probe);
        // A video with people talking is also a human voice. Only what truly comes from in front of
        // the microphone is counted.
        out.voice = if out.ringing && out.level == 0.0 {
            0.0
        } else {
            voice
        };
        out.maybe = voice;
        let state = side.speaker.as_ref().map(|(_, e)| e.state());
        if let Some(w) = &mut side.watch {
            w.note(raw, &out, state);
        }
        Ok(Some(out))
    }

    /// Tells the room: this sound, and when it came in.
    fn tell(&self, room: &dyn Room, s: &Sound) {
        room.clock(self.at.get());
        room.sound(s, self.ms(s));
    }

    fn ms(&self, s: &Sound) -> f64 {
        s.samples.len() as f64 / self.rate() * 1000.0
    }
}

pub fn authorize() -> Result<(), String> {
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

/// Opens one recognition request. The old one is closed after its replacement is ready.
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

pub enum Trouble {
    /// The microphone went off. Open it again.
    Lost,
    /// The recogniser failed. It may be retried a few times.
    Hiccup(String),
}

/// The state around the microphone, and who needs to know while the user is speaking.
pub trait Room {
    /// Forget everything, the conversation is closed.
    fn hush(&self) -> bool;
    /// The microphone was just muted. What has already been heard is still used.
    fn cut(&self) -> bool;
    /// Joki is speaking.
    fn speaking(&self) -> bool;
    /// The user starts speaking. Joki stops.
    fn voice(&self);
    /// It seems to be the user, but it could also be Joki's own voice. It will be found out later
    /// from the words, so Joki's speech is left running.
    fn suspect(&self);
    /// It is not yet known who that is.
    fn unsure(&self) -> bool;
    fn partial(&self, text: &str);
    /// The next sound entered the microphone at this time. It can be much later than now, if
    /// something was waited for earlier.
    fn clock(&self, at: f64);
    /// The sound that just came in, and its length in milliseconds.
    fn sound(&self, s: &Sound, ms: f64);
    /// The user was silent for this long, then continued speaking.
    fn paused(&self, _ms: f64) {}
    /// How long the silence must last before this utterance is considered finished.
    fn settle(&self, text: &str) -> Duration;
}

/// Adds sound to the request that is currently running.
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

/// How tall the sound line is on the island. Noise only makes it move a little, so the user knows
/// when the sound is really being heard.
pub fn shown(s: &Sound) -> f32 {
    loudness(s.level) * if s.voice > STILL { 1.0 } else { 0.3 }
}

/// Waits for someone to start speaking. The result is a little of the sound before, so the first
/// word is complete. `idle` is called repeatedly while waiting.
fn wait_for_voice(
    mic: &Mic,
    room: &dyn Room,
    mut idle: impl FnMut(),
) -> Result<Option<Vec<f32>>, Trouble> {
    let mut gate = Gate::default();
    let mut lead: VecDeque<f32> = VecDeque::new();
    let mut alive = Instant::now();
    loop {
        if room.hush() || room.cut() {
            return Ok(None);
        }
        let Some(s) = mic.read()? else {
            if alive.elapsed() > DEAD_AIR {
                return Err(Trouble::Lost);
            }
            continue;
        };
        alive = Instant::now();
        idle();
        mic.tell(room, &s);
        let own = room.speaking();
        // While Joki is speaking, less is kept, so the words are not carried along in large
        // amounts.
        let keep = mic.rate() * if own { 0.7 } else { 1.0 };
        lead.extend(&s.samples);
        lead.drain(..lead.len().saturating_sub(keep as usize));
        let strikes = strikes();
        let enough = match (own, s.ringing) {
            (true, _) => 110.0 * (1.0 + 0.4 * f64::from(strikes)),
            (_, true) => 110.0,
            _ => 80.0,
        };
        // The first time, anything resembling a human voice is suspected. After a mistake, only
        // what is certainly not from the speaker.
        let voice = match own && strikes == 0 {
            true => s.maybe,
            false => s.voice,
        };
        if !gate.push(voice, mic.ms(&s), enough) {
            continue;
        }
        match own && !mic.private() {
            true => room.suspect(),
            false => room.voice(),
        }
        return Ok(Some(lead.into()));
    }
}

/// How many times Joki's own voice was mistaken for the user. It goes down again once the user
/// really interrupts.
static STRIKES: AtomicU32 = AtomicU32::new(0);

/// The more often it is mistaken, the more evidence is required. At most 3.
pub fn strikes() -> u32 {
    STRIKES.load(Ordering::SeqCst).min(3)
}

/// The outcome of what was just suspected.
pub fn learn(was_user: bool) {
    let n = STRIKES.load(Ordering::SeqCst);
    let next = if was_user { n / 2 } else { (n + 1).min(6) };
    STRIKES.store(next, Ordering::SeqCst);
}

/// One sentence through a realtime provider. `None` means nobody spoke.
pub fn stream(
    mic: &Mic,
    line: &mut Line,
    reopen: &dyn Fn() -> Line,
    room: &dyn Room,
) -> Result<Option<String>, Trouble> {
    // The server closed a connection that had not been used for a long time. It is reconnected now,
    // not later when the user is already speaking.
    let idle = || {
        if line.read().is_err() && line.born.elapsed() > Duration::from_secs(8) {
            *line = reopen();
        }
    };
    let Some(lead) = wait_for_voice(mic, room, idle)? else {
        return Ok(None);
    };
    let mut small = Shrink::new(mic.rate());
    // Kept so it can be resent if the connection drops in the middle of a sentence.
    let mut sent = pcm16(&small.push(&lead));
    let mut retried = false;
    line.audio(&sent);
    let begun = Instant::now();
    let mut alive = begun;
    let mut turn = Utterance::default();
    // Sent every 100 ms, as the provider recommends.
    let batch = pcm_rate(mic.rate()) as usize / 10 * 2;
    let mut pending: Vec<u8> = vec![];
    // There is speech that has not yet been asked to be finalised.
    let mut fresh = true;
    let mut part = Instant::now();
    let mut parts = 0;
    let mut asked = Instant::now();
    loop {
        if room.hush() {
            line.commit();
            line.abandon();
            return Ok(None);
        }
        if let Some(s) = mic.read()? {
            alive = Instant::now();
            mic.tell(room, &s);
            turn.hear(s.voice, mic.ms(&s));
            fresh |= turn.talking();
            // Sent continuously, also when it seems silent. If the guess is wrong, the speech still
            // gets through.
            pending.extend(pcm16(&small.push(&s.samples)));
            if pending.len() >= batch {
                line.audio(&pending);
                sent.append(&mut pending);
            }
        } else if alive.elapsed() > DEAD_AIR {
            return Err(Trouble::Lost);
        }
        match line.read() {
            Ok(None) => {}
            Ok(Some(LiveText::Partial(t))) => {
                if turn.read(&t) {
                    if let Some(ms) = turn.resumed() {
                        room.paused(ms);
                    }
                    room.partial(turn.text());
                }
            }
            Ok(Some(LiveText::Final(t))) => {
                sent.clear();
                if turn.seal(&t) {
                    room.partial(turn.text());
                }
            }
            Ok(Some(_)) => {}
            Err(e) => {
                let owed = line.waiting();
                *line = reopen();
                if retried {
                    return Err(Trouble::Hiccup(e));
                }
                retried = true;
                line.audio(&sent);
                if owed {
                    line.commit();
                    asked = Instant::now();
                }
            }
        }
        let settle = room.settle(turn.text());
        let over = turn.over(settle, room.unsure()) || room.cut() || begun.elapsed() > MAX_SESSION;
        // As soon as the user pauses, the chunk is immediately asked to be finalised. The official
        // text is far more accurate than the interim one, and usually arrives before the turn is
        // considered finished. Asking too often makes the model worse, so a gap is left between
        // requests.
        let pause = turn.paused(EARLY_MS)
            && !turn.text().is_empty()
            && (parts == 0 || part.elapsed() > Duration::from_millis(1500));
        if fresh && (over || pause) {
            line.audio(&pending);
            sent.append(&mut pending);
            line.commit();
            (asked, part, fresh, parts) = (Instant::now(), Instant::now(), false, parts + 1);
        }
        if !over {
            continue;
        }
        let patience = if room.cut() { 150 } else { 650 };
        // A short command that is already clear does not need to wait for anything else.
        if !line.waiting()
            || turn.text().is_empty()
            || settle <= SURE
            || asked.elapsed() > Duration::from_millis(patience)
        {
            line.abandon();
            break;
        }
    }
    let text = turn.text().to_string();
    Ok(Some(text).filter(|t| !t.is_empty()))
}

fn pcm16(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
        .collect()
}

fn group(rate: f64) -> usize {
    ((rate / 16_000.0) as usize).max(1)
}

/// Samples per second coming out of `Shrink`.
pub fn pcm_rate(rate: f64) -> u32 {
    (rate / group(rate) as f64) as u32
}

/// One sentence through Apple's speech recogniser. `None` means nobody spoke.
pub fn hear(
    app: &AppHandle,
    mic: &Mic,
    locale: &str,
    room: &dyn Room,
) -> Result<Option<String>, Trouble> {
    let Some(lead) = wait_for_voice(mic, room, || {})? else {
        return Ok(None);
    };
    let (tx, rx) = channel();
    let lang = locale.to_string();
    on_main(app, move || recognize(&lang, tx))
        .and_then(|r| r)
        .map_err(Trouble::Hiccup)?;
    feed(&lead, mic.rate());
    let begun = Instant::now();
    let mut alive = begun;
    let mut turn = Utterance::default();
    let said = |t: &str| Ok(Some(tidy(t)).filter(|t| !t.is_empty()));
    loop {
        if room.hush() {
            return Ok(None);
        }
        if let Some(mut s) = mic.read()? {
            alive = Instant::now();
            turn.hear(s.voice, mic.ms(&s));
            mic.tell(room, &s);
            if turn.quiet() {
                s.samples.fill(0.0);
            }
            feed(&s.samples, mic.rate());
        } else if alive.elapsed() > DEAD_AIR {
            return Err(Trouble::Lost);
        }
        while let Ok(heard) = rx.try_recv() {
            match heard {
                Heard::Partial(t) => {
                    if turn.read(&t) {
                        if let Some(ms) = turn.resumed() {
                            room.paused(ms);
                        }
                        room.partial(turn.text());
                    }
                }
                Heard::Final(t) => return said(&t),
                Heard::Error(_) if !turn.text().is_empty() => return said(turn.text()),
                // A sound that is not speech. That is not a problem.
                Heard::Error(_) if begun.elapsed() > Duration::from_millis(1500) => {
                    return Ok(None)
                }
                Heard::Error(e) => return Err(Trouble::Hiccup(e)),
            }
        }
        if turn.over(room.settle(turn.text()), room.unsure())
            || room.cut()
            || begun.elapsed() > MAX_SESSION
        {
            return said(turn.text());
        }
    }
}

/// One sentence as WAV, for online providers. `None` means nobody spoke.
pub fn record(mic: &Mic, room: &dyn Room) -> Result<Option<Vec<u8>>, Trouble> {
    let Some(lead) = wait_for_voice(mic, room, || {})? else {
        return Ok(None);
    };
    let mut rec = Recorder::new(mic.rate());
    let mut first = Sound::raw(lead);
    first.voice = 1.0;
    rec.push(&first);
    let mut alive = Instant::now();
    while !rec.finished() && !room.cut() {
        if room.hush() {
            return Ok(None);
        }
        if let Some(s) = mic.read()? {
            alive = Instant::now();
            rec.push(&s);
            mic.tell(room, &s);
        } else if alive.elapsed() > DEAD_AIR {
            return Err(Trouble::Lost);
        }
    }
    Ok(rec.heard().then(|| rec.wav()))
}

/// Joki's volume, in percent. The player follows this smoothly.
static VOLUME: AtomicU32 = AtomicU32::new(100);

/// While this is alive, Joki speaks softly. The speech keeps running: a player that is frozen
/// midway makes macOS repeat its last chunk of sound over and over.
pub struct Soft;

impl Soft {
    pub fn start() -> Self {
        VOLUME.store(25, Ordering::SeqCst);
        Self
    }
}

impl Drop for Soft {
    fn drop(&mut self) {
        VOLUME.store(100, Ordering::SeqCst);
    }
}

/// Waits until it finishes, is cancelled, or takes too long. `true` if the process succeeded.
fn run(mut cmd: Command, most: Duration, cancel: &Cancel) -> bool {
    let begun = Instant::now();
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    loop {
        // A stuck audio device must not make Joki stuck too.
        if cancel.is_cancelled() || begun.elapsed() > most {
            let _ = child.kill();
            let _ = child.wait();
            return true;
        }
        match child.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return false,
        }
    }
}

/// The built-in macOS voice. It is made into a file first, so there is only one player.
pub fn speak(text: &str, voice: &str, speed: f32, cancel: &Cancel) {
    let path = temp_audio("aiff");
    // The voice may not have been downloaded yet; repeat with the system's default voice.
    for voice in [Some(voice), None] {
        let mut cmd = Command::new("/usr/bin/say");
        if let Some(v) = voice.filter(|v| !v.is_empty()) {
            cmd.args(["-v", v]);
        }
        cmd.args(["-r", &format!("{:.0}", 180.0 * speed), "-o"]);
        cmd.arg(&path).arg("--").arg(text);
        if run(cmd, Duration::from_secs(20), cancel) {
            break;
        }
    }
    let audio = std::fs::read(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    if !cancel.is_cancelled() && !audio.is_empty() {
        let _ = play(&audio, 1.0, cancel);
    }
}

/// The macOS temp folder is private to each user. The file is deleted after use.
fn temp_audio(kind: &str) -> std::path::PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("joki-{}-{n}.{kind}", std::process::id()))
}

/// (name, language) from `say -v ?`, only Indonesian and English.
pub fn voices() -> Vec<(String, String)> {
    let Ok(out) = Command::new("/usr/bin/say").args(["-v", "?"]).output() else {
        return vec![];
    };
    // Example line: `Bad News            en_US    # Hello! My name is Bad News.`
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

/// Plays Joki's voice (WAV, AIFF, or MP3) until it ends or is cut off.
pub fn play(bytes: &[u8], speed: f32, cancel: &Cancel) -> Result<(), String> {
    if objc2::rc::autoreleasepool(|_| perform(bytes, speed, cancel)) {
        return Ok(());
    }
    crate::log::write("the audio player will not start, using afplay");
    aloud(bytes, speed, Duration::from_secs(60), cancel)
}

/// `false` if the sound could not start.
fn perform(bytes: &[u8], speed: f32, cancel: &Cancel) -> bool {
    let data = NSData::with_bytes(bytes);
    let player = unsafe { AVAudioPlayer::initWithData_error(AVAudioPlayer::alloc(), &data) };
    let Ok(player) = player else { return false };
    let long = unsafe {
        if (speed - 1.0).abs() > 0.01 {
            player.setEnableRate(true);
            player.setRate(speed.clamp(0.5, 2.0));
        }
        if !player.prepareToPlay() || !player.play() {
            return false;
        }
        player.duration() / f64::from(speed.clamp(0.5, 2.0))
    };
    let begun = Instant::now();
    // A stuck audio device must not make Joki stuck too.
    let most = Duration::from_secs_f64(long.clamp(0.0, 600.0) + 3.0);
    let mut volume = 100;
    while unsafe { player.isPlaying() } && begun.elapsed() < most {
        if cancel.is_cancelled() {
            // Cut off abruptly, it makes a "tick" sound.
            unsafe { player.setVolume_fadeDuration(0.0, 0.05) };
            std::thread::sleep(Duration::from_millis(60));
            break;
        }
        let want = VOLUME.load(Ordering::SeqCst);
        if want != volume {
            let slow = if want < volume { 0.12 } else { 0.4 };
            unsafe { player.setVolume_fadeDuration(want as f32 / 100.0, slow) };
            volume = want;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    unsafe { player.stop() };
    true
}

/// Plays through another process.
fn aloud(bytes: &[u8], speed: f32, most: Duration, cancel: &Cancel) -> Result<(), String> {
    let path = temp_audio("audio");
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("/usr/bin/afplay");
    cmd.args(["-r", &speed.to_string()]).arg(&path);
    let ok = run(cmd, most, cancel);
    let _ = std::fs::remove_file(&path);
    ok.then_some(())
        .ok_or(t("Suaranya nggak bisa diputar.", "Could not play the audio.").into())
}

pub enum Chime {
    Start,
    Ask,
    Done,
    Error,
}

pub fn chime(c: Chime) {
    let bytes: &[u8] = match c {
        Chime::Start => include_bytes!("../sounds/start.wav"),
        Chime::Ask => include_bytes!("../sounds/ask.wav"),
        Chime::Done => include_bytes!("../sounds/done.wav"),
        Chime::Error => include_bytes!("../sounds/error.wav"),
    };
    let _ = aloud(bytes, 1.0, Duration::from_secs(2), &Cancel::default());
}

//! Mikrofon, pengenal suara Apple, dan semua yang bunyi dari Joki.

use crate::capture::{self, Grant, Speaker, Tape};
use crate::live::Line;
use block2::RcBlock;
use joki_core::{loudness, tidy, Cancel, Echo, Gate, LiveText, Recorder, Shrink, Sound, Utterance};
use joki_core::{t, tr};
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_avf_audio::{AVAudioFormat, AVAudioPCMBuffer};
use objc2_foundation::{NSError, NSLocale, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// Apple membatasi satu sesi pengenalan sekitar semenit.
const MAX_SESSION: Duration = Duration::from_secs(50);
/// Mikrofon yang diam total selama ini berarti perangkatnya ganti atau dicabut.
const DEAD_AIR: Duration = Duration::from_secs(2);
/// Di bawah ini kalimatnya sudah pasti, jadi versi resminya nggak usah ditunggu.
const SURE: Duration = Duration::from_millis(450);
/// Jeda selama ini sudah cukup buat minta teks resminya.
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

/// Request yang lagi nerima suara. Diganti tiap kalimat tanpa mematikan mikrofonnya.
struct Inlet(Mutex<Option<Retained<SFSpeechAudioBufferRecognitionRequest>>>);
// Menambah audio ke request boleh dari thread mana pun, dan aksesnya lewat Mutex.
unsafe impl Sync for Inlet {}
unsafe impl Send for Inlet {}
static INLET: Inlet = Inlet(Mutex::new(None));

thread_local! {
    // Cuma disentuh dari main thread.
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
    rx.recv_timeout(Duration::from_secs(8)).map_err(|_| {
        t(
            "macOS lama banget ngerespons. Coba lagi.",
            "macOS took too long. Try again.",
        )
        .into()
    })
}

/// Mikrofon yang nyala terus selama ngobrol, jadi nggak ada kata yang kepotong antar kalimat.
/// Suara laptop sendiri sudah dibuang dari hasilnya.
pub struct Mic {
    tape: Tape,
    device: u32,
    side: RefCell<Side>,
}

/// Yang dibutuhkan buat ngenalin suara laptop sendiri.
struct Side {
    /// Speaker yang lagi dipakai, dan apakah itu headphone.
    output: Option<(u32, bool)>,
    speaker: Option<(Speaker, Echo)>,
    coming: Option<Receiver<Result<Speaker, String>>>,
    checked: Instant,
    watch: Option<Watch>,
    /// Suara yang sudah telanjur dibaca, tapi punya kalimat berikutnya.
    kept: VecDeque<Sound>,
}

/// Mikrofon, speaker, dan kecepatan sampel keduanya.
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

/// Catatan tiap setengah detik buat tes di CI, nyala lewat `JOKI_TELINGA`.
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
            "telinga: mic {:.3} (rms {mic:.3}, lembut {gentle:.3}, ketat {strict:.3}), user {:.3}, \
             speaker {} kali, {} sampel dalam {} ms",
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
    /// Secepat mungkin, supaya kata pertama user nggak kelewat.
    pub fn open() -> Result<Self, String> {
        let device = capture::default_mic()
            .ok_or(t("Nggak ada mikrofon yang kebaca.", "No microphone found."))?;
        let tape = Tape::start(device).map_err(|e| {
            tr!(
                "Mikrofonnya gagal nyala. {e}",
                "The microphone would not start. {e}"
            )
        })?;
        let mic = Self {
            tape,
            device,
            side: RefCell::new(Side {
                output: None,
                speaker: None,
                coming: None,
                checked: Instant::now(),
                watch: std::env::var_os("JOKI_TELINGA").map(|_| Watch::default()),
                kept: VecDeque::new(),
            }),
        };
        mic.follow_speaker(&mut mic.side.borrow_mut());
        Ok(mic)
    }

    pub fn rate(&self) -> f64 {
        self.tape.rate
    }

    /// Sudah terbukti suara Joki sendiri nggak kedengeran di sini, jadi nggak perlu tutup kuping.
    pub fn clear(&self) -> bool {
        let side = self.side.borrow();
        side.speaker.as_ref().is_some_and(|(_, e)| e.proven())
            || side.output.is_some_and(|(_, headphones)| headphones)
    }

    /// Suara Joki sendiri ternyata masih kedengeran.
    pub fn doubt(&self) {
        if let Some((_, e)) = &mut self.side.borrow_mut().speaker {
            e.doubt();
        }
    }

    /// Penyaring yang sudah hafal ruangan dan speaker ini dipakai lagi di obrolan berikutnya.
    fn echo(&self, speaker: Option<u32>, rate: f64) -> Option<Echo> {
        let key = (self.device, speaker, self.rate() as u32, rate as u32);
        let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).take();
        kept.filter(|(k, _)| *k == key)
            .map(|(_, e)| e)
            .or_else(|| Echo::new(self.rate(), rate))
    }

    /// Pasang penyaring buat speaker yang lagi dipakai. Dibuka di belakang karena bisa nunggu izin.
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
                false => Err("izin suara laptop belum dikasih".into()),
            });
        });
    }

    fn look_around(&self) -> Result<(), Trouble> {
        let mut side = self.side.borrow_mut();
        if let Some(Ok(new)) = side.coming.as_ref().map(Receiver::try_recv) {
            side.coming = None;
            let ready = new.and_then(|s| {
                let speaker = side.output.map(|(d, _)| d);
                let echo = self
                    .echo(speaker, s.tape.rate)
                    .ok_or(format!("{} Hz nggak didukung", s.tape.rate))?;
                Ok((s, echo))
            });
            match ready {
                Ok(s) => {
                    crate::log::write(&format!("suara laptop disaring, {} Hz", s.0.tape.rate));
                    side.speaker = Some(s);
                }
                Err(e) => crate::log::write(&format!("suara laptop nggak disaring: {e}")),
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

    /// `None` kalau belum ada suara baru.
    fn read(&self) -> Result<Option<Sound>, Trouble> {
        self.look_around()?;
        let mut side = self.side.borrow_mut();
        if let Some(s) = side.kept.pop_front() {
            return Ok(Some(s));
        }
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
            raw = c.samples.iter().fold(raw, |m, s| m.max(s.abs()));
            let s = match &mut side.speaker {
                Some((_, echo)) => echo.clean(c.at, &c.samples),
                None => Sound::raw(c.samples),
            };
            out.level = out.level.max(s.level);
            out.ringing |= s.ringing;
            out.samples.extend(s.samples);
            let short = (out.samples.len() as f64) < self.rate() * 0.02;
            next = short.then(|| self.tape.rx.try_recv().ok()).flatten();
        }
        let state = side.speaker.as_ref().map(|(_, e)| e.state());
        if let Some(w) = &mut side.watch {
            w.note(raw, &out, state);
        }
        Ok(Some(out))
    }

    /// Buang suara yang masuk selama Joki ngomong. Tetap lewat penyaring, supaya dia belajar.
    pub fn skip(&self) -> Result<(), Trouble> {
        self.read().map(drop)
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

/// Buka satu request pengenalan. Yang lama ditutup setelah penggantinya siap.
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

/// Keadaan di sekitar mikrofon, dan siapa yang perlu tahu selama user ngomong.
pub trait Room {
    /// Lupakan semuanya: obrolannya ditutup, atau Joki mau ngomong dan nggak bisa sambil dengerin.
    fn hush(&self) -> bool;
    /// Mikrofonnya baru dibisukan. Yang sudah kedengeran tetap dipakai.
    fn cut(&self) -> bool;
    /// Joki lagi ngomong.
    fn speaking(&self) -> bool;
    /// User mulai ngomong.
    fn voice(&self);
    fn partial(&self, text: &str);
    /// 0 sampai 1.
    fn level(&self, loud: f32);
    /// User diam selama ini, terus lanjut ngomong.
    fn paused(&self, _ms: f64) {}
    /// Berapa lama harus hening sampai ucapan ini dianggap selesai.
    fn settle(&self, text: &str) -> Duration;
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

/// Tunggu ada yang mulai ngomong. Hasilnya sedikit suara sebelumnya, supaya kata pertamanya utuh,
/// dan keras suara ruangannya. `idle` dipanggil terus selama nunggu.
fn wait_for_voice(
    mic: &Mic,
    room: &dyn Room,
    mut idle: impl FnMut(),
) -> Result<Option<(Vec<f32>, f32)>, Trouble> {
    let mut gate = Gate::default();
    let mut lead: VecDeque<f32> = VecDeque::new();
    let keep = mic.rate() as usize;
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
        room.level(loudness(s.level));
        lead.extend(&s.samples);
        lead.drain(..lead.len().saturating_sub(keep));
        // Makin mungkin yang bunyi itu laptopnya sendiri, makin ketat syaratnya.
        let (least, need) = match (room.speaking(), s.ringing) {
            (true, _) => (0.012, 260.0),
            (_, true) => (0.012, 170.0),
            _ => (0.0, 90.0),
        };
        let level = if s.level < least { 0.0 } else { s.level };
        if gate.push(level, mic.ms(&s), need) {
            room.voice();
            return Ok(Some((lead.into(), gate.noise())));
        }
    }
}

/// Satu kalimat lewat provider realtime. `None` berarti nggak ada yang ngomong.
pub fn stream(
    mic: &Mic,
    line: &mut Line,
    reopen: &dyn Fn() -> Line,
    room: &dyn Room,
) -> Result<Option<String>, Trouble> {
    // Server nutup sambungan yang lama nggak dipakai. Disambung lagi sekarang, bukan nanti waktu
    // user keburu ngomong.
    let idle = || {
        if line.read().is_err() && line.born.elapsed() > Duration::from_secs(8) {
            *line = reopen();
        }
    };
    let Some((lead, noise)) = wait_for_voice(mic, room, idle)? else {
        return Ok(None);
    };
    let mut small = Shrink::new(mic.rate());
    // Disimpan buat dikirim ulang kalau sambungannya putus di tengah kalimat.
    let mut sent = pcm16(&small.push(&lead));
    let mut retried = false;
    line.audio(&sent);
    let begun = Instant::now();
    let mut alive = begun;
    let mut turn = Utterance::after(noise);
    // Dikirim per 100 ms, sesuai saran providernya.
    let batch = pcm_rate(mic.rate()) as usize / 10 * 2;
    let mut pending: Vec<u8> = vec![];
    // Suara sejak potongan terakhir ditutup. Kalau user lanjut, ini jadi awal potongan berikutnya.
    let mut late: VecDeque<Sound> = VecDeque::new();
    let mut open = true;
    let mut part = Instant::now();
    let mut parts = 0;
    let mut asked = Instant::now();
    loop {
        if room.hush() {
            if open {
                line.commit();
            }
            line.abandon();
            return Ok(None);
        }
        if let Some(s) = mic.read()? {
            alive = Instant::now();
            room.level(loudness(s.level));
            turn.hear(s.level, mic.ms(&s));
            if open {
                pending.extend(pcm16(&small.push(&s.samples)));
            } else {
                late.push_back(s);
                if turn.talking() {
                    // Tadi cuma jeda. Yang barusan ikut dikirim supaya kata pertamanya utuh.
                    open = true;
                    part = Instant::now();
                    for s in late.drain(..) {
                        pending.extend(pcm16(&small.push(&s.samples)));
                    }
                }
                let held: f64 = late.iter().map(|s| mic.ms(s)).sum();
                if held > 600.0 {
                    late.pop_front();
                }
            }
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
        let over = turn.over(settle) || room.cut() || begun.elapsed() > MAX_SESSION;
        // Begitu user jeda, potongannya langsung minta disahkan. Teks resminya jauh lebih akurat
        // dari yang sementara, dan biasanya sudah datang sebelum gilirannya dianggap selesai.
        // Terlalu sering minta malah bikin modelnya jelek, jadi dikasih jarak.
        let pause = turn.paused(EARLY_MS)
            && !turn.text().is_empty()
            && (parts == 0 || part.elapsed() > Duration::from_millis(1500));
        if open && (over || pause) {
            line.audio(&pending);
            sent.append(&mut pending);
            line.commit();
            (asked, open, parts) = (Instant::now(), false, parts + 1);
        }
        if !over {
            continue;
        }
        let patience = if room.cut() { 150 } else { 650 };
        // Perintah pendek yang sudah jelas nggak usah nunggu apa-apa lagi.
        if !line.waiting()
            || turn.text().is_empty()
            || settle <= SURE
            || asked.elapsed() > Duration::from_millis(patience)
        {
            line.abandon();
            break;
        }
    }
    mic.side.borrow_mut().kept.extend(late);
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

/// Sampel per detik yang keluar dari `Shrink`.
pub fn pcm_rate(rate: f64) -> u32 {
    (rate / group(rate) as f64) as u32
}

/// Satu kalimat lewat pengenal suara Apple. `None` berarti nggak ada yang ngomong.
pub fn hear(
    app: &AppHandle,
    mic: &Mic,
    locale: &str,
    room: &dyn Room,
) -> Result<Option<String>, Trouble> {
    let Some((lead, noise)) = wait_for_voice(mic, room, || {})? else {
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
    let mut turn = Utterance::after(noise);
    let said = |t: &str| Ok(Some(tidy(t)).filter(|t| !t.is_empty()));
    loop {
        if room.hush() {
            return Ok(None);
        }
        if let Some(mut s) = mic.read()? {
            alive = Instant::now();
            turn.hear(s.level, mic.ms(&s));
            room.level(loudness(s.level));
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
                // Bunyi yang bukan omongan. Itu bukan masalah.
                Heard::Error(_) if begun.elapsed() > Duration::from_millis(1500) => {
                    return Ok(None)
                }
                Heard::Error(e) => return Err(Trouble::Hiccup(e)),
            }
        }
        if turn.over(room.settle(turn.text())) || room.cut() || begun.elapsed() > MAX_SESSION {
            return said(turn.text());
        }
    }
}

/// Satu kalimat jadi WAV, buat provider online. `None` berarti nggak ada yang ngomong.
pub fn record(mic: &Mic, room: &dyn Room) -> Result<Option<Vec<u8>>, Trouble> {
    let mut rec = Recorder::new(mic.rate());
    let mut alive = Instant::now();
    let mut noticed = false;
    while !rec.finished() && !room.cut() {
        if room.hush() {
            return Ok(None);
        }
        if let Some(s) = mic.read()? {
            alive = Instant::now();
            rec.push(&s);
            room.level(loudness(s.level));
            if rec.heard() && !noticed {
                noticed = true;
                room.voice();
            }
        } else if alive.elapsed() > DEAD_AIR {
            return Err(Trouble::Lost);
        }
    }
    Ok(rec.heard().then(|| rec.wav()))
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
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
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
    let _ = play(bytes, 1.0, Duration::from_secs(2), &Cancel::default());
}

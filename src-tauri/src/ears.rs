//! Telinga yang tetap nyala selama ngobrol, di thread sendiri.

use crate::{live::Line, log, net::Client, speech, speech::Trouble};
use joki_core::{instant, is_bye, is_stop, is_yes, Cancel};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub enum Ear {
    Apple { locale: String },
    Cloud { client: Client, locale: String },
}

/// Yang dilakukan sambil user ngomong.
pub trait Listener: Send {
    fn partial(&self, text: &str);
    /// Berapa lama harus hening sampai kalimat ini dianggap selesai.
    fn settle(&self, text: &str) -> Duration;
}

pub type Said = Result<String, String>;

pub struct Hearing {
    rx: Mutex<Receiver<Said>>,
    inbox: Sender<Said>,
    /// Lebih dari nol selama Joki ngomong, supaya dia nggak dengerin suaranya sendiri.
    muted: Arc<AtomicU32>,
    talking: Arc<AtomicBool>,
    stop: Cancel,
}

/// Selama ini hidup, Joki tutup kuping.
pub struct Hush(Arc<AtomicU32>);

impl Drop for Hush {
    fn drop(&mut self) {
        // Gema di ruangan masih kedengeran sebentar setelah suaranya habis.
        std::thread::sleep(Duration::from_millis(160));
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Hearing {
    pub fn open(
        app: &AppHandle,
        ear: Ear,
        listener: impl Listener + 'static,
    ) -> Result<Self, String> {
        if matches!(ear, Ear::Apple { .. }) {
            speech::authorize()?;
        }
        let mic = speech::Mic::open(app)?;
        let (inbox, rx) = channel();
        let this = Self {
            rx: Mutex::new(rx),
            inbox: inbox.clone(),
            muted: Arc::default(),
            talking: Arc::default(),
            stop: Cancel::default(),
        };
        let worker = Worker {
            app: app.clone(),
            ear,
            listener: Box::new(listener),
            line: RefCell::new(None),
            out: inbox,
            muted: this.muted.clone(),
            talking: this.talking.clone(),
            stop: this.stop.clone(),
        };
        std::thread::spawn(move || worker.run(mic));
        Ok(this)
    }

    /// Jalur buat perintah yang diketik selama ngobrol.
    pub fn inbox(&self) -> Sender<Said> {
        self.inbox.clone()
    }

    pub fn hush(&self) -> Hush {
        self.muted.fetch_add(1, Ordering::SeqCst);
        Hush(self.muted.clone())
    }

    /// Tunggu kalimat berikutnya. `None` kalau dibatalkan, atau user diam selama `patience`.
    pub fn next(&self, patience: Option<Duration>, cancel: &Cancel) -> Option<Said> {
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let mut quiet = Instant::now();
        while !cancel.is_cancelled() && patience.is_none_or(|p| quiet.elapsed() < p) {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(s) => return Some(s),
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.talking.load(Ordering::SeqCst) || self.muted.load(Ordering::SeqCst) > 0 {
                quiet = Instant::now();
            }
        }
        None
    }

    pub fn try_next(&self) -> Option<String> {
        self.rx.try_lock().ok()?.try_recv().ok()?.ok()
    }

    /// Lupakan yang barusan kedengeran, termasuk kalimat yang belum selesai.
    pub fn forget(&self) {
        let begun = Instant::now();
        while self.talking.load(Ordering::SeqCst) && begun.elapsed() < Duration::from_millis(1500) {
            std::thread::sleep(Duration::from_millis(30));
        }
        while self.try_next().is_some() {}
    }

    /// Tunggu user selesai ngomong sebelum Joki nyela.
    pub fn wait_turn(&self) {
        let begun = Instant::now();
        while self.talking.load(Ordering::SeqCst) && begun.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

impl Drop for Hearing {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

struct Worker {
    app: AppHandle,
    ear: Ear,
    listener: Box<dyn Listener>,
    line: RefCell<Option<Line>>,
    out: Sender<Said>,
    muted: Arc<AtomicU32>,
    talking: Arc<AtomicBool>,
    stop: Cancel,
}

impl Worker {
    fn run(&self, first: speech::Mic) {
        let mut mic = Some(first);
        let mut failures = 0;
        while !self.stop.is_cancelled() {
            let Some(m) = &mic else {
                match speech::Mic::open(&self.app) {
                    Ok(m) => mic = Some(m),
                    Err(e) => {
                        log::write(&format!("mikrofon: {e}"));
                        failures += 1;
                        self.struggle(failures, e);
                    }
                }
                continue;
            };
            if self.muted.load(Ordering::SeqCst) > 0 {
                std::thread::sleep(Duration::from_millis(20));
                m.skip();
                continue;
            }
            let heard = self.sentence(m);
            self.talking.store(false, Ordering::SeqCst);
            match heard {
                Ok(said) => {
                    failures = 0;
                    if let Some(s) = said.filter(|s| !phantom(s)) {
                        let _ = self.out.send(Ok(s));
                    }
                }
                Err(Trouble::Lost) => {
                    log::write("mikrofon berhenti, dibuka lagi");
                    mic = None;
                }
                Err(Trouble::Hiccup(e)) => {
                    log::write(&format!("telinga: {e}"));
                    failures += 1;
                    self.struggle(failures, e);
                }
            }
        }
    }

    /// Terus dicoba, makin lama makin jarang. User cuma dikasih tahu sekali per gangguan.
    fn struggle(&self, failures: u32, e: String) {
        if failures == 4 {
            let _ = self.out.send(Err(e));
        }
        let wait = Duration::from_millis(300 * u64::from(failures.min(20)));
        let begun = Instant::now();
        while begun.elapsed() < wait && !self.stop.is_cancelled() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn sentence(&self, mic: &speech::Mic) -> Result<Option<String>, Trouble> {
        let last_level = std::cell::Cell::new(0.0f32);
        let hooks = speech::Hooks {
            hush: &|| self.stop.is_cancelled() || self.muted.load(Ordering::SeqCst) > 0,
            partial: &|t| {
                self.talking.store(true, Ordering::SeqCst);
                self.listener.partial(t);
            },
            level: &|l| {
                // Nggak usah ngirim ulang angka yang hampir sama.
                if (l - last_level.replace(l)).abs() > 0.02 {
                    let _ = self.app.emit("level", l);
                }
            },
            settle: &|t| match instant(t).is_some() || is_yes(t) || is_stop(t) || is_bye(t) {
                true => Duration::from_millis(500),
                false => self.listener.settle(t),
            },
        };
        match &self.ear {
            Ear::Apple { locale } => speech::hear(mic, locale, &hooks),
            Ear::Cloud { client, locale } if client.engine.live() => {
                let open = || {
                    let rate = speech::pcm_rate(mic.rate);
                    Line::open(&client.engine, client.key(), locale, rate)
                };
                let mut line = self.line.borrow_mut();
                speech::stream(mic, line.get_or_insert_with(open), &open, &hooks)
            }
            Ear::Cloud { client, locale } => {
                let talking = |on| self.talking.store(on, Ordering::SeqCst);
                let Some(wav) = speech::record(mic, &talking, &hooks)? else {
                    return Ok(None);
                };
                let text = client.transcribe(wav, locale, &self.stop);
                let text = text.map_err(Trouble::Hiccup)?;
                Ok(Some(text).filter(|t| !t.trim().is_empty()))
            }
        }
    }
}

/// Whisper suka ngarang kalimat penutup video waktu dikasih suara bising.
fn phantom(s: &str) -> bool {
    let s = s.to_lowercase();
    [
        "terima kasih telah menonton",
        "terima kasih sudah menonton",
        "thanks for watching",
        "thank you for watching",
        "subtitles by",
        "sampai jumpa di video",
    ]
    .iter()
    .any(|p| s.contains(p))
}

//! Ears that stay on throughout the conversation, on their own thread.

use crate::{live::Line, log, net::Client, os::sound, speech, speech::Trouble};
use joki_core::{
    dangling, instant, is_bye, is_no, is_stop, is_yes, Cancel, Diary, Gate, Rhythm, Sound,
};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub enum Ear {
    /// The recogniser that comes with the system.
    System {
        locale: String,
    },
    Cloud {
        client: Client,
        locale: String,
    },
}

/// What is done while the user is speaking.
pub trait Listener: Send {
    /// The user started speaking. Joki must go silent immediately.
    fn voice(&self);
    fn partial(&self, text: &str);
    /// Joki is speaking.
    fn speaking(&self) -> bool;
    /// How long it must be quiet before this sentence is considered finished.
    fn settle(&self, text: &str) -> Duration;
}

/// The microphone is muted by the user. The device is really switched off, not just ignored.
static MUTED: AtomicBool = AtomicBool::new(false);

pub fn mute(on: bool) {
    MUTED.store(on, Ordering::SeqCst);
}

pub fn is_muted() -> bool {
    MUTED.load(Ordering::SeqCst)
}

/// The user's pause habits, remembered while Joki runs.
static RHYTHM: Mutex<Rhythm> = Mutex::new(Rhythm::new());

pub type Said = Result<String, String>;

pub struct Hearing {
    rx: Mutex<Receiver<Said>>,
    inbox: Sender<Said>,
    shared: Arc<Shared>,
    stop: Cancel,
}

#[derive(Default)]
struct Shared {
    /// Greater than zero while Joki speaks.
    speaking: AtomicU32,
    talking: AtomicBool,
    /// When Joki said what.
    diary: Mutex<Diary>,
}

impl Shared {
    fn diary(&self) -> std::sync::MutexGuard<'_, Diary> {
        self.diary.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// While this is alive, Joki is speaking.
pub struct Speaking(Arc<Shared>);

impl Drop for Speaking {
    fn drop(&mut self) {
        self.0.diary().end(sound::now());
        self.0.speaking.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Hearing {
    /// `mic` was opened beforehand, so what is said before this is ready is still heard.
    pub fn open(
        app: &AppHandle,
        mic: speech::Mic,
        ear: Ear,
        listener: impl Listener + 'static,
    ) -> Result<Self, String> {
        if let Ear::System { locale } = &ear {
            speech::authorize(locale)?;
        }
        let (inbox, rx) = channel();
        let this = Self {
            rx: Mutex::new(rx),
            inbox: inbox.clone(),
            shared: Arc::default(),
            stop: Cancel::default(),
        };
        let worker = Worker {
            app: app.clone(),
            ear,
            listener: Box::new(listener),
            line: RefCell::new(None),
            ended: Cell::new(None),
            out: inbox,
            shared: this.shared.clone(),
            stop: this.stop.clone(),
        };
        std::thread::spawn(move || worker.run(mic));
        Ok(this)
    }

    /// A path for commands typed during the conversation.
    pub fn inbox(&self) -> Sender<Said> {
        self.inbox.clone()
    }

    /// Joki is about to speak. Its ears stay open, so the user can interrupt at any time.
    pub fn speak(&self, text: &str) -> Speaking {
        self.shared.diary().begin(text, sound::now());
        self.shared.speaking.fetch_add(1, Ordering::SeqCst);
        Speaking(self.shared.clone())
    }

    /// Waits for the next sentence. `None` if cancelled, or if the user stays silent for
    /// `patience`.
    pub fn next(&self, patience: Option<Duration>, cancel: &Cancel) -> Option<Said> {
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let mut quiet = Instant::now();
        while !cancel.is_cancelled() && patience.is_none_or(|p| quiet.elapsed() < p) {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(s) => return Some(s),
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let busy = self.shared.talking.load(Ordering::SeqCst)
                || self.shared.speaking.load(Ordering::SeqCst) > 0;
            if busy || is_muted() {
                quiet = Instant::now();
            }
        }
        None
    }

    pub fn try_next(&self) -> Option<String> {
        self.rx.try_lock().ok()?.try_recv().ok()?.ok()
    }

    /// Waits for the user to finish speaking before Joki cuts in.
    pub fn wait_turn(&self) {
        let begun = Instant::now();
        while self.shared.talking.load(Ordering::SeqCst) && begun.elapsed() < Duration::from_secs(4)
        {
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
    /// When the last sentence was considered finished, and after how long a silence.
    ended: Cell<Option<(Instant, Duration)>>,
    out: Sender<Said>,
    shared: Arc<Shared>,
    stop: Cancel,
}

/// One sentence that is currently being listened to.
struct Now<'a> {
    worker: &'a Worker,
    shown: Cell<(f32, Instant)>,
    settled: Cell<Duration>,
    /// The pause that cut the user off, recorded if what followed really was speech.
    cut_off: Cell<Option<f64>>,
    /// Started to be heard while Joki was speaking, or right after.
    during: Cell<bool>,
    /// The start time of the sentence and the time of the last sound, as it entered the microphone.
    from: Cell<f64>,
    at: Cell<f64>,
    /// The words are only read after the sentence ends, so only the sound is judged.
    blind: bool,
    /// Not yet known whether this is the user or Joki's own voice.
    doubt: Cell<bool>,
    /// Sound that clearly does not come from the speaker.
    proof: RefCell<Gate>,
    sure: Cell<bool>,
    /// Joki is being turned down because the user seems to want to interrupt.
    soft: RefCell<Option<speech::Soft>>,
}

impl speech::Room for Now<'_> {
    fn hush(&self) -> bool {
        self.worker.stop.is_cancelled()
    }
    fn cut(&self) -> bool {
        is_muted()
    }
    fn speaking(&self) -> bool {
        self.worker.shared.diary().loud(self.at.get())
    }
    fn clock(&self, at: f64) {
        self.at.set(at);
    }
    fn voice(&self) {
        self.notice();
        self.worker.listener.voice();
    }
    fn suspect(&self) {
        self.notice();
        self.doubt.set(true);
    }
    fn unsure(&self) -> bool {
        self.doubt.get()
    }
    fn partial(&self, text: &str) {
        if let Some(text) = self.users(text) {
            self.worker.shared.talking.store(true, Ordering::SeqCst);
            // It is truly stopped first, and only then is the volume restored.
            self.worker.listener.partial(&text);
            if self.doubt.take() {
                self.soft.borrow_mut().take();
                speech::learn(true);
            }
        }
    }
    fn sound(&self, s: &Sound, ms: f64) {
        let mut proof = self.proof.borrow_mut();
        let strikes = f64::from(speech::strikes());
        if proof.push(s.voice, ms, 350.0 * (1.0 + strikes)) {
            self.sure.set(true);
        }
        // Make room for the user from now on, while waiting for the words to be read.
        let likely = self.doubt.get() && proof.ms() >= 450.0 * (1.0 + strikes);
        if likely && self.worker.listener.speaking() && self.soft.borrow().is_none() {
            log::write("the user seems to interrupt, lowering Joki's voice");
            *self.soft.borrow_mut() = Some(speech::Soft::start());
        }
        if self.blind && self.doubt.get() && proof.ms() >= 1200.0 * (1.0 + strikes) {
            self.worker.listener.voice();
        }
        // The audio arrives hundreds of times per second. The eye only needs to be told
        // occasionally.
        let l = speech::shown(s);
        let (last, at) = self.shown.get();
        if (l - last).abs() > 0.02 && at.elapsed() > Duration::from_millis(33) {
            self.shown.set((l, Instant::now()));
            let _ = self.app().emit("level", l);
        }
    }
    fn paused(&self, ms: f64) {
        RHYTHM.lock().unwrap_or_else(|e| e.into_inner()).note(ms);
    }
    fn settle(&self, t: &str) -> Duration {
        // So far it contains only Joki's own words.
        if self.unsure() && self.users(t).is_none() {
            return Duration::from_millis(300);
        }
        // An answer this short cannot have an important continuation.
        if is_yes(t) || is_no(t) || is_stop(t) || is_bye(t) {
            return Duration::from_millis(350);
        }
        let base = match dangling(t) {
            true => Duration::from_millis(1600),
            false if instant(t).is_some() => Duration::from_millis(600),
            false => self.worker.listener.settle(t),
        };
        let settle = RHYTHM
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .patience(base);
        self.settled.set(settle);
        settle
    }
}

impl Now<'_> {
    fn users(&self, text: &str) -> Option<String> {
        let (from, to) = (self.from.get(), self.at.get());
        let diary = self.worker.shared.diary();
        diary.users(text, from, to, self.during.get(), self.sure.get())
    }

    fn notice(&self) {
        let at = self.at.get();
        self.from.set(at);
        self.during.set(self.worker.shared.diary().audible(at));
        // Evidence from before this is only used if the sound is still continuous.
        self.sure.set(false);
        // The user carries on speaking right away, which means they were cut off.
        if let Some((at, settle)) = self.worker.ended.take().filter(|_| !self.during.get()) {
            if at.elapsed() < Duration::from_millis(1200) {
                let ms = (at.elapsed() + settle).as_secs_f64() * 1000.0;
                self.cut_off.set(Some(ms));
            }
        }
    }

    fn app(&self) -> &AppHandle {
        &self.worker.app
    }
}

impl Worker {
    fn run(&self, first: speech::Mic) {
        let mut mic = Some(first);
        let mut failures = 0;
        while !self.stop.is_cancelled() {
            if is_muted() {
                if mic.take().is_some() {
                    log::write("microphone muted");
                    let _ = self.app.emit("level", 0.0);
                }
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            let Some(m) = &mic else {
                match speech::Mic::open() {
                    Ok(m) => mic = Some(m),
                    Err(e) => {
                        log::write(&format!("microphone: {e}"));
                        failures += 1;
                        self.struggle(failures, e);
                    }
                }
                continue;
            };
            let heard = self.sentence(m);
            self.shared.talking.store(false, Ordering::SeqCst);
            match heard {
                Ok(users) => {
                    failures = 0;
                    if let Some(s) = users {
                        let _ = self.out.send(Ok(s));
                    }
                }
                Err(Trouble::Lost) => {
                    log::write("microphone stopped, reopened");
                    mic = None;
                }
                Err(Trouble::Hiccup(e)) => {
                    log::write(&format!("ear: {e}"));
                    failures += 1;
                    self.struggle(failures, e);
                }
            }
        }
    }

    /// Keeps retrying, less and less often. The user is told only once per disruption.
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

    /// One sentence from the user. Joki's own voice has already been set aside.
    fn sentence(&self, mic: &speech::Mic) -> Result<Option<String>, Trouble> {
        let room = Now {
            worker: self,
            shown: Cell::new((0.0, Instant::now())),
            settled: Cell::new(Duration::ZERO),
            cut_off: Cell::new(None),
            during: Cell::new(false),
            from: Cell::new(sound::now()),
            at: Cell::new(sound::now()),
            blind: matches!(&self.ear, Ear::Cloud { client, .. } if !client.engine.live()),
            doubt: Cell::new(false),
            proof: RefCell::default(),
            sure: Cell::new(false),
            soft: RefCell::new(None),
        };
        let heard = self.listen(mic, &room);
        if let (Ok(Some(_)), Some(ms)) = (&heard, room.cut_off.get()) {
            log::write(&format!(
                "user was cut off after a pause of {ms:.0} ms, being more patient next time"
            ));
            speech::Room::paused(&room, ms);
        }
        let done = matches!(&heard, Ok(Some(_))).then(|| (Instant::now(), room.settled.get()));
        self.ended.set(done);
        let users = heard.map(|said| {
            let said = said.filter(|s| !phantom(s));
            said.and_then(|s| room.users(&s))
        });
        if room.doubt.get() {
            let user = matches!(&users, Ok(Some(_)));
            match user {
                true => self.listener.voice(),
                false => log::write("heard only Joki's own voice, continuing"),
            }
            speech::learn(user);
        }
        users
    }

    fn listen(&self, mic: &speech::Mic, room: &Now) -> Result<Option<String>, Trouble> {
        match &self.ear {
            Ear::System { locale } => speech::hear(&self.app, mic, locale, room),
            Ear::Cloud { client, locale } if client.engine.live() => {
                // App names are often misheard, even though they are the most frequently mentioned.
                let names = crate::desktop::open_apps();
                let open = || {
                    let rate = speech::pcm_rate(mic.rate());
                    Line::open(&client.engine, client.key(), locale, rate, &names)
                };
                let mut line = self.line.borrow_mut();
                speech::stream(mic, line.get_or_insert_with(open), &open, room)
            }
            Ear::Cloud { client, locale } => {
                let Some(wav) = speech::record(mic, room)? else {
                    return Ok(None);
                };
                self.shared.talking.store(true, Ordering::SeqCst);
                let text = client.transcribe(wav, locale, &self.stop);
                let text = joki_core::tidy(&text.map_err(Trouble::Hiccup)?);
                Ok(Some(text).filter(|t| !t.is_empty()))
            }
        }
    }
}

/// What models tend to invent when given noise: the closing lines of videos, mostly.
fn phantom(s: &str) -> bool {
    let s = s.to_lowercase();
    [
        "terima kasih telah menonton",
        "terima kasih sudah menonton",
        "thanks for watching",
        "thank you for watching",
        "subtitles by",
        "i'm gonna go ahead and do this",
        "sampai jumpa di video",
    ]
    .iter()
    .any(|p| s.contains(p))
}

//! Telinga yang tetap nyala selama ngobrol, di thread sendiri.

use crate::{live::Line, log, net::Client, speech, speech::Trouble};
use joki_core::{
    cuts_in, dangling, instant, is_bye, is_no, is_stop, is_yes, mirrors, Cancel, Gate, Rhythm,
    Sound,
};
use std::cell::{Cell, RefCell};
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
    /// User mulai ngomong. Joki harus langsung diam.
    fn voice(&self);
    fn partial(&self, text: &str);
    /// Joki lagi ngomong.
    fn speaking(&self) -> bool;
    /// Berapa lama harus hening sampai kalimat ini dianggap selesai.
    fn settle(&self, text: &str) -> Duration;
}

/// Mikrofonnya dibisukan user. Perangkatnya beneran dimatikan, bukan cuma diabaikan.
static MUTED: AtomicBool = AtomicBool::new(false);

pub fn mute(on: bool) {
    MUTED.store(on, Ordering::SeqCst);
}

pub fn is_muted() -> bool {
    MUTED.load(Ordering::SeqCst)
}

/// Kebiasaan jeda user, diingat selama Joki jalan.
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
    /// Lebih dari nol selama Joki ngomong.
    speaking: AtomicU32,
    talking: AtomicBool,
    /// Yang terakhir diucapkan Joki, dan kapan selesainya.
    said: Mutex<(String, Option<Instant>)>,
}

impl Shared {
    /// Joki lagi ngomong, atau baru banget selesai.
    fn just_spoke(&self) -> bool {
        let (_, end) = &*self.said.lock().unwrap();
        self.speaking.load(Ordering::SeqCst) > 0
            || end.is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
    }

    /// Omongan user, tanpa kata-kata Joki yang ikut kedengeran. `None` kalau isinya cuma suara
    /// Joki. `during`: mulainya barengan Joki ngomong. `sure`: suaranya bukan dari speaker.
    fn users(&self, text: &str, during: bool, sure: bool) -> Option<String> {
        let (said, end) = &*self.said.lock().unwrap();
        if during {
            return cuts_in(text, said, sure);
        }
        // User boleh ngulang kata-kata Joki, asal nggak barengan.
        let long_ago = end.is_some_and(|t| t.elapsed() > Duration::from_secs(6));
        (!text.is_empty() && (long_ago || !mirrors(text, said, false))).then(|| text.into())
    }
}

/// Selama ini hidup, Joki lagi ngomong.
pub struct Speaking(Arc<Shared>);

impl Drop for Speaking {
    fn drop(&mut self) {
        self.0.said.lock().unwrap().1 = Some(Instant::now());
        self.0.speaking.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Hearing {
    /// `mic` sudah dibuka duluan, jadi yang diucapkan sebelum ini siap tetap kedengeran.
    pub fn open(
        app: &AppHandle,
        mic: speech::Mic,
        ear: Ear,
        listener: impl Listener + 'static,
    ) -> Result<Self, String> {
        if matches!(ear, Ear::Apple { .. }) {
            speech::authorize()?;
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

    /// Jalur buat perintah yang diketik selama ngobrol.
    pub fn inbox(&self) -> Sender<Said> {
        self.inbox.clone()
    }

    /// Joki mau ngomong. Kupingnya tetap kebuka, supaya user bisa nyela kapan aja.
    pub fn speak(&self, text: &str) -> Speaking {
        *self.shared.said.lock().unwrap() = (text.into(), None);
        self.shared.speaking.fetch_add(1, Ordering::SeqCst);
        Speaking(self.shared.clone())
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

    /// Tunggu user selesai ngomong sebelum Joki nyela.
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
    /// Kapan kalimat terakhir dianggap selesai, dan setelah hening berapa lama.
    ended: Cell<Option<(Instant, Duration)>>,
    out: Sender<Said>,
    shared: Arc<Shared>,
    stop: Cancel,
}

/// Satu kalimat yang lagi didengerin.
struct Now<'a> {
    worker: &'a Worker,
    shown: Cell<(f32, Instant)>,
    settled: Cell<Duration>,
    /// Jeda yang bikin user kepotong, dicatat kalau lanjutannya memang omongan.
    cut_off: Cell<Option<f64>>,
    /// Mulai kedengeran waktu Joki ngomong, atau tepat setelahnya.
    during: Cell<bool>,
    /// Kata-katanya baru kebaca setelah kalimatnya selesai, jadi yang dinilai cuma suaranya.
    blind: bool,
    /// Belum ketahuan ini user atau suara Joki sendiri.
    doubt: Cell<bool>,
    /// Suara yang jelas-jelas bukan dari speaker.
    proof: RefCell<Gate>,
    sure: Cell<bool>,
    /// Joki lagi dikecilkan suaranya karena kayaknya user mau nyela.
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
        self.worker.listener.speaking()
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
            // Dihentikan beneran dulu, baru volumenya dibalikin.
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
        // Kasih tempat buat user dari sekarang, sambil nunggu kata-katanya kebaca.
        let likely = self.doubt.get() && proof.ms() >= 450.0 * (1.0 + strikes);
        if likely && self.speaking() && self.soft.borrow().is_none() {
            log::write("kayaknya user mau nyela, suara Joki dikecilin");
            *self.soft.borrow_mut() = Some(speech::Soft::start());
        }
        if self.blind && self.doubt.get() && proof.ms() >= 1200.0 * (1.0 + strikes) {
            self.worker.listener.voice();
        }
        // Suaranya datang ratusan kali per detik. Mata cukup dikasih tahu sesekali.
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
        // Sejauh ini isinya cuma kata-kata Joki sendiri.
        if self.unsure() && self.users(t).is_none() {
            return Duration::from_millis(300);
        }
        // Jawaban sependek ini nggak mungkin ada lanjutannya yang penting.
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
        let shared = &self.worker.shared;
        shared.users(text, self.during.get(), self.sure.get())
    }

    fn notice(&self) {
        self.during.set(self.worker.shared.just_spoke());
        // Bukti dari sebelum ini cuma dipakai kalau suaranya masih nyambung.
        self.sure.set(false);
        // User langsung lanjut ngomong, berarti tadi dia kepotong.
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
                    log::write("mikrofon dibisukan");
                    let _ = self.app.emit("level", 0.0);
                }
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            let Some(m) = &mic else {
                match speech::Mic::open() {
                    Ok(m) => mic = Some(m),
                    Err(e) => {
                        log::write(&format!("mikrofon: {e}"));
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

    /// Satu kalimat dari user. Suara Joki sendiri sudah disisihkan.
    fn sentence(&self, mic: &speech::Mic) -> Result<Option<String>, Trouble> {
        let room = Now {
            worker: self,
            shown: Cell::new((0.0, Instant::now())),
            settled: Cell::new(Duration::ZERO),
            cut_off: Cell::new(None),
            during: Cell::new(false),
            blind: matches!(&self.ear, Ear::Cloud { client, .. } if !client.engine.live()),
            doubt: Cell::new(false),
            proof: RefCell::default(),
            sure: Cell::new(false),
            soft: RefCell::new(None),
        };
        let heard = self.listen(mic, &room);
        if let (Ok(Some(_)), Some(ms)) = (&heard, room.cut_off.get()) {
            log::write(&format!(
                "user kepotong setelah jeda {ms:.0} ms, lain kali lebih sabar"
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
                false => log::write("yang kedengeran cuma suara Joki sendiri, lanjut"),
            }
            speech::learn(user);
        }
        users
    }

    fn listen(&self, mic: &speech::Mic, room: &Now) -> Result<Option<String>, Trouble> {
        match &self.ear {
            Ear::Apple { locale } => speech::hear(&self.app, mic, locale, room),
            Ear::Cloud { client, locale } if client.engine.live() => {
                // Nama app sering salah dengar, padahal paling sering disebut.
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

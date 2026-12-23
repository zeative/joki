use crate::{
    access, desktop,
    desktop::Show,
    ears,
    ears::{Ear, Hearing, Listener, Said},
    island,
    island::Hat,
    log,
    net::{Client, Thinking},
    notes, screens, selftest, settings, speech,
    speech::Chime,
    store, takeover, update,
};
use joki_core::lessons::{Lesson, Trace};
use joki_core::recall::Past;
use joki_core::{
    instant, is_bye, is_chatter, is_heavy, is_no, is_stop, is_yes, look, split, Answer, Cancel,
    Crew, Desk, HeadStart, Memory, Mode, Model, Observation, Outcome, Part, Plan, Policy, Prompt,
    Run, Settings, Slip, Step, Ui, Wire, ALWAYS_BLOCKED,
};
use joki_core::{is_english, t, tr, Book};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{
    ActivationPolicy, AppHandle, Emitter, LogicalSize, Manager, RunEvent, WebviewWindow,
    WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Terakhir kali ada yang ngomong atau dikerjain.
static BUSY_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// Obrolan yang dilanjutin setelah update nggak perlu bunyi pembuka.
static RESUMED: AtomicBool = AtomicBool::new(false);

/// Obrolan yang lagi kebuka. Isinya bisa banyak tugas.
struct Open {
    cancel: Cancel,
    /// Jalur buat perintah yang diketik. Kosong kalau mikrofonnya nggak dipakai.
    inbox: Option<Sender<Said>>,
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);
/// Tugas yang lagi dikerjakan di obrolan itu.
static TASK: Mutex<Option<Cancel>> = Mutex::new(None);
/// Joki lagi ngomong. Dipotong kalau user mencet shortcut.
static SPEECH: Mutex<Option<Cancel>> = Mutex::new(None);
/// Diisi selama nunggu tombol Ya/Jangan.
static CONFIRM: Mutex<Option<Sender<Answer>>> = Mutex::new(None);
static LAST_GOAL: Mutex<Option<String>> = Mutex::new(None);
static STATUS: Mutex<Option<Status>> = Mutex::new(None);

/// Panic di satu thread nggak boleh bikin semua tombol mati.
fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Default, Serialize)]
struct Status {
    phase: &'static str,
    text: String,
    note: String,
    /// Penyebab gagalnya ada di pengaturan, bukan di tugasnya.
    setup: bool,
}

/// Keluaran kode yang lagi jalan, buat dilihat user di island.
pub fn says(output: &str) {
    if let Some(app) = APP.get() {
        let _ = app.emit_to("panel", "output", output);
    }
}

fn ends(s: &str, most: usize) -> String {
    let extra = s.chars().count().saturating_sub(most);
    s.chars().skip(extra).collect()
}

pub fn emit(app: &AppHandle, phase: &'static str, text: &str, note: &str) {
    show(
        app,
        Status {
            phase,
            text: text.into(),
            note: note.into(),
            setup: false,
        },
    );
}

fn show(app: &AppHandle, s: Status) {
    island::hat(
        app,
        match s.phase {
            "working" => Hat::Riding,
            "confirm" | "ask" => Hat::Waiting,
            _ => Hat::Off,
        },
    );
    *lock(&BUSY_AT) = Some(Instant::now());
    let mut last = lock(&STATUS);
    if last.as_ref().is_none_or(|l| l.phase != s.phase) {
        log::write(s.phase);
    }
    *last = Some(s.clone());
    drop(last);
    let _ = app.emit("status", s);
}

/// Gambar aksinya di lapisan di atas layar.
pub fn overlay(app: &AppHandle) -> impl Fn(Show) + 'static {
    let app = app.clone();
    move |s| {
        if matches!(s, Show::Note(_) | Show::Mark { .. } | Show::Erase) {
            return notes::show(&app, s);
        }
        let _ = app.emit_to("overlay", "show", s);
    }
}

/// Satu obrolan. Dilepas sendiri, juga kalau ada panic.
struct Turn(Cancel);

impl Turn {
    fn take() -> Option<Self> {
        let mut open = lock(&OPEN);
        if open.is_some() {
            return None;
        }
        let cancel = Cancel::default();
        *open = Some(Open {
            cancel: cancel.clone(),
            inbox: None,
        });
        drop(open);
        if let Some(c) = lock(&SPEECH).take() {
            c.cancel();
        }
        Some(Self(cancel))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // Bisa saja user sudah membuka obrolan baru sementara yang ini baru selesai.
        let mut open = lock(&OPEN);
        if open.as_ref().is_some_and(|o| o.cancel.same(&self.0)) {
            *open = None;
        }
    }
}

/// Tandai ada tugas yang jalan, supaya mouse dan Esc bisa menghentikannya.
struct Working(Cancel);

impl Working {
    fn start() -> Self {
        let cancel = Cancel::default();
        *lock(&TASK) = Some(cancel.clone());
        takeover::grace();
        Self(cancel)
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        let mut task = lock(&TASK);
        if task.as_ref().is_some_and(|t| t.same(&self.0)) {
            *task = None;
        }
    }
}

/// Tutup obrolan dan tugasnya sekarang juga. Slotnya langsung dikosongkan, jadi panggilan
/// berikutnya selalu bisa jalan walaupun thread yang lama masih macet.
fn end(app: &AppHandle) -> bool {
    let open = lock(&OPEN).take();
    if let Some(t) = lock(&TASK).take() {
        t.cancel();
    }
    if let Some(s) = lock(&SPEECH).take() {
        s.cancel();
    }
    let Some(o) = open else { return false };
    o.cancel.cancel();
    emit(app, "idle", "", "");
    tell_mic(app);
    true
}

/// Tebakan perintah selama user masih ngomong, supaya modelnya sudah mulai mikir duluan.
#[derive(Default)]
struct Ahead {
    /// Teks terakhir yang kedengeran, dan sejak kapan nggak berubah.
    saying: Mutex<Option<(String, Instant)>>,
    guess: Mutex<Option<Guess>>,
}

struct Guess {
    text: String,
    obs: Observation,
    thinking: Thinking,
}

/// Sama kalau cuma beda huruf besar dan tanda baca.
fn same_words(a: &str, b: &str) -> bool {
    let words = |s: &str| {
        let s = s.to_lowercase();
        let w = s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty());
        w.map(String::from).collect::<Vec<_>>()
    };
    words(a) == words(b)
}

impl Ahead {
    /// Jalan terus selama obrolannya kebuka.
    fn watch(
        self: Arc<Self>,
        app: AppHandle,
        model: Arc<Brain>,
        settings: Settings,
        owner: Cancel,
    ) {
        const PAUSE: Duration = Duration::from_millis(180);
        let mut last = String::new();
        while !owner.is_cancelled() {
            std::thread::sleep(Duration::from_millis(20));
            let Ok(client) = &model.0 else { continue };
            let ripe = self.saying.lock().unwrap().clone();
            let Some((text, _)) = ripe.filter(|(_, s)| s.elapsed() > PAUSE) else {
                continue;
            };
            let small = instant(&text).is_some()
                || is_chatter(&text)
                || is_bye(&text)
                || store::knows(&app, &text);
            let busy = lock(&TASK).is_some();
            if busy || small || text.split_whitespace().count() < 2 || same_words(&text, &last) {
                continue;
            }
            last = text.clone();
            let policy = Policy::from(&settings);
            let seen = desktop::Mac::new(settings.pace, |_| {})
                .and_then(|mac| look(&mac, &policy, client.sees(), false));
            let Ok((obs, sensitive)) = seen else { continue };
            let earlier = store::recall(&app, &text);
            let about = store::Recipes(&app).about(&text);
            let learned: Vec<String> = match sensitive {
                true => vec![],
                false => store::Recipes(&app)
                    .learned(&joki_core::lessons::place(&obs), &text)
                    .into_iter()
                    .map(|l| l.text)
                    .collect(),
            };
            let thinking = client.think(&Prompt {
                goal: &text,
                learned: &learned,
                about: &about,
                added: &[],
                earlier: &earlier,
                history: &[],
                obs: &obs,
                sensitive,
                desk: &Desk::default(),
                hard: is_heavy(&text),
            });
            // Tebakan sebelumnya otomatis dihentikan waktu diganti.
            *self.guess.lock().unwrap() = Some(Guess {
                text,
                obs,
                thinking,
            });
        }
    }

    /// Ambil tebakannya kalau memang cocok dengan yang akhirnya diucapkan.
    fn take(&self, goal: &str) -> Option<Guess> {
        *self.saying.lock().unwrap() = None;
        let guess = self.guess.lock().unwrap().take();
        guess.filter(|g| same_words(&g.text, goal))
    }

    fn ready(&self, text: &str) -> bool {
        let guess = self.guess.lock().unwrap();
        guess
            .as_ref()
            .is_some_and(|g| g.thinking.ready.load(Ordering::SeqCst) && same_words(&g.text, text))
    }
}

/// Yang dilakukan Joki sambil user ngomong.
struct Attentive {
    app: AppHandle,
    owner: Cancel,
    ahead: Arc<Ahead>,
}

/// Potong omongan Joki. `true` kalau dia memang lagi ngomong.
pub fn silence() -> bool {
    let speech = lock(&SPEECH).take();
    speech.inspect(Cancel::cancel).is_some()
}

impl Listener for Attentive {
    fn voice(&self) {
        if silence() {
            log::write("omongan Joki dipotong user");
        }
    }

    fn speaking(&self) -> bool {
        lock(&SPEECH).is_some()
    }

    fn partial(&self, t: &str) {
        if self.owner.is_cancelled() {
            return;
        }
        silence();
        let task = lock(&TASK).clone();
        let Some(task) = task else {
            *self.ahead.saying.lock().unwrap() = Some((t.into(), Instant::now()));
            return emit(&self.app, "listening", t, "");
        };
        let _ = self.app.emit("heard", t);
        // "Stop" nggak perlu nunggu kalimatnya selesai.
        if is_stop(t) {
            task.cancel();
        }
    }

    fn settle(&self, text: &str) -> Duration {
        // Joki sudah mikir duluan selama user diam, jadi sabar sedikit nggak bikin dia lebih lambat.
        // Kepotong di tengah kalimat jauh lebih nyebelin.
        match self.ahead.ready(text) {
            true => Duration::from_millis(750),
            false => Duration::from_millis(900),
        }
    }
}

/// Catatan satu tugas, dikirim ke jendela app tiap berubah.
struct Journal {
    run: Run,
    begun: Instant,
}

impl Journal {
    fn now(&self) -> u64 {
        self.begun.elapsed().as_millis() as u64
    }
}

struct Voice<'a> {
    app: &'a AppHandle,
    settings: &'a Settings,
    /// Obrolan yang punya suara ini. Kalau sudah ditutup, semua yang telat datang dibuang.
    owner: Cancel,
    ears: Option<Hearing>,
    ahead: Arc<Ahead>,
    journal: Mutex<Option<Journal>>,
}

impl<'a> Voice<'a> {
    fn new(app: &'a AppHandle, settings: &'a Settings, owner: Cancel) -> Self {
        Self {
            app,
            settings,
            owner,
            ears: None,
            ahead: Arc::default(),
            journal: Mutex::new(None),
        }
    }

    fn show(&self, s: Status) {
        if !self.owner.is_cancelled() {
            show(self.app, s);
        }
    }

    fn emit(&self, phase: &'static str, text: &str, note: &str) {
        self.show(Status {
            phase,
            text: text.into(),
            note: note.into(),
            setup: false,
        });
    }

    /// Bunyi pendek di belakang. Nggak pernah bikin Joki berhenti dengerin.
    fn sound(&self, c: Chime) {
        if self.settings.sounds && !self.owner.is_cancelled() {
            std::thread::spawn(move || speech::chime(c));
        }
    }

    /// Sambungin mikrofon yang sudah nyala ke pengenal suara.
    fn open_ears(&self, mic: speech::Mic) -> Result<Hearing, String> {
        let engine = self.settings.current(Part::Ear)?;
        let ear = if engine.wire == Wire::System {
            Ear::Apple {
                // Pengenal suara Apple cuma bisa satu bahasa per sesi.
                locale: match self.settings.locale.as_str() {
                    "auto" => "id-ID".into(),
                    l => l.into(),
                },
            }
        } else {
            let key = settings::key(&engine);
            Ear::Cloud {
                client: Client::new(engine, key)?,
                locale: self.settings.locale.clone(),
            }
        };
        let ahead = self.ahead.clone();
        let (app, owner) = (self.app.clone(), self.owner.clone());
        Hearing::open(self.app, mic, ear, Attentive { app, owner, ahead })
    }

    /// Perintah yang diketik nggak punya telinga, jadi dipinjam sebentar buat dengerin jawaban.
    fn borrow_ears(&self) -> Option<Hearing> {
        match &self.ears {
            Some(_) => None,
            None => open_mic().and_then(|m| self.open_ears(m)).ok(),
        }
    }

    /// Yang terlanjur diucapkan user sebelum Joki nanya. Isinya bukan jawaban, tapi jangan hilang.
    fn unanswered(&self) -> Option<String> {
        let ears = self.ears.as_ref()?;
        ears.wait_turn();
        let said: Vec<String> = std::iter::from_fn(|| ears.try_next())
            .filter(|t| !is_chatter(t) && !is_yes(t))
            .collect();
        (!said.is_empty()).then(|| said.join(". "))
    }

    fn log(&self, change: impl FnOnce(&mut Run, u64)) {
        if let Some(j) = self.journal.lock().unwrap().as_mut() {
            let now = j.now();
            j.run.took = now;
            change(&mut j.run, now);
            let _ = self.app.emit("run", &j.run);
        }
    }

    fn log_step(&self, kind: &str, text: &str) {
        self.log(|run, at| {
            run.steps.push(Step {
                at,
                kind: kind.into(),
                text: text.into(),
                ..Default::default()
            })
        });
    }

    fn log_answer(&self, answer: &str) {
        self.log(|run, now| {
            if let Some(s) = run.steps.last_mut() {
                s.waited = now.saturating_sub(s.at);
                s.answer = answer.into();
            }
        });
    }

    fn try_say(&self, text: &str, cancel: &Cancel) -> Result<(), String> {
        let engine = self.settings.current(Part::Voice)?;
        if engine.wire == Wire::System {
            speech::speak(text, &engine.voice, self.settings.speed, cancel);
            return Ok(());
        }
        let key = settings::key(&engine);
        let audio = Client::new(engine, key)?.synthesize(text, cancel)?;
        if cancel.is_cancelled() {
            return Ok(());
        }
        speech::play(&audio, self.settings.speed, cancel)
    }

    /// Ngomong sampai selesai, dibatalkan, atau dipotong user.
    fn say(&self, text: &str, cancel: &Cancel) {
        if text.is_empty() || !settings::load(self.app).speak || self.owner.is_cancelled() {
            return;
        }
        if let Some(e) = &self.ears {
            e.wait_turn();
        }
        // Dipotong user cuma menghentikan omongannya, bukan tugasnya.
        let cut = cancel.child();
        *lock(&SPEECH) = Some(cut.clone());
        let _speaking = self.ears.as_ref().map(|e| e.speak(text));
        if let Err(e) = self.try_say(text, &cut) {
            log::write(&format!("suara: {e}"));
            // Pertanyaan harus tetap kedengeran walaupun provider suaranya lagi mati.
            if !cut.is_cancelled() {
                speech::speak(text, "", self.settings.speed, &cut);
            }
        }
        let mut now = lock(&SPEECH);
        if now.as_ref().is_some_and(|c| c.same(&cut)) {
            *now = None;
        }
    }

    /// Evaluasi tugas yang barusan, di belakang. User nggak pernah nunggu ini.
    fn reflect(&self, run: u64, trace: Option<Trace>) {
        let Some(trace) = trace.filter(|t| self.settings.learn && t.is_worth_it()) else {
            return;
        };
        let Ok(client) = brain(self.settings, None) else {
            return;
        };
        let app = self.app.clone();
        std::thread::spawn(move || learn(&app, &client, run, &trace));
    }

    /// Kerjakan satu perintah sampai selesai. Mengembalikan teks buat diucapkan.
    fn work(&self, goal: &str, model: &Brain, memory: &mut Memory) -> (&'static str, String) {
        let task = Working::start();
        *lock(&LAST_GOAL) = Some(goal.into());
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        crate::usage::task(Some(id));
        *self.journal.lock().unwrap() = Some(Journal {
            begun: Instant::now(),
            run: Run {
                id,
                goal: goal.into(),
                took: 0,
                steps: vec![],
                outcome: "running".into(),
                result: String::new(),
            },
        });
        self.log(|_, _| {});
        self.emit("working", goal, "");
        let outcome = desktop::Mac::new(self.settings.pace, overlay(self.app)).map(|mac| {
            let crew = Crew {
                max_steps: self.settings.max_steps,
                policy: &Policy::from(&settings::load(self.app)),
                desktop: &mac,
                model,
                ui: self,
                cancel: &task.0,
                book: &store::Recipes(self.app),
            };
            let guess = self.ahead.take(goal);
            if guess.is_some() {
                log::write("pakai hasil mikir duluan");
            }
            memory.earlier = store::recall(self.app, goal);
            let head = guess.map(|g| HeadStart {
                obs: g.obs,
                plan: Box::new(g.thinking.until(&task.0)),
            });
            let end = joki_core::run(goal, &crew, memory, head);
            crate::jobs::stop_all();
            end
        });
        let (outcome, phase, text) = match outcome.unwrap_or_else(Outcome::Failed) {
            Outcome::Done(t) => ("done", "done", t),
            // Provider yang diputus user juga ngembaliin error.
            _ if task.0.is_cancelled() => ("stopped", "stopped", t("Berhenti.", "Stopped.").into()),
            Outcome::Stopped => ("stopped", "stopped", t("Berhenti.", "Stopped.").into()),
            Outcome::Rejected => (
                "rejected",
                "stopped",
                t("Oke, nggak jadi.", "Okay, cancelled.").into(),
            ),
            Outcome::Failed(e) => ("failed", "error", e),
        };
        log::write(&format!("tugas selesai: {outcome}"));
        if outcome == "failed" {
            log::write(&text);
        }
        self.log(|run, _| {
            run.outcome = outcome.into();
            run.result = text.clone();
        });
        let trace = memory.trace.take();
        if let Some(p) = trace.as_ref().and_then(|t| Past::new(id, t)) {
            store::edit_pasts(self.app, |all| all.insert(0, p));
        }
        self.reflect(id, trace);
        crate::usage::task(None);
        let finished = self.journal.lock().unwrap().take();
        // Omongan orang lain yang nggak dikerjain nggak perlu dicatat.
        let worth = |j: &Journal| !j.run.steps.is_empty() || !j.run.result.is_empty();
        if let Some(j) = finished.filter(|j| self.settings.keep_history && worth(j)) {
            // Gagal nyimpen riwayat nggak boleh mengubah hasil tugasnya.
            if let Err(e) = store::edit(self.app, |all| all.insert(0, j.run)) {
                log::write(&e);
            }
        }
        (phase, text)
    }
}

/// Tanya modelnya apa yang bisa dipelajari, lalu simpan. Jumlah pelajaran barunya.
pub(crate) fn learn(app: &AppHandle, client: &Client, run: u64, trace: &Trace) -> usize {
    let shelf = store::lessons(app);
    let here: Vec<u64> = trace
        .places
        .iter()
        .flat_map(|p| shelf.pick(p, &trace.goal))
        .chain(shelf.about(&trace.goal))
        .map(|l| l.id)
        .chain(trace.shown.iter().copied())
        .collect();
    let known = shelf.0.iter().filter(|l| here.contains(&l.id));
    let known: Vec<Lesson> = known.take(24).cloned().collect();
    let language = match is_english() {
        true => "casual English",
        false => "casual Indonesian",
    };
    let (system, text) = joki_core::lessons::ask(trace, &known, language);
    let said = match client.chat(&system, &text, &Cancel::default()) {
        Ok(s) => s,
        Err(e) => {
            log::write(&format!("belajar: {e}"));
            return 0;
        }
    };
    let review = joki_core::lessons::parse(&said);
    let new: Vec<String> = store::edit_lessons(app, |all| {
        all.credit(&trace.shown, &review);
        let add = |(place, text, replaces): &(String, String, u64)| {
            let lesson = Lesson {
                id: store::now(),
                place: place.clone(),
                text: text.clone(),
                from: trace.goal.chars().take(160).collect(),
                ..Lesson::default()
            };
            all.add(lesson, *replaces).then(|| text.clone())
        };
        let about = review
            .about
            .iter()
            .map(|(text, replaces)| (joki_core::lessons::ME.to_string(), text.clone(), *replaces));
        let every: Vec<_> = about.chain(review.lessons.iter().cloned()).collect();
        every.iter().filter_map(add).collect()
    });
    log::write(&format!("belajar: {} hal baru", new.len()));
    if !new.is_empty() {
        // Ditulis di riwayat tugasnya juga, supaya ketahuan dari mana asalnya.
        let _ = store::edit(app, |all| {
            for r in all.iter_mut().filter(|r| r.id == run) {
                let at = r.took;
                r.steps.extend(new.iter().map(|text| Step {
                    at,
                    kind: "learn".into(),
                    text: tr!("Belajar: {text}", "Learned: {text}"),
                    ..Step::default()
                }));
                let _ = app.emit("run", &*r);
            }
        });
    }
    new.len()
}

/// Semua yang sudah dipelajari, yang terbaru di depan.
#[tauri::command]
fn lessons(app: AppHandle) -> Vec<Lesson> {
    store::lessons(&app).0
}

/// Ajarin yang baru, atau ubah yang sudah ada kalau `id` diisi.
#[tauri::command]
fn teach(app: AppHandle, id: u64, place: String, text: String) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(t("Isinya masih kosong.", "It is still empty.").into());
    }
    if id == 0 {
        store::Recipes(&app).teach(&place, text);
        return Ok(());
    }
    store::edit_lessons(&app, |all| {
        for l in all.0.iter_mut().filter(|l| l.id == id) {
            l.text = text.chars().take(400).collect();
            l.taught = true;
        }
    });
    Ok(())
}

/// Icon di Dock selama Joki jalan. Kosong berarti balik ke icon bawaannya.
#[tauri::command]
fn dress_icon(app: AppHandle, png: String) -> Result<(), String> {
    use base64::Engine;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png)
        .map_err(|e| e.to_string())?;
    app.run_on_main_thread(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let data = objc2_foundation::NSData::with_bytes(&bytes);
        let image = NSImage::initWithData(NSImage::alloc(), &data);
        // Gambar yang rusak atau kosong jadi `None`, dan itu artinya icon bawaan.
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(image.as_deref()) };
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn forget(app: AppHandle, id: u64) {
    store::edit_lessons(&app, |all| all.0.retain(|l| l.id != id));
}

impl Ui for Voice<'_> {
    fn step(&self, kind: &str, text: &str) {
        log::write(&format!("aksi {kind}"));
        self.log_step(kind, text);
        self.emit("working", text, "");
    }

    fn preview(&self, code: &str) {
        let _ = self.app.emit_to("panel", "code", code);
    }

    fn code(&self, code: &str) {
        self.preview(code);
        self.log(|run, _| {
            if let Some(s) = run.steps.last_mut() {
                s.code = code.chars().take(6000).collect();
            }
        });
    }

    fn ran(&self, output: &str) {
        says(&ends(output, 1600));
        let _ = self.app.emit_to("panel", "ran", ());
        self.log(|run, _| {
            if let Some(s) = run.steps.iter_mut().rev().find(|s| !s.code.is_empty()) {
                s.out = ends(output.trim(), 3000);
            }
        });
    }

    fn thinking(&self, app: &str) {
        // Teksnya tetap langkah terakhir. Yang berubah cuma catatan di bawahnya.
        let last = lock(&STATUS)
            .as_ref()
            .map(|s| s.text.clone())
            .unwrap_or_default();
        let note = match app {
            "" => t("Mikir…", "Thinking…").into(),
            app => tr!("Mikir sambil lihat {app}…", "Thinking, looking at {app}…"),
        };
        self.emit("working", &last, &note);
    }

    fn progress(&self, desk: &Desk) {
        let _ = self.app.emit("plan", (desk.done, &desk.plan));
        if desk.done == 0 {
            self.log_step("think", &desk.plan.join("; "));
        }
    }

    fn mode(&self) -> Option<Mode> {
        Some(settings::load(self.app).mode)
    }

    fn heard(&self) -> Option<String> {
        self.ears.as_ref()?.try_next()
    }

    /// Dijawab lewat suara atau tombol, mana yang duluan.
    fn confirm(&self, what: &str, why: &str, cancel: &Cancel) -> Answer {
        if let Some(said) = self.unanswered() {
            return match is_stop(&said) || is_no(&said) {
                true => Answer::No,
                false => Answer::Instead(said),
            };
        }
        let _mouse = takeover::allow_mouse();
        let (tx, rx) = channel();
        *lock(&CONFIRM) = Some(tx.clone());
        self.log_step("confirm", what);
        self.emit("confirm", what, why);
        // Dibatalkan sendiri begitu tombol dipencet, tanpa menghentikan tugasnya.
        let quiet = Cancel::default();
        let answer = std::thread::scope(|s| {
            s.spawn(|| {
                if self.settings.sounds {
                    speech::chime(Chime::Ask);
                }
                self.say(&tr!("{what}. Lanjut?", "{what}. Go ahead?"), &quiet);
                let borrowed = self.borrow_ears();
                let Some(ears) = self.ears.as_ref().or(borrowed.as_ref()) else {
                    return;
                };
                // Gumaman bukan jawaban. Kalau nggak kedengeran apa-apa, tombolnya tetap ditunggu.
                while let Some(said) = ears.next(Some(Duration::from_secs(900)), &quiet) {
                    let Ok(said) = said else { continue };
                    let answer = match said.trim() {
                        t if is_yes(t) => Answer::Yes,
                        t if is_no(t) || is_stop(t) => Answer::No,
                        t if is_chatter(t) => continue,
                        t => Answer::Instead(t.into()),
                    };
                    let _ = tx.send(answer);
                    return;
                }
            });
            let begun = Instant::now();
            let answer = loop {
                if let Ok(a) = rx.recv_timeout(Duration::from_millis(30)) {
                    break a;
                }
                // Orang bisa ninggalin laptopnya sebentar. Diam bukan berarti nolak.
                if cancel.is_cancelled() || begun.elapsed() > Duration::from_secs(900) {
                    break Answer::No;
                }
            };
            quiet.cancel();
            answer
        });
        *lock(&CONFIRM) = None;
        self.log_answer(match &answer {
            Answer::Yes => "ya",
            Answer::No => "jangan",
            Answer::Instead(t) => t,
        });
        self.emit("working", what, "");
        answer
    }

    fn ask(&self, question: &str, options: &[String], cancel: &Cancel) -> Option<String> {
        if let Some(said) = self.unanswered() {
            return Some(said);
        }
        let _mouse = takeover::allow_mouse();
        self.log_step("ask", question);
        self.emit("ask", question, "");
        if !settings::load(self.app).speak {
            self.sound(Chime::Ask);
        }
        if !options.is_empty() {
            notes::ask(self.app, question, options);
            if let Some(e) = &self.ears {
                notes::listen(e.inbox());
            }
        }
        self.say(question, cancel);
        // Dibuka setelah ngomong, supaya nggak dengerin pertanyaannya sendiri.
        let borrowed = self.borrow_ears();
        if let Some(e) = &borrowed {
            notes::listen(e.inbox());
        }
        let ears = self.ears.as_ref().or(borrowed.as_ref());
        // Orang bisa ninggalin laptopnya sebentar.
        let patience = 600;
        let answer = ears.and_then(|e| e.next(Some(Duration::from_secs(patience)), cancel));
        if !options.is_empty() {
            notes::answered(self.app);
        }
        let answer = answer?.ok();
        self.log_answer(answer.as_deref().unwrap_or(""));
        self.emit("working", answer.as_deref().unwrap_or(question), "");
        answer
    }
}

/// Nyalain mikrofon. Izinnya diminta kalau memang belum pernah ditanya.
fn open_mic() -> Result<speech::Mic, String> {
    if access::microphone_denied() {
        return Err(t(
            "Mic belum diizinkan. Buka Permissions di Joki.",
            "Microphone access is off. Open Permissions in Joki.",
        )
        .into());
    }
    speech::Mic::open()
}

fn brain(s: &Settings, id: Option<&str>) -> Result<Client, String> {
    let engine = match id {
        Some(id) => s.engine(Part::Brain, id)?,
        None => s.current(Part::Brain)?,
    };
    if engine.model.is_empty() {
        return Err(tr!(
            "Model {} belum dipilih.",
            "No model selected for {}.",
            engine.name
        ));
    }
    let key = settings::key(&engine);
    Client::new(engine, key)
}

/// Perintah sederhana jalan tanpa otak, jadi masalahnya baru disebut kalau memang dibutuhkan.
struct Brain(Result<Client, String>);

impl Model for Brain {
    fn next<'a>(&'a self, p: &Prompt, cancel: &'a Cancel) -> Plan<'a> {
        match &self.0 {
            Ok(c) => c.next(p, cancel),
            Err(e) => Box::new(std::iter::once(Err(Slip::Fatal(e.clone())))),
        }
    }

    fn sees(&self) -> bool {
        self.0.as_ref().is_ok_and(Client::sees)
    }
}

/// Mulai ngobrol. `typed` berarti perintahnya diketik, jadi mikrofonnya nggak dinyalain.
pub fn converse(app: &AppHandle, typed: Option<String>) {
    let Some(turn) = Turn::take() else { return };
    log::write(if typed.is_some() {
        "mulai, diketik"
    } else {
        "mulai, suara"
    });
    let app = app.clone();
    std::thread::spawn(move || {
        // Paling duluan, supaya kata pertamanya nggak kelewat. Sisanya nyusul sambil user ngomong.
        let mic = typed.is_none().then(open_mic);
        if let Some(Ok(_)) = &mic {
            emit(&app, "listening", "", "");
        }
        let settings = settings::load(&app);
        let mut voice = Voice::new(&app, &settings, turn.0.clone());
        let model = Arc::new(Brain(brain(&settings, None)));
        if let Ok(m) = &model.0 {
            m.warm();
        }
        if let Some(mic) = mic {
            match mic.and_then(|m| voice.open_ears(m)) {
                Ok(e) => {
                    if let Some(o) = lock(&OPEN).as_mut().filter(|o| o.cancel.same(&turn.0)) {
                        o.inbox = Some(e.inbox());
                    }
                    voice.ears = Some(e);
                    tell_mic(&app);
                }
                Err(text) => {
                    log::write(&text);
                    voice.emit("error", &text, "");
                    return voice.sound(Chime::Error);
                }
            }
            let ahead = voice.ahead.clone();
            let (m, s, o) = (model.clone(), settings.clone(), turn.0.clone());
            let handle = app.clone();
            std::thread::spawn(move || ahead.watch(handle, m, s, o));
            screens::keep_watching(turn.0.clone());
            if !RESUMED.swap(false, Ordering::SeqCst) {
                voice.sound(Chime::Start);
            }
        }
        // Tugas yang kepotong waktu app-nya ditutup masih bisa dilanjutin.
        let mut memory = Memory {
            unfinished: store::unfinished(&app),
            ..Default::default()
        };
        let mut next = typed;
        loop {
            let goal = match (next.take(), &voice.ears) {
                (Some(g), _) => g,
                (None, None) => return,
                // Nggak ada batas waktu. Cuma user yang boleh nutup obrolannya.
                (None, Some(ears)) => match ears.next(None, &turn.0) {
                    Some(Ok(said)) => said,
                    Some(Err(text)) => {
                        voice.emit("ready", &text, "");
                        continue;
                    }
                    None => break,
                },
            };
            let goal = goal.trim();
            if voice.ears.is_some() {
                if is_bye(goal) {
                    break;
                }
                if is_chatter(goal) || is_stop(goal) {
                    voice.emit("ready", "", "");
                    continue;
                }
            }
            let (phase, text) = voice.work(goal, &model, &mut memory);
            store::keep_unfinished(&app, memory.unfinished.as_ref());
            if turn.0.is_cancelled() {
                return;
            }
            let news = lock(&NEWS).take();
            let text = match text.is_empty() {
                true => news.unwrap_or_default(),
                false => text,
            };
            let mut text_shown = text.clone();
            let setup = phase == "error" && model.0.is_err();
            if phase != "stopped" {
                let note = if setup {
                    t("Pasang dulu di Models.", "Set it up in Models.")
                } else {
                    ""
                };
                // Yang panjang ditulis di layar, bukan dibacain.
                let (said, written) = split(&text);
                if let Some(text) = written.filter(|_| phase == "done") {
                    notes::write(&app, text);
                    text_shown = t("Kutulis di layar", "It's on your screen").to_string();
                }
                voice.show(Status {
                    phase,
                    text: text_shown.clone(),
                    note: note.into(),
                    setup,
                });
                // Buka app dan sejenisnya kelihatan sendiri hasilnya, jadi langsung siap lagi.
                if phase == "error" {
                    voice.sound(Chime::Error);
                    voice.say(&said, &Cancel::default());
                } else if instant(goal).is_some() || said.is_empty() {
                    voice.sound(Chime::Done);
                } else {
                    voice.say(&said, &Cancel::default());
                }
            }
            if WANTS_UPDATE.swap(false, Ordering::SeqCst) {
                voice.emit("working", t("Update Joki…", "Updating Joki…"), "");
                match tauri::async_runtime::block_on(update::install(app.clone())) {
                    Ok(()) => return,
                    Err(e) => voice.emit("ready", &e, ""),
                }
            }
            if voice.ears.is_none() || !settings.stay {
                if phase == "stopped" {
                    voice.emit("idle", &text, "");
                }
                return;
            }
            voice.emit("ready", &text_shown, "");
        }
        voice.emit("idle", "", "");
        drop(turn);
        tell_mic(&app);
    });
}

/// Pasang pengaturan baru ke obrolan yang lagi kebuka, tanpa user harus manggil lagi.
fn refresh(app: &AppHandle) {
    let listening = lock(&OPEN).as_ref().is_some_and(|o| o.inbox.is_some());
    if listening && lock(&TASK).is_none() {
        end(app);
        converse(app, None);
    }
}

/// Bisukan atau nyalakan mikrofon tanpa menutup obrolannya.
#[tauri::command]
fn toggle_mute(app: AppHandle) {
    let listening = lock(&OPEN).as_ref().is_some_and(|o| o.inbox.is_some());
    if listening {
        set_mute(&app, !ears::is_muted());
    }
}

fn set_mute(app: &AppHandle, on: bool) {
    ears::mute(on);
    tell_mic(app);
    label_tray(app);
}

/// Isi menu di menu bar.
struct Tray {
    talk: MenuItem<tauri::Wry>,
    mute: MenuItem<tauri::Wry>,
    open: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

/// Sesuaikan teksnya dengan bahasa dan keadaan mic sekarang.
fn label_tray(app: &AppHandle) {
    let Some(m) = app.try_state::<Tray>() else {
        return;
    };
    let _ = m.talk.set_text(t("Ngomong ke Joki", "Talk to Joki"));
    let _ = m.mute.set_text(match ears::is_muted() {
        true => "Unmute mic",
        false => "Mute mic",
    });
    let _ = m.open.set_text(t("Buka Joki", "Open Joki"));
    let _ = m.quit.set_text(t("Keluar", "Quit Joki"));
}

/// `off` di luar obrolan, `muted`, atau `on`.
fn mic_state() -> &'static str {
    let listening = lock(&OPEN).as_ref().is_some_and(|o| o.inbox.is_some());
    match (listening, ears::is_muted()) {
        (false, _) => "off",
        (true, true) => "muted",
        (true, false) => "on",
    }
}

fn tell_mic(app: &AppHandle) {
    let _ = app.emit("mic", mic_state());
}

#[tauri::command]
fn stop(app: AppHandle) {
    // Tugasnya saja. Obrolannya tetap jalan kalau mikrofonnya nyala.
    let task = lock(&TASK).clone();
    match task {
        Some(t) => t.cancel(),
        None => {
            end(&app);
        }
    }
}

#[tauri::command]
fn toggle(app: AppHandle) {
    // Joki lagi ngomong: potong omongannya, terus dengerin user.
    if silence() && lock(&TASK).is_none() && lock(&OPEN).is_some() {
        return;
    }
    let closed = end(&app);
    set_mute(&app, false);
    if !closed {
        converse(&app, None);
    }
}

#[tauri::command]
fn run_text(app: AppHandle, goal: String) {
    let inbox = lock(&OPEN).as_ref().map(|o| o.inbox.clone());
    match inbox {
        Some(Some(tx)) => {
            let _ = tx.send(Ok(goal));
        }
        Some(None) => {}
        None => converse(&app, Some(goal)),
    }
}

#[tauri::command]
fn retry(app: AppHandle) {
    let goal = lock(&LAST_GOAL).clone();
    converse(&app, goal);
}

#[tauri::command]
fn confirm(yes: bool) {
    if let Some(tx) = lock(&CONFIRM).take() {
        let _ = tx.send(if yes { Answer::Yes } else { Answer::No });
    }
}

/// Versi macOS-nya.
fn macos() -> String {
    std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Laporan buat dikirim ke pembuat Joki. Nggak ada isi perintah atau API key di dalamnya.
#[tauri::command(async)]
fn copy_report(app: AppHandle) {
    let s = settings::load(&app);
    let engine = |p: Part| match s.current(p) {
        Ok(e) => format!("{} {}", e.id, e.model),
        Err(e) => e,
    };
    let macos = macos();
    desktop::copy(&format!(
        "Joki {} di macOS {macos}\nTelinga: {}\nOtak: {}\nSuara: {}\nBahasa: {}\nLayar: {}\nIzin: {}\n\n{}",
        app.package_info().version,
        engine(Part::Ear),
        engine(Part::Brain),
        engine(Part::Voice),
        s.locale,
        screens::summary(),
        serde_json::to_string(&access::status()).unwrap_or_default(),
        log::tail()
    ));
}

#[derive(Serialize)]
struct State {
    settings: Settings,
    /// `ear.openai`, `brain.anthropic`, dan seterusnya.
    keys: Vec<String>,
    access: access::Access,
    runs: Vec<Run>,
    status: Option<Status>,
    mic: &'static str,
    always_blocked: Vec<&'static str>,
    version: String,
    macos: String,
    /// Versi baru yang siap dipasang.
    update: Option<String>,
}

#[tauri::command(async)]
fn get_state(app: AppHandle) -> State {
    let settings = settings::load(&app);
    let keys = joki_core::PROVIDERS
        .iter()
        .filter(|p| p.wire != Wire::System)
        .filter_map(|p| {
            settings::key(&settings.engine(p.part, p.id).ok()?)?;
            Some(format!("{}.{}", p.part.name(), p.id))
        })
        .collect();
    State {
        settings,
        keys,
        access: access::status(),
        runs: store::runs(&app),
        status: lock(&STATUS).clone(),
        mic: mic_state(),
        always_blocked: ALWAYS_BLOCKED.iter().map(|(name, _)| *name).collect(),
        version: app.package_info().version.to_string(),
        macos: macos(),
        update: update::available(),
    }
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    settings.validate()?;
    let old = settings::load(&app);
    if settings.shortcut == settings.mute_shortcut {
        return Err(t(
            "Shortcut-nya udah dipakai buat yang lain.",
            "That shortcut is already in use.",
        )
        .into());
    }
    for (old, new) in [
        (&old.shortcut, &settings.shortcut),
        (&old.mute_shortcut, &settings.mute_shortcut),
    ] {
        if old != new {
            let gs = app.global_shortcut();
            gs.register(new.as_str()).map_err(|_| {
                t(
                    "Shortcut itu nggak bisa dipakai. Coba kombinasi lain.",
                    "That shortcut can't be used. Try another one.",
                )
            })?;
            let _ = gs.unregister(old.as_str());
        }
    }
    *lock(&MUTE_KEY) = shortcut_id(&settings.mute_shortcut);
    settings::save(&app, &settings)?;
    // Yang ini dibaca langsung waktu dipakai, jadi obrolan yang lagi jalan nggak usah diulang.
    let engine = |s: &Settings| Settings {
        look: old.look.clone(),
        big_island: old.big_island,
        float_island: old.float_island,
        shortcut: old.shortcut.clone(),
        mute_shortcut: old.mute_shortcut.clone(),
        mode: old.mode,
        ask_send: old.ask_send,
        ask_delete: old.ask_delete,
        ask_share: old.ask_share,
        blocked: old.blocked.clone(),
        speak: old.speak,
        ..s.clone()
    };
    if engine(&settings) != old {
        refresh(&app);
    }
    label_tray(&app);
    let _ = app.emit("settings", settings);
    Ok(())
}

/// Lepas shortcut Joki selama user merekam yang baru, supaya tekanannya sampai ke jendelanya.
#[tauri::command]
fn pause_shortcuts(app: AppHandle, paused: bool) {
    let s = settings::load(&app);
    let keys = app.global_shortcut();
    for k in [s.shortcut.as_str(), s.mute_shortcut.as_str()] {
        // Gagal berarti memang sudah dilepas atau sudah terpasang.
        let _ = match paused {
            true => keys.unregister(k),
            false => keys.register(k),
        };
    }
}

#[tauri::command(async)]
fn set_key(
    app: AppHandle,
    part: Part,
    provider: String,
    key: Option<String>,
) -> Result<(), String> {
    let engine = settings::load(&app).engine(part, &provider)?;
    let key = key.as_deref().map(str::trim).filter(|k| !k.is_empty());
    settings::set_key(&engine, key)?;
    refresh(&app);
    Ok(())
}

/// Kerjaan yang nunggu jaringan atau mikrofon, di luar thread async.
pub async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn models(app: AppHandle, part: Part, provider: String) -> Result<Vec<String>, String> {
    blocking(move || {
        let engine = settings::load(&app).engine(part, &provider)?;
        let key = settings::key(&engine);
        Client::new(engine, key)?.models()
    })
    .await
}

#[tauri::command]
async fn voices(app: AppHandle, provider: String) -> Result<Vec<(String, String)>, String> {
    blocking(move || {
        let engine = settings::load(&app).engine(Part::Voice, &provider)?;
        let key = settings::key(&engine);
        Client::new(engine, key)?.voices()
    })
    .await
}

/// Coba satu provider tanpa harus memakainya dulu.
#[tauri::command]
async fn test_engine(app: AppHandle, part: Part, provider: String) -> Result<String, String> {
    blocking(move || {
        let turn = Turn::take().ok_or(t("Joki lagi kerja. Tunggu sebentar.", "Joki is busy. Give it a moment."))?;
        let mut settings = settings::load(&app);
        match part {
            Part::Brain => {
                let model = brain(&settings, Some(&provider))?;
                let obs = Default::default();
                let prompt = Prompt {
                    goal: "This is a connection test. Call `done` with the summary \"ok\".",
                    added: &[],
                    earlier: &[],
                                        history: &[],
                    obs: &obs,
                    sensitive: false,
                                        learned: &[],
                    about: &[],
                    desk: &Desk::default(),
                    hard: false,
                };
                // Yang pertama ikut ngitung waktu nyambung, jadi yang dilaporkan yang kedua.
                match model.next(&prompt, &turn.0).next() {
                    Some(Ok(_)) => {}
                    Some(Err(Slip::Fatal(e))) => return Err(e),
                    _ => {
                        return Err(
                            t("Nyambung, tapi modelnya nggak bisa pakai tool. Pilih yang lain.", "Connected, but this model can't use tools. Pick another.")
                                .into(),
                        )
                    }
                }
                let begun = Instant::now();
                let _ = model.next(&prompt, &turn.0).next();
                Ok(tr!("Nyambung, dan modelnya bisa pakai tool. Aksi pertama keluar dalam {:.1} detik.", "Connected. First action in {:.1} s.",
                    begun.elapsed().as_secs_f32()
                ))
            }
            Part::Ear => {
                settings.ear.provider = provider;
                let mut voice = Voice::new(&app, &settings, turn.0.clone());
                voice.emit("listening", "", "");
                let mic = open_mic();
                let said = mic.and_then(|m| voice.open_ears(m)).and_then(|e| {
                    voice.ears = Some(e);
                    voice.sound(Chime::Start);
                    let ears = voice.ears.as_ref();
                    ears.and_then(|e| e.next(Some(Duration::from_secs(10)), &turn.0))
                        .unwrap_or(Ok(String::new()))
                });
                voice.emit("idle", "", "");
                match said?.trim() {
                    "" => Err(t("Nggak kedengeran apa-apa. Cek mikrofonnya.", "Heard nothing. Check the microphone.").into()),
                    t => Ok(tr!("Kedengeran: “{t}”", "Heard: “{t}”")),
                }
            }
            Part::Voice => {
                settings.voice.provider = provider;
                Voice::new(&app, &settings, turn.0.clone())
                    .try_say(t("Halo, aku Joki. Mau disuruh apa hari ini?", "Hi, I'm Joki. What should I do today?"), &turn.0)?;
                Ok(t("Kedengeran, kan?", "Did you hear it?").into())
            }
        }
    })
    .await
}

/// Cuma id yang app-nya kepasang yang dibalikin.
#[tauri::command(async)]
fn app_icons(ids: Vec<String>) -> std::collections::HashMap<String, String> {
    let found = ids.into_iter().filter_map(|id| {
        let icon = desktop::app_icon(&id)?;
        Some((id, icon))
    });
    found.collect()
}

#[tauri::command(async)]
fn system_voices() -> Vec<(String, String)> {
    speech::voices()
}

#[tauri::command(async)]
fn delete_run(app: AppHandle, id: u64) -> Result<(), String> {
    store::edit_pasts(&app, |all| all.retain(|p| p.id != id));
    store::edit(&app, |all| all.retain(|r| r.id != id))
}

#[tauri::command]
async fn usage(app: AppHandle, days: i64, shift: i64) -> joki_core::cost::Report {
    crate::usage::read(&app, days, shift)
}

#[tauri::command]
fn clear_usage(app: AppHandle) -> Result<(), String> {
    crate::usage::clear(&app)
}

#[tauri::command(async)]
fn clear_runs(app: AppHandle) -> Result<(), String> {
    store::edit_recipes(&app, Vec::clear);
    store::edit_pasts(&app, Vec::clear);
    store::edit(&app, Vec::clear)
}

#[tauri::command(async)]
fn get_access() -> access::Access {
    access::status()
}

#[tauri::command]
fn request_access(kind: String) {
    access::request(&kind);
}

#[tauri::command]
fn fit_island(
    window: WebviewWindow,
    width: f64,
    height: f64,
    floating: bool,
) -> Option<island::Shape> {
    (window.label() == "panel")
        .then(|| island::fit(&window, width, height, floating))
        .flatten()
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    update::look(&app).await
}

#[tauri::command]
async fn releases() -> Result<Vec<update::Release>, String> {
    update::releases().await
}

/// Buka halaman Joki di browser. Alamatnya tetap, jadi nggak bisa dipakai buat buka yang lain.
#[tauri::command]
fn open_page(page: String) {
    let base = "https://github.com/zeative/joki";
    let url = match page.as_str() {
        "issues" => format!("{base}/issues/new"),
        "releases" => format!("{base}/releases"),
        _ => base.into(),
    };
    let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    if lock(&TASK).is_some() {
        let busy = t(
            "Joki lagi kerja. Tunggu sampai beres dulu.",
            "Joki is busy. Wait until it finishes.",
        );
        return Err(busy.into());
    }
    update::install(app).await
}

static APP: OnceLock<AppHandle> = OnceLock::new();
/// Kabar buat user dari perintah yang nggak lewat model.
static NEWS: Mutex<Option<String>> = Mutex::new(None);
/// Versi baru dipasang begitu tugas yang lagi jalan selesai.
static WANTS_UPDATE: AtomicBool = AtomicBool::new(false);

pub fn full_control() -> bool {
    APP.get()
        .is_some_and(|a| settings::load(a).mode == Mode::Full)
}

/// Joki ngurus dirinya sendiri. Dipanggil dari dalam tugas.
pub fn look_after_joki(what: &str) -> Result<String, String> {
    let app = APP.get().ok_or("Joki is still starting")?.clone();
    match what {
        "update" => {
            let now = app.package_info().version.to_string();
            let new = tauri::async_runtime::block_on(update::look(&app))?;
            Ok(match new {
                Some(v) => {
                    WANTS_UPDATE.store(true, Ordering::SeqCst);
                    format!("version {v} installs right after this task, you are on {now}")
                }
                None => {
                    *lock(&NEWS) =
                        Some(tr!("Udah paling baru, {now}", "Already up to date, {now}"));
                    format!("already on the newest version, {now}")
                }
            })
        }
        "mute" => {
            set_mute(&app, true);
            Ok("the microphone is off".into())
        }
        "open" => {
            let handle = app.clone();
            app.run_on_main_thread(move || open_app(handle))
                .map_err(|e| e.to_string())?;
            Ok("your window is open".into())
        }
        _ => Err("Joki can only update, open or mute itself".into()),
    }
}

/// Nggak ada yang bakal keganggu kalau Joki dibuka ulang sekarang.
pub fn is_idle(app: &AppHandle) -> bool {
    const CALM: Duration = Duration::from_secs(60);
    let calm = lock(&BUSY_AT).is_none_or(|t| t.elapsed() > CALM);
    let looking = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_focused().unwrap_or(false));
    calm && !looking && lock(&TASK).is_none() && lock(&SPEECH).is_none()
}

/// Yang harus dibalikin setelah update.
#[derive(Default, Serialize, serde::Deserialize)]
struct Note {
    talking: bool,
    muted: bool,
    window: bool,
}

fn note_path(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(app.path().app_config_dir().ok()?.join("lanjut.json"))
}

pub fn leave_note(app: &AppHandle) {
    let window = app.get_webview_window("main");
    let note = Note {
        talking: mic_state() != "off",
        muted: ears::is_muted(),
        window: window.is_some_and(|w| w.is_visible().unwrap_or(false)),
    };
    if let (Some(p), Ok(json)) = (note_path(app), serde_json::to_vec(&note)) {
        let _ = std::fs::write(p, json);
    }
}

/// Lanjutin seperti sebelum update: jendelanya, obrolannya, dan mic-nya.
fn resume(app: &AppHandle) {
    let Some(p) = note_path(app) else { return };
    let Ok(json) = std::fs::read(&p) else { return };
    let _ = std::fs::remove_file(&p);
    let note: Note = serde_json::from_slice(&json).unwrap_or_default();
    if note.window {
        open_app(app.clone());
    }
    if note.talking {
        RESUMED.store(true, Ordering::SeqCst);
        set_mute(app, note.muted);
        converse(app, None);
    }
}

/// Ukuran paling besar jendela app-nya, dari `tauri.conf.json`.
pub fn max_size(app: &AppHandle) -> Option<LogicalSize<f64>> {
    let main = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")?;
    Some(LogicalSize::new(main.max_width?, main.max_height?))
}

/// Macetin di ukuran maksimal. Ukuran yang diatur app lain atau kode bisa melewati batas macOS.
fn cap_size(w: &tauri::Window, size: tauri::PhysicalSize<u32>) {
    let Some(max) = max_size(w.app_handle()) else {
        return;
    };
    let now: LogicalSize<f64> = size.to_logical(w.scale_factor().unwrap_or(1.0));
    if now.width > max.width + 1.0 || now.height > max.height + 1.0 {
        let fit = LogicalSize::new(now.width.min(max.width), now.height.min(max.height));
        let _ = w.set_size(fit);
    }
}

#[tauri::command]
fn open_app(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        // Punya ikon di Dock cuma selama jendelanya kebuka.
        let _ = app.set_activation_policy(ActivationPolicy::Regular);
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Shortcut yang buat bisu. Yang lainnya berarti manggil Joki.
static MUTE_KEY: Mutex<Option<u32>> = Mutex::new(None);

fn shortcut_id(keys: &str) -> Option<u32> {
    keys.parse::<Shortcut>().ok().map(|s| s.id())
}

fn tray(app: &tauri::App) -> tauri::Result<()> {
    let item = |id: &str| MenuItem::with_id(app, id, "", true, None::<&str>);
    let tray = Tray {
        talk: item("talk")?,
        mute: item("mute")?,
        open: item("open")?,
        quit: item("quit")?,
    };
    let menu = MenuBuilder::new(app)
        .items(&[&tray.talk, &tray.mute, &tray.open])
        .separator()
        .item(&tray.quit)
        .build()?;
    app.manage(tray);
    label_tray(app.handle());
    TrayIconBuilder::new()
        .icon_templated(tauri::include_image!("icons/tray.png"))
        .tooltip("Joki")
        .menu(&menu)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "talk" => toggle(app.clone()),
            "mute" => toggle_mute(app.clone()),
            "open" => open_app(app.clone()),
            _ => app.exit(0),
        })
        .build(app)?;
    Ok(())
}

pub fn run() {
    let shortcuts = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, keys, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            match *lock(&MUTE_KEY) == Some(keys.id()) {
                true => toggle_mute(app.clone()),
                false => toggle(app.clone()),
            }
        })
        .build();
    tauri::Builder::default()
        .plugin(shortcuts)
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let handle = app.handle();
            let _ = APP.set(handle.clone());
            crate::usage::start(handle);
            for label in ["panel", "overlay", "notes"] {
                if let Some(w) = app.get_webview_window(label) {
                    island::float(&w);
                }
            }
            if let Some(w) = app.get_webview_window("main") {
                island::keep_small(&w);
            }
            for label in ["overlay", "notes"] {
                if let Some(w) = app.get_webview_window(label) {
                    w.set_ignore_cursor_events(true)?;
                }
            }
            // Bahasanya harus sudah diketahui sebelum menunya dibuat.
            settings::load(handle);
            tray(app)?;
            if let Ok(dir) = app.path().app_log_dir() {
                log::open(dir.join("joki.log"));
            }
            log::write(&format!("Joki {} mulai", app.package_info().version));
            desktop::limit_patience();
            settings::receive(handle);
            let s = settings::load(handle);
            let shortcut = handle.global_shortcut().register(s.shortcut.as_str());
            if let Err(e) = &shortcut {
                log::write(&format!("shortcut {}: {e}", s.shortcut));
            }
            *lock(&MUTE_KEY) = shortcut_id(&s.mute_shortcut);
            if let Err(e) = handle.global_shortcut().register(s.mute_shortcut.as_str()) {
                log::write(&format!("shortcut {}: {e}", s.mute_shortcut));
            }
            let handle_for_island = handle.clone();
            // Baca key bisa ketahan dialog Keychain, jadi nggak boleh di main thread.
            let (handle, broken) = (handle.clone(), shortcut.is_err());
            std::thread::spawn(move || {
                let ready = s.onboarded && !broken && desktop::accessibility_granted(false);
                if !ready || brain(&s, None).is_err() {
                    let _ = handle.clone().run_on_main_thread(move || open_app(handle));
                }
            });
            island::follow_user(handle_for_island);
            takeover::watch(|| lock(&TASK).clone());
            if std::env::args().any(|a| a == "--selftest") {
                let handle = app.handle().clone();
                std::thread::spawn(move || selftest::run(&handle));
                return Ok(());
            }
            resume(app.handle());
            update::watch(app.handle().clone());
            Ok(())
        })
        .on_window_event(|w, e| match e {
            // Cukup disembunyikan supaya bisa dibuka lagi.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if w.label() == "main" {
                    let _ = w.hide();
                    let _ = w
                        .app_handle()
                        .set_activation_policy(ActivationPolicy::Accessory);
                }
            }
            WindowEvent::Resized(size) if w.label() == "main" => cap_size(w, *size),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            stop,
            toggle,
            toggle_mute,
            pause_shortcuts,
            run_text,
            retry,
            confirm,
            copy_report,
            get_state,
            save_settings,
            set_key,
            models,
            voices,
            test_engine,
            system_voices,
            app_icons,
            delete_run,
            clear_runs,
            usage,
            clear_usage,
            lessons,
            teach,
            forget,
            dress_icon,
            get_access,
            request_access,
            fit_island,
            install_update,
            check_update,
            releases,
            open_page,
            open_app,
            screens::own_view,
            notes::hold_notes,
            notes::answer,
            notes::copy_note,
        ])
        .build(tauri::generate_context!())
        .expect("Joki gagal jalan")
        .run(|app, e| {
            if let RunEvent::Reopen { .. } = e {
                open_app(app.clone());
            }
        });
}

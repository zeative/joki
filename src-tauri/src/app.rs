use crate::{
    access, desktop, island, net::Client, selftest, settings, speech, speech::Sound, store,
    takeover, update,
};
use joki_core::{
    instant, is_yes, Cancel, Model, Outcome, Part, Policy, Prompt, Reply, Run, Settings, Step, Ui,
    Wire, ALWAYS_BLOCKED,
};
use serde::Serialize;
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::MenuBuilder;
use tauri::tray::TrayIconBuilder;
use tauri::{ActivationPolicy, AppHandle, Emitter, Manager, RunEvent, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Tugas atau tes yang lagi jalan. Cuma boleh ada satu.
static RUNNING: Mutex<Option<Cancel>> = Mutex::new(None);
/// Ucapan penutup, dipotong begitu tugas baru mulai.
static CLOSING_SPEECH: Mutex<Option<Cancel>> = Mutex::new(None);
/// Diisi selama nunggu tombol Ya/Jangan.
static CONFIRM: Mutex<Option<Sender<bool>>> = Mutex::new(None);
static LAST_GOAL: Mutex<Option<String>> = Mutex::new(None);
static STATUS: Mutex<Option<Status>> = Mutex::new(None);

#[derive(Clone, Default, Serialize)]
struct Status {
    phase: &'static str,
    text: String,
    note: String,
    /// Penyebab gagalnya ada di pengaturan, bukan di tugasnya.
    setup: bool,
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
    island::hat(app, matches!(s.phase, "working" | "confirm"));
    *STATUS.lock().unwrap() = Some(s.clone());
    let _ = app.emit("status", s);
}

/// Kirim kotak target ke lapisan di atas layar.
pub fn show_target(app: &AppHandle) -> impl Fn(desktop::Rect) + 'static {
    let app = app.clone();
    move |(x, y, w, h)| {
        let _ = app.emit_to(
            "overlay",
            "target",
            serde_json::json!({"x": x, "y": y, "w": w, "h": h}),
        );
    }
}

/// Hak buat jalan. Dilepas sendiri, juga kalau ada panic.
struct Turn(Cancel);

impl Turn {
    fn take() -> Option<Self> {
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if running.is_some() {
            return None;
        }
        let cancel = running.insert(Cancel::default()).clone();
        drop(running);
        if let Some(c) = CLOSING_SPEECH.lock().unwrap().take() {
            c.cancel();
        }
        takeover::grace();
        Some(Self(cancel))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = None;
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
    journal: Mutex<Option<Journal>>,
}

impl<'a> Voice<'a> {
    fn new(app: &'a AppHandle, settings: &'a Settings) -> Self {
        Self {
            app,
            settings,
            journal: Mutex::new(None),
        }
    }

    fn sound(&self, s: Sound) {
        if self.settings.sounds {
            speech::sound(s);
        }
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

    /// `complete`: ucapannya sudah pasti utuh, jadi nggak usah nunggu lama.
    fn listen(
        &self,
        cancel: &Cancel,
        partial: impl Fn(&str),
        complete: fn(&str) -> bool,
    ) -> Result<String, String> {
        let level = |l: f32| {
            let _ = self.app.emit("level", l);
        };
        let engine = self.settings.current(Part::Ear)?;
        if engine.wire == Wire::System {
            // Pengenal suara Apple cuma bisa satu bahasa per sesi.
            let locale = match self.settings.locale.as_str() {
                "auto" => "id-ID",
                l => l,
            };
            return speech::listen(self.app, locale, cancel, partial, level, complete);
        }
        let key = settings::key(&engine);
        let ear = Client::new(engine, key)?;
        let wav = speech::record(self.app, cancel, level)?;
        if wav.is_empty() {
            return Ok(String::new());
        }
        ear.transcribe(wav, &self.settings.locale, cancel)
    }

    fn hear(&self, cancel: &Cancel, complete: fn(&str) -> bool) -> Result<String, String> {
        let _mouse = takeover::allow_mouse();
        emit(self.app, "listening", "", "");
        self.sound(Sound::Start);
        self.listen(cancel, |t| emit(self.app, "listening", t, ""), complete)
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

    fn say(&self, text: &str, cancel: &Cancel) {
        // Pertanyaan harus tetap kedengeran walaupun provider suaranya lagi mati.
        if self.try_say(text, cancel).is_err() && !cancel.is_cancelled() {
            speech::speak(text, "", self.settings.speed, cancel);
        }
    }
}

impl Ui for Voice<'_> {
    fn step(&self, kind: &str, text: &str) {
        self.log_step(kind, text);
        emit(self.app, "working", text, "");
    }

    /// Dijawab lewat suara atau tombol, mana yang duluan.
    fn confirm(&self, what: &str, why: &str, cancel: &Cancel) -> bool {
        let _mouse = takeover::allow_mouse();
        let (tx, rx) = channel();
        *CONFIRM.lock().unwrap() = Some(tx.clone());
        self.log_step("confirm", what);
        emit(self.app, "confirm", what, why);
        // Dibatalkan sendiri begitu tombol dipencet, tanpa menghentikan tugasnya.
        let voice_cancel = Cancel::default();
        let answer = std::thread::scope(|s| {
            s.spawn(|| {
                self.sound(Sound::Ask);
                self.say(&format!("{what}. Lanjut?"), &voice_cancel);
                if voice_cancel.is_cancelled() {
                    return;
                }
                // Kalau nggak kedengeran apa-apa, tombolnya tetap ditunggu.
                if let Ok(text) = self.listen(&voice_cancel, |_| {}, is_yes) {
                    if !text.trim().is_empty() {
                        let _ = tx.send(is_yes(&text));
                    }
                }
            });
            let mut waited = 0;
            let answer = loop {
                if let Ok(a) = rx.recv_timeout(Duration::from_millis(30)) {
                    break a;
                }
                waited += 30;
                if cancel.is_cancelled() || waited > 60_000 {
                    break false;
                }
            };
            voice_cancel.cancel();
            answer
        });
        *CONFIRM.lock().unwrap() = None;
        self.log_answer(if answer { "ya" } else { "jangan" });
        emit(self.app, "working", what, "");
        answer && !cancel.is_cancelled()
    }

    fn ask(&self, question: &str, cancel: &Cancel) -> Option<String> {
        self.log_step("ask", question);
        emit(self.app, "working", question, "");
        self.say(question, cancel);
        let answer = self
            .hear(cancel, |_| false)
            .ok()
            .filter(|t| !t.trim().is_empty());
        self.log_answer(answer.as_deref().unwrap_or(""));
        emit(
            self.app,
            "working",
            answer.as_deref().unwrap_or(question),
            "",
        );
        answer
    }
}

fn brain(s: &Settings, id: Option<&str>) -> Result<Client, String> {
    let engine = match id {
        Some(id) => s.engine(Part::Brain, id)?,
        None => s.current(Part::Brain)?,
    };
    if engine.model.is_empty() {
        return Err(format!("Model {} belum dipilih.", engine.name));
    }
    let key = settings::key(&engine);
    Client::new(engine, key)
}

/// Perintah sederhana jalan tanpa otak, jadi masalahnya baru disebut kalau memang dibutuhkan.
struct Brain(Result<Client, String>);

impl Model for Brain {
    fn next(&self, p: &Prompt, cancel: &Cancel) -> Reply {
        self.0.as_ref().map_err(Clone::clone)?.next(p, cancel)
    }
}

/// `goal` kosong berarti dengerin dulu lewat mikrofon.
fn start(app: &AppHandle, goal: Option<String>) {
    let Some(turn) = Turn::take() else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        let cancel = turn.0.clone();
        let settings = settings::load(&app);
        let voice = Voice::new(&app, &settings);
        let model = Brain(brain(&settings, None));
        if let Ok(m) = &model.0 {
            m.warm();
        }
        let outcome = (|| -> Result<Outcome, String> {
            let goal = match goal {
                Some(g) => g,
                None => voice.hear(&cancel, |t| instant(t).is_some())?,
            };
            let goal = goal.trim();
            if cancel.is_cancelled() || goal.is_empty() {
                return Ok(Outcome::Stopped);
            }
            *LAST_GOAL.lock().unwrap() = Some(goal.into());
            let id = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            *voice.journal.lock().unwrap() = Some(Journal {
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
            voice.log(|_, _| {});
            emit(&app, "working", goal, "");
            let mac = desktop::Mac::new(settings.pace, show_target(&app))?;
            Ok(joki_core::run(
                goal,
                settings.max_steps,
                &Policy::from(&settings),
                &mac,
                &model,
                &voice,
                &cancel,
            ))
        })()
        .unwrap_or_else(Outcome::Failed);

        let (outcome, phase, text) = match outcome {
            Outcome::Done(t) => ("done", "done", t),
            // Provider yang diputus user juga ngembaliin error.
            _ if cancel.is_cancelled() => ("stopped", "idle", "Berhenti.".into()),
            Outcome::Stopped => ("stopped", "idle", "Berhenti.".into()),
            Outcome::Rejected => ("rejected", "idle", "Oke, nggak jadi.".into()),
            Outcome::Failed(e) => ("failed", "error", e),
        };
        voice.log(|run, _| {
            run.outcome = outcome.into();
            run.result = text.clone();
        });
        let finished = voice.journal.lock().unwrap().take();
        if let Some(j) = finished.filter(|_| settings.keep_history) {
            // Gagal nyimpen riwayat nggak boleh mengubah hasil tugasnya.
            if let Err(e) = store::edit(&app, |all| all.insert(0, j.run)) {
                eprintln!("{e}");
            }
        }
        let setup = phase == "error" && model.0.is_err();
        show(
            &app,
            Status {
                phase,
                text: text.clone(),
                note: if setup {
                    "Pasang dulu di bagian Mesin."
                } else {
                    ""
                }
                .into(),
                setup,
            },
        );
        if phase == "idle" {
            return;
        }
        let quiet = Cancel::default();
        *CLOSING_SPEECH.lock().unwrap() = Some(quiet.clone());
        drop(turn);
        voice.sound(if phase == "done" {
            Sound::Done
        } else {
            Sound::Error
        });
        voice.say(&text, &quiet);
    });
}

#[tauri::command]
fn stop() {
    if let Some(c) = RUNNING.lock().unwrap().as_ref() {
        c.cancel();
    }
}

#[tauri::command]
fn toggle(app: AppHandle) {
    if RUNNING.lock().unwrap().is_some() {
        stop();
    } else {
        start(&app, None);
    }
}

#[tauri::command]
fn run_text(app: AppHandle, goal: String) {
    start(&app, Some(goal));
}

#[tauri::command]
fn retry(app: AppHandle) {
    let goal = LAST_GOAL.lock().unwrap().clone();
    start(&app, goal);
}

#[tauri::command]
fn confirm(yes: bool) {
    if let Some(tx) = CONFIRM.lock().unwrap().take() {
        let _ = tx.send(yes);
    }
}

#[derive(Serialize)]
struct State {
    settings: Settings,
    /// `ear.openai`, `brain.anthropic`, dan seterusnya.
    keys: Vec<String>,
    access: access::Access,
    runs: Vec<Run>,
    status: Option<Status>,
    always_blocked: Vec<&'static str>,
    version: String,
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
        status: STATUS.lock().unwrap().clone(),
        always_blocked: ALWAYS_BLOCKED.iter().map(|(name, _)| *name).collect(),
        version: app.package_info().version.to_string(),
        update: update::available(),
    }
}

#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    settings.validate()?;
    let old = settings::load(&app);
    if old.shortcut != settings.shortcut {
        let gs = app.global_shortcut();
        gs.register(settings.shortcut.as_str())
            .map_err(|_| "Shortcut itu nggak bisa dipakai. Coba kombinasi lain.")?;
        let _ = gs.unregister(old.shortcut.as_str());
    }
    settings::save(&app, &settings)?;
    let _ = app.emit("settings", settings);
    Ok(())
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
    settings::set_key(&engine, key)
}

/// Kerjaan yang nunggu jaringan atau mikrofon, di luar thread async.
async fn blocking<T: Send + 'static>(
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
        let turn = Turn::take().ok_or("Joki lagi kerja. Tunggu sebentar.")?;
        let _mouse = takeover::allow_mouse();
        let mut settings = settings::load(&app);
        match part {
            Part::Brain => {
                let model = brain(&settings, Some(&provider))?;
                let obs = Default::default();
                let prompt = Prompt {
                    goal: "This is a connection test. Call `done` with the summary \"ok\".",
                    history: &[],
                    obs: &obs,
                    sensitive: false,
                };
                model
                    .next(&prompt, &turn.0)?
                    .map(|_| "Nyambung, dan modelnya bisa pakai tool.".into())
                    .map_err(|_| {
                        "Nyambung, tapi modelnya nggak bisa pakai tool. Pilih yang lain.".into()
                    })
            }
            Part::Ear => {
                settings.ear.provider = provider;
                let voice = Voice::new(&app, &settings);
                let heard = voice.hear(&turn.0, |_| false);
                emit(&app, "idle", "", "");
                match heard?.trim() {
                    "" => Err("Nggak kedengeran apa-apa. Cek mikrofonnya.".into()),
                    t => Ok(format!("Kedengeran: “{t}”")),
                }
            }
            Part::Voice => {
                settings.voice.provider = provider;
                Voice::new(&app, &settings)
                    .try_say("Halo, aku Joki. Mau disuruh apa hari ini?", &turn.0)?;
                Ok("Kedengeran, kan?".into())
            }
        }
    })
    .await
}

#[tauri::command(async)]
fn system_voices() -> Vec<(String, String)> {
    speech::voices()
}

#[tauri::command(async)]
fn delete_run(app: AppHandle, id: u64) -> Result<(), String> {
    store::edit(&app, |all| all.retain(|r| r.id != id))
}

#[tauri::command(async)]
fn clear_runs(app: AppHandle) -> Result<(), String> {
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
fn fit_island(window: WebviewWindow, width: f64, height: f64) -> Option<island::Shape> {
    (window.label() == "panel")
        .then(|| island::fit(&window, width, height))
        .flatten()
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    // Ditahan sampai restart supaya tugas nggak mulai di tengah pemasangan.
    let _turn = Turn::take().ok_or("Joki lagi kerja. Tunggu sampai beres dulu.")?;
    update::install(app).await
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

fn tray(app: &tauri::App) -> tauri::Result<()> {
    let menu = MenuBuilder::new(app)
        .text("talk", "Ngomong ke Joki")
        .text("open", "Buka Joki")
        .separator()
        .text("quit", "Keluar")
        .build()?;
    TrayIconBuilder::new()
        .icon_templated(tauri::include_image!("icons/tray.png"))
        .tooltip("Joki")
        .menu(&menu)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "talk" => toggle(app.clone()),
            "open" => open_app(app.clone()),
            _ => app.exit(0),
        })
        .build(app)?;
    Ok(())
}

pub fn run() {
    let shortcuts = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, event| {
            if event.state() == ShortcutState::Pressed {
                toggle(app.clone());
            }
        })
        .build();
    tauri::Builder::default()
        .plugin(shortcuts)
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let handle = app.handle();
            for label in ["panel", "overlay"] {
                if let Some(w) = app.get_webview_window(label) {
                    island::float(&w);
                }
            }
            if let Some(w) = app.get_webview_window("overlay") {
                w.set_ignore_cursor_events(true)?;
            }
            tray(app)?;
            let s = settings::load(handle);
            let shortcut = handle.global_shortcut().register(s.shortcut.as_str());
            if let Err(e) = &shortcut {
                eprintln!("shortcut {}: {e}", s.shortcut);
            }
            if !s.onboarded
                || shortcut.is_err()
                || brain(&s, None).is_err()
                || !desktop::accessibility_granted(false)
            {
                open_app(handle.clone());
            }
            takeover::watch(&RUNNING);
            if std::env::args().any(|a| a == "--selftest") {
                let handle = handle.clone();
                std::thread::spawn(move || selftest::run(&handle));
                return Ok(());
            }
            update::watch(handle.clone());
            Ok(())
        })
        .on_window_event(|w, e| {
            // Cukup disembunyikan supaya bisa dibuka lagi.
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                if w.label() == "main" {
                    let _ = w.hide();
                    let _ = w
                        .app_handle()
                        .set_activation_policy(ActivationPolicy::Accessory);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            stop,
            toggle,
            run_text,
            retry,
            confirm,
            get_state,
            save_settings,
            set_key,
            models,
            voices,
            test_engine,
            system_voices,
            delete_run,
            clear_runs,
            get_access,
            request_access,
            fit_island,
            install_update,
            open_app,
        ])
        .build(tauri::generate_context!())
        .expect("Joki gagal jalan")
        .run(|app, e| {
            if let RunEvent::Reopen { .. } = e {
                open_app(app.clone());
            }
        });
}

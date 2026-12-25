use crate::os::{about, access, apps, board, input, surface, tree, vault, Access};
use crate::{
    desktop,
    desktop::Show,
    ears,
    ears::{Ear, Hearing, Listener, Said},
    island,
    island::Hat,
    log, logins,
    net::{Client, Thinking},
    notes, screens, selftest, settings, speech,
    speech::Chime,
    store, takeover, update, weights,
};
use joki_core::lessons::{Lesson, Trace};
use joki_core::recall::Past;
use joki_core::{
    instant, is_bye, is_chatter, is_heavy, is_no, is_stop, is_yes, look, split, Answer, Cancel,
    Crew, Desk, Frame, HeadStart, Memory, Mode, Model, Observation, Outcome, Part, Place, Plan, Policy, Prompt,
    Run, Settings, Slip, Step, Ui, Wide, Wire, ALWAYS_BLOCKED,
};
use joki_core::{speaks, t, tr, words, Book, Hears, Language};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// The last time someone spoke or something was being done.
static BUSY_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// A conversation resumed after an update does not need an opening sound.
static RESUMED: AtomicBool = AtomicBool::new(false);

/// The conversation that is currently open. It can contain many tasks.
struct Open {
    cancel: Cancel,
    /// The channel for typed commands. Empty if the microphone is not used.
    inbox: Option<Sender<Said>>,
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);
/// The task currently being worked on in that conversation.
static TASK: Mutex<Option<Cancel>> = Mutex::new(None);

/// For the self-test: as if a task is running that can be stopped with this.
pub fn pretend_task(stop: Option<Cancel>) {
    *lock(&TASK) = stop;
}
/// Joki is speaking. Cut off if the user presses the shortcut.
static SPEECH: Mutex<Option<Cancel>> = Mutex::new(None);
/// Filled while waiting for the Yes/No buttons.
static CONFIRM: Mutex<Option<Sender<Answer>>> = Mutex::new(None);
static LAST_GOAL: Mutex<Option<String>> = Mutex::new(None);
static STATUS: Mutex<Option<Status>> = Mutex::new(None);

/// A panic in one thread must not make all the buttons dead.
fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Default, Serialize)]
struct Status {
    phase: &'static str,
    text: String,
    note: String,
    /// The cause of the failure is in the settings, not in the task.
    setup: bool,
}

/// Output of the code that is running, for the user to see in the island.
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

/// Draws the action on a layer above the screen.
pub fn overlay(app: &AppHandle) -> impl Fn(Show) + 'static {
    let app = app.clone();
    move |s| {
        if matches!(s, Show::Note(_) | Show::Mark { .. } | Show::Erase) {
            return notes::show(&app, s);
        }
        let _ = app.emit_to("overlay", "show", s);
    }
}

/// One conversation. Released automatically, also on a panic.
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
        // The user may already have opened a new conversation while this one was just finishing.
        let mut open = lock(&OPEN);
        if open.as_ref().is_some_and(|o| o.cancel.same(&self.0)) {
            *open = None;
        }
    }
}

/// Marks that a task is running, so the mouse and Esc can stop it.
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

/// Closes the conversation and its task right now. The slot is cleared immediately, so the next
/// call can always run even if the old thread is still stuck.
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

/// A guess of the command while the user is still speaking, so the model can start thinking early.
#[derive(Default)]
struct Ahead {
    /// The last text heard, and since when it has not changed.
    saying: Mutex<Option<(String, Instant)>>,
    guess: Mutex<Option<Guess>>,
}

struct Guess {
    text: String,
    obs: Observation,
    thinking: Thinking,
    place: Place,
}

/// Equal if they differ only in letter case and punctuation.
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
    /// Keeps running as long as the conversation is open.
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
            let wide = match client.is_quick_to_see() {
                true => Wide::IfMore,
                false => Wide::No,
            };
            let seen = desktop::Machine::new(settings.pace, |_| {})
                .and_then(|mac| look(&mac, &policy, client, false, wide));
            let Ok((obs, sensitive)) = seen else { continue };
            let earlier = store::recall(&app, &text);
            let about = store::Recipes(&app).about(&text);
            let learned: Vec<String> = match sensitive {
                true => vec![],
                false => {
                    let place = joki_core::lessons::place(&obs);
                    let all = store::Recipes(&app).learned(&place, &text);
                    all.iter().map(|l| l.told(&place)).collect()
                }
            };
            let place = Place::new();
            let frame = obs.screenshot.as_deref().and_then(Frame::of);
            let frame = frame.filter(|_| client.counts_pixels());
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
                hard: is_heavy(&text) && !client.is_quick_to_see(),
                place,
                news: &[],
                frame: frame.unwrap_or_default(),
            });
            // The previous guess is stopped automatically when it is replaced.
            *self.guess.lock().unwrap() = Some(Guess {
                text,
                obs,
                thinking,
                place,
            });
        }
    }

    /// Takes the guess if it matches what was finally said.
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

/// What Joki does while the user is speaking.
struct Attentive {
    app: AppHandle,
    owner: Cancel,
    ahead: Arc<Ahead>,
}

/// Cuts off Joki's speech. `true` if it was indeed speaking.
pub fn silence() -> bool {
    let speech = lock(&SPEECH).take();
    speech.inspect(Cancel::cancel).is_some()
}

impl Listener for Attentive {
    fn voice(&self) {
        if silence() {
            log::write("Joki's speech interrupted by user");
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
        // "Stop" does not need to wait for the sentence to finish.
        if is_stop(t) {
            task.cancel();
        }
    }

    fn settle(&self, text: &str) -> Duration {
        // Joki has already been thinking ahead while the user was quiet, so waiting a little does
        // not make it slower. Being cut off in the middle of a sentence is far more annoying.
        match self.ahead.ready(text) {
            true => Duration::from_millis(750),
            false => Duration::from_millis(900),
        }
    }
}

/// The record of one task, sent to the app window on every change.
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
    /// The conversation that owns this sound. Once it is closed, anything that arrives late is
    /// discarded.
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

    /// A short sound in the background. It never makes Joki stop listening.
    fn sound(&self, c: Chime) {
        if self.settings.sounds && !self.owner.is_cancelled() {
            std::thread::spawn(move || speech::chime(c));
        }
    }

    /// Connects the already running microphone to the speech recognizer.
    fn open_ears(&self, mic: speech::Mic) -> Result<Hearing, String> {
        let engine = self.settings.current(Part::Ear)?;
        let ear = if engine.wire == Wire::System {
            Ear::System {
                // The built-in recognizers support only one language per session.
                locale: joki_core::built_in_locale(
                    &self.settings.locale,
                    settings::spoken(),
                    &speech::languages(),
                ),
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

    /// A typed command has no ears, so they are borrowed briefly to listen for the answer.
    fn borrow_ears(&self) -> Option<Hearing> {
        match &self.ears {
            Some(_) => None,
            None => open_mic().and_then(|m| self.open_ears(m)).ok(),
        }
    }

    /// What the user already said before Joki asked. It is not an answer, but it must not be lost.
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

    fn try_say(&self, text: &str, l: &Language, cancel: &Cancel) -> Result<(), String> {
        let engine = self.settings.current(Part::Voice)?;
        let built_in = engine.wire == Wire::System;
        if built_in || !speaks(&engine, l) {
            let chosen = if built_in { &engine.voice } else { "" };
            let Some(voice) = speech::voice_for(l, chosen) else {
                self.no_voice(l);
                return Ok(());
            };
            return speech::speak(text, &voice, self.settings.speed, cancel);
        }
        let key = settings::key(&engine);
        let audio = Client::new(engine, key)?.synthesize(text, l, cancel)?;
        if cancel.is_cancelled() {
            return Ok(());
        }
        speech::play(&audio, self.settings.speed, cancel)
    }

    /// Said once for each language, instead of reading it with a voice that does not know it. The text
    /// itself is always on the screen.
    fn no_voice(&self, l: &Language) {
        static TOLD: Mutex<Vec<&'static str>> = Mutex::new(vec![]);
        let known = joki_core::LANGUAGES.iter().find(|known| *known == l);
        let Some(code) = known.map(|k| k.code.as_str()) else {
            return;
        };
        let mut told = lock(&TOLD);
        if told.contains(&code) {
            return;
        }
        told.push(code);
        log::write(&format!("no voice for {code}"));
        notes::write(
            self.app,
            tr!(
                "Belum ada suara {} di laptop ini, jadi jawabannya cuma kutulis.",
                "There is no {} voice on this computer yet, so I only write my answers.",
                l.name
            ),
        );
    }

    /// The language of an answer: its own if that is certain, or else the one of the request.
    fn tongue(&self, text: &str) -> &'static Language {
        let of = |s: &str| words::language_of(s, words::mine());
        let asked = || of(lock(&LAST_GOAL).as_deref()?);
        of(text).or_else(asked).unwrap_or_else(joki_core::language)
    }

    /// Speaks until finished, cancelled, or cut off by the user.
    fn say(&self, text: &str, l: &Language, cancel: &Cancel) {
        if text.is_empty() || !settings::load(self.app).speak || self.owner.is_cancelled() {
            return;
        }
        if let Some(e) = &self.ears {
            e.wait_turn();
        }
        // Being cut off by the user stops only the speech, not the task.
        let cut = cancel.child();
        *lock(&SPEECH) = Some(cut.clone());
        let _speaking = self.ears.as_ref().map(|e| e.speak(text));
        if let Err(e) = self.try_say(text, l, &cut) {
            log::write(&format!("voice: {e}"));
            // The question must still be audible even if the voice provider is down.
            if !cut.is_cancelled() {
                let voice = speech::voice_for(l, "").unwrap_or_default();
                let _ = speech::speak(text, &voice, self.settings.speed, &cut);
            }
        }
        let mut now = lock(&SPEECH);
        if now.as_ref().is_some_and(|c| c.same(&cut)) {
            *now = None;
        }
    }

    /// Evaluates the task that just finished, in the background. The user never waits for this.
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

    /// Carries out one command to completion. Returns the text to be spoken.
    fn work(&self, goal: &str, model: &Brain, memory: &mut Memory) -> (&'static str, String) {
        let task = Working::start();
        words::listen(goal);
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
        let outcome = desktop::Machine::new(self.settings.pace, overlay(self.app)).map(|mac| {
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
                log::write("using answer prepared ahead");
            }
            memory.earlier = store::recall(self.app, goal);
            let head = guess.map(|g| HeadStart {
                obs: g.obs,
                plan: Box::new(g.thinking.until(&task.0)),
                place: g.place,
            });
            let end = joki_core::run(goal, &crew, memory, head);
            crate::jobs::stop_all();
            // Nobody waits for this.
            std::thread::spawn(joki_core::cli::over);
            end
        });
        let (outcome, phase, text) = match outcome.unwrap_or_else(Outcome::Failed) {
            Outcome::Done(t) => ("done", "done", t),
            // A provider that the user disconnected also returns an error.
            _ if task.0.is_cancelled() => ("stopped", "stopped", t("Berhenti.", "Stopped.").into()),
            Outcome::Stopped => ("stopped", "stopped", t("Berhenti.", "Stopped.").into()),
            Outcome::Rejected => (
                "rejected",
                "stopped",
                t("Oke, nggak jadi.", "Okay, cancelled.").into(),
            ),
            Outcome::Failed(e) => ("failed", "error", e),
        };
        log::write(&format!("task finished: {outcome}"));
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
        // Speech from other people that is not acted on does not need to be recorded.
        let worth = |j: &Journal| !j.run.steps.is_empty() || !j.run.result.is_empty();
        if let Some(j) = finished.filter(|j| self.settings.keep_history && worth(j)) {
            // Failing to save the history must not change the result of the task.
            if let Err(e) = store::edit(self.app, |all| all.insert(0, j.run)) {
                log::write(&e);
            }
        }
        (phase, text)
    }
}

/// Asks the model what can be learned, then saves it. Returns the number of new lessons.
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
    let language = format!("casual {}", joki_core::language().english);
    let (system, text) = joki_core::lessons::ask(trace, &known, &language);
    let said = match client.chat(&system, &text, &Cancel::default()) {
        Ok(s) => s,
        Err(e) => {
            log::write(&format!("learning: {e}"));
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
    log::write(&format!("learning: {} new things", new.len()));
    if !new.is_empty() {
        // Also written to the task's history, so its origin is known.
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

/// Everything that has been learned, newest first.
#[tauri::command]
fn lessons(app: AppHandle) -> Vec<Lesson> {
    store::lessons(&app).0
}

/// Teaches a new one, or changes an existing one if `id` is given.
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

/// The icon of the app while Joki is running. Empty means going back to the default icon.
#[tauri::command]
fn dress_icon(app: AppHandle, png: String) -> Result<(), String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(png)
        .map_err(|e| e.to_string())?;
    let handle = app.clone();
    app.run_on_main_thread(move || surface::dress_icon(&handle, &bytes))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn forget(app: AppHandle, id: u64) {
    store::edit_lessons(&app, |all| all.0.retain(|l| l.id != id));
}

impl Ui for Voice<'_> {
    fn step(&self, kind: &str, text: &str) {
        log::write(&format!("action {kind}"));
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
        // The text stays as the last step. Only the note below it changes.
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

    /// Answered by voice or by button, whichever comes first.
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
        // Cancelled by itself as soon as the button is pressed, without stopping the task.
        let quiet = Cancel::default();
        let answer = std::thread::scope(|s| {
            s.spawn(|| {
                if self.settings.sounds {
                    speech::chime(Chime::Ask);
                }
                let question = tr!("{what}. Lanjut?", "{what}. Go ahead?");
                self.say(&question, joki_core::language(), &quiet);
                let borrowed = self.borrow_ears();
                let Some(ears) = self.ears.as_ref().or(borrowed.as_ref()) else {
                    return;
                };
                // Mumbling is not an answer. If nothing is heard, the button is still awaited.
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
                // People may leave the computer for a moment. Silence does not mean refusal.
                if cancel.is_cancelled() || begun.elapsed() > Duration::from_secs(900) {
                    break Answer::No;
                }
            };
            quiet.cancel();
            answer
        });
        *lock(&CONFIRM) = None;
        self.log_answer(match &answer {
            Answer::Yes => t("ya", "yes"),
            Answer::No => t("jangan", "no"),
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
        self.say(question, self.tongue(question), cancel);
        // Opened after speaking, so it does not listen to its own question.
        let borrowed = self.borrow_ears();
        if let Some(e) = &borrowed {
            notes::listen(e.inbox());
        }
        let ears = self.ears.as_ref().or(borrowed.as_ref());
        // People may leave the computer for a moment.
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

/// Turns on the microphone. The permission is requested if it has never been asked.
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
    if let Some(cli) = engine.cli() {
        // It knows its own usual model.
        cli.at(&engine.base)?;
    } else if engine.model.is_empty() {
        return Err(tr!(
            "Model {} belum dipilih.",
            "No model selected for {}.",
            engine.name
        ));
    }
    let key = settings::key(&engine);
    Client::new(engine, key)
}

/// Simple commands run without the model, so the problem is only mentioned when it is actually
/// needed.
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

    fn is_quick_to_see(&self) -> bool {
        self.0.as_ref().is_ok_and(Client::is_quick_to_see)
    }

    fn counts_pixels(&self) -> bool {
        self.0.as_ref().is_ok_and(Client::counts_pixels)
    }
}

/// Starts a conversation. `typed` means the command was typed, so the microphone is not turned on.
pub fn converse(app: &AppHandle, typed: Option<String>) {
    let Some(turn) = Turn::take() else { return };
    log::write(if typed.is_some() {
        "started, typed"
    } else {
        "started, voice"
    });
    let app = app.clone();
    std::thread::spawn(move || {
        // First of all, so the first word is not missed. The rest follows while the user speaks.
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
                    voice.show(Status {
                        phase: "error",
                        text,
                        note: String::new(),
                        // With a button that leads to it.
                        setup: weights::lacking(&app),
                    });
                    return voice.sound(Chime::Error);
                }
            }
            let ahead = voice.ahead.clone();
            let (m, s, o) = (model.clone(), settings.clone(), turn.0.clone());
            let handle = app.clone();
            std::thread::spawn(move || ahead.watch(handle, m, s, o));
            screens::keep_watching(turn.0.clone(), || lock(&TASK).is_some());
            if !RESUMED.swap(false, Ordering::SeqCst) {
                voice.sound(Chime::Start);
            }
        }
        // A task that was cut off when the app was closed can still be resumed.
        let mut memory = Memory {
            unfinished: store::unfinished(&app),
            ..Default::default()
        };
        let mut next = typed;
        loop {
            let goal = match (next.take(), &voice.ears) {
                (Some(g), _) => g,
                (None, None) => return,
                // No time limit. Only the user may close the conversation.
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
                // Long text is written on the screen, not read aloud.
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
                // The result of opening an app and similar actions is visible on its own, so it is
                // ready again immediately.
                if phase == "error" {
                    voice.sound(Chime::Error);
                    voice.say(&said, joki_core::language(), &Cancel::default());
                } else if instant(goal).is_some() || said.is_empty() {
                    voice.sound(Chime::Done);
                } else {
                    voice.say(&said, voice.tongue(&said), &Cancel::default());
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

/// Applies the new settings to the conversation that is open, without the user having to call
/// again.
fn refresh(app: &AppHandle) {
    let listening = lock(&OPEN).as_ref().is_some_and(|o| o.inbox.is_some());
    if listening && lock(&TASK).is_none() {
        end(app);
        converse(app, None);
    }
}

/// Mutes or unmutes the microphone without closing the conversation.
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

/// The contents of the menu bar menu.
struct Tray {
    talk: MenuItem<tauri::Wry>,
    mute: MenuItem<tauri::Wry>,
    open: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

/// Adjusts the text to the current language and microphone state.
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

/// `off` outside a conversation, `muted`, or `on`.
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
    // The task only. The conversation keeps running if the microphone is on.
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
    // Joki is speaking: cut off its speech, then listen to the user.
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

/// A report to be sent to Joki's maker. It contains no command contents or API keys.
#[tauri::command(async)]
fn copy_report(app: AppHandle) -> Result<(), String> {
    let s = settings::load(&app);
    let engine = |p: Part| match s.current(p) {
        Ok(e) => format!("{} {}", e.id, e.model),
        Err(e) => e,
    };
    board::copy(&format!(
        "Joki {} di {} {}\nTelinga: {}\nOtak: {}\nSuara: {}\nBahasa: {}\nLayar: {}\nIzin: {}\n\n{}",
        app.package_info().version,
        joki_core::system().name(),
        about::version(),
        engine(Part::Ear),
        engine(Part::Brain),
        engine(Part::Voice),
        s.locale,
        screens::summary(),
        serde_json::to_string(&access::status()).unwrap_or_default(),
        log::tail()
    ))
}

#[derive(Serialize)]
struct State {
    settings: Settings,
    /// `ear.openai`, `brain.anthropic`, and so on.
    keys: Vec<String>,
    /// What was found of Claude Code, Codex and OpenCode. Empty while Joki is still looking.
    logins: logins::Logins,
    /// The speech model on this computer. `None` where the system has its own recogniser.
    hearing: Option<weights::Standing>,
    access: Access,
    runs: Vec<Run>,
    status: Option<Status>,
    mic: &'static str,
    always_blocked: Vec<&'static str>,
    version: String,
    /// The version of the operating system, with its name.
    system: String,
    /// What does not work in this session, for the user to read.
    limits: Vec<String>,
    /// Where the API keys are kept.
    vault: &'static str,
    /// A new version that is ready to install.
    update: Option<String>,
}

#[tauri::command(async)]
fn get_state(app: AppHandle) -> State {
    let settings = settings::load(&app);
    let keys = joki_core::PROVIDERS
        .iter()
        .filter(|p| !p.wire.keyless())
        .filter_map(|p| {
            settings::key(&settings.engine(p.part, p.id).ok()?)?;
            Some(format!("{}.{}", p.part.name(), p.id))
        })
        .collect();
    State {
        settings,
        keys,
        logins: logins::known(),
        hearing: weights::standing(&app),
        access: access::status(),
        runs: store::runs(&app),
        status: lock(&STATUS).clone(),
        mic: mic_state(),
        always_blocked: ALWAYS_BLOCKED.iter().map(|(name, _)| *name).collect(),
        version: app.package_info().version.to_string(),
        system: format!("{} {}", joki_core::system().name(), about::version()),
        limits: about::limits(),
        vault: vault::place(),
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
    listen(&settings);
    settings::save(&app, &settings)?;
    // This one is read directly when used, so a running conversation does not need to be restarted.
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
    if settings.locale != old.locale {
        weights::changed(&app);
    }
    let _ = app.emit("settings", settings);
    Ok(())
}

/// Releases Joki's shortcut while the user records a new one, so the key press reaches the window.
#[tauri::command]
fn pause_shortcuts(app: AppHandle, paused: bool) {
    let s = settings::load(&app);
    let keys = app.global_shortcut();
    for k in [s.shortcut.as_str(), s.mute_shortcut.as_str()] {
        // Failure means it was already released or already registered.
        let _ = match paused {
            true => keys.unregister(k),
            false => keys.register(k),
        };
    }
    match paused {
        true => input::listen(vec![], |_| {}),
        false => listen(&s),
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

/// Work that waits on the network or the microphone, kept off the async thread.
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

/// Tests a single provider without having to use it first.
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
                    place: Place::default(),
                    news: &[],
                    frame: Frame::default(),
                };
                // The first one also counts the connection time, so the second one is what gets
                // reported.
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
                    .try_say(t("Halo, aku Joki. Mau disuruh apa hari ini?", "Hi, I'm Joki. What should I do today?"), joki_core::language(), &turn.0)?;
                Ok(t("Kedengeran, kan?", "Did you hear it?").into())
            }
        }
    })
    .await
}

/// Only the ids of installed apps are returned.
#[tauri::command(async)]
fn app_icons(ids: Vec<String>) -> std::collections::HashMap<String, String> {
    let found = ids.into_iter().filter_map(|id| {
        let icon = apps::icon(&id)?;
        Some((id, icon))
    });
    found.collect()
}

/// What this provider can listen for.
#[tauri::command(async)]
fn ear_languages(app: AppHandle, provider: String) -> Result<Hears, String> {
    let engine = settings::load(&app).engine(Part::Ear, &provider)?;
    Ok(joki_core::hears(&engine, &speech::languages()))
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
fn get_access() -> Access {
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

/// Opens Joki's page in the browser. The address is fixed, so it cannot be used to open anything
/// else.
#[tauri::command]
fn open_page(page: String) {
    let base = "https://github.com/zeative/joki";
    let url = match page.as_str() {
        "issues" => format!("{base}/issues/new"),
        "releases" => format!("{base}/releases"),
        _ => base.into(),
    };
    apps::show_page(&url);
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
/// A message for the user from a command that does not go through the model.
static NEWS: Mutex<Option<String>> = Mutex::new(None);
/// The new version is installed as soon as the currently running task finishes.
static WANTS_UPDATE: AtomicBool = AtomicBool::new(false);

pub fn full_control() -> bool {
    APP.get()
        .is_some_and(|a| settings::load(a).mode == Mode::Full)
}

/// Joki looks after itself. Called from inside a task.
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

/// Nothing would be disturbed if Joki were reopened now.
pub fn is_idle(app: &AppHandle) -> bool {
    const CALM: Duration = Duration::from_secs(60);
    let calm = lock(&BUSY_AT).is_none_or(|t| t.elapsed() > CALM);
    let looking = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_focused().unwrap_or(false));
    calm && !looking && lock(&TASK).is_none() && lock(&SPEECH).is_none()
}

/// What has to be restored after an update.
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

/// Continues as before the update: the window, the conversation, and the microphone.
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

/// The maximum size of the app window, from `tauri.conf.json`.
pub fn max_size(app: &AppHandle) -> Option<LogicalSize<f64>> {
    let main = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")?;
    Some(LogicalSize::new(main.max_width?, main.max_height?))
}

/// Clamps it to the maximum size. A size set by another app or by code can exceed the limit of the system.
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
        surface::dock(&app, true);
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The shortcut for muting. Any other one means calling Joki.
static MUTE_KEY: Mutex<Option<u32>> = Mutex::new(None);

fn shortcut_id(keys: &str) -> Option<u32> {
    keys.parse::<Shortcut>().ok().map(|s| s.id())
}

/// Lets the desktop pass the shortcuts on, where an app cannot hear them itself.
fn listen(s: &Settings) {
    let keys = vec![s.shortcut.clone(), s.mute_shortcut.clone()];
    input::listen(keys, |keys| {
        let Some(app) = APP.get() else { return };
        match shortcut_id(keys) == *lock(&MUTE_KEY) {
            true => toggle_mute(app.clone()),
            false => toggle(app.clone()),
        }
    });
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
    // The Mac colors a one-color icon to fit its menu bar. Elsewhere the bar can be light or dark.
    #[cfg(target_os = "macos")]
    let icon = TrayIconBuilder::new().icon_templated(tauri::include_image!("icons/tray.png"));
    #[cfg(not(target_os = "macos"))]
    let icon = TrayIconBuilder::new().icon(tauri::include_image!("icons/32x32.png"));
    icon.tooltip("Joki")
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
    let system = joki_core::system();
    // The page has to know this before it draws its first text.
    let here = serde_json::json!({
        "os": system.name().to_lowercase(),
        "voice": system.talks(),
        "languages": settings::spoken(),
    });
    let builder = tauri::Builder::default();
    // This one has to come first: a second copy ends here, and the first one shows its window.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        open_app(app.clone());
    }));
    builder
        .append_invoke_initialization_script(format!("window.__JOKI__ = {here};"))
        .plugin(shortcuts)
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle();
            surface::dock(handle, false);
            let _ = APP.set(handle.clone());
            crate::usage::start(handle);
            for label in ["panel", "overlay", "notes"] {
                if let Some(w) = app.get_webview_window(label) {
                    surface::float(&w);
                }
            }
            if let Some(w) = app.get_webview_window("main") {
                surface::keep_small(&w);
            }
            for label in ["overlay", "notes"] {
                if let Some(w) = app.get_webview_window(label) {
                    surface::let_clicks_through(&w, true);
                }
            }
            weights::settle_in(handle);
            // The language must be known before the menu is built.
            settings::load(handle);
            tray(app)?;
            if let Ok(dir) = app.path().app_log_dir() {
                log::open(dir.join("joki.log"));
            }
            log::write(&format!("Joki {} started", app.package_info().version));
            tree::limit_patience();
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
            listen(&s);
            let handle_for_island = handle.clone();
            // Reading the key can be held up by a dialog of the system, so it must not happen on the
            // main thread.
            let (handle, broken) = (handle.clone(), shortcut.is_err());
            std::thread::spawn(move || {
                let ready = s.onboarded && !broken && access::granted();
                let show = |app: AppHandle| {
                    let _ = app.clone().run_on_main_thread(move || open_app(app));
                };
                if !ready {
                    show(handle.clone());
                }
                weights::choose(&handle);
                logins::choose(&handle);
                if ready && brain(&settings::load(&handle), None).is_err() {
                    show(handle);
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
            // Just hide it, so it can be opened again.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if w.label() == "main" {
                    let _ = w.hide();
                    surface::dock(w.app_handle(), false);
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
            logins::find_logins,
            logins::sign_in,
            weights::fetch_hearing,
            weights::use_hearing,
            weights::stop_fetching,
            weights::drop_hearing,
            system_voices,
            ear_languages,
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
        .expect("Joki failed to run")
        .run(|app, e| {
            // Only the Mac tells that its Dock icon was clicked.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = e {
                open_app(app.clone());
            }
            let _ = (app, e);
        });
}

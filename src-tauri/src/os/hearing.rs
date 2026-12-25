//! The recogniser of the systems that bring none: an open model on the processor of this computer. Which
//! one, and where its file comes from, is in `joki_core::hearing` and `crate::weights`.
//!
//! These models work through a whole sentence at once. So that text still appears while the user speaks,
//! the sentence so far is read again and again, and once more when it is over.

use crate::os::Heard;
use crate::weights;
use joki_core::hearing::{model_for, parrots, Model, Slower};
use joki_core::{t, tr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use transcribe_cpp::{CancelToken, Error, Feature, RunOptions, Session, SessionOptions};

/// A sentence is read again when there is this much more of it.
const MORE: usize = Slower::RATE as usize * 35 / 100;
/// Shorter than this, a model only guesses.
const LEAST: usize = Slower::RATE as usize * 3 / 10;
/// The silence that is left behind the last word. Without any, that word tends to be cut off.
const TAIL: usize = Slower::RATE as usize / 5;
/// After this much silence the sentence may be over, so all of it is read right away.
const PAUSE: usize = Slower::RATE as usize * 18 / 100;
/// In less than this there are hardly any words to help with, and a model would sooner read out the list.
const WORDY: usize = Slower::RATE as usize * 6 / 5;
/// What is softer than this part of the voice is the room. The end of a word is softer still, but that lies
/// within the tail.
const ROOM: f32 = 0.08;
/// The memory is given back when nobody has talked for this long.
const IDLE: Duration = Duration::from_secs(600);

/// Names and loanwords that people mix into their own language.
const LOANS: &[&str] = &[
    "YouTube",
    "Google",
    "WhatsApp",
    "email",
    "meeting",
    "folder",
    "file",
    "download",
    "upload",
    "browser",
    "tab",
    "volume",
    "dashboard",
    "spreadsheet",
    "screenshot",
    "login",
    "deadline",
];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The model that is in memory.
struct Ear {
    model: &'static Model,
    session: Session,
    used: Instant,
}
static EAR: Mutex<Option<Ear>> = Mutex::new(None);

struct Sound {
    slower: Option<(f64, Slower)>,
    all: Vec<f32>,
    /// Up to here somebody spoke.
    said: usize,
    /// How loud the voice is.
    loud: f32,
}

impl Sound {
    fn is_quiet(&self) -> bool {
        self.all.len() - self.said > PAUSE
    }
}

struct Sentence {
    sound: Mutex<Sound>,
    over: AtomicBool,
    /// The user seems to have stopped, so the last part is not waited for any more.
    last: AtomicBool,
    stop: CancelToken,
    /// How much of the sound is being read right now, and how much is in the text that was sent.
    reading: AtomicUsize,
    read: AtomicUsize,
}

impl Sentence {
    fn end(&self) {
        self.over.store(true, Ordering::SeqCst);
        self.stop.cancel();
    }
}

static NOW: Mutex<Option<Arc<Sentence>>> = Mutex::new(None);

/// What the engine was built for. Without it, the first run would end Joki.
fn able() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::is_x86_feature_detected as has;
        has!("avx2") && has!("fma") && has!("f16c") && has!("bmi2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    true
}

/// Asked when a conversation starts with it. The model is brought into memory while the user is still
/// taking a breath.
pub fn authorize(locale: &str) -> Result<(), String> {
    let model = ready(locale)?;
    std::thread::spawn(move || {
        if let Err(e) = wake(&mut lock(&EAR), model) {
            crate::log::write(&format!("{}: {e}", model.name));
        }
    });
    Ok(())
}

fn ready(locale: &str) -> Result<&'static Model, String> {
    if !able() {
        return Err(t(
            "Prosesor komputer ini terlalu lama buat dengerin offline. Pilih yang lain di Models.",
            "This computer's processor is too old to listen offline. Choose another one in Models.",
        )
        .into());
    }
    let model = model_for(locale).ok_or(t(
        "Bahasa ini belum bisa didengerin offline. Pilih yang lain di Models.",
        "This language can't be heard offline yet. Choose another one in Models.",
    ))?;
    match weights::path(model) {
        Some(_) => Ok(model),
        None => Err(tr!(
            "Pendengarnya belum di-download ({} MB). Buka Models.",
            "The speech model is not downloaded yet ({} MB). Open Models.",
            model.bytes / 1_000_000
        )),
    }
}

/// What it can listen for, for example `id-ID`.
pub fn languages() -> Vec<String> {
    joki_core::hearing::locales()
}

/// Brings that model into memory, unless it is there.
fn wake<'a>(ear: &'a mut Option<Ear>, model: &'static Model) -> Result<&'a mut Ear, String> {
    if ear.as_ref().is_none_or(|e| e.model != model) {
        // The old one first, so that there are never two.
        *ear = None;
        let begun = Instant::now();
        let path = weights::path(model).ok_or("the model is not there")?;
        // It would write a page about every model it opens.
        transcribe_cpp::disable_logging();
        let load = || {
            let weights = transcribe_cpp::Model::load(&path)?;
            weights.session_with(&SessionOptions {
                n_threads: threads(),
                ..Default::default()
            })
        };
        let session = load().map_err(|e| e.to_string())?;
        crate::log::write(&format!(
            "{} is awake after {} ms, {} threads",
            model.name,
            begun.elapsed().as_millis(),
            threads()
        ));
        *ear = Some(Ear {
            model,
            session,
            used: Instant::now(),
        });
        doze();
    }
    let ear = ear.as_mut().ok_or("the model is gone")?;
    ear.used = Instant::now();
    Ok(ear)
}

/// Half of what the processor can do at once is about its number of real cores. More than those make it
/// slower, and the app that Joki works in needs some too.
fn threads() -> i32 {
    match std::thread::available_parallelism().map_or(4, |n| n.get()) {
        n @ 1..=3 => n as i32,
        4..=7 => 3,
        n => (n / 2).min(6) as i32,
    }
}

/// Gives the memory back after a while.
fn doze() {
    static WATCHED: AtomicBool = AtomicBool::new(false);
    if WATCHED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(60));
        // Somebody who holds it is using it.
        if let Ok(mut ear) = EAR.try_lock() {
            if ear.as_ref().is_some_and(|e| e.used.elapsed() > IDLE) {
                *ear = None;
                crate::log::write("the speech model has gone to sleep");
            }
        }
    });
}

/// Lets go of a model whose file is about to be deleted.
pub fn release(model: &Model) {
    let mut ear = lock(&EAR);
    if ear.as_ref().is_some_and(|e| e.model == model) {
        *ear = None;
    }
}

/// Starts listening to one sentence, until `end`. The previous one is over.
pub fn start(_: &AppHandle, locale: &str, tx: Sender<Heard>) -> Result<(), String> {
    let model = ready(locale)?;
    let sentence = Arc::new(Sentence {
        sound: Mutex::new(Sound {
            slower: None,
            all: vec![],
            said: 0,
            loud: 0.0,
        }),
        over: AtomicBool::new(false),
        last: AtomicBool::new(false),
        stop: CancelToken::new(),
        reading: AtomicUsize::new(0),
        read: AtomicUsize::new(0),
    });
    if let Some(old) = lock(&NOW).replace(sentence.clone()) {
        old.end();
    }
    let locale = locale.to_string();
    std::thread::spawn(move || {
        if let Err(e) = listen(&sentence, model, &locale, &tx) {
            let _ = tx.send(Heard::Error(e));
        }
    });
    Ok(())
}

/// The next piece of sound for it, without the computer's own sound.
pub fn feed(samples: &[f32], rate: f64) {
    let Some(sentence) = lock(&NOW).clone() else {
        return;
    };
    let mut sound = lock(&sentence.sound);
    let was_quiet = sound.is_quiet();
    if sound.slower.as_ref().is_none_or(|(r, _)| *r != rate) {
        sound.slower = Some((rate, Slower::new(rate)));
    }
    let Sound { slower, all, .. } = &mut *sound;
    if let Some((_, slower)) = slower {
        slower.push(samples, all);
    }
    let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32;
    let level = power.sqrt();
    sound.loud = sound.loud.max(level);
    if level > sound.loud * ROOM {
        sound.said = sound.all.len();
        sentence.last.store(false, Ordering::SeqCst);
    } else if !was_quiet && sound.is_quiet() {
        // What is being read now lacks the end of the sentence.
        if sentence.reading.load(Ordering::SeqCst) < sound.said {
            sentence.stop.cancel();
        }
    }
}

/// The user seems to be done. `true` once everything that was said has been read. Until then the last
/// reading is on its way, and it begins at once.
pub fn caught_up() -> bool {
    let Some(sentence) = lock(&NOW).clone() else {
        return true;
    };
    if sentence.over.load(Ordering::SeqCst) {
        return true;
    }
    let said = lock(&sentence.sound).said;
    if sentence.read.load(Ordering::SeqCst) >= said {
        return true;
    }
    // What is being read lacks the end, so it is no use any more.
    let first = !sentence.last.swap(true, Ordering::SeqCst);
    if first && sentence.reading.load(Ordering::SeqCst) < said {
        sentence.stop.cancel();
    }
    false
}

/// Nobody waits for this sentence any more.
pub fn end() {
    if let Some(sentence) = lock(&NOW).take() {
        sentence.end();
    }
}

/// Reads the sentence until the next one begins.
fn listen(
    now: &Sentence,
    model: &'static Model,
    locale: &str,
    tx: &Sender<Heard>,
) -> Result<(), String> {
    let words = match model.takes_words {
        true => {
            let loans = LOANS.iter().map(|w| w.to_string());
            crate::desktop::open_apps()
                .into_iter()
                .chain(loans)
                .collect()
        }
        false => vec![],
    };
    let mut ear = lock(&EAR);
    let ear = wake(&mut ear, model)?;
    let code = locale.split(['-', '_']).next().unwrap_or_default();
    let told = ear.session.model().capabilities();
    let told = told.map_err(|e| e.to_string())?.languages;
    let mut options = RunOptions {
        language: told.iter().any(|l| l == code).then(|| code.to_string()),
        ..Default::default()
    };
    ear.session.set_cancel_token(&now.stop);
    // A model that cannot be stopped halfway would often still be busy when the sentence ends. It rests as
    // long as it has worked.
    let stops = ear.session.model().supports(Feature::Cancellation);
    let mut rested = Instant::now();
    let mut text = String::new();
    while !now.over.load(Ordering::SeqCst) {
        let (sound, said) = {
            let s = lock(&now.sound);
            let read = now.read.load(Ordering::SeqCst);
            let new = s.said.saturating_sub(read);
            // The longer the sentence, the longer it takes to read it, so it is done less often.
            let enough = MORE.max(s.said / 7);
            let ends = s.is_quiet() || now.last.load(Ordering::SeqCst);
            let due = new > 0 && (ends || new >= enough && Instant::now() >= rested);
            match due && s.said >= LEAST {
                true => (s.all[..s.all.len().min(s.said + TAIL)].to_vec(), s.said),
                false if new > 0 && now.last.load(Ordering::SeqCst) => {
                    // Too short to be a word.
                    now.read.store(s.said, Ordering::SeqCst);
                    continue;
                }
                false => (vec![], 0),
            }
        };
        if sound.is_empty() {
            std::thread::sleep(Duration::from_millis(15));
            continue;
        }
        // The tail holds the soft end of the last word, so a little more sound changes nothing.
        let covers = said.max(sound.len().saturating_sub(TAIL / 2));
        now.reading.store(covers, Ordering::SeqCst);
        if sound.len() > WORDY && options.vocabulary.is_empty() {
            options.vocabulary.clone_from(&words);
        }
        now.stop.reset();
        let begun = Instant::now();
        let got = ear.session.run(&sound, &options);
        if !stops {
            rested = Instant::now() + begun.elapsed();
        }
        match got {
            Ok(new) => {
                let new = match new.text.trim() {
                    t if parrots(t, &words) || !t.contains(char::is_alphanumeric) => "",
                    t => t,
                };
                if new != text && !new.is_empty() {
                    text = new.into();
                    if tx.send(Heard::Whole(text.clone())).is_err() {
                        break;
                    }
                }
                now.read.store(covers, Ordering::SeqCst);
                ear.used = Instant::now();
                if std::env::var_os("JOKI_EAR").is_some() {
                    crate::log::write(&format!(
                        "read {:.1} s in {} ms: {text}",
                        sound.len() as f64 / Slower::RATE,
                        begun.elapsed().as_millis()
                    ));
                }
            }
            Err(Error::Aborted { .. }) => {}
            // It began to repeat itself, which happens with noise. More sound may help.
            Err(e) if e.partial().is_some() => now.read.store(covers, Ordering::SeqCst),
            Err(e) => return Err(e.to_string()),
        }
    }
    ear.session.clear_cancel_token();
    Ok(())
}

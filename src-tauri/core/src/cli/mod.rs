//! The command-line apps the user is already signed in to: Claude Code, Codex and OpenCode.
//!
//! Joki runs the app itself, unchanged, the way a terminal would, and talks to it over its own
//! input and output. The sign-in stays inside that app: Joki never opens its files and never sees
//! a token. Its own tools are switched off, so only Joki's hands act and Joki's rules stay in
//! force.

mod acp;
mod claude;
mod codex;
mod find;
mod hands;
mod talk;

use crate::cost::Used;
use crate::types::Cancel;
use crate::{t, tr, wire, Engine, Place, Prompt, Wire};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use find::find;
pub use find::refresh;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cli {
    ClaudeCode,
    Codex,
    OpenCode,
}

/// Whether one of these apps can be used right now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Login {
    pub state: Ready,
    /// Where the app was found.
    pub path: String,
    /// Uses an account of the user's own. OpenCode also runs without one, with a few free models.
    pub own: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ready {
    #[default]
    Missing,
    SignedOut,
    SignedIn,
}

/// One question. Without `system` it is a step of a task, and the instructions are Joki's own.
#[derive(Clone, Default)]
pub struct Ask {
    pub model: String,
    pub system: Option<String>,
    pub text: String,
    /// JPEG in base64.
    pub pictures: Vec<String>,
    pub hard: bool,
    /// Where it belongs in a conversation that lasts for a whole task, and what to say there instead of
    /// `text` if the app still has it.
    pub place: Place,
    pub next: String,
}

impl Ask {
    pub fn step(model: &str, p: &Prompt) -> Self {
        let (text, pictures) = wire::shown(p);
        Self {
            model: model.into(),
            system: None,
            text,
            pictures,
            hard: p.hard,
            place: p.place,
            next: match p.place.turn {
                0 => String::new(),
                _ => wire::news(p),
            },
        }
    }

    /// An estimate of what the model has to read, for when it is stopped before it could say.
    pub fn tokens(&self) -> u64 {
        let system = self.system.as_ref().map_or(STEPS.len(), String::len);
        ((system + self.text.len()) / 4 + self.pictures.len() * 1500) as u64
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub used: Used,
    /// The model that really answered.
    pub model: String,
}

/// Longer than this without a single sign of life means it hangs.
const SILENCE: Duration = Duration::from_secs(75);
/// How long a reply may still go on after the plan in it is complete. The figures come at the very
/// end, but some models ramble on for minutes, on the user's account.
const GRACE: Duration = Duration::from_millis(600);

/// A conversation that is still open: which one, and how many questions it has had.
#[derive(Clone, Copy, PartialEq)]
struct Mark {
    talk: u64,
    turns: u32,
}

impl Mark {
    /// This question is the next one in it.
    fn goes_on(&self, ask: &Ask) -> bool {
        ask.place.turn > 0 && self.talk == ask.place.talk && self.turns == ask.place.turn
    }

    /// After this question.
    fn after(ask: &Ask) -> Self {
        Self {
            talk: ask.place.talk,
            turns: ask.place.turn + 1,
        }
    }
}

/// The conversation of the task that is running, between two questions.
struct Shelf<T> {
    held: Mutex<Option<(Mark, T)>>,
    /// The conversation that is answering right now.
    busy: AtomicU64,
}

impl<T: Send + 'static> Shelf<T> {
    const fn new() -> Self {
        Self {
            held: Mutex::new(None),
            busy: AtomicU64::new(0),
        }
    }

    /// The one this question belongs to. `None`: it has to begin again.
    fn take(&self, ask: &Ask) -> Option<T> {
        // The question before it may have been let go only just now.
        let begun = Instant::now();
        let talk = ask.place.talk;
        while ask.place.turn > 0
            && self.busy.load(Ordering::SeqCst) == talk
            && begun.elapsed() < Duration::from_millis(500)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut held = talk::lock(&self.held);
        let mine = held.as_ref().is_some_and(|(m, _)| m.goes_on(ask));
        // A single question in between leaves the task alone.
        if !mine && ask.system.is_some() {
            return None;
        }
        self.busy.store(talk, Ordering::SeqCst);
        held.take().filter(|_| mine).map(|(_, t)| t)
    }

    /// It is not answering any more. With `t` it can go on later.
    fn give_back(&'static self, ask: &Ask, t: Option<T>) {
        if ask.system.is_some() {
            return;
        }
        let mark = Mark::after(ask);
        if let Some(t) = t {
            *talk::lock(&self.held) = Some((mark, t));
            std::thread::spawn(move || {
                std::thread::sleep(IDLE);
                let mut held = talk::lock(&self.held);
                if held.as_ref().is_some_and(|(m, _)| *m == mark) {
                    *held = None;
                }
            });
        }
        let _ = self.busy.compare_exchange(
            ask.place.talk,
            0,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }

    fn clear(&self) {
        *talk::lock(&self.held) = None;
    }
}

/// Nobody has asked anything for this long, so what is still open is put away.
const IDLE: Duration = Duration::from_secs(600);

/// How long to keep listening to a reply.
#[derive(Default)]
struct Patience(Option<Instant>);

impl Patience {
    fn heard(&mut self, more: bool) {
        if !more {
            self.0.get_or_insert_with(Instant::now);
        }
    }

    fn left(&self) -> Duration {
        self.0
            .map_or(SILENCE, |since| GRACE.saturating_sub(since.elapsed()))
    }

    /// Everything that matters has been said.
    fn enough(&self) -> bool {
        self.0.is_some() && self.left().is_zero()
    }
}

/// What was found last time.
static SEEN: Mutex<Vec<(Cli, Login)>> = Mutex::new(vec![]);

/// The instructions for a step of a task: with the tools written out in them, and without.
static STEPS: LazyLock<Arc<str>> = LazyLock::new(|| wire::in_words(true).into());
static RULES: LazyLock<Arc<str>> = LazyLock::new(|| wire::rules().into());
static RULES_FOR_ONE: LazyLock<Arc<str>> = LazyLock::new(|| wire::rules_for_one().into());

/// A bit of a reply, as soon as it is there.
pub enum Piece<'a> {
    Text(&'a str),
    /// One whole call: the name of the tool, and what goes with it.
    Call(&'a str, &'a serde_json::Value),
}

/// The task is over, so nothing of its conversation has to be kept.
pub fn over() {
    claude::over();
    codex::over();
    acp::over();
}

impl Cli {
    pub const ALL: [Cli; 3] = [Cli::ClaudeCode, Cli::Codex, Cli::OpenCode];

    pub const fn id(self) -> &'static str {
        match self {
            Cli::ClaudeCode => "claude-code",
            Cli::Codex => "codex",
            Cli::OpenCode => "opencode",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Cli::ClaudeCode => "Claude Code",
            Cli::Codex => "Codex",
            Cli::OpenCode => "OpenCode",
        }
    }

    /// Where to get it.
    pub fn page(self) -> &'static str {
        match self {
            Cli::ClaudeCode => "https://claude.com/product/claude-code",
            Cli::Codex => "https://developers.openai.com/codex/cli",
            Cli::OpenCode => "https://opencode.ai",
        }
    }

    /// The app's own way to sign in, which happens in the user's terminal and browser.
    pub fn sign_in(self) -> &'static [&'static str] {
        match self {
            Cli::Codex => &["login"],
            Cli::ClaudeCode | Cli::OpenCode => &["auth", "login"],
        }
    }

    fn command(self) -> &'static str {
        match self {
            Cli::ClaudeCode => "claude",
            Cli::Codex => "codex",
            Cli::OpenCode => "opencode",
        }
    }

    /// Where it is. `own`: the path the user filled in, or empty.
    pub fn at(self, own: &str) -> Result<PathBuf, String> {
        find(self, own).ok_or_else(|| {
            tr!(
                "{} nggak ketemu di laptop ini.",
                "{} was not found on this computer.",
                self.name()
            )
        })
    }

    /// Looks for the app and asks it whether the user is signed in. Takes up to a few seconds.
    pub fn login(self, own: &str) -> Login {
        let now = self.look(own);
        let mut seen = talk::lock(&SEEN);
        let old = seen.iter_mut().find(|(c, _)| *c == self);
        let changed = old.as_ref().is_some_and(|(_, l)| *l != now);
        match old {
            Some(old) => old.1 = now.clone(),
            None => seen.push((self, now.clone())),
        }
        if changed {
            // One that is already running may still think the user is signed out.
            talk::let_go(self);
            claude::let_go();
            codex::over();
            acp::over();
        }
        now
    }

    fn look(self, own: &str) -> Login {
        let Some(path) = find(self, own) else {
            return Login::default();
        };
        let (state, own) = match self {
            Cli::ClaudeCode => claude::login(&path),
            Cli::Codex => codex::login(&path),
            Cli::OpenCode => acp::login(&path),
        };
        Login {
            state,
            path: path.to_string_lossy().into(),
            own,
        }
    }

    pub fn models(self, own: &str) -> Result<Vec<String>, String> {
        match self {
            Cli::ClaudeCode => Ok(claude::MODELS.map(String::from).to_vec()),
            Cli::Codex => codex::models(&self.at(own)?),
            Cli::OpenCode => acp::models(&self.at(own)?),
        }
    }

    /// Starts the app in advance, so the first answer does not wait for it.
    pub fn warm(self, own: &str, model: &str) {
        let Some(path) = find(self, own) else { return };
        match self {
            Cli::ClaudeCode => claude::warm(&path, model),
            Cli::Codex => codex::warm(&path),
            Cli::OpenCode => acp::warm(&path),
        }
    }

    /// Asks, and hands over the reply as it is written. Waits until the reply is finished, or until
    /// `on` says it has heard enough. `told` is filled in along the way, so it also counts when it
    /// is stopped halfway.
    pub fn ask(
        self,
        own: &str,
        ask: &Ask,
        cancel: &Cancel,
        told: &mut Told,
        on: &mut dyn FnMut(Piece) -> bool,
    ) -> Result<(), String> {
        let path = self.at(own)?;
        match self {
            Cli::ClaudeCode => claude::ask(&path, ask, cancel, told, on),
            Cli::Codex => codex::ask(&path, ask, cancel, told, on),
            Cli::OpenCode => acp::ask(&path, ask, cancel, told, on),
        }
    }

    /// What went wrong, in a sentence for the user. `said` comes from the app.
    fn trouble(self, said: &str) -> String {
        let name = self.name();
        let low = said.to_lowercase();
        let has = |all: &[&str]| all.iter().any(|w| low.contains(w));
        if has(&[
            "usage limit",
            "rate limit",
            "hit your",
            "limit reached",
            "out of credits",
            "quota",
        ]) {
            return tr!(
                "Jatah {name} lagi habis. Coba lagi nanti.",
                "{name} rate limit reached. Try again later."
            );
        }
        if has(&[
            "/login",
            "not logged in",
            "not signed in",
            "unauthorized",
            "authenticat",
            "401",
        ]) {
            return tr!("{name} belum login.", "{name} is not signed in.");
        }
        // It does not know an option Joki needs.
        if has(&[
            "unknown option",
            "unexpected argument",
            "unknown configuration field",
        ]) {
            return tr!(
                "{name} di laptop ini kelamaan. Update dulu.",
                "{name} on this computer is too old. Update it first."
            );
        }
        let said: String = said.trim().chars().take(200).collect();
        match said.is_empty() {
            true => tr!("{name} berhenti sendiri.", "{name} stopped by itself."),
            false => format!("{name}: {said}"),
        }
    }
}

impl Engine {
    pub fn cli(&self) -> Option<Cli> {
        match self.wire {
            Wire::Cli(c) => Some(c),
            _ => None,
        }
    }
}

/// A folder of Joki's own for the instructions and for an empty place to work in.
static HOME: OnceLock<PathBuf> = OnceLock::new();

pub fn set_home(dir: PathBuf) {
    let _ = HOME.set(dir);
}

pub fn home() -> Result<PathBuf, String> {
    let dir = HOME
        .get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join(format!("joki-cli-{}", std::process::id())));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// The app sees no project here, so it cannot read or change anything of the user's.
fn nowhere() -> Result<PathBuf, String> {
    let dir = home()?.join("empty");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Too long for a command line on Windows, so it goes through a file. The name follows the
/// contents: a file that exists is always the right one.
fn note(contents: &str, kind: &str) -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    contents.hash(&mut h);
    let dir = home()?;
    let path = dir.join(format!("{:016x}.{kind}", h.finish()));
    if std::fs::read(&path).is_ok_and(|b| b == contents.as_bytes()) {
        return Ok(path);
    }
    // Written aside first, because another request may be reading the same file. Under a name of its
    // own, because another one may be writing it as well.
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mine = COUNT.fetch_add(1, Ordering::Relaxed);
    let aside = dir.join(format!(
        "{:016x}.{}-{mine}.new",
        h.finish(),
        std::process::id()
    ));
    std::fs::write(&aside, contents).map_err(|e| e.to_string())?;
    std::fs::rename(&aside, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

fn stopped() -> String {
    t("Dihentikan.", "Stopped.").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_can_write_the_same_note_at_once() {
        for round in 0..40 {
            let text = format!("round {round} {}", std::process::id());
            let gate = std::sync::Barrier::new(8);
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| {
                        gate.wait();
                        let path = note(&text, "test").unwrap();
                        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
                    });
                }
            });
            let _ = std::fs::remove_file(note(&text, "test").unwrap());
        }
    }
}

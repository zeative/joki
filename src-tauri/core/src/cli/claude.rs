//! Claude Code, asked one question per process. The next process is started in advance, because
//! starting is a third of the waiting time.

use super::talk::{app, lines, lock, next, Fault, Running};
use super::{find, note, Ask, Cli, Patience, Ready, Told, STEPS};
use crate::settings::Wire;
use crate::types::Cancel;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The names Claude Code itself keeps pointing at the newest model.
pub const MODELS: [&str; 4] = ["sonnet", "opus", "haiku", "fable"];

pub fn login(path: &Path) -> (Ready, bool) {
    let said = app(path, &["auth", "status"])
        .ok()
        .and_then(|c| find::short(c, Duration::from_secs(12)))
        .map(|s| s.said)
        .unwrap_or_default();
    let v: Value = serde_json::from_str(&said).unwrap_or_default();
    // Amazon, Google and Microsoft have sign-ins of their own.
    let elsewhere = v["apiProvider"].as_str().is_some_and(|p| p != "firstParty");
    match v["loggedIn"] == true || elsewhere {
        true => (Ready::SignedIn, true),
        false => (Ready::SignedOut, false),
    }
}

/// What a process was started with. It cannot be changed afterwards.
#[derive(Clone, PartialEq)]
struct Kind {
    path: PathBuf,
    model: String,
    effort: &'static str,
    system: String,
}

struct Process {
    app: Running,
    rx: Receiver<Value>,
    since: Instant,
}

static SPARE: Mutex<Option<(Kind, Process)>> = Mutex::new(None);

/// A process that waits longer than this is put away.
const IDLE: Duration = Duration::from_secs(600);

fn start(kind: &Kind) -> Result<Process, String> {
    let system = note(&kind.system, "md")?;
    let mut c = app(
        &kind.path,
        &[
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--no-session-persistence",
            // Every tool, plugin, hook and server of its own is off. The sign-in works as usual.
            "--safe-mode",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--no-chrome",
            "--tools",
            "",
            "--model",
            &kind.model,
            "--effort",
            kind.effort,
            "--system-prompt-file",
        ],
    )?;
    c.arg(system);
    let (app, out) = Running::start(c)?;
    let (tx, rx) = channel();
    lines(out, move |v| tx.send(v).is_ok());
    Ok(Process {
        app,
        rx,
        since: Instant::now(),
    })
}

fn put_aside(kind: Kind) {
    std::thread::spawn(move || {
        if lock(&SPARE)
            .as_mut()
            .is_some_and(|(k, p)| *k == kind && p.app.alive())
        {
            return;
        }
        let Ok(p) = start(&kind) else { return };
        let since = p.since;
        *lock(&SPARE) = Some((kind, p));
        std::thread::sleep(IDLE);
        let mut spare = lock(&SPARE);
        if spare.as_ref().is_some_and(|(_, p)| p.since == since) {
            *spare = None;
        }
    });
}

pub fn let_go() {
    *lock(&SPARE) = None;
}

fn kind(path: &Path, model: &str, hard: bool, system: &str) -> Kind {
    Kind {
        path: path.into(),
        model: if model.is_empty() { MODELS[0] } else { model }.into(),
        effort: if hard { "medium" } else { "low" },
        system: system.into(),
    }
}

pub fn warm(path: &Path, model: &str) {
    put_aside(kind(path, model, false, &STEPS));
}

fn ready(kind: &Kind) -> Result<Process, String> {
    let spare = {
        let mut spare = lock(&SPARE);
        match spare.as_ref().is_some_and(|(k, _)| k == kind) {
            true => spare.take(),
            false => None,
        }
    };
    if let Some((_, mut p)) = spare {
        if p.app.alive() {
            return Ok(p);
        }
    }
    start(kind)
}

pub fn ask(
    path: &Path,
    ask: &Ask,
    cancel: &Cancel,
    told: &mut Told,
    on: &mut dyn FnMut(&str) -> bool,
) -> Result<(), String> {
    let kind = kind(
        path,
        &ask.model,
        ask.hard,
        ask.system.as_deref().unwrap_or(&STEPS),
    );
    let fail = |f: Fault| f.text(Cli::ClaudeCode);
    let mut p = ready(&kind)?;
    let mut content: Vec<Value> = ask
        .pictures
        .iter()
        .map(|b| {
            json!({"type": "image",
                "source": {"type": "base64", "media_type": "image/jpeg", "data": b}})
        })
        .collect();
    content.push(json!({"type": "text", "text": ask.text}));
    let sent = p
        .app
        .send(&json!({"type": "user", "message": {"role": "user", "content": content}}));
    if sent.is_err() {
        return Err(fail(Fault::Gone(p.app.grumble())));
    }
    p.app.close();
    let mut spare = ask.system.is_none().then_some(kind);
    let mut key = false;
    let mut patience = Patience::default();
    while !patience.enough() {
        let v = match next(&p.rx, cancel, patience.left()) {
            Ok(v) => v,
            Err(_) if patience.enough() => break,
            Err(Fault::Gone(_)) => return Err(fail(Fault::Gone(p.app.grumble()))),
            Err(f) => return Err(fail(f)),
        };
        match v["type"].as_str().unwrap_or_default() {
            "system" if v["subtype"] == "init" => {
                told.model = v["model"].as_str().unwrap_or_default().into();
                // A subscription is not billed per request, an API key is.
                key = v["apiKeySource"].as_str().is_some_and(|k| k != "none");
                told.used.said = (!key).then_some(0.0);
            }
            "stream_event" => {
                let e = &v["event"];
                told.used.read(Wire::Messages, e);
                if let Some(text) = e["delta"]["text"].as_str().filter(|t| !t.is_empty()) {
                    // The answer is on its way, so there is time to get the next one ready.
                    if let Some(kind) = spare.take() {
                        put_aside(kind);
                    }
                    patience.heard(on(text));
                }
            }
            "result" => {
                if v["is_error"] == true {
                    let said = v["result"].as_str().unwrap_or_default();
                    return Err(Cli::ClaudeCode.trouble(said));
                }
                told.used.read(Wire::Messages, &v);
                if key {
                    told.used.said = v["total_cost_usd"].as_f64();
                }
                return Ok(());
            }
            _ => {}
        }
    }
    Ok(())
}

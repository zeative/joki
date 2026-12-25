//! Claude Code, one process for each task. It keeps the conversation, so only the first answer has to
//! wait for everything to be read. The next process is started in advance, because starting is a third
//! of that wait.

use super::hands::Room;
use super::talk::{app, lines, lock, next, Fault, Running};
use super::{find, note, Ask, Cli, Patience, Piece, Ready, Shelf, Told, IDLE, RULES, STEPS};
use crate::settings::Wire;
use crate::thread::Pieces;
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
    /// Without it, it is a step of a task and Joki's own instructions are used.
    system: Option<String>,
}

struct Process {
    app: Running,
    rx: Receiver<Value>,
    since: Instant,
    /// Where its calls arrive. A process without it can only talk.
    room: Option<Room>,
    /// The parts of the reply that are being written.
    pieces: Pieces,
    /// Signed in with an API key, so every request costs money.
    pays: bool,
}

static SPARE: Mutex<Option<(Kind, Process)>> = Mutex::new(None);

/// The conversation of the task that is running.
struct Live {
    kind: Kind,
    process: Process,
    /// The last reply has not been heard to its end.
    midway: bool,
}

static LIVE: Shelf<Live> = Shelf::new();

/// The name Claude Code gives to the tools of a server called `joki`.
const PREFIX: &str = "mcp__joki__";

fn start(kind: &Kind) -> Result<Process, String> {
    let room = match kind.system {
        Some(_) => None,
        None => Room::open(),
    };
    let system = match (&kind.system, &room) {
        (Some(own), _) => own,
        (_, Some(_)) => &**RULES,
        _ => &**STEPS,
    };
    let system = note(system, "md")?;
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
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--no-chrome",
            "--tools",
            "",
            "--model",
            &kind.model,
            "--effort",
            kind.effort,
        ],
    )?;
    match &room {
        Some(room) => {
            let servers = json!({"mcpServers": {"joki": {"type": "http", "url": room.address()}}});
            c.args(["--mcp-config", &servers.to_string()])
                .args(["--allowedTools", "mcp__joki"])
                // Neither the user's settings nor their notes for programming belong here.
                .args(["--setting-sources", ""])
                .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
                .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
                // All tools at once, and as much time and text as a step needs.
                .env("ENABLE_TOOL_SEARCH", "false")
                .env("MCP_TOOL_TIMEOUT", "3600000")
                .env("MAX_MCP_OUTPUT_TOKENS", "400000");
        }
        None => {
            c.arg("--safe-mode");
        }
    }
    c.arg("--system-prompt-file").arg(system);
    let (app, out) = Running::start(c)?;
    let (tx, rx) = channel();
    lines(out, move |v| tx.send(v).is_ok());
    Ok(Process {
        app,
        rx,
        since: Instant::now(),
        room,
        pieces: Pieces::default(),
        pays: false,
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
    over();
}

pub fn over() {
    LIVE.clear();
}

fn model(name: &str) -> &str {
    if name.is_empty() {
        MODELS[0]
    } else {
        name
    }
}

fn kind(path: &Path, name: &str, hard: bool, system: Option<&String>) -> Kind {
    Kind {
        path: path.into(),
        model: model(name).into(),
        effort: if hard { "medium" } else { "low" },
        system: system.cloned(),
    }
}

pub fn warm(path: &Path, model: &str) {
    put_aside(kind(path, model, false, None));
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
    on: &mut dyn FnMut(Piece) -> bool,
) -> Result<(), String> {
    let mut kept = None;
    let end = converse(path, ask, cancel, told, on, &mut kept);
    LIVE.give_back(ask, kept);
    end
}

/// `kept` is filled in if the conversation can go on.
fn converse(
    path: &Path,
    ask: &Ask,
    cancel: &Cancel,
    told: &mut Told,
    on: &mut dyn FnMut(Piece) -> bool,
    kept: &mut Option<Live>,
) -> Result<(), String> {
    let old = resume(path, ask, cancel);
    let going = old.is_some();
    let mut live = match old {
        Some(l) => l,
        None => {
            let kind = kind(path, &ask.model, ask.hard, ask.system.as_ref());
            Live {
                process: ready(&kind)?,
                kind,
                midway: false,
            }
        }
    };
    let p = &mut live.process;
    let asked = going && p.room.as_ref().is_some_and(Room::has_calls);
    if !asked || !p.answer(ask) {
        if asked {
            // A call that never arrived. The app must not go on waiting for its answer.
            let stopped = p.interrupt(ask.place.turn, cancel);
            stopped.ok_or_else(|| trouble(Trouble::Fault(Fault::Silent)))?;
        }
        p.say(ask, going).map_err(trouble)?;
    }
    // A single question. Nothing more will be said.
    if ask.system.is_some() {
        p.app.close();
        return p.hear(cancel, told, on).map(drop).map_err(trouble);
    }
    let end = p.hear(cancel, told, on);
    if !going {
        // The first reply is here, so there is time to get the next conversation ready.
        put_aside(kind(path, &ask.model, false, None));
    }
    // Stopped by the user, or by a step that did not work. The conversation itself is fine.
    live.midway = !matches!(end, Ok(true));
    if matches!(end, Ok(_) | Err(Trouble::Fault(Fault::Stopped))) {
        *kept = Some(live);
    }
    end.map(drop).map_err(trouble)
}

/// The conversation this question belongs to, ready to listen. `None`: it has to begin again.
fn resume(path: &Path, ask: &Ask, cancel: &Cancel) -> Option<Live> {
    let mut live = LIVE.take(ask)?;
    let same = live.kind.path == path && live.kind.model == model(&ask.model);
    if !same || !live.process.app.alive() {
        return None;
    }
    if live.midway && !live.process.catch_up() {
        live.process.interrupt(ask.place.turn, cancel)?;
    }
    live.midway = false;
    Some(live)
}

enum Trouble {
    Fault(Fault),
    /// The app has said what is wrong.
    Said(String),
}

fn trouble(t: Trouble) -> String {
    match t {
        Trouble::Fault(f) => f.text(Cli::ClaudeCode),
        Trouble::Said(s) => Cli::ClaudeCode.trouble(&s),
    }
}

/// What one line of its output means.
enum Heard {
    Nothing,
    Text(String),
    Call(String, Value),
    /// It has said everything and waits for the answer to its last call, or for the next question.
    End,
    Wrong(String),
}

impl Process {
    /// The new screen is the answer to the last call of the reply. `false`: there was none.
    fn answer(&self, ask: &Ask) -> bool {
        let Some(room) = self.room.as_ref().filter(|r| r.has_calls()) else {
            return false;
        };
        let mut content: Vec<Value> = ask
            .pictures
            .iter()
            .map(|b| json!({"type": "image", "data": b, "mimeType": "image/jpeg"}))
            .collect();
        content.push(json!({"type": "text", "text": ask.next}));
        room.answer(&json!(content))
    }

    fn say(&mut self, ask: &Ask, going: bool) -> Result<(), Trouble> {
        let mut content: Vec<Value> = ask
            .pictures
            .iter()
            .map(|b| {
                json!({"type": "image",
                    "source": {"type": "base64", "media_type": "image/jpeg", "data": b}})
            })
            .collect();
        let text = if going { &ask.next } else { &ask.text };
        content.push(json!({"type": "text", "text": text}));
        let said = json!({"type": "user", "message": {"role": "user", "content": content}});
        let sent = self.app.send(&said);
        sent.map_err(|_| Trouble::Fault(Fault::Gone(self.app.grumble())))
    }

    /// Listens to one reply. `true`: to its very end.
    fn hear(
        &mut self,
        cancel: &Cancel,
        told: &mut Told,
        on: &mut dyn FnMut(Piece) -> bool,
    ) -> Result<bool, Trouble> {
        let mut patience = Patience::default();
        // A subscription is not billed per request, an API key is.
        told.used.said = (!self.pays).then_some(0.0);
        while !patience.enough() {
            let v = match next(&self.rx, cancel, patience.left()) {
                Ok(v) => v,
                Err(_) if patience.enough() => break,
                Err(Fault::Gone(_)) => {
                    return Err(Trouble::Fault(Fault::Gone(self.app.grumble())));
                }
                Err(f) => return Err(Trouble::Fault(f)),
            };
            match self.take(&v, told) {
                Heard::Text(text) => patience.heard(on(Piece::Text(&text))),
                Heard::Call(name, input) => patience.heard(on(Piece::Call(&name, &input))),
                Heard::End => return Ok(true),
                Heard::Wrong(why) => return Err(Trouble::Said(why)),
                Heard::Nothing => {}
            }
        }
        Ok(false)
    }

    fn take(&mut self, v: &Value, told: &mut Told) -> Heard {
        match v["type"].as_str().unwrap_or_default() {
            "system" if v["subtype"] == "init" => {
                told.model = v["model"].as_str().unwrap_or_default().into();
                self.pays = v["apiKeySource"].as_str().is_some_and(|k| k != "none");
                told.used.said = (!self.pays).then_some(0.0);
                Heard::Nothing
            }
            "stream_event" => {
                let e = &v["event"];
                told.used.read(Wire::Messages, e);
                self.part(e)
            }
            "result" => {
                if v["is_error"] == true {
                    return Heard::Wrong(v["result"].as_str().unwrap_or_default().into());
                }
                told.used.read(Wire::Messages, v);
                if self.pays {
                    told.used.said = v["total_cost_usd"].as_f64();
                }
                Heard::End
            }
            _ => Heard::Nothing,
        }
    }

    fn part(&mut self, e: &Value) -> Heard {
        let had = self.pieces.whole.len();
        self.pieces.push(Wire::Messages, e);
        match e["type"].as_str().unwrap_or_default() {
            "message_start" => {
                self.pieces = Pieces::default();
                self.room.iter().for_each(Room::begin);
            }
            "content_block_start" if e["content_block"]["type"] == "tool_use" => {
                self.room.iter().for_each(Room::call);
            }
            "content_block_delta" => {
                let text = e["delta"]["text"].as_str().filter(|t| !t.is_empty());
                return text.map_or(Heard::Nothing, |t| Heard::Text(t.into()));
            }
            "content_block_stop" if self.pieces.whole.len() > had => {
                let last = self.pieces.whole.last().filter(|b| b["type"] == "tool_use");
                if let Some(b) = last {
                    let name = b["name"].as_str().unwrap_or_default();
                    let name = name.strip_prefix(PREFIX).unwrap_or(name);
                    return Heard::Call(name.into(), b["input"].clone());
                }
            }
            // With a call in it there is no other end: the app now waits for Joki.
            "message_stop" if self.room.as_ref().is_some_and(Room::has_calls) => return Heard::End,
            _ => {}
        }
        Heard::Nothing
    }

    /// The rest of its plan may have been written in the meantime. `true`: it is at its end.
    fn catch_up(&mut self) -> bool {
        let mut told = Told::default();
        while let Ok(v) = self.rx.try_recv() {
            if matches!(self.take(&v, &mut told), Heard::End) {
                return true;
            }
        }
        false
    }

    /// The rest of its plan is not needed any more. It says so itself once it has stopped.
    fn interrupt(&mut self, n: u32, cancel: &Cancel) -> Option<()> {
        let stop = json!({"type": "control_request", "request_id": format!("stop-{n}"),
            "request": {"subtype": "interrupt"}});
        self.app.send(&stop).ok()?;
        let begun = Instant::now();
        loop {
            let left = Duration::from_millis(2500).checked_sub(begun.elapsed())?;
            let v = next(&self.rx, cancel, left).ok()?;
            if v["type"] == "result" {
                self.room.iter().for_each(Room::begin);
                return Some(());
            }
        }
    }
}

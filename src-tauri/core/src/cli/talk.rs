//! A running app, and the conversation with one that speaks JSON-RPC, one message per line.

use super::{find, Cli};
use crate::types::Cancel;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

pub fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The app while it runs. It stops as soon as this is let go.
pub struct Running {
    child: Child,
    input: Option<ChildStdin>,
    /// The last things it complained about, for when it stops by itself.
    grumble: Arc<Mutex<String>>,
}

impl Running {
    pub fn start(mut c: Command) -> Result<(Self, ChildStdout), String> {
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let out = child.stdout.take().ok_or("no output")?;
        let grumble = Arc::new(Mutex::new(String::new()));
        if let Some(err) = child.stderr.take() {
            listen(err, grumble.clone());
        }
        let this = Self {
            input: child.stdin.take(),
            child,
            grumble,
        };
        Ok((this, out))
    }

    pub fn send(&mut self, v: &Value) -> Result<(), String> {
        let input = self.input.as_mut().ok_or("already closed")?;
        let mut line = v.to_string();
        line.push('\n');
        input
            .write_all(line.as_bytes())
            .and_then(|()| input.flush())
            .map_err(|e| e.to_string())
    }

    /// Nothing more will be said to it.
    pub fn close(&mut self) {
        self.input = None;
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn grumble(&self) -> String {
        // What it wrote just before it stopped may still be on its way.
        std::thread::sleep(Duration::from_millis(60));
        lock(&self.grumble).trim().to_string()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.close();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Always read, because an app whose complaints nobody reads stops when the pipe is full.
fn listen(err: ChildStderr, to: Arc<Mutex<String>>) {
    std::thread::spawn(move || {
        let mut err = BufReader::new(err);
        let mut buf = [0u8; 2048];
        while let Ok(n @ 1..) = err.read(&mut buf) {
            let mut all = lock(&to);
            all.push_str(&String::from_utf8_lossy(&buf[..n]));
            if all.len() > 4000 {
                let from = all.len() - 2000;
                let from = (from..all.len()).find(|i| all.is_char_boundary(*i));
                *all = all.split_off(from.unwrap_or(0));
            }
        }
    });
}

/// Each line of JSON the app writes. Anything else it prints is skipped.
pub fn lines(out: ChildStdout, mut on: impl FnMut(Value) -> bool + Send + 'static) {
    std::thread::spawn(move || {
        let mut out = BufReader::new(out);
        let mut line = vec![];
        while let Ok(1..) = out.read_until(b'\n', &mut line) {
            if let Ok(v) = serde_json::from_slice(&line) {
                if !on(v) {
                    return;
                }
            }
            line.clear();
        }
    });
}

/// Why a conversation ended early.
#[derive(Debug, PartialEq)]
pub enum Fault {
    Stopped,
    Silent,
    /// The app is gone, with its last words.
    Gone(String),
    /// It answered with an error.
    No(String),
}

impl Fault {
    pub fn text(self, cli: Cli) -> String {
        match self {
            Fault::Stopped => super::stopped(),
            Fault::Silent => crate::tr!(
                "{} kelamaan nggak jawab.",
                "{} took too long to answer.",
                cli.name()
            ),
            Fault::Gone(why) | Fault::No(why) => cli.trouble(&why),
        }
    }
}

/// Waits for the next message, for as long as nobody presses stop.
pub fn next<T>(rx: &Receiver<T>, cancel: &Cancel, limit: Duration) -> Result<T, Fault> {
    let begun = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(m) => return Ok(m),
            Err(RecvTimeoutError::Disconnected) => return Err(Fault::Gone(String::new())),
            Err(RecvTimeoutError::Timeout) if cancel.is_cancelled() => return Err(Fault::Stopped),
            Err(RecvTimeoutError::Timeout) if begun.elapsed() >= limit => {
                return Err(Fault::Silent)
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

pub enum Mail {
    /// (method, params)
    News(String, Value),
    /// The model calls one of Joki's tools: the number to answer to, and what it wants.
    Call(Value, Value),
    Reply(Result<Value, String>),
}

#[derive(Default)]
struct Post {
    gone: bool,
    asked: u64,
    replies: HashMap<u64, Sender<Mail>>,
    /// Who wants to hear about which conversation.
    talks: HashMap<String, Sender<Mail>>,
}

/// One app that stays running and holds several conversations.
pub struct Talk {
    app: Arc<Mutex<Running>>,
    post: Arc<Mutex<Post>>,
    last: Mutex<Instant>,
}

impl Talk {
    pub fn start(c: Command) -> Result<Self, String> {
        let (app, out) = Running::start(c)?;
        let app = Arc::new(Mutex::new(app));
        let post = Arc::new(Mutex::new(Post::default()));
        let (to, back) = (post.clone(), Arc::downgrade(&app));
        // When this end is reached the app has stopped, and everybody waiting must know.
        let end = End(post.clone());
        lines(out, move |v| {
            let _ = &end;
            deliver(&to, &back, v);
            true
        });
        Ok(Self {
            app,
            post,
            last: Mutex::new(Instant::now()),
        })
    }

    /// Asks, and lets the reply arrive at `to`.
    pub fn ask(&self, method: &str, params: Value, to: Sender<Mail>) -> Result<(), Fault> {
        *lock(&self.last) = Instant::now();
        let id = {
            let mut post = lock(&self.post);
            if post.gone {
                drop(post);
                return Err(self.last_words());
            }
            post.asked += 1;
            let id = post.asked;
            post.replies.insert(id, to);
            id
        };
        let sent = lock(&self.app)
            .send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        sent.map_err(|_| self.last_words())
    }

    pub fn call(
        &self,
        method: &str,
        params: Value,
        cancel: &Cancel,
        limit: Duration,
    ) -> Result<Value, Fault> {
        let (tx, rx) = channel();
        self.ask(method, params, tx)?;
        match self.next(&rx, cancel, limit)? {
            Mail::Reply(r) => r.map_err(Fault::No),
            Mail::News(..) | Mail::Call(..) => Err(Fault::No(String::new())),
        }
    }

    /// Says something that needs no answer.
    pub fn tell(&self, method: &str, params: Value) {
        let _ =
            lock(&self.app).send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// The answer to a `Mail::Call`.
    pub fn answer(&self, id: &Value, result: Value) -> bool {
        *lock(&self.last) = Instant::now();
        let said = json!({"jsonrpc": "2.0", "id": id, "result": result});
        lock(&self.app).send(&said).is_ok()
    }

    pub fn next(
        &self,
        rx: &Receiver<Mail>,
        cancel: &Cancel,
        limit: Duration,
    ) -> Result<Mail, Fault> {
        next(rx, cancel, limit).map_err(|f| match f {
            Fault::Gone(_) => self.last_words(),
            f => f,
        })
    }

    /// Everything about this conversation goes to `to`, until `forget`.
    pub fn follow(&self, talk: &str, to: Sender<Mail>) {
        lock(&self.post).talks.insert(talk.into(), to);
    }

    pub fn forget(&self, talk: &str) {
        lock(&self.post).talks.remove(talk);
        *lock(&self.last) = Instant::now();
    }

    fn last_words(&self) -> Fault {
        Fault::Gone(lock(&self.app).grumble())
    }

    fn alive(&self) -> bool {
        !lock(&self.post).gone && lock(&self.app).alive()
    }
}

struct End(Arc<Mutex<Post>>);

impl Drop for End {
    fn drop(&mut self) {
        let mut post = lock(&self.0);
        post.gone = true;
        post.replies.clear();
        post.talks.clear();
    }
}

fn deliver(post: &Mutex<Post>, app: &Weak<Mutex<Running>>, v: Value) {
    let Some(method) = v["method"].as_str() else {
        let Some(to) = v["id"]
            .as_u64()
            .and_then(|id| lock(post).replies.remove(&id))
        else {
            return;
        };
        let reply = match &v["error"] {
            Value::Null => Ok(v["result"].clone()),
            e => {
                // The real reason is often one level deeper.
                let deep = &e["data"]["message"];
                let said = deep.as_str().or(e["message"].as_str());
                Err(said.map_or_else(|| e.to_string(), String::from))
            }
        };
        let _ = to.send(Mail::Reply(reply));
        return;
    };
    let p = &v["params"];
    let talk = p["threadId"].as_str().or(p["sessionId"].as_str());
    let to = talk.and_then(|t| lock(post).talks.get(t).cloned());
    if let ("item/tool/call", Some(to)) = (method, &to) {
        let _ = to.send(Mail::Call(v["id"].clone(), p.clone()));
        return;
    }
    if !v["id"].is_null() {
        // It wants to do something itself: run a command, change a file, ask for permission.
        // Joki has offered none of that.
        if let Some(app) = app.upgrade() {
            let no = json!({"code": -32601, "message": "not available"});
            let _ = lock(&app).send(&json!({"jsonrpc": "2.0", "id": v["id"], "error": no}));
        }
        return;
    }
    if let Some(to) = to {
        let _ = to.send(Mail::News(method.into(), p.clone()));
    }
}

/// Ready to use between two tasks, but not kept around for nothing.
const IDLE: Duration = Duration::from_secs(600);

type Slot = Arc<Mutex<Option<Arc<Talk>>>>;
static TALKS: Mutex<Vec<((Cli, PathBuf), Slot)>> = Mutex::new(vec![]);

/// The running app, started if needed. `start` also does the introductions.
pub fn held(
    cli: Cli,
    path: &Path,
    start: impl FnOnce() -> Result<Talk, String>,
) -> Result<Arc<Talk>, String> {
    let slot = {
        let mut all = lock(&TALKS);
        let key = (cli, path.to_path_buf());
        match all.iter().find(|(k, _)| *k == key) {
            Some((_, slot)) => slot.clone(),
            None => {
                let slot = Slot::default();
                all.push((key, slot.clone()));
                slot
            }
        }
    };
    // Held while it starts, so a second request waits for the same one.
    let mut place = lock(&slot);
    if let Some(talk) = place.as_ref().filter(|t| t.alive()) {
        *lock(&talk.last) = Instant::now();
        return Ok(talk.clone());
    }
    *place = None;
    let talk = Arc::new(start()?);
    *place = Some(talk.clone());
    let (talk_, slot_) = (Arc::downgrade(&talk), slot.clone());
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(20));
        let Some(talk) = talk_.upgrade() else { return };
        let busy = !lock(&talk.post).talks.is_empty();
        if !busy && lock(&talk.last).elapsed() > IDLE {
            let mut place = lock(&slot_);
            if place.as_ref().is_some_and(|t| Arc::ptr_eq(t, &talk)) {
                *place = None;
            }
            return;
        }
    });
    Ok(talk)
}

/// The next request starts a new one.
pub fn let_go(cli: Cli) {
    let slots: Vec<Slot> = lock(&TALKS)
        .iter()
        .filter(|((c, _), _)| *c == cli)
        .map(|(_, slot)| slot.clone())
        .collect();
    for slot in slots {
        *lock(&slot) = None;
    }
}

/// The app with its own surroundings, ready for its arguments.
pub fn app(path: &Path, args: &[&str]) -> Result<Command, String> {
    let mut c = find::command(path)?;
    c.args(args);
    Ok(c)
}

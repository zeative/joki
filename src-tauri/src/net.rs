//! Sends requests from `joki_core` to the provider.

use joki_core::cli::{Ask, Cli, Piece, Told};
use joki_core::{
    brain_request, brain_request_in, ear_request, models_request, parse_actions, parse_models, parse_transcript,
    parse_voices, salvage, voice_request, voices_request, Action, Body, Cancel, Engine, Language,
    Model, Plan, Prompt, Reply, Request, Slip, Stream, Thread,
};
use joki_core::{t, tr};
use reqwest::multipart::{Form, Part};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Shared so that connections that are already open do not have to be reconnected at every step.
static HTTP: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| {
    // No redirects so the API key does not travel to another host.
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        // Long documents are written over several minutes. It is the silence that is limited, not
        // the total.
        .read_timeout(Duration::from_secs(75))
        .timeout(Duration::from_secs(900))
        .pool_idle_timeout(Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
});

/// The provider plus its key.
#[derive(Clone)]
pub struct Client {
    pub engine: Engine,
    key: Option<String>,
    /// The conversation of the task that is running.
    thread: Arc<Mutex<Thread>>,
}

impl Client {
    pub fn new(engine: Engine, key: Option<String>) -> Result<Self, String> {
        if engine.needs_key && key.is_none() {
            return Err(tr!(
                "API key {} belum diisi.",
                "The {} API key is missing.",
                engine.name
            ));
        }
        Ok(Self {
            engine,
            key,
            thread: Arc::default(),
        })
    }

    /// Opens the connection in advance while the user is still speaking. The result does not
    /// matter.
    pub fn warm(&self) {
        if let Some(cli) = self.engine.cli() {
            return cli.warm(&self.engine.base, &self.engine.model);
        }
        let Ok(http) = HTTP.as_ref() else { return };
        // The request must be created inside the async runtime. Outside it, reqwest panics.
        let (http, url) = (http.clone(), self.engine.base.clone());
        tauri::async_runtime::spawn(async move {
            if let Ok(r) = http.get(url).send().await {
                let _ = r.bytes().await;
            }
        });
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    fn build(&self, r: Request) -> Result<reqwest::RequestBuilder, String> {
        let http = HTTP.as_ref().map_err(Clone::clone)?;
        let wav = |bytes| {
            Part::bytes(bytes)
                .file_name("voice.wav")
                .mime_str("audio/wav")
                .map_err(|e| e.to_string())
        };
        let req = match r.body {
            Body::None => http.get(&r.url),
            Body::Json(v) => http.post(&r.url).json(&v),
            Body::Wav(b) => http
                .post(&r.url)
                .header("content-type", "audio/wav")
                .body(b),
            Body::Form { fields, wav: bytes } => {
                let form = Form::new().part("file", wav(bytes)?);
                let form = fields.into_iter().fold(form, |f, (k, v)| f.text(k, v));
                http.post(&r.url).multipart(form)
            }
        };
        Ok(r.headers.into_iter().fold(req, |q, (k, v)| q.header(k, v)))
    }

    /// Do not call from an async thread.
    fn send(&self, r: Request, cancel: &Cancel) -> Result<Vec<u8>, String> {
        let req = self.build(r)?;
        let call = async {
            let res = open(self.engine.name, req).await?;
            let body = res.bytes().await.map_err(|e| e.to_string())?;
            Ok(body.to_vec())
        };
        tauri::async_runtime::block_on(async {
            tokio::select! {
                r = call => r,
                _ = stopped(cancel) => Err(t("Dihentikan.", "Stopped.").into()),
            }
        })
    }

    /// A plain question, the answer is text. Used for evaluation in the background.
    pub fn chat(&self, system: &str, text: &str, cancel: &Cancel) -> Result<String, String> {
        if let Some(cli) = self.engine.cli() {
            let ask = Ask {
                model: self.engine.model.clone(),
                system: Some(system.into()),
                text: text.into(),
                ..Ask::default()
            };
            let mut said = String::new();
            let end = self.hear(cli, &ask, cancel, &mut |piece| {
                if let Piece::Text(t) = piece {
                    said += t;
                }
                true
            });
            return end.map(|_| said);
        }
        let begun = Instant::now();
        let r = joki_core::chat_request(&self.engine, self.key(), system, text);
        let got = self.send(r, cancel);
        let v: Value = match &got {
            Ok(b) => serde_json::from_slice(b).unwrap_or_default(),
            Err(_) => Value::Null,
        };
        let mut used = joki_core::cost::Used::default();
        used.read(self.engine.wire, &v);
        let took = begun.elapsed();
        crate::usage::note(
            joki_core::Part::Brain,
            &self.engine,
            used,
            took,
            got.is_err(),
        );
        got?;
        Ok(joki_core::chat_text(self.engine.wire, &v))
    }

    /// Asks one of the apps the user is signed in to, and records what it used.
    fn hear(
        &self,
        cli: Cli,
        ask: &Ask,
        cancel: &Cancel,
        on: &mut dyn FnMut(Piece) -> bool,
    ) -> Result<(), String> {
        let begun = Instant::now();
        let mut told = Told::default();
        let mut letters = 0;
        let end = cli.ask(&self.engine.base, ask, cancel, &mut told, &mut |piece| {
            letters += match &piece {
                Piece::Text(t) => t.len(),
                Piece::Call(name, input) => name.len() + input.to_string().len(),
            };
            on(piece)
        });
        let mut used = told.used;
        let failed = end.is_err() && !cancel.is_cancelled();
        // Stopped before it could give the figures.
        if used.out == 0 && !failed {
            used.guess = true;
            used.out = letters as u64 / 4;
            if used.fresh + used.cached + used.wrote + used.wrote_long == 0 {
                used.fresh = ask.tokens();
            }
        }
        let mut engine = self.engine.clone();
        if !told.model.is_empty() {
            engine.model = told.model;
        }
        crate::usage::note(
            joki_core::Part::Brain,
            &engine,
            used,
            begun.elapsed(),
            failed,
        );
        end
    }

    /// The same as `think`, for a reply that is plain text with the plan written in it.
    fn listen(self, cli: Cli, ask: Ask, out: Out, stop: Cancel) {
        let label = format!("{} {}", self.engine.id, self.engine.model);
        let mut stream = Stream::new(self.engine.wire);
        let mut first = None;
        let mut give = |all: Vec<Result<Action, Slip>>| {
            for a in all {
                first.get_or_insert(out.begun.elapsed().as_millis());
                out.send(a);
            }
        };
        let end = self.hear(cli, &ask, &stop, &mut |piece| {
            give(match piece {
                Piece::Text(t) => stream.say(t),
                Piece::Call(name, input) => stream.call(name, input),
            });
            !stream.complete
        });
        if stop.is_cancelled() {
            return;
        }
        if end.is_ok() {
            give(stream.end());
        }
        let took = out.begun.elapsed().as_millis();
        match end {
            // The plan was already complete, so nothing is lost.
            Err(e) if !stream.complete => {
                crate::log::write(&format!("brain {label}: {took} ms, {e}"));
                out.send(Err(Slip::Fatal(e)));
            }
            _ => crate::log::write(&format!(
                "brain {label}: first action {} ms, finished {took} ms{}",
                first.unwrap_or(took),
                if ask.pictures.is_empty() {
                    ""
                } else {
                    ", with image"
                },
            )),
        }
    }

    /// Asks the model without waiting. Actions enter `Thinking` one by one as they are produced.
    pub fn think(&self, p: &Prompt) -> Thinking {
        let (tx, rx) = channel();
        let this = Thinking {
            rx,
            ready: Arc::default(),
            stop: Cancel::default(),
        };
        if let Some(cli) = self.engine.cli() {
            let ask = Ask::step(&self.engine.model, p);
            #[cfg(feature = "e2e")]
            dump(&ask);
            let out = Out {
                tx,
                ready: this.ready.clone(),
                begun: Instant::now(),
            };
            let (me, stop) = (self.clone(), this.stop.clone());
            std::thread::spawn(move || me.listen(cli, ask, out, stop));
            return this;
        }
        let mut thread = self.thread.lock().unwrap_or_else(|e| e.into_inner());
        let r = brain_request_in(&self.engine, self.key(), p, &mut thread);
        let (going, reply) = (thread.going, thread.reply());
        drop(thread);
        // For a server that does not take the conversation back. Then it hears everything once more.
        let whole = going.then(|| self.build(brain_request(&self.engine, self.key(), p)));
        // An estimate for when the request is stopped before the server could report the number.
        let asked = match &r.body {
            Body::Json(v) => joki_core::text_size(v) as u64 / 4,
            _ => 0,
        };
        let engine = self.engine.clone();
        let req = self.build(r);
        let (wire, name) = (self.engine.wire, self.engine.name);
        let label = format!("{} {}", self.engine.id, self.engine.model);
        let (ready, stop) = (this.ready.clone(), this.stop.clone());
        let patient = p.history.len() > 4;
        let eyes = match p.obs.sights.len() + usize::from(p.obs.screenshot.is_some()) {
            0 => String::new(),
            1 => ", with image".into(),
            n => format!(", with {n} images"),
        };
        // Only on the test machine: what the model knew at that time, to find the cause of
        // mistakes.
        #[cfg(feature = "e2e")]
        for h in p.history.iter().rev().take(2).rev() {
            crate::log::write(&format!(
                "  knew: {}",
                h.chars().take(400).collect::<String>()
            ));
        }
        tauri::async_runtime::spawn(async move {
            let begun = Instant::now();
            let used = Arc::new(std::sync::Mutex::new((joki_core::cost::Used::default(), 0)));
            let tally = used.clone();
            let note = move |failed: bool, whole: bool| {
                let (mut u, letters) = used.lock().map(|u| u.clone()).unwrap_or_default();
                if !whole || (u.is_empty() && !failed) {
                    u.guess = true;
                    if u.fresh + u.cached + u.wrote == 0 {
                        u.fresh = asked;
                    }
                    u.out = u.out.max(letters as u64 / 4);
                }
                crate::usage::note(joki_core::Part::Brain, &engine, u, begun.elapsed(), failed);
            };
            let out = Out { tx, ready, begun };
            let work = async {
                let mut req = req?;
                let mut tries = 0;
                let (mut whole, mut reply) = (whole, reply);
                loop {
                    let again = req.try_clone();
                    let no = match open_or_say_why(name, req).await {
                        Ok(res) => return pump(res, wire, name, &out, &tally, &reply).await,
                        Err(no) => no,
                    };
                    if let (Some(next), 400 | 404 | 413 | 422) = (whole.take(), no.status) {
                        crate::log::write(&format!("brain {label}: {}, starting over", no.text));
                        // Its answer belongs to no conversation, so the next request begins a new one.
                        reply = Reply::default();
                        req = next?;
                        continue;
                    }
                    // The format was rejected by the server, but the intent is still readable.
                    let saved = salvage(&no.body);
                    if saved.iter().any(Result::is_ok) {
                        crate::log::write("a call the server rejected was salvaged");
                        let at = begun.elapsed().as_millis();
                        saved.into_iter().for_each(|a| out.send(a));
                        return Ok(at);
                    }
                    let wait = no.worth_retrying(tries, patient);
                    let (Some(wait), Some(next)) = (wait, again) else {
                        return Err(no.text);
                    };
                    crate::log::write(&format!("brain {label}: {}, retrying", no.text));
                    tries += 1;
                    tokio::time::sleep(wait).await;
                    req = next;
                }
            };
            tokio::pin!(work);
            let end = tokio::select! {
                r = &mut work => r,
                _ = stopped(&stop) => {
                    // The last action has been used, but the usage figure only arrives at the end.
                    let rest = tokio::time::timeout(Duration::from_millis(900), &mut work).await;
                    note(false, matches!(rest, Ok(Ok(_))));
                    return;
                }
            };
            note(end.is_err(), true);
            let took = begun.elapsed().as_millis();
            match end {
                Ok(first) => crate::log::write(&format!(
                    "brain {label}: first action {first} ms, finished {took} ms{eyes}"
                )),
                Err(e) => {
                    crate::log::write(&format!("brain {label}: {took} ms, {e}"));
                    out.send(Err(Slip::Fatal(e)));
                }
            }
        });
        this
    }

    fn json(&self, r: Request, cancel: &Cancel) -> Result<Value, String> {
        let body = self.send(r, cancel)?;
        serde_json::from_slice(&body).map_err(|_| {
            tr!(
                "Balasan {} nggak kebaca.",
                "Could not read the reply from {}.",
                self.engine.name
            )
        })
    }

    pub fn models(&self) -> Result<Vec<String>, String> {
        if let Some(cli) = self.engine.cli() {
            return cli.models(&self.engine.base);
        }
        let r = models_request(&self.engine, self.key());
        Ok(parse_models(&self.json(r, &Cancel::default())?))
    }

    /// (id, name). Empty if the provider has no voice list.
    pub fn voices(&self) -> Result<Vec<(String, String)>, String> {
        let Some(r) = voices_request(&self.engine, self.key()) else {
            return Ok(vec![]);
        };
        Ok(parse_voices(&self.json(r, &Cancel::default())?))
    }

    pub fn transcribe(&self, wav: Vec<u8>, locale: &str, c: &Cancel) -> Result<String, String> {
        let secs = joki_core::wav_seconds(&wav);
        let begun = Instant::now();
        let r = ear_request(&self.engine, self.key(), locale, wav);
        let got = self.json(r, c);
        let used = joki_core::cost::Used {
            secs: if got.is_ok() { secs } else { 0.0 },
            ..Default::default()
        };
        crate::usage::note(
            joki_core::Part::Ear,
            &self.engine,
            used,
            begun.elapsed(),
            got.is_err(),
        );
        parse_transcript(self.engine.wire, &got?)
    }

    pub fn synthesize(&self, text: &str, l: &Language, c: &Cancel) -> Result<Vec<u8>, String> {
        // The model this one was replaced by, once the server does not know it any more.
        static GONE: AtomicBool = AtomicBool::new(false);
        let next = joki_core::next_voice(&self.engine);
        if let Some(next) = next.clone().filter(|_| GONE.load(Ordering::Relaxed)) {
            return Client::new(next, self.key.clone())?.synthesize(text, l, c);
        }
        let begun = Instant::now();
        let asked = self.send(voice_request(&self.engine, self.key(), text, l), c);
        let got = asked.and_then(|b| match joki_core::voice_data(&self.engine, &b) {
            None => Ok(b),
            Some(data) => {
                use base64::Engine as _;
                let sound = base64::engine::general_purpose::STANDARD.decode(data?);
                sound.map_err(|e| e.to_string())
            }
        });
        if let (Err(_), Some(next)) = (&got, next.filter(|_| !c.is_cancelled())) {
            let sound = Client::new(next, self.key.clone())?.synthesize(text, l, c);
            if sound.is_ok() {
                GONE.store(true, Ordering::Relaxed);
                return sound;
            }
        }
        let used = joki_core::cost::Used {
            chars: if got.is_ok() {
                text.chars().count() as u64
            } else {
                0
            },
            ..Default::default()
        };
        if !c.is_cancelled() || got.is_ok() {
            crate::usage::note(
                joki_core::Part::Voice,
                &self.engine,
                used,
                begun.elapsed(),
                got.is_err(),
            );
        }
        got
    }
}

impl Model for Client {
    fn next<'a>(&'a self, p: &Prompt, cancel: &'a Cancel) -> Plan<'a> {
        Box::new(self.think(p).until(cancel))
    }

    fn counts_pixels(&self) -> bool {
        self.engine.counts_pixels()
    }

    fn sees(&self) -> bool {
        self.engine.vision
    }

    /// On the user's own computer every picture takes seconds.
    fn is_quick_to_see(&self) -> bool {
        self.engine.vision
            && self.engine.wire != joki_core::Wire::Ollama
            && self.engine.id != "lmstudio"
    }
}

/// The public price list. Without a key, and without anything about the user.
pub async fn public_prices() -> Option<Value> {
    let http = HTTP.as_ref().ok()?;
    let r = http.get("https://openrouter.ai/api/v1/models").send().await;
    r.ok()?.json().await.ok()
}

/// A model reply that is still in progress.
pub struct Thinking {
    rx: Receiver<Result<Action, Slip>>,
    /// The first action is available.
    pub ready: Arc<AtomicBool>,
    stop: Cancel,
}

impl Thinking {
    pub fn until(self, cancel: &Cancel) -> impl Iterator<Item = Result<Action, Slip>> + Send + '_ {
        std::iter::from_fn(move || loop {
            match self.rx.recv_timeout(Duration::from_millis(25)) {
                Ok(a) => return Some(a),
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) if cancel.is_cancelled() => return None,
                Err(RecvTimeoutError::Timeout) => {}
            }
        })
    }
}

impl Drop for Thinking {
    fn drop(&mut self) {
        // The rest of the plan that is not used does not need to be produced any more.
        self.stop.cancel();
    }
}

struct Out {
    tx: Sender<Result<Action, Slip>>,
    ready: Arc<AtomicBool>,
    begun: Instant,
}

impl Out {
    fn send(&self, a: Result<Action, Slip>) {
        let _ = self.tx.send(a);
        self.ready.store(true, Ordering::SeqCst);
    }
}

/// Only on the test machine: `JOKI_DUMP` is a folder for everything the model is told, to try the same
/// question again outside of Joki.
#[cfg(feature = "e2e")]
fn dump(ask: &Ask) {
    let Ok(folder) = std::env::var("JOKI_DUMP") else {
        return;
    };
    let n = ask.place.turn;
    let _ = std::fs::write(format!("{folder}/ask-{n:02}.txt"), &ask.text);
    let _ = std::fs::write(format!("{folder}/next-{n:02}.txt"), &ask.next);
    for (i, p) in ask.pictures.iter().enumerate() {
        let _ = std::fs::write(format!("{folder}/ask-{n:02}-{i}.b64"), p);
    }
}

async fn stopped(cancel: &Cancel) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Sends, and turns every failure into a sentence the user can read.
async fn open(name: &str, req: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    open_or_say_why(name, req).await.map_err(|no| no.text)
}

/// A failed request, together with its reason.
struct No {
    text: String,
    status: u16,
    body: Vec<u8>,
    /// The server says to wait this long.
    after: Option<Duration>,
}

impl No {
    /// A transient disruption. Anything else is pointless to retry.
    fn worth_retrying(&self, tries: u32, patient: bool) -> Option<Duration> {
        // Less and less often. A task that is already far along must not die just because the WiFi
        // dropped briefly.
        let wait = Duration::from_millis(350 << tries.min(6));
        let most = if patient { 7 } else { 2 };
        let after = self.after.unwrap_or(wait);
        match self.status {
            _ if tries >= most => None,
            // Could not connect, or dropped midway.
            0 => Some(wait),
            429 => Some(after.max(wait)).filter(|d| patient || *d <= Duration::from_secs(4)),
            500 | 502 | 503 | 504 | 529 => Some(after.min(wait * 2)),
            // Groq rejects the model's own reply if its format is wrong. Retrying usually fixes it.
            400 if String::from_utf8_lossy(&self.body).contains("failed_generation") => Some(wait),
            _ => None,
        }
    }
}

async fn open_or_say_why(
    name: &str,
    req: reqwest::RequestBuilder,
) -> Result<reqwest::Response, No> {
    let sent = req.send().await.map_err(|e| {
        if e.is_connect() {
            tr!(
                "Nggak bisa nyambung ke {name}.",
                "Could not connect to {name}."
            )
        } else if e.is_timeout() {
            tr!(
                "{name} kelamaan nggak jawab.",
                "{name} took too long to answer."
            )
        } else {
            tr!(
                "Gagal menghubungi {name}: {}",
                "Could not reach {name}: {}",
                e.without_url()
            )
        }
    });
    let res = sent.map_err(|text| No {
        text,
        status: 0,
        body: vec![],
        after: None,
    })?;
    let status = res.status();
    if status.is_success() {
        return Ok(res);
    }
    let after = res.headers().get("retry-after");
    let after = after
        .and_then(|v| v.to_str().ok()?.trim().parse::<f64>().ok())
        .map(|s| Duration::from_secs_f64(s.clamp(0.0, 600.0)));
    let body = res.bytes().await.unwrap_or_default();
    let text = match status.as_u16() {
        401 | 403 => tr!("{name} nolak API key-nya.", "{name} rejected the API key."),
        429 => tr!(
            "Jatah {name} lagi habis. Coba lagi nanti.",
            "{name} rate limit reached. Try again later."
        ),
        code => {
            let said = serde_json::from_slice::<Value>(&body)
                .ok()
                .and_then(|v| {
                    [&v["error"]["message"], &v["detail"]["message"]]
                        .iter()
                        .find_map(|m| m.as_str())
                        .map(String::from)
                })
                .unwrap_or_else(|| String::from_utf8_lossy(&body).into());
            let said: String = said.chars().take(200).collect();
            format!("{name} error {code}: {said}")
        }
    };
    Err(No {
        text,
        status: status.as_u16(),
        body: body.to_vec(),
        after,
    })
}

/// Reads the reply as it goes. Returns how many milliseconds until the first action.
async fn pump(
    mut res: reqwest::Response,
    wire: joki_core::Wire,
    name: &str,
    out: &Out,
    tally: &std::sync::Mutex<(joki_core::cost::Used, usize)>,
    reply: &Reply,
) -> Result<u128, String> {
    let mut first = None;
    let mut give = |actions: Vec<Result<Action, Slip>>| {
        for a in actions {
            first.get_or_insert(out.begun.elapsed().as_millis());
            out.send(a);
        }
    };
    let kind = res.headers().get("content-type");
    let kind = kind.map(|k| k.as_bytes()).unwrap_or_default();
    // Ollama sends one JSON per line.
    let lines = kind.starts_with(b"application/x-ndjson");
    if !lines && !kind.starts_with(b"text/event-stream") {
        // Some servers ignore the streaming request.
        let body = res.bytes().await.map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_slice(&body).map_err(|_| {
            tr!(
                "Balasan {name} nggak kebaca.",
                "Could not read the reply from {name}."
            )
        })?;
        if let Ok(mut t) = tally.lock() {
            t.0.read(wire, &v);
        }
        give(parse_actions(wire, &v));
    } else {
        let mut stream = Stream::new(wire);
        let mut buf: Vec<u8> = vec![];
        while let Some(chunk) = res.chunk().await.map_err(|_| {
            tr!(
                "Sambungan ke {name} putus.",
                "Lost the connection to {name}."
            )
        })? {
            buf.extend_from_slice(&chunk);
            while let Some(end) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                let line = line.trim_end();
                if let Some(data) = line.strip_prefix("data:").or(lines.then_some(line)) {
                    let new = stream.push(data.trim_start());
                    // Written down first as well, because the next request may follow at once.
                    let mut kept = reply.lock().unwrap_or_else(|e| e.into_inner());
                    if *kept != stream.whole() {
                        *kept = stream.whole().to_vec();
                    }
                    drop(kept);
                    // Recorded before the action is sent, because after that it can be stopped
                    // right away.
                    if let Ok(mut t) = tally.lock() {
                        *t = (stream.used.clone(), stream.letters);
                    }
                    give(new);
                }
            }
        }
        give(stream.end());
    }
    Ok(first.unwrap_or_default())
}

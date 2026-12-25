//! web-arena <address> <task> <evidence folder> Needs JOKI_KEY_FILE (a file containing the API
//! key), JOKI_MODEL, CHROME, and optionally JOKI_MINUTES. With JOKI_PROVIDER=codex, claude-code or
//! opencode it uses the app that is signed in here, and needs no key.

use base64::Engine as _;
use joki_core::aim::{spot, Aim, Aimer, Pull};
use joki_core::cost::Used;
use joki_core::gesture::{timeline, Beat};
use joki_core::lessons::Lesson;
use joki_core::reflex::{color, Band, Deed, Do, Frame, Reflex};
use joki_core::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tungstenite::{stream::MaybeTlsStream, Message, WebSocket};

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;
const W: f64 = 1280.0;
const H: f64 = 820.0;

fn nap(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// One connection to the Chrome tab.
struct Line {
    socket: RefCell<Socket>,
    n: Cell<u64>,
}

impl Line {
    fn open(url: &str) -> Self {
        let (socket, _) = tungstenite::connect(url).expect("cannot reach Chrome");
        Self {
            socket: RefCell::new(socket),
            n: Cell::new(0),
        }
    }
    fn send(&self, method: &str, params: Value) -> u64 {
        self.n.set(self.n.get() + 1);
        let id = self.n.get();
        let m = json!({"id": id, "method": method, "params": params}).to_string();
        self.socket.borrow_mut().send(Message::Text(m)).unwrap();
        id
    }
    fn read(&self) -> Value {
        loop {
            if let Message::Text(t) = self.socket.borrow_mut().read().unwrap() {
                return serde_json::from_str(&t).unwrap_or_default();
            }
        }
    }
    fn ask(&self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        loop {
            let v = self.read();
            if v["id"] == id {
                return v["result"].clone();
            }
        }
    }
    fn js(&self, code: &str) -> Value {
        let r = self.ask(
            "Runtime.evaluate",
            json!({"expression": code, "returnByValue": true, "awaitPromise": true}),
        );
        r["result"]["value"].clone()
    }
}

#[derive(Default)]
struct Shot {
    id: u64,
    w: usize,
    h: usize,
    px: Vec<u8>,
    jpeg: Vec<u8>,
    at: f64,
}

impl Shot {
    fn frame(&self) -> Frame<'_> {
        Frame {
            w: self.w,
            h: self.h,
            row: self.w * 4,
            px: &self.px,
        }
    }
    fn age(&self) -> f64 {
        ((clock() - self.at) * 1000.0).max(0.0)
    }
}

fn clock() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    now.as_secs_f64()
}

#[derive(Default)]
struct Eye {
    last: Mutex<Arc<Shot>>,
    news: Condvar,
}

impl Eye {
    fn now(&self) -> Arc<Shot> {
        self.last.lock().unwrap().clone()
    }
    fn next(&self, after: u64, most: Duration) -> Option<Arc<Shot>> {
        let guard = self.last.lock().unwrap();
        let (g, _) = self
            .news
            .wait_timeout_while(guard, most, |s| s.id <= after)
            .unwrap();
        (g.id > after).then(|| g.clone())
    }
}

/// Shrinks to a width of `wide`, each pixel being the average of those it represents.
fn shrink(px: &[u8], w: usize, h: usize, wide: usize) -> (Vec<u8>, usize, usize) {
    if w <= wide {
        return (px.to_vec(), w, h);
    }
    let tall = h * wide / w;
    let mut out = vec![255u8; wide * tall * 4];
    for y in 0..tall {
        let (y0, y1) = (y * h / tall, ((y + 1) * h).div_ceil(tall));
        for x in 0..wide {
            let (x0, x1) = (x * w / wide, ((x + 1) * w).div_ceil(wide));
            let mut sum = [0u32; 3];
            for qy in y0..y1 {
                for qx in x0..x1 {
                    let i = (qy * w + qx) * 4;
                    (0..3).for_each(|k| sum[k] += u32::from(px[i + k]));
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = (y * wide + x) * 4;
            (0..3).for_each(|k| out[o + k] = (sum[k] / n) as u8);
        }
    }
    (out, wide, tall)
}

/// Keeps receiving images in the background, and saves one every second as evidence.
fn watch(url: String, eye: Arc<Eye>, folder: String) {
    std::thread::spawn(move || {
        let line = Line::open(&url);
        line.send(
            "Page.startScreencast",
            json!({"format": "jpeg", "quality": 75, "everyNthFrame": 1}),
        );
        // SHOT_EVERY=100: the evidence is saved every that many milliseconds, to see the movement.
        let gap = std::env::var("SHOT_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(1000u128);
        let (mut n, mut saved, begun) = (0, 0, Instant::now());
        loop {
            let v = line.read();
            if v["method"] != "Page.screencastFrame" {
                continue;
            }
            let p = &v["params"];
            line.send(
                "Page.screencastFrameAck",
                json!({"sessionId": p["sessionId"]}),
            );
            let data = p["data"].as_str().unwrap_or_default();
            let Ok(jpeg) = base64::engine::general_purpose::STANDARD.decode(data) else {
                continue;
            };
            let how = zune_core::options::DecoderOptions::default()
                .jpeg_set_out_colorspace(zune_core::colorspace::ColorSpace::BGRA);
            let mut d = zune_jpeg::JpegDecoder::new_with_options(&jpeg, how);
            let Ok(px) = d.decode() else { continue };
            let (w, h) = d.dimensions().unwrap();
            // Joki's eyes on the Mac are this wide too.
            let (px, w, h) = shrink(&px, w as usize, h as usize, 720);
            n += 1;
            if begun.elapsed().as_millis() / gap >= saved {
                saved = begun.elapsed().as_millis() / gap + 1;
                let _ = std::fs::write(format!("{folder}/f{saved:04}.jpg"), &jpeg);
            }
            let at = p["metadata"]["timestamp"].as_f64().unwrap_or_else(clock);
            *eye.last.lock().unwrap() = Arc::new(Shot {
                id: n,
                w,
                h,
                px,
                jpeg,
                at,
            });
            eye.news.notify_all();
        }
    });
}

/// The mouse. A movement the page has not yet had time to read is overwritten by the newest one,
/// just like a real mouse; if all were queued, a heavy game would fall further and further behind.
#[derive(Default)]
struct Paw {
    queue: Mutex<std::collections::VecDeque<Value>>,
    news: Condvar,
}

impl Paw {
    fn run(self: &Arc<Self>, url: String) {
        let me = self.clone();
        std::thread::spawn(move || {
            let line = Line::open(&url);
            loop {
                let mut q = me.queue.lock().unwrap();
                while q.is_empty() {
                    q = me.news.wait(q).unwrap();
                }
                let next = q.pop_front().unwrap();
                drop(q);
                line.ask("Input.dispatchMouseEvent", next);
            }
        });
    }
    fn push(&self, v: Value) {
        let mut q = self.queue.lock().unwrap();
        if v["type"] == "mouseMoved" && q.back().is_some_and(|b| b["type"] == "mouseMoved") {
            q.pop_back();
        }
        q.push_back(v);
        self.news.notify_one();
    }
}

struct Web {
    line: Line,
    paw: Arc<Paw>,
    eye: Arc<Eye>,
    spots: RefCell<Vec<[i32; 4]>>,
    mouse: Cell<[f64; 2]>,
    held: Cell<bool>,
    hand: Cell<f64>,
    folder: String,
}

fn key(k: &str) -> Value {
    let k = k.trim().to_lowercase();
    let (key, code, n) = match k.as_str() {
        "space" | " " => (" ".into(), "Space".into(), 32),
        "up" => ("ArrowUp".into(), "ArrowUp".into(), 38),
        "down" => ("ArrowDown".into(), "ArrowDown".into(), 40),
        "left" => ("ArrowLeft".into(), "ArrowLeft".into(), 37),
        "right" => ("ArrowRight".into(), "ArrowRight".into(), 39),
        "enter" | "return" => ("Enter".into(), "Enter".into(), 13),
        "esc" | "escape" => ("Escape".into(), "Escape".into(), 27),
        "tab" => ("Tab".into(), "Tab".into(), 9),
        "shift" => ("Shift".into(), "ShiftLeft".into(), 16),
        "ctrl" | "cmd" => ("Control".into(), "ControlLeft".into(), 17),
        k => {
            let up = k.to_uppercase();
            let c = up.chars().next().unwrap_or('A');
            let code = if c.is_ascii_digit() { format!("Digit{c}") } else { format!("Key{c}") };
            (k.to_string(), code, c as i32)
        }
    };
    json!({"key": key, "code": code, "windowsVirtualKeyCode": n, "nativeVirtualKeyCode": n})
}

impl Web {
    fn at(&self, p: [f64; 2]) -> [f64; 2] {
        [p[0] / 1000.0 * W, p[1] / 1000.0 * H]
    }
    fn mouse(&self, kind: &str, p: [f64; 2], count: u32) {
        let held = self.held.get();
        let button = if kind == "mouseMoved" && !held { "none" } else { "left" };
        let buttons = u32::from(held && kind != "mouseReleased");
        self.paw.push(
            json!({"type": kind, "x": p[0], "y": p[1], "button": button, "buttons": buttons, "clickCount": count}),
        );
        self.mouse.set(p);
    }
    fn hover(&self, p: [f64; 2]) {
        self.mouse("mouseMoved", p, 0);
    }
    fn down(&self, p: [f64; 2]) {
        self.hover(p);
        self.held.set(true);
        self.mouse("mousePressed", p, 1);
    }
    fn up(&self, p: [f64; 2]) {
        self.mouse("mouseReleased", p, 1);
        self.held.set(false);
    }
    fn glide(&self, to: [f64; 2]) {
        let from = self.mouse.get();
        for i in 1..=12 {
            let k = f64::from(i) / 12.0;
            self.hover([from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k]);
            nap(12);
        }
    }
    fn click(&self, p: [f64; 2]) {
        self.press(p, Press::Left);
    }
    fn press(&self, p: [f64; 2], how: Press) {
        self.glide(p);
        nap(40);
        let (button, buttons, times) = match how {
            Press::Right => ("right", 2, 1),
            Press::Double => ("left", 1, 2),
            Press::Triple => ("left", 1, 3),
            Press::Left => ("left", 1, 1),
        };
        for n in 1..=times {
            self.paw.push(json!({"type": "mousePressed", "x": p[0], "y": p[1], "button": button, "buttons": buttons, "clickCount": n}));
            nap(45);
            self.paw.push(json!({"type": "mouseReleased", "x": p[0], "y": p[1], "button": button, "buttons": 0, "clickCount": n}));
            nap(40);
        }
    }
    fn key(&self, k: &str, down: bool) {
        let mut v = key(k);
        v["type"] = json!(if down { "keyDown" } else { "keyUp" });
        if down && k.trim().chars().count() == 1 {
            v["text"] = json!(k.trim());
        }
        self.line.send("Input.dispatchKeyEvent", v);
    }
    fn combo(&self, keys: &str, ms: u64) {
        let all: Vec<&str> = keys.split('+').collect();
        all.iter().for_each(|k| self.key(k, true));
        nap(ms);
        all.iter().rev().for_each(|k| self.key(k, false));
    }

    fn show_strip(&self, film: &Film, keys: &str, e: &mut Effect) {
        let Some((px, w, h, about)) = film.strip(keys) else {
            return;
        };
        let rgb: Vec<u8> = px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        let mut out = vec![];
        let made = jpeg_encoder::Encoder::new(&mut out, 80);
        if made.encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).is_ok() {
            let _ = std::fs::write(format!("{}/strip-{:04}.jpg", self.folder, clock() as u64 % 10_000), &out);
            e.picture = Some(base64::engine::general_purpose::STANDARD.encode(&out));
            e.about = about;
        }
    }

    fn reflex(&self, rule: &Reflex, cancel: &Cancel) -> Result<Effect, String> {
        if rule.act == Do::Aim {
            return self.aim(rule, cancel);
        }
        let mut shot = self.eye.now();
        let mut band = Band::new(rule, &shot.frame())?;
        let begun = Instant::now();
        let most = Duration::from_millis(match rule.act {
            Do::Report => rule.ms.min(700),
            _ => rule.ms.max(200),
        });
        let (mut agency, mut film) = (Agency::default(), Film::default());
        let mut down: Vec<String> = vec![];
        let (mut lull, mut looked, mut over) = (Lull::default(), begun, false);
        while begun.elapsed() < most && !band.finished() && !cancel.is_cancelled() && !over {
            if most.as_secs() > 8 && rule.act != Do::Dodge && looked.elapsed().as_millis() > 500 {
                looked = Instant::now();
                over = self.scene().is_some_and(|p| lull.is_over(p));
            }
            let next = self.eye.next(shot.id, Duration::from_millis(12));
            let new = next.is_some() || band.runs[0].frames == 0;
            if let Some(n) = next {
                shot = n;
            }
            let now = begun.elapsed().as_secs_f64() * 1000.0;
            if new && !rule.keys.is_empty() {
                let f = shot.frame();
                let small = Picture::new(f.px, f.w, f.h, f.row, 4, 0, 4);
                film.frame(now - shot.age().min(120.0), &f, &small);
                agency.frame(now - shot.age().min(120.0), small);
            }
            for d in band.step(&shot.frame(), now, shot.age().min(120.0), self.hand.get(), new) {
                match d {
                    Deed::Click(p) => {
                        self.down(self.at(p));
                        nap(14);
                        self.up(self.at(p));
                    }
                    Deed::Go(p, hold) => match hold && !self.held.get() {
                        true => self.down(self.at(p)),
                        false => self.hover(self.at(p)),
                    },
                    Deed::Nap(ms) => std::thread::sleep(Duration::from_secs_f64(ms / 1000.0)),
                    Deed::Key(k, true) => {
                        if k == rule.keys.trim().to_lowercase() {
                            agency.press(now);
                            film.press(now);
                        }
                        self.key(&k, true);
                        down.push(k);
                    }
                    Deed::Key(k, false) => {
                        self.key(&k, false);
                        down.retain(|d| *d != k);
                    }
                }
            }
        }
        down.iter().for_each(|k| self.key(k, false));
        let run = &band.runs[0];
        if self.held.get() {
            self.up(self.mouse.get());
        }
        let took = begun.elapsed().as_secs_f64().max(0.001);
        let mut e = Effect::sure(band.told(took));
        if let Some(y) = agency.told(&rule.keys) {
            e.note += &format!(". {y}");
        }
        self.show_strip(&film, &rule.keys, &mut e);
        if rule.act == Do::Report || run.hits == 0 && rule.act != Do::Dodge {
            let each = run.blobs.iter().take(30).enumerate().map(|(i, b)| {
                format!("{}. centre {:.1},{:.1} size {:.1}x{:.1}", i + 1, b.at[0], b.at[1], b.size[0], b.size[1])
            });
            let each: Vec<String> = each.collect();
            e.output = match each.is_empty() {
                true => "nothing like that is on the screen".into(),
                false => format!("where it is now, 0 to 1000, biggest first:\n{}", each.join("\n")),
            };
        }
        if over {
            e.note += ", then stopped by itself because everything stopped moving: the round is probably over";
        }
        e.sure = run.seen > 0;
        Ok(e)
    }

    fn aim(&self, rule: &Reflex, cancel: &Cancel) -> Result<Effect, String> {
        let mut shot = self.eye.now();
        let goal = Aim::plan(rule, &shot.frame())?;
        let g = goal.grab;
        let begun = Instant::now();
        let ms = || begun.elapsed().as_secs_f64() * 1000.0;
        let (mut a, mut todo) = Aimer::new(goal, &shot.frame(), ms());
        let mut told = vec![];
        // Every image taken while aiming is saved: RECORD=1.
        let film = std::env::var("RECORD").ok().map(|_| format!("{}/aim-{:.0}", self.folder, clock()));
        if let Some(d) = &film {
            std::fs::create_dir_all(d).unwrap();
        }
        // MOVES="0,0,2000;44,0,1500": moves according to a script, to see how the app responds.
        if let Ok(plan) = std::env::var("MOVES") {
            self.down(self.at(g));
            for p in plan.split(';') {
                let v: Vec<f64> = p.split(',').map(|n| n.parse().unwrap()).collect();
                self.hover(self.at([g[0] + v[0], g[1] + v[1]]));
                let until = ms() + v[2];
                while ms() < until {
                    let Some(s) = self.eye.next(shot.id, Duration::from_millis(30)) else { continue };
                    shot = s;
                    let name = format!("{:05.0}-{:.0}-{:.0}.jpg", ms() - shot.age(), g[0] + v[0], g[1] + v[1]);
                    let _ = std::fs::write(format!("{}/{name}", film.as_ref().unwrap()), &shot.jpeg);
                }
            }
            self.up(self.mouse.get());
            return Ok(Effect::sure("naskahnya habis"));
        }
        for n in 1..=rule.times.max(1) {
            loop {
                for p in std::mem::take(&mut todo) {
                    match p {
                        Pull::Down(p) => self.down(self.at(p)),
                        Pull::Drag(p) => self.hover(self.at(p)),
                        Pull::Up => self.up(self.mouse.get()),
                    }
                }
                if a.finished() || cancel.is_cancelled() {
                    break;
                }
                let age = match self.eye.next(shot.id, Duration::from_millis(120)) {
                    Some(s) => {
                        shot = s;
                        shot.age().min(200.0)
                    }
                    None => 0.0,
                };
                if let Some(d) = &film {
                    let m = self.mouse.get();
                    let name = format!("{d}/{:05.0}-{:.0}-{:.0}.jpg", ms(), m[0] / W * 1000.0, m[1] / H * 1000.0);
                    let _ = std::fs::write(name, &shot.jpeg);
                }
                todo = a.step(&shot.frame(), ms(), age, self.hand.get());
            }
            if film.is_some() {
                println!("{}", a.tale.join("\n"));
            }
            told.push(format!("shot {n}: {:?} off {:?} at {:?}", a.why, a.off, a.where_now()));
            if a.why.is_some() || n == rule.times.max(1) {
                break;
            }
            nap(rule.every.max(900));
            let since = Instant::now();
            while !a.is_ready(&self.eye.now().frame()) && since.elapsed().as_secs() < 9 {
                nap(100);
            }
            nap(350);
            shot = self.eye.now();
            todo = a.again(&shot.frame(), ms());
        }
        nap(900);
        let mut e = Effect::sure(told.join("; "));
        e.sure = a.why.is_none();
        Ok(e)
    }
}

const LIST: &str = r#"(()=>{const o=[],R={A:'AXLink',BUTTON:'AXButton',INPUT:'AXTextField',TEXTAREA:'AXTextArea',H1:'AXHeading',H2:'AXHeading',H3:'AXHeading',LABEL:'AXStaticText',IFRAME:'AXWebArea'};
for(const e of document.querySelectorAll('a,button,input,textarea,h1,h2,h3,label,[role=button],[role=menuitem],[role^=menuitem],[title],.color-button,.window-title,iframe')){const r=e.getBoundingClientRect();
if(r.width<4||r.height<4||r.bottom<0||r.right<0||r.top>innerHeight||r.left>innerWidth||getComputedStyle(e).visibility=='hidden')continue;
const box=/checkbox|radio/.test(e.type);
o.push({role:e.type=='checkbox'?'AXCheckBox':e.type=='radio'?'AXRadioButton':R[e.tagName]||'AXButton',label:(e.ariaLabel||e.innerText||e.title||e.placeholder||'').trim().slice(0,80),value:box?(e.checked?'1':'0'):e.value||'',at:[r.x|0,r.y|0,r.width|0,r.height|0]})}
return {title:document.title,url:location.href,els:o.slice(0,110)}})()"#;

impl Desktop for Web {
    fn observe(&self, screenshot: bool) -> Result<Observation, String> {
        let v = self.line.js(LIST);
        let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let mut spots = self.spots.borrow_mut();
        spots.clear();
        let mut o = Observation {
            app: "Google Chrome".into(),
            bundle_id: "com.google.Chrome".into(),
            window: s(&v["title"]),
            url: Some(s(&v["url"])),
            running: vec!["Google Chrome".into(), "Finder".into()],
            area: Some([0, 0, W as i32, H as i32]),
            ..Default::default()
        };
        for (id, e) in v["els"].as_array().into_iter().flatten().enumerate() {
            let at: Vec<i32> = (0..4).map(|i| e["at"][i].as_i64().unwrap_or(0) as i32).collect();
            let at = [at[0], at[1], at[2], at[3]];
            spots.push(at);
            o.elements.push(Element {
                id,
                role: s(&e["role"]),
                label: s(&e["label"]),
                value: s(&e["value"]),
                at: Some(at),
            });
        }
        if screenshot {
            let jpeg = &self.eye.now().jpeg;
            o.screenshot = Some(base64::engine::general_purpose::STANDARD.encode(jpeg));
        }
        Ok(o)
    }
    fn scene(&self) -> Option<Picture> {
        let s = self.eye.now();
        (!s.px.is_empty()).then(|| Picture::new(&s.px, s.w, s.h, s.w * 4, 4, 0, 5))
    }
    fn face(&self) -> u64 {
        self.scene().map_or(0, |p| p.print())
    }
    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<Effect, String> {
        let middle = |id: usize| -> Result<[f64; 2], String> {
            let s = self.spots.borrow().get(id).copied().ok_or("element is gone")?;
            Ok([f64::from(s[0] + s[2] / 2), f64::from(s[1] + s[3] / 2)])
        };
        let mut e = Effect::sure("");
        match action {
            Action::Click { id, how } => self.press(middle(*id)?, *how),
            Action::ClickAt { x, y, how } => self.press(self.at([*x, *y]), *how),
            Action::TypeText { text, replace, id, .. } => {
                if let Some(id) = id {
                    self.press(middle(*id)?, if *replace { Press::Triple } else { Press::Left });
                    nap(120);
                }
                let enter = text.ends_with('\n');
                self.line.ask("Input.insertText", json!({"text": text.trim_end_matches('\n')}));
                if enter {
                    self.combo("return", 30);
                }
            }
            Action::Hover { id } => self.glide(middle(*id)?),
            Action::HoverAt { x, y } => self.glide(self.at([*x, *y])),
            Action::Drag { x1, y1, x2, y2 } => {
                self.glide(self.at([*x1, *y1]));
                nap(60);
                self.down(self.at([*x1, *y1]));
                nap(60);
                self.glide(self.at([*x2, *y2]));
                nap(120);
                self.up(self.at([*x2, *y2]));
            }
            Action::PressKey { keys, times } => {
                for _ in 0..times.unwrap_or(1) {
                    self.combo(keys, 40);
                    nap(30);
                }
            }
            Action::Gesture { hands, times } => {
                let begun = Instant::now();
                let (mut lull, mut looked, mut over) = (Lull::default(), begun, false);
                let beats = timeline(hands, *times);
                let main = main_key(&beats);
                let (mut agency, mut last, mut film) = (Agency::default(), 0, Film::default());
                let ms = || begun.elapsed().as_secs_f64() * 1000.0;
                for (at, beat) in beats {
                    if looked.elapsed().as_millis() > 500 {
                        looked = Instant::now();
                        over = self.scene().is_some_and(|p| lull.is_over(p));
                    }
                    if over {
                        hands.iter().filter(|h| !h.keys.is_empty()).for_each(|h| self.key(&h.keys, false));
                        break;
                    }
                    while (begun.elapsed().as_millis() as u64) < at && !cancel.is_cancelled() {
                        let left = at - begun.elapsed().as_millis() as u64;
                        match self.eye.next(last, Duration::from_millis(left.min(30))) {
                            Some(s) if main.is_some() => {
                                last = s.id;
                                let small = Picture::new(&s.px, s.w, s.h, s.w * 4, 4, 0, 4);
                                film.frame(ms() - s.age().min(200.0), &s.frame(), &small);
                                agency.frame(ms() - s.age().min(200.0), small);
                            }
                            _ => {}
                        }
                    }
                    if cancel.is_cancelled() {
                        break;
                    }
                    match beat {
                        Beat::KeyDown(k) => {
                            if main.as_ref() == Some(&k) {
                                agency.press(ms());
                                film.press(ms());
                            }
                            self.key(&k, true)
                        }
                        Beat::KeyUp(k) => self.key(&k, false),
                        Beat::Down(p, _) => self.down(self.at(p)),
                        Beat::Move(p) => self.hover(self.at(p)),
                        Beat::Up(p, _) => self.up(self.at(p)),
                        Beat::Color(_) => {}
                    }
                }
                e.note = format!("it took {} ms{}", begun.elapsed().as_millis(), if over { ", stopped by itself because everything stopped moving: the round is probably over" } else { "" });
                if let Some(y) = main.as_ref().and_then(|k| agency.told(k)) {
                    e.note += &format!(". {y}");
                }
                if let Some(k) = &main {
                    self.show_strip(&film, k, &mut e);
                }
            }
            Action::Draw { drawing } => {
                let _ = std::fs::write(format!("{}/drawing-{:04}.json", self.folder, clock() as u64 % 10_000), serde_json::to_string(drawing).unwrap());
                let begun = Instant::now();
                for (at, _, beat) in drawing.schedule([W, H])? {
                    let due = Duration::from_millis(at);
                    std::thread::sleep(due.saturating_sub(begun.elapsed()));
                    if cancel.is_cancelled() {
                        self.up(self.mouse.get());
                        return Err("stopped by the user".into());
                    }
                    match beat {
                        Beat::Down(p, _) => self.down(self.at(p)),
                        Beat::Move(p) => self.hover(self.at(p)),
                        Beat::Up(p, _) => self.up(self.at(p)),
                        Beat::Color(_) => return Err("this page has no macOS Colors panel, use `tap` on its own colours".into()),
                        _ => {}
                    }
                }
                e.note = format!("drew all {} in {:.1} s; {}", drawing.strokes.len(), begun.elapsed().as_secs_f64(), drawing.about([W, H]));
            }
            Action::Reflex { rule } => e = self.reflex(rule, cancel)?,
            Action::Wait { ms } => {
                let end = Instant::now() + Duration::from_millis(*ms);
                while Instant::now() < end && !cancel.is_cancelled() {
                    nap(30);
                }
            }
            Action::Scroll { lines, .. } => {
                let [x, y] = self.mouse.get();
                self.line.send("Input.dispatchMouseEvent", json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": lines * 40}));
                nap(300);
            }
            Action::OpenApp { .. } | Action::SwitchWindow { .. } => {}
            Action::Write { .. } => {}
            _ => return Err("this is not available on this computer".into()),
        }
        self.line.js("1");
        nap(120);
        Ok(e)
    }
}

/// Through curl, and the secret goes through stdin so it does not show in the process list.
fn post(url: &str, headers: &[(&str, String)], body: &Value) -> Value {
    use std::io::Write;
    let file = std::env::temp_dir().join(format!("arena-{}.json", std::process::id()));
    std::fs::write(&file, body.to_string()).unwrap();
    let mut c = std::process::Command::new("curl")
        .args(["-s", "--max-time", "180", "-K", "-", "--data-binary"])
        .arg(format!("@{}", file.display()))
        .arg(url)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = c.stdin.take().unwrap();
    let all = headers.iter().map(|(k, v)| format!("header = \"{k}: {v}\"\n"));
    let all: String = all.collect::<String>() + "header = \"content-type: application/json\"\n";
    pipe.write_all(all.as_bytes()).unwrap();
    drop(pipe);
    let out = c.wait_with_output().unwrap();
    let _ = std::fs::remove_file(&file);
    serde_json::from_slice(&out.stdout).unwrap_or_default()
}

struct Brain {
    engine: Engine,
    key: String,
    used: RefCell<Used>,
    asked: Cell<u32>,
    begun: Instant,
    thread: RefCell<Thread>,
}

impl Brain {
    /// The app the user is signed in to, instead of a key.
    fn ask_app(&self, cli: cli::Cli, p: &Prompt) -> Vec<Result<Action, Slip>> {
        let (mut stream, mut told) = (Stream::new(self.engine.wire), cli::Told::default());
        let (mut out, mut raw) = (vec![], String::new());
        let ask = cli::Ask::step(&self.engine.model, p);
        let end = cli.ask("", &ask, &Cancel::default(), &mut told, &mut |piece| {
            out.extend(match piece {
                cli::Piece::Text(t) => {
                    raw += t;
                    stream.say(t)
                }
                cli::Piece::Call(name, input) => stream.call(name, input),
            });
            !stream.complete
        });
        out.extend(stream.end());
        if out.is_empty() {
            println!("brain said nothing usable: {raw:?}");
        }
        let mut all = self.used.borrow_mut();
        all.fresh += told.used.fresh;
        all.cached += told.used.cached;
        all.out += told.used.out;
        if let Err(e) = end {
            println!("brain: {e}");
            out = vec![Err(Slip::Fatal(e))];
        }
        out
    }
}

impl Model for Brain {
    fn counts_pixels(&self) -> bool {
        self.engine.counts_pixels()
    }
    fn next<'a>(&'a self, p: &Prompt, _: &'a Cancel) -> Plan<'a> {
        for h in p.history.iter().rev().take(2).rev() {
            println!("          knows: {}", h.chars().take(420).collect::<String>().replace('\n', " / "));
        }
        self.asked.set(self.asked.get() + 1);
        let t = Instant::now();
        let mut out = vec![];
        let r = match self.engine.cli() {
            Some(cli) => {
                out = self.ask_app(cli, p);
                None
            }
            None => Some(brain_request_in(&self.engine, Some(&self.key), p, &mut self.thread.borrow_mut())),
        };
        let mut body = match &r {
            Some(Request { body: Body::Json(v), .. }) => v.clone(),
            _ => Value::Null,
        };
        body["stream"] = json!(false);
        for (wait, r) in [0, 2, 8, 20].into_iter().filter_map(|w| Some((w, r.as_ref()?))) {
            std::thread::sleep(Duration::from_secs(wait));
            let v = post(&r.url, &r.headers, &body);
            if v["type"] == "message" {
                let mut u = Used::default();
                u.read(Wire::Messages, &v);
                let mut all = self.used.borrow_mut();
                all.fresh += u.fresh;
                all.cached += u.cached;
                all.wrote += u.wrote;
                all.out += u.out;
                out = parse_actions(Wire::Messages, &v);
                *self.thread.borrow().reply().lock().unwrap() = v["content"].as_array().cloned().unwrap_or_default();
                break;
            }
            println!("brain: {}", v["error"]);
            out = vec![Err(Slip::Fatal("the brain did not answer".into()))];
        }
        let each: Vec<String> = out.iter().map(|a| match a {
            Ok(a) => serde_json::to_string(a).unwrap_or_default().chars().take(260).collect(),
            Err(e) => format!("{e:?}"),
        }).collect();
        println!("{:>7.1} s brain {:.1} s{}: {}", self.begun.elapsed().as_secs_f64(), t.elapsed().as_secs_f64(), if p.obs.screenshot.is_some() { " (with image)" } else { "" }, each.join("  "));
        Box::new(out.into_iter())
    }
}

struct Say(Instant, Cell<u32>);
impl Ui for Say {
    fn step(&self, kind: &str, text: &str) {
        self.1.set(self.1.get() + 1);
        println!("{:>7.1} s   {kind}: {text}", self.0.elapsed().as_secs_f64());
    }
    fn confirm(&self, _: &str, _: &str, _: &Cancel) -> Answer {
        Answer::Yes
    }
    fn ask(&self, q: &str, o: &[String], _: &Cancel) -> Option<String> {
        println!("  ask: {q} {o:?}");
        Some(o.first().cloned().unwrap_or_else(|| "Terserah kamu, yang penting beres.".into()))
    }
    fn mode(&self) -> Option<Mode> {
        Some(Mode::Full)
    }
    fn progress(&self, d: &Desk) {
        println!("  plan {}/{} {:?} {:?}", d.done, d.plan.len(), d.plan, d.facts);
    }
}

/// The lessons are saved in a file, so the next attempt starts smarter.
struct Shelf(String);
impl Book for Shelf {
    fn learned(&self, _: &str, _: &str) -> Vec<Lesson> {
        let text = std::fs::read_to_string(&self.0).unwrap_or_default();
        let each = text.lines().enumerate().map(|(i, l)| Lesson {
            id: i as u64,
            place: "crazygames.com".into(),
            text: l.into(),
            from: String::new(),
            taught: false,
            used: 0,
            helped: 0,
            hurt: 0,
        });
        each.collect()
    }
    fn teach(&self, place: &str, lesson: &str) {
        println!("  LESSON [{place}] {lesson}");
        let old = std::fs::read_to_string(&self.0).unwrap_or_default();
        let _ = std::fs::write(&self.0, format!("{old}{}\n", lesson.replace('\n', " ")));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (url, goal, folder) = (&a[1], &a[2], a[3].clone());
    let var = |k: &str| std::env::var(k).ok();
    std::fs::create_dir_all(&folder).unwrap();
    let port = var("PORT").unwrap_or_else(|| "9341".into());
    let mut chrome = std::process::Command::new(var("CHROME").expect("CHROME"))
        .args([
            "--headless=new", "--no-sandbox", "--use-angle=swiftshader-webgl", "--mute-audio", "--no-first-run",
            "--autoplay-policy=no-user-gesture-required", "--disable-background-timer-throttling",
            "--user-agent=Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36",
        ])
        .arg(format!("--window-size={W},{H}"))
        .arg(format!("--remote-debugging-port={port}"))
        .arg(format!("--user-data-dir={folder}/profile"))
        .arg("about:blank")
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let tab = (0..60).find_map(|_| {
        nap(250);
        let out = std::process::Command::new("curl").args(["-s", &format!("http://127.0.0.1:{port}/json")]).output().ok()?;
        let v: Value = serde_json::from_slice(&out.stdout).ok()?;
        let page = v.as_array()?.iter().find(|t| t["type"] == "page")?;
        page["webSocketDebuggerUrl"].as_str().map(String::from)
    });
    let tab = tab.expect("Chrome is not running");
    let line = Line::open(&tab);
    line.ask("Page.enable", json!({}));
    line.ask("Emulation.setDeviceMetricsOverride", json!({"width": W, "height": H, "deviceScaleFactor": 1, "mobile": false}));
    line.ask("Page.navigate", json!({"url": url}));
    // Navigating can cut off the recording, so it is only recorded after the page has opened.
    nap(7_000);
    let eye = Arc::new(Eye::default());
    watch(tab.clone(), eye.clone(), folder.clone());
    let paw = Arc::new(Paw::default());
    paw.run(tab);
    nap(11_000);
    let web = Web {
        line,
        paw,
        eye,
        spots: RefCell::default(),
        mouse: Cell::new([W / 2.0, H / 2.0]),
        held: Cell::new(false),
        hand: Cell::new(24.0),
        folder: folder.clone(),
    };
    // Actions from a file, without the model: ACTIONS=file.json contains a list of actions. Only to
    // try out the hand.
    if let Some(f) = var("ACTIONS") {
        let all: Vec<Action> = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).expect("ACTIONS");
        web.observe(false).unwrap();
        for (i, a) in all.iter().enumerate() {
            let r = web.perform(a, &Cancel::default());
            println!("{i}: {:?}", r.map(|e| e.note));
            nap(300);
            let _ = std::fs::write(format!("{folder}/aksi-{i:02}.jpg"), &web.eye.now().jpeg);
        }
        let _ = chrome.kill();
        return;
    }
    // One reflex repeated without the model: REFLEX='{"find":"#535353",...}', START_KEY=space.
    if let Some(r) = var("REFLEX") {
        let rule: Reflex = serde_json::from_str(&r).expect("REFLEX");
        let most: u64 = var("JOKI_MINUTES").and_then(|m| m.parse().ok()).unwrap_or(4);
        let (begun, mut n) = (Instant::now(), 0);
        while begun.elapsed().as_secs() < most * 60 {
            // OPENING="x,y;x,y": clicks to get into the game, from a freshly opened page.
            if let Some(open) = var("OPENING") {
                if n > 0 {
                    web.line.ask("Page.navigate", json!({"url": url}));
                    nap(12_000);
                }
                for p in open.split(';').filter_map(spot) {
                    web.click(web.at(p));
                    nap(2_600);
                }
            } else if rule.act != Do::Dodge {
                web.combo(&var("START_KEY").unwrap_or_else(|| "space".into()), 40);
            }
            nap(300);
            if let Some(shot) = web.eye.next(0, Duration::from_millis(1)) {
                let _ = std::fs::write(format!("{folder}/start-{n:04}.jpg"), &shot.jpeg);
            }
            let go = Cancel::default();
            let e = match rule.act == Do::Aim {
                true => web.aim(&rule, &go),
                false => web.reflex(&rule, &go),
            };
            let e = e.unwrap();
            println!("{n}: {}", e.note);
            let _ = std::fs::write(format!("{folder}/end-{n:04}.jpg"), &web.eye.now().jpeg);
            nap(900);
            n += 1;
        }
        let _ = chrome.kill();
        return;
    }
    // A fixed rhythm without the model, to find out which way of playing really works:
    // "up,450,1000".
    if let Some(r) = var("RHYTHM") {
        let v: Vec<&str> = r.split(',').collect();
        let (hold, every): (u64, u64) = (v[1].parse().unwrap(), v[2].parse().unwrap());
        let most: u64 = var("JOKI_MINUTES").and_then(|m| m.parse().ok()).unwrap_or(5);
        let begun = Instant::now();
        let mut n = 0u64;
        let (mut agency, mut last) = (Agency::default(), 0u64);
        while begun.elapsed().as_secs() < most * 60 {
            // A dark screen means the match is over: start again.
            let shot = web.eye.now();
            let dark = shot.px.chunks(4).step_by(97).filter(|p| p[0] < 112 && p[1] < 112 && p[2] < 112).count();
            if n % 6 == 0 && (n == 0 || dark * 97 * 4 > shot.px.len() * 68 / 100) {
                let _ = std::fs::write(format!("{folder}/end-{:04}.jpg", begun.elapsed().as_secs()), &shot.jpeg);
                web.click(web.at([316.0, 393.0]));
                nap(1500);
            }
let ms = || begun.elapsed().as_secs_f64() * 1000.0;
            let mut until = |t: f64, agency: &mut Agency, last: &mut u64| {
                while ms() < t {
                    if let Some(s) = web.eye.next(*last, Duration::from_millis(((t - ms()) as u64).clamp(1, 30))) {
                        *last = s.id;
                        agency.frame(ms() - s.age().min(200.0), Picture::new(&s.px, s.w, s.h, s.w * 4, 4, 0, 4));
                    }
                }
            };
            let t = ms();
            agency.press(t);
            v[0].split('+').for_each(|k| web.key(k, true));
            until(t + hold as f64, &mut agency, &mut last);
            v[0].split('+').for_each(|k| web.key(k, false));
            until(t + every as f64, &mut agency, &mut last);
            web.line.js("1");
            if n % 15 == 14 {
                println!("{:.0} s {} {:?}", ms() / 1000.0, v[0], agency.told(v[0]));
                agency = Agency::default();
            }
            n += 1;
        }
        let _ = chrome.kill();
        return;
    }
    let provider = var("JOKI_PROVIDER").unwrap_or_else(|| "anthropic".into());
    let mut engine = Settings::default().engine(Part::Brain, &provider).unwrap();
    let keyless = engine.cli().is_some();
    let usual = if keyless { "" } else { "claude-sonnet-5-6" };
    engine.model = var("JOKI_MODEL").unwrap_or_else(|| usual.into());
    let key = match keyless {
        true => String::new(),
        false => std::fs::read_to_string(var("JOKI_KEY_FILE").expect("JOKI_KEY_FILE")).unwrap(),
    };
    let begun = Instant::now();
    let brain = Brain {
        engine,
        key: key.trim().into(),
        used: RefCell::default(),
        asked: Cell::new(0),
        begun,
        thread: RefCell::default(),
    };
    let ui = Say(begun, Cell::new(0));
    let cancel = Cancel::default();
    let stop = cancel.clone();
    let most: u64 = var("JOKI_MINUTES").and_then(|m| m.parse().ok()).unwrap_or(10);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(most * 60));
        println!("time is up");
        stop.cancel();
    });
    let crew = Crew {
        max_steps: 0,
        policy: &Policy {
            mode: Mode::Full,
            ..Policy::default()
        },
        desktop: &web,
        model: &brain,
        ui: &ui,
        cancel: &cancel,
        book: &Shelf(var("LESSONS").unwrap_or_else(|| format!("{folder}/lessons.txt"))),
    };
    let end = joki_core::run(goal, &crew, &mut Memory::default(), None);
    let _ = std::fs::write(format!("{folder}/final.jpg"), &web.eye.now().jpeg);
    let u = brain.used.borrow();
    println!(
        "RESULT {end:?} | {} steps | {:.0} s | {} requests | {} new {} cache {} write {} out",
        ui.1.get(),
        begun.elapsed().as_secs_f64(),
        brain.asked.get(),
        u.fresh,
        u.cached,
        u.wrote,
        u.out
    );
    let _ = chrome.kill();
}

//! `joki --selftest`: runs small tasks on a real computer with a fake model, used in CI. The contents
//! are fixed, so it cannot be used to tell Joki to do anything else. The scenarios are the same on
//! every system, and `os::practice` says which programs they work with.

use crate::os::practice::{self, PRACTICE as HERE};
use crate::os::{about, access, apps, screen, Point};
use crate::{app, desktop, notes, settings};
use joki_core::{
    Action, Answer, Cancel, Crew, Desktop, Memory, Model, Observation, Outcome, Pace, Part, Plan,
    Policy, Press, Prompt, Settings, Ui,
};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use tauri::AppHandle;

mod safety;

const TEXT: &str = "Halo dari Joki, ditulis tanpa disentuh.";

struct Script(RefCell<Vec<Vec<Action>>>);

impl Model for Script {
    fn next<'a>(&'a self, p: &Prompt, _: &'a Cancel) -> Plan<'a> {
        println!(
            "  model asked, screen: {} ({} elements)",
            p.obs.app,
            p.obs.elements.len()
        );
        for h in p.history {
            println!("    {h}");
        }
        let mut plan = self.0.borrow_mut();
        let next = if plan.is_empty() {
            vec![]
        } else {
            plan.remove(0)
        };
        Box::new(next.into_iter().map(Ok))
    }
}

struct Log<'a>(Instant, &'a AppHandle, Cell<bool>);

impl Ui for Log<'_> {
    fn step(&self, kind: &str, text: &str) {
        println!("  {:>5} ms  {kind}: {text}", self.0.elapsed().as_millis());
        let says = |what: &str| text.to_lowercase().contains(&what.to_lowercase());
        if kind == "click" && says(HERE.discard) {
            self.2.set(true);
        }
        app::emit(self.1, "working", text, "");
    }
    fn confirm(&self, what: &str, why: &str, _: &Cancel) -> Answer {
        println!(
            "  {:>5} ms  permission: {what} ({why})",
            self.0.elapsed().as_millis()
        );
        app::emit(self.1, "confirm", what, why);
        // Give it time to be photographed.
        std::thread::sleep(Duration::from_millis(1500));
        Answer::Yes
    }
    fn ask(&self, _: &str, _: &[String], _: &Cancel) -> Option<String> {
        None
    }
}

fn task(
    app: &AppHandle,
    pace: Pace,
    goal: &str,
    plan: Vec<Vec<Action>>,
) -> Result<(Outcome, bool), String> {
    println!("task: {goal}");
    let begun = Instant::now();
    let mac = desktop::Machine::new(pace, app::overlay(app))?;
    let script = Script(RefCell::new(plan));
    let log = Log(begun, app, Cell::new(false));
    let crew = Crew {
        max_steps: 20,
        policy: &Policy::default(),
        desktop: &mac,
        model: &script,
        ui: &log,
        cancel: &Cancel::default(),
        book: &joki_core::NoBook,
    };
    let end = joki_core::run(goal, &crew, &mut Memory::default(), None);
    println!("  {:>5} ms  finished: {end:?}", begun.elapsed().as_millis());
    Ok((end, log.2.get()))
}

fn check(app: &AppHandle) -> Result<(), String> {
    println!(
        "permissions: {}",
        serde_json::to_string(&access::status()).unwrap_or_default()
    );
    if !access::granted() {
        return Err("Accessibility is not enabled on this machine.".into());
    }
    let editor = HERE.editor;
    let opened = task(app, Pace::Fast, &format!("buka {editor}"), vec![])?;
    if !matches!(opened.0, Outcome::Done(_)) {
        return Err(format!(
            "{editor} did not open through the instant path: {:?}",
            opened.0
        ));
    }
    let key = |k: &str| Action::PressKey {
        keys: k.into(),
        times: None,
    };
    let written = task(
        app,
        Pace::Fast,
        "tulis salam di dokumen baru",
        vec![
            vec![
                Action::OpenApp {
                    name: HERE.editor.into(),
                },
                key("cmd+n"),
                Action::TypeText {
                    text: TEXT.into(),
                    id: None,
                    replace: false,
                    into: String::new(),
                },
            ],
            vec![Action::Done {
                summary: "beres".into(),
                expect: String::new(),
            }],
        ],
    )?;
    if !matches!(written.0, Outcome::Done(_)) {
        return Err("The task sequence did not finish.".into());
    }
    let mac = desktop::Machine::new(Pace::Fast, |_| {})?;
    let mut times = vec![];
    let mut seen = Observation::default();
    for _ in 0..10 {
        let t = Instant::now();
        seen = mac.observe(false)?;
        times.push(t.elapsed().as_micros() as f64 / 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "read screen: median {:.1} ms, {} elements",
        times[5],
        seen.elements.len()
    );
    let value = seen.focus.map(|f| f.value).unwrap_or_default();
    println!("document contents: {value:?}");
    if !value.contains(TEXT) {
        return Err("The text did not reach the document.".into());
    }
    let title = seen.window;
    let closed = task(
        app,
        Pace::Slow,
        "tutup dokumen tanpa disimpan",
        vec![
            vec![
                key("cmd+w"),
                Action::ClickText {
                    label: HERE.discard.into(),
                    how: Press::Left,
                },
            ],
            vec![Action::Done {
                summary: "beres".into(),
                expect: String::new(),
            }],
        ],
    )?;
    let after = mac.observe(false)?.window;
    println!("window: {title:?} became {after:?}");
    if !closed.1 {
        return Err("The app did not ask to save, so the text could be lost silently.".into());
    }
    let kept = practice::clipboard();
    println!("clipboard: {kept:?}");
    if kept.trim_end() != "punya user" {
        return Err("The user clipboard was not restored.".into());
    }
    if matches!(closed.0, Outcome::Done(_)) && after != title {
        Ok(())
    } else {
        Err("The document did not close.".into())
    }
}

/// A long page in the browser: find text far away, move a slider, fill in a field, and choose a menu.
fn browse(app: &AppHandle) -> Result<(), String> {
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>Halaman uji</title>\
         <style>header{position:sticky;top:0;background:#fff;padding:12px}</style>\
         <header><label>Terang <input type=range min=0 max=10 value=2 aria-label=Terang></label>\
         <input aria-label=Nama> <input aria-label=Kota value=Jakarta>\
         <input aria-label=Kode value=A onpaste='return false'>\
         <button onclick=\"this.textContent='Tersimpan'\">Simpan</button> <button>Diam</button></header>",
    );
    for i in 1..=90 {
        html += &format!(
            "<h2>Bagian {i}</h2><p>{}</p>",
            "Isi bagian ini. ".repeat(30)
        );
        if i == 71 {
            html += "<h2>Kontak Kami</h2>";
        }
    }
    let path = std::env::temp_dir().join("joki-uji.html");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    let _ = apps::open(&path, Some(HERE.browser));
    let mac = desktop::Machine::new(Pace::Fast, |_| {})?;
    let mut seen = Observation::default();
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(500));
        seen = mac.observe(false).unwrap_or_default();
        if seen.bundle_id != HERE.browser_id {
            println!("  the front app is still {:?}", seen.app);
            let safari = Action::OpenApp {
                name: HERE.browser.into(),
            };
            let _ = mac.perform(&safari, &Cancel::default());
        } else if seen.shows("Bagian 1") && !seen.shows("Stop loading") {
            break;
        }
    }
    for e in seen
        .elements
        .iter()
        .filter(|e| e.role != "AXMenuBarItem")
        .take(24)
    {
        println!("  [{}] {} {:?} = {:?}", e.id, e.role, e.label, e.value);
    }
    let id = |name: &str| {
        let e = seen
            .elements
            .iter()
            .find(|e| e.label == name && e.role != "AXStaticText");
        e.map(|e| e.id)
            .ok_or(format!("{name} is not readable in {}", HERE.browser))
    };
    let scroll = |lines| Action::Scroll {
        lines,
        across: 0,
        id: None,
    };
    let done = || Action::Done {
        summary: "beres".into(),
        expect: String::new(),
    };
    let press = |label: &str| Action::ClickText {
        label: label.into(),
        how: Press::Left,
    };
    let menu = HERE.menu.map(|path| Action::Menu { path: path.into() });
    let plan = vec![
        vec![
            Action::SetValue {
                id: id("Terang")?,
                value: 7.0,
            },
            Action::TypeText {
                text: "Joki".into(),
                id: Some(id("Nama")?),
                replace: false,
                into: String::new(),
            },
            Action::TypeText {
                text: "Bandung".into(),
                id: Some(id("Kota")?),
                replace: true,
                into: String::new(),
            },
            Action::TypeText {
                text: "XYZ".into(),
                id: Some(id("Kode")?),
                replace: false,
                into: String::new(),
            },
            press("Simpan"),
            press("Diam"),
        ],
        vec![Action::ScrollTo {
            text: "Kontak Kami".into(),
        }],
        vec![scroll(-15), scroll(200)],
        menu.into_iter().collect(),
        vec![done()],
        vec![done()],
    ];
    let end = task(app, Pace::Fast, "jelajahi halaman uji", plan)?;
    let page = mac.read_page(None)?;
    // The page has been scrolled, but its head is stuck at the top.
    let last = mac.observe(false)?;
    println!(
        "page: {} characters, reaches section 30: {}",
        page.len(),
        page.contains("Bagian 30")
    );
    let value = |name: &str| {
        let e = last
            .elements
            .iter()
            .find(|e| e.label == name && e.role != "AXStaticText");
        e.map(|e| e.value.clone()).unwrap_or_default()
    };
    let mut wrong = vec![];
    for (name, want) in [
        ("Terang", "7"),
        ("Nama", "Joki"),
        ("Kota", "Bandung"),
        ("Kode", "XYZ"),
    ] {
        let got = value(name);
        println!("{name}: {got:?}");
        if !got.contains(want) {
            wrong.push(format!("{name} holds {got:?}, expected {want}"));
        }
    }
    if !last.shows("Tersimpan") {
        wrong.push("the Simpan button was not pressed".into());
    }
    if !page.contains("Bagian 30") {
        wrong.push("the page contents were not readable".into());
    }
    if !matches!(end.0, Outcome::Done(_)) {
        wrong.push(format!("the task ended with {:?}", end.0));
    }
    let find = |name: &str| last.elements.iter().find(|e| e.label == name).map(|e| e.id);
    let note = Action::Write {
        text: "- **Terang** jadi 7\n- **Nama** diisi Joki\n\nSisanya nggak disentuh.".into(),
        title: "Yang berubah".into(),
        id: None,
        place: String::new(),
        keep: false,
    };
    let mut show = vec![note];
    show.extend(find("Diam").map(|id| Action::Mark {
        id,
        label: "Tombol ini diam".into(),
    }));
    let want = show.len();
    show.push(done());
    let shown = task(app, Pace::Fast, "tunjukin yang berubah", vec![show])?;
    std::thread::sleep(Duration::from_millis(1500));
    println!("notes on screen: {}, {:?}", notes::count(), shown.0);
    if notes::count() != want {
        wrong.push(format!(
            "there are {} notes, expected {want}",
            notes::count()
        ));
    }
    // Give it time to be photographed.
    std::thread::sleep(Duration::from_millis(3500));
    task(app, Pace::Fast, "hapus catatan", vec![])?;
    std::thread::sleep(Duration::from_millis(2500));
    if notes::any() {
        wrong.push("the notes did not disappear".into());
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// Opens the test page and makes sure it really is the one in front. Joki's own window often covers
/// it.
fn page(mac: &desktop::Machine, path: &std::path::Path, title: &str) -> Result<(), String> {
    let safari = Action::OpenApp {
        name: HERE.browser.into(),
    };
    for _ in 0..4 {
        let _ = apps::open(path, Some(HERE.browser));
        let opened = mac.perform(&safari, &Cancel::default());
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(400));
            let now = mac.observe(false).unwrap_or_default();
            if now.window.contains(title) {
                std::thread::sleep(Duration::from_millis(600));
                return Ok(());
            }
        }
        println!("the page is not in front yet: {opened:?}");
    }
    Err(format!("page {title:?} did not open"))
}

/// An app that draws everything itself: the system sees only a single box, so the text and buttons have
/// to be read from the image. Tested in the real Blender, after the script test opens it.
fn drawn(app: &AppHandle) -> Result<(), String> {
    let mac = desktop::Machine::new(Pace::Fast, |_| {})?;
    let go = |a: Action| mac.perform(&a, &Cancel::default());
    let blender = Action::OpenApp {
        name: "Blender".into(),
    };
    go(blender.clone())?;
    // The welcome screen covers it.
    mac.observe(false)?;
    go(Action::PressKey {
        keys: "escape".into(),
        times: None,
    })?;
    std::thread::sleep(Duration::from_millis(1200));
    let begun = Instant::now();
    let seen = mac.observe(false)?;
    println!(
        "self-drawn: {:?}, {} ms, area {:?}",
        seen.drawn,
        begun.elapsed().as_millis(),
        seen.area
    );
    let drawn = seen
        .elements
        .iter()
        .filter(|e| e.role.starts_with("AXSeen"));
    let icons = drawn.clone().filter(|e| e.role == "AXSeenIcon").count();
    println!("texts and icons: {}, icons: {icons}", drawn.clone().count());
    for e in drawn.take(60) {
        println!("  [{}] {} {:?} {:?}", e.id, e.role, e.label, e.at);
    }
    let plan = vec![vec![
        Action::ClickText {
            label: "Modeling".into(),
            how: Press::Left,
        },
        Action::Done {
            summary: "beres".into(),
            expect: String::new(),
        },
    ]];
    let end = task(app, Pace::Fast, "pindah ke tab Modeling", plan)?;
    println!("{:?}", end.0);
    std::thread::sleep(Duration::from_millis(1500));
    let tab = go(Action::Run {
        app: "Blender".into(),
        code: "result = bpy.context.window_manager.windows[0].workspace.name".into(),
        why: String::new(),
        folder: String::new(),
    })?;
    println!("current tab: {}", tab.output);
    match tab.output.contains("Modeling") && icons >= 3 {
        true => Ok(()),
        false => Err("the button drawn by Blender was not clicked".into()),
    }
}

/// A fake game: walking while shooting, and a joystick that keeps being pushed while another button
/// is tapped. The page records what actually arrives.
fn at_once(app: &AppHandle) -> Result<(), String> {
    use joki_core::gesture::Hand;
    let html = r#"<!doctype html><meta charset=utf-8><title>Permainan</title><style>body{margin:0;height:100vh;user-select:none}</style>
<p id=k>tombol</p><p id=m>mouse</p><script>
const K={},L=[],M=[];let d=0;const say=()=>{k.textContent='tombol '+L.join(' ');m.textContent='mouse '+M.join(' ')};
onkeydown=e=>{e.preventDefault();if(!K[e.code])K[e.code]=performance.now()};
onkeyup=e=>{L.push(e.code+'='+Math.round((performance.now()-K[e.code])/100)*100+(d?'+mouse':''));delete K[e.code];say()};
onmousedown=e=>{d=1;M.push((K.KeyW?'W':'')+'turun');say()};onmouseup=e=>{d=0;M.push('naik@'+Math.round(e.clientY/innerHeight*10));say()};
onmousemove=e=>{if(d&&M[M.length-1]!='geser'){M.push('geser');say()}};</script>"#;
    let path = std::env::temp_dir().join("joki-main.html");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    let mac = desktop::Machine::new(Pace::Fast, app::overlay(app))?;
    page(&mac, &path, "Permainan")?;
    app::emit(app, "working", "main", "");
    let spot = |x: f64, y: f64| vec![[x, y]];
    let go = |hands: Vec<Hand>| {
        mac.observe(false)?;
        let done = mac.perform(&Action::Gesture { hands, times: 1 }, &Cancel::default())?;
        std::thread::sleep(Duration::from_millis(400));
        let seen = mac.observe(false)?;
        let all = seen.elements.iter().map(|e| e.label.clone());
        let text: Vec<String> = all
            .filter(|l| l.starts_with("tombol") || l.starts_with("mouse"))
            .collect();
        println!("{} -> {text:?}", done.note);
        Ok::<String, String>(text.join(" | "))
    };
    // Walk while running, shoot three times.
    let walk = Hand {
        keys: "shift+w".into(),
        ms: 1500,
        ..Hand::default()
    };
    let fire = Hand {
        path: spot(700.0, 600.0),
        at: 200,
        times: 3,
        every: 350,
        ..Hand::default()
    };
    let one = go(vec![walk, fire])?;
    if !one.contains("KeyW=1500") || one.matches("Wturun").count() != 3 {
        return Err(format!("walking while shooting is not right yet: {one}"));
    }
    // The joystick is pushed up, another button is tapped in the middle of it.
    let stick = Hand {
        path: vec![[200.0, 800.0], [200.0, 700.0]],
        ms: 100,
        hold: 1800,
        ..Hand::default()
    };
    let skill = Hand {
        path: spot(850.0, 500.0),
        at: 900,
        ..Hand::default()
    };
    let two = go(vec![stick, skill])?;
    let mouse = two.split("mouse ").nth(1).unwrap_or_default();
    let taps = mouse.matches("turun").count() - 3;
    match taps == 3 && mouse.contains("geser") {
        true => Ok(()),
        false => Err(format!("joystick while tapping is not right yet: {two}")),
    }
}

/// Painting on a native easel that writes down every point it receives: round circles, corners that
/// are not cut, and colors set in the macOS Colors panel without touching it.
fn painting(app: &AppHandle) -> Result<(), String> {
    use joki_core::draw::{Drawing, Stroke};
    let mac = desktop::Machine::new(Pace::Fast, app::overlay(app))?;
    app::emit(app, "working", "practice", "");
    let file = std::env::temp_dir().join("easel.json");
    let _ = std::fs::remove_file(&file);
    let mut easel = std::process::Command::new(practice::program("easel"))
        .arg(&file)
        .spawn()
        .map_err(|e| e.to_string())?;
    // The window may take a while on a busy machine.
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(250));
        if mac.observe(false).is_ok_and(|o| o.window == "Easel") {
            break;
        }
    }
    let line = |color: &str, d: &str, fill: f64| Stroke {
        color: color.into(),
        d: d.into(),
        fill,
        ..Stroke::default()
    };
    // The easel is one white sheet of 600 by 400 points below the title bar.
    let mut drawing = Drawing {
        canvas: [0.0, 66.0, 1000.0, 1000.0],
        size: Some([600.0, 400.0]),
        strokes: vec![
            line(
                "#8A9A7B",
                "M100 200a80 80 0 1 1 160 0a80 80 0 1 1-160 0z",
                0.0,
            ),
            line("#2E261B", "M320 80H560V200H320Z", 0.0),
            line("", "M320 260H560V360H320Z", 12.0),
        ],
    };
    if !HERE.mac_practice {
        // Below a palette of 40 pixels, and the colors are chosen from it.
        drawing.canvas[1] = 40.0 / 440.0 * 1000.0;
        for (stroke, at) in drawing.strokes.iter_mut().zip([60.0, 100.0]) {
            stroke.color.clear();
            stroke.tap = Some([at / 600.0 * 1000.0, 20.0 / 440.0 * 1000.0]);
        }
    }
    let begun = Instant::now();
    let end = mac.perform(&Action::Draw { drawing }, &Cancel::default());
    println!("drawing: {end:?} in {} ms", begun.elapsed().as_millis());
    std::thread::sleep(Duration::from_millis(400));
    let _ = easel.kill();
    let _ = easel.wait();
    end?;
    let read = std::fs::read(&file).map_err(|e| e.to_string())?;
    let all: Vec<serde_json::Value> = serde_json::from_slice(&read).map_err(|e| e.to_string())?;
    let points = |v: &serde_json::Value| -> Vec<[f64; 2]> {
        let list = v["points"].as_array().cloned().unwrap_or_default();
        let one = |p: &serde_json::Value| Some([p[0].as_f64()?, p[1].as_f64()?]);
        list.iter().filter_map(one).collect()
    };
    for s in &all {
        println!("  {} with {} points", s["color"], points(s).len());
    }
    let mut wrong: Vec<String> = vec![];
    if all.len() < 3 {
        return Err(format!("only {} strokes arrived", all.len()));
    }
    // A color may shift by a hair on its way through the color space of the display.
    let same = |a: &str, b: &str| {
        let part = |s: &str, i: usize| {
            s.get(i * 2..i * 2 + 2)
                .and_then(|h| i32::from_str_radix(h, 16).ok())
        };
        (0..3).all(|i| matches!((part(a, i), part(b, i)), (Some(a), Some(b)) if (a - b).abs() <= 6))
    };
    for (i, want) in ["8A9A7B", "2E261B", "2E261B"].iter().enumerate() {
        let got = all[i]["color"].as_str().unwrap_or_default();
        if !same(got, want) {
            wrong.push(format!("stroke {} has {got} and not {want}", i + 1));
        }
    }
    // Round: neither its points nor the lines between them leave the circle.
    let circle = points(&all[0]);
    let range = |l: &[[f64; 2]], k: usize| {
        let v = l.iter().map(|p| p[k]);
        (
            v.clone().fold(f64::MAX, f64::min),
            v.fold(f64::MIN, f64::max),
        )
    };
    let ((left, right), (top, bottom)) = (range(&circle, 0), range(&circle, 1));
    let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
    let radius = (right - left + bottom - top) / 4.0;
    let off = circle.windows(2).fold(0.0f64, |most, w| {
        (0..=8).fold(most, |most, k| {
            let k = f64::from(k) / 8.0;
            let p = [0, 1].map(|i| w[0][i] + (w[1][i] - w[0][i]) * k);
            most.max(((p[0] - x).hypot(p[1] - y) - radius).abs())
        })
    });
    println!(
        "  circle: {off:.1} off at most, radius {radius:.1}, {} points",
        circle.len()
    );
    if off > 3.0 || (radius - 80.0).abs() > 3.0 {
        println!("  {:.0?}", circle);
        wrong.push("the circle is not round".into());
    }
    // The corners of the rectangle must really be reached.
    let square = points(&all[1]);
    let ((left, right), (top, bottom)) = (range(&square, 0), range(&square, 1));
    let miss = [[left, top], [right, top], [right, bottom], [left, bottom]]
        .iter()
        .map(|c| {
            let near = square.iter().map(|p| (p[0] - c[0]).hypot(p[1] - c[1]));
            near.fold(f64::MAX, f64::min)
        })
        .fold(0.0, f64::max);
    println!("  corners are missed by at most {miss:.1}");
    if miss > 2.0 {
        wrong.push("a corner was cut".into());
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// Reflexes in a practice app that draws 60 times per second. The app records the score itself.
fn reflexes(app: &AppHandle) -> Result<(), String> {
    use joki_core::reflex::{Do, Reflex};
    let mac = desktop::Machine::new(Pace::Fast, app::overlay(app))?;
    app::emit(app, "working", "practice", "");
    let mut wrong = vec![];
    let play = |mode: &str, rule: Reflex| -> Result<Vec<serde_json::Value>, String> {
        let file = std::env::temp_dir().join(format!("practice-{mode}.json"));
        let _ = std::fs::remove_file(&file);
        let mut game = std::process::Command::new(practice::program("practice"))
            .arg(mode)
            .arg(&file)
            .spawn()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(1800));
        let _ = mac.observe(false);
        // What happened before Joki joined in is not its fault.
        let clock = || {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            t.map_or(0.0, |d| d.as_secs_f64())
        };
        let begun = clock() + 1.2;
        let end = mac.perform(&Action::Reflex { rule }, &Cancel::default());
        let over = clock();
        std::thread::sleep(Duration::from_millis(300));
        let _ = game.kill();
        let _ = game.wait();
        println!("{mode}: {end:?}");
        let read = std::fs::read(&file).unwrap_or_default();
        let mut all: Vec<serde_json::Value> = serde_json::from_slice(&read).unwrap_or_default();
        all.retain(|v| {
            v["time"]
                .as_f64()
                .is_some_and(|t| (begun..over).contains(&t))
        });
        Ok(all)
    };
    let num = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap_or(f64::NAN);
    let mid = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
    };
    let hits = |l: &[serde_json::Value]| {
        let ok = |v: &&serde_json::Value| v["hit"] == true || v["hit"] == 1;
        l.iter().filter(ok).count()
    };
    let basic = |find: &str, act: Do, ms: u64| Reflex {
        find: find.into(),
        act,
        ms,
        ..Reflex::default()
    };

    let l = play("target", basic("#f03b30", Do::Click, 14_000))?;
    let react = mid(l
        .iter()
        .map(|v| num(v, "ms"))
        .filter(|n| n.is_finite())
        .collect());
    println!(
        "target: {} of {} hit, reaction {react:.0} ms",
        hits(&l),
        l.len()
    );
    if l.len() < 15 || hits(&l) * 10 < l.len() * 8 {
        wrong.push("targets that popped up often got away");
    }

    let l = play(
        "timing",
        Reflex {
            zone: Some([478.0, 0.0, 522.0, 1000.0]),
            keys: "space".into(),
            every: 400,
            ..basic("#ffffff", Do::Press, 12_000)
        },
    )?;
    let off: Vec<f64> = l.iter().map(|v| num(v, "distance")).collect();
    let late: Vec<f64> = l.iter().map(|v| num(v, "late")).collect();
    println!(
        "timing: {} times, off by {off:.0?} pixels, late {late:.0?}",
        l.len()
    );
    if off.len() < 3 || off.iter().filter(|d| **d <= 26.0).count() * 10 < off.len() * 8 {
        wrong.push("the timing was often off");
    }

    let l = play(
        "paddle",
        Reflex {
            me: "#2e5cff".into(),
            arrows: vec!["left".into(), "right".into()],
            ..basic("#f03b30", Do::Steer, 16_000)
        },
    )?;
    println!("paddle: {} of {} hit", hits(&l), l.len());
    if l.len() < 3 || hits(&l) < l.len() {
        wrong.push("the ball often got past the paddle");
    }

    // 380,300 inside the window. The title bar is counted as part of the window, so it is shifted.
    let bar = if HERE.mac_practice { 32.0 } else { 0.0 };
    let y = |v: f64| (v + bar) / (600.0 + bar) * 1000.0;
    let l = play(
        "arrow",
        Reflex {
            me: format!("{},{:.1}", 560.0 / 0.9, y(400.0)),
            me_color: "#0f0f0f".into(),
            spot: Some([700.0, 700.0]),
            times: 6,
            every: 1300,
            ..basic(
                &format!("{:.1},{:.1}", 380.0 / 0.9, y(300.0)),
                Do::Aim,
                9000,
            )
        },
    )?;
    let off: Vec<f64> = l.iter().map(|v| num(v, "distance")).collect();
    println!(
        "arrow: {} shots, off by {off:.1?} pixels (the yellow is 8 pixels)",
        l.len()
    );
    if off.len() < 6 || mid(off) > 9.0 {
        wrong.push("the arrow missed the center");
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// Hears without any server: gets the models, and listens to recordings of real people as if they came out
/// of the microphone. `JOKI_SAMPLES`: the folder with the recordings. `JOKI_EARS`: other models than the
/// usual ones, such as `id-ID=whisper-small en-US=parakeet`.
#[cfg(not(target_os = "macos"))]
fn offline(app: &AppHandle) -> Result<(), String> {
    use crate::os::{hearing, Heard};
    let folder = std::env::var("JOKI_SAMPLES").unwrap_or("scripts/samples".into());
    // The last one hears worse than the one before. It is used all the same, because it was chosen.
    let ears = std::env::var("JOKI_EARS")
        .unwrap_or("id-ID=qwen en-US=cohere-nano en-US=whisper-base".into());
    let mut wrong = vec![];
    for (locale, id) in ears.split_whitespace().filter_map(|e| e.split_once('=')) {
        let (file, words) = match locale {
            "id-ID" => ("id.wav", ["kepulauan", "danau", "kapal", "pesiar"]),
            _ => ("en.wav", ["fellow", "americans", "country", "you"]),
        };
        let model = joki_core::hearing::model(id).ok_or("no such model")?;
        let begun = Instant::now();
        tauri::async_runtime::block_on(crate::weights::fetch_hearing(app.clone(), id.into()))?;
        if crate::weights::pick(locale) != Some(model) {
            wrong.push(format!("{locale}: another model is used than {id}"));
        }
        println!(
            "{locale}: {} is here after {:.0?}",
            model.name,
            begun.elapsed()
        );
        let wav = std::fs::read(format!("{folder}/{file}")).map_err(|e| format!("{file}: {e}"))?;
        let from = wav
            .windows(4)
            .position(|w| w == b"data")
            .ok_or("no sound")?
            + 8;
        let pcm: Vec<f32> = wav[from..]
            .chunks_exact(2)
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
            // Three times as many samples, as from a usual microphone.
            .flat_map(|s| [s; 3])
            .collect();
        hearing::authorize(locale)?;
        let (tx, rx) = std::sync::mpsc::channel();
        hearing::start(app, locale, tx)?;
        let begun = Instant::now();
        let mut first = None;
        let mut text = String::new();
        let mut take = || {
            while let Ok(heard) = rx.try_recv() {
                match heard {
                    Heard::Whole(t) | Heard::Partial(t) | Heard::Final(t) => {
                        first.get_or_insert(begun.elapsed());
                        println!("  {:>5} ms  {t}", begun.elapsed().as_millis());
                        text = t;
                    }
                    Heard::Error(e) => return Err(e),
                }
            }
            Ok(())
        };
        // As fast as a person speaks.
        for (i, piece) in pcm.chunks(960).enumerate() {
            hearing::feed(piece, 48_000.0);
            let due = Duration::from_millis(20) * (i as u32 + 1);
            std::thread::sleep(due.saturating_sub(begun.elapsed()));
            take()?;
        }
        let spoken = Instant::now();
        while !hearing::caught_up() && spoken.elapsed() < Duration::from_secs(20) {
            hearing::feed(&[0.0; 960], 48_000.0);
            std::thread::sleep(Duration::from_millis(20));
            take()?;
        }
        take()?;
        hearing::end();
        let late = spoken.elapsed();
        println!(
            "{locale}, {id}: first words after {:.1?}, all {} ms after the last one, {:.1} s of speech",
            first.unwrap_or_default(),
            late.as_millis(),
            pcm.len() as f64 / 48_000.0
        );
        let said = text.to_lowercase();
        let missing: Vec<&str> = words.into_iter().filter(|w| !said.contains(w)).collect();
        if !missing.is_empty() {
            wrong.push(format!("{id}: {missing:?} not heard in {text:?}"));
        }
        // On an ordinary computer it takes about a second. The machines of the tests are slow.
        if late > Duration::from_secs(8) {
            wrong.push(format!("{id}: the text came {late:.1?} after the voice"));
        }
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// A fake spreadsheet with the same keys as Google Sheets: go to a cell, copy, and paste.
fn cells(_: &AppHandle) -> Result<(), String> {
    let html = r#"<!doctype html><meta charset=utf-8><title>Anggota - Spreadsheet</title>
<style>body{font:14px Helvetica;margin:16px}#g{outline:0;border:1px solid #bbb;min-height:300px}td{border:1px solid #ddd;padding:5px 12px;min-width:80px}
.s{background:#cfe3ff}#d{display:none}</style><input id=t-name-box aria-label="Name box"><div id=d>Go to range <input id=r></div>
<div id=g contenteditable role=grid aria-label=Sheet></div><script>
const $=i=>document.getElementById(i),C=[['Nama','Harga','Bulan'],['Rani','144000','12'],['Bagas','72000','6'],['Dewi','20000','3']];
let a=[0,0],b=[0,0];const N=n=>String.fromCharCode(65+n);
const P=t=>{const m=/([A-Z]+)(\d+)/.exec(t.toUpperCase());return[+m[2]-1,m[1].charCodeAt(0)-65]};
const V=(y,x)=>{const v=(C[y]||[])[x]||'',m=/^=([A-Z]\d+)\*([A-Z]\d+)$/.exec(v);if(!m)return v[0]=='='?'#ERROR!':v;
const k=m.slice(1).map(q=>+V(...P(q)));return 'Rp'+(k[0]*k[1]).toLocaleString('id-ID')};
function draw(){let h='<table>';for(let y=0;y<8;y++){h+='<tr>';for(let x=0;x<8;x++)h+=`<td class=${y>=a[0]&&y<=b[0]&&x>=a[1]&&x<=b[1]?'s':''}>${V(y,x)}</td>`;h+='</tr>'}
$('g').innerHTML=h+'</table>';const f=N(a[1])+(a[0]+1),t=N(b[1])+(b[0]+1);$('t-name-box').value=f==t?f:f+':'+t}
$('g').onbeforeinput=e=>e.preventDefault();
$('g').onkeydown=e=>{if(e.ctrlKey&&e.key=='g'){$('d').style.display='block';$('r').value='';$('r').focus();e.preventDefault()}
if((e.metaKey||e.ctrlKey)&&e.key=='a'){a=[0,0];b=[C.length-1,Math.max(...C.map(r=>r.length))-1];draw();e.preventDefault()}};
$('r').onkeydown=e=>{if(e.key=='Escape'){$('d').style.display='none';$('g').focus()}if(e.key!='Enter')return;const[p,q]=$('r').value.split(':');a=P(p);b=q?P(q):a;$('d').style.display='none';$('g').focus();draw()};
document.oncopy=e=>{if(document.activeElement!=$('g'))return;const o=[];for(let y=a[0];y<=b[0];y++)o.push(Array.from({length:b[1]-a[1]+1},(_,i)=>V(y,a[1]+i)).join('\t'));
e.clipboardData.setData('text/plain',o.join('\n'));e.preventDefault()};
document.onpaste=e=>{if(document.activeElement!=$('g'))return;const t=e.clipboardData.getData('text/plain').split(/\r?\n/).map(l=>l.split('\t'));
t.forEach((r,y)=>r.forEach((v,x)=>{while(C.length<=a[0]+y)C.push([]);C[a[0]+y][a[1]+x]=v}));b=[a[0]+t.length-1,a[1]+t[0].length-1];draw();e.preventDefault()};
draw();$('g').focus();</script>"#;
    let folder = std::env::temp_dir().join("docs.google.com/spreadsheets");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join("tes.html");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    let mac = desktop::Machine::new(Pace::Fast, |_| {})?;
    page(&mac, &path, "Anggota")?;
    let go = |a: Action| {
        let begun = Instant::now();
        let r = mac.perform(&a, &Cancel::default());
        println!(
            "{:>5} ms  {} -> {r:?}",
            begun.elapsed().as_millis(),
            a.describe(&Observation::default())
        );
        r
    };
    let read = |range: &str| {
        go(Action::ReadCells {
            range: range.into(),
        })
        .map(|e| e.output)
    };
    let all = read("")?;
    if !all.contains("3\tBagas\t72000\t6") {
        return Err(format!("the table contents are wrong: {all}"));
    }
    let rows = ["Total", "=B2*C2", "=B3*C3", "=B4*C4"];
    let wrote = go(Action::WriteCells {
        start: "D1".into(),
        rows: rows.iter().map(|r| vec![(*r).to_string()]).collect(),
    })?;
    let total = read("D1:D4")?;
    if !wrote.sure || !total.contains("Rp1.728.000") {
        return Err(format!("the written result is wrong: {wrote:?} {total}"));
    }
    let bad = go(Action::WriteCells {
        start: "E1".into(),
        rows: vec![vec!["Cek".into()], vec!["=SALAH(1)".into()]],
    })?;
    match !bad.sure && format!("{bad:?}").contains("E2") {
        true => Ok(()),
        false => Err(format!("the broken formula went unnoticed: {bad:?}")),
    }
}

/// A real spreadsheet in LibreOffice: filled and read through the app itself, and visible on the screen.
fn office(_: &AppHandle) -> Result<(), String> {
    let mac = desktop::Machine::new(Pace::Fast, |_| {})?;
    let go = |a: Action| {
        let begun = Instant::now();
        let r = mac.perform(&a, &Cancel::default());
        let ms = begun.elapsed().as_millis();
        println!(
            "{ms:>5} ms  {} -> {r:?}",
            a.describe(&Observation::default())
        );
        r
    };
    go(Action::OpenApp {
        name: "LibreOffice Calc".into(),
    })?;
    let text = |r: &[&str]| r.iter().map(|c| (*c).to_string()).collect::<Vec<_>>();
    let rows = vec![
        text(&["Nama", "Harga", "Bulan", "Total"]),
        text(&["Rani", "144000", "12", "=B2*C2"]),
        text(&["Bagas, adiknya", "72000", "6", "=IF(C3>5,B3*C3,0)"]),
    ];
    let write = |start: &str, rows: Vec<Vec<String>>| {
        go(Action::WriteCells {
            start: start.into(),
            rows,
        })
    };
    let read = |range: &str| {
        let range = range.into();
        go(Action::ReadCells { range }).map(|e| e.output)
    };
    // The program itself may still be opening its first sheet.
    let mut wrote = write("A1", rows.clone());
    for _ in 0..20 {
        if wrote.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(700));
        wrote = write("A1", rows.clone());
    }
    if !wrote?.sure {
        return Err("the sheet was not filled".into());
    }
    let all = read("")?;
    if !all.contains("2\tRani\t144000\t12\t1728000")
        || !all.contains("Bagas, adiknya\t72000\t6\t432000")
    {
        return Err(format!("the sheet reads {all}"));
    }
    if !read("D:D")?.contains("432000") {
        return Err("a whole column cannot be read".into());
    }
    let bad = write("E1", vec![text(&["=SALAH(1)"])])?;
    if bad.sure || !format!("{bad:?}").contains("E1") {
        return Err(format!("the broken formula went unnoticed: {bad:?}"));
    }
    let run = |code: &str| {
        go(Action::Run {
            app: "LibreOffice".into(),
            code: code.into(),
            why: String::new(),
            folder: String::new(),
        })
    };
    let bold = "s = doc.CurrentController.ActiveSheet\ns.getCellRangeByName('A1:D1').CharWeight = 150\n\
                s.getCellRangeByName('E1').clearContents(31)\nresult = s.getCellRangeByName('D3').Value";
    if run(bold)?.output != "432000.0" {
        return Err("code in LibreOffice gave another answer".into());
    }
    if !run("doc.nothing.at_all()").is_err_and(|e| e.contains("nothing")) {
        return Err("a mistake in the code was not reported".into());
    }
    // It greets a new user with a tip, which takes its time to come.
    let mut seen = mac.observe(false)?;
    for _ in 0..6 {
        if seen.shows("Rani") {
            break;
        }
        go(Action::PressKey {
            keys: "escape".into(),
            times: None,
        })?;
        std::thread::sleep(Duration::from_millis(600));
        seen = mac.observe(false)?;
    }
    println!(
        "on the screen: {} elements, {:?}",
        seen.elements.len(),
        seen.focus
    );
    match seen.shows("Rani") && seen.shows("1728000") {
        true => Ok(()),
        false => Err("the cells are not on the screen".into()),
    }
}

/// Documents: a fake Google Docs that draws its own text, then a real text editor.
fn documents(_: &AppHandle) -> Result<(), String> {
    use joki_core::paper::Edit;
    let html = include_str!("../../scripts/document.html");
    let folder = std::env::temp_dir().join("docs.google.com/document/d/tes");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join("edit.html");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    let mac = desktop::Machine::new(Pace::Fast, |_| {})?;
    page(&mac, &path, "Todo Revamp")?;
    let go = |a: Action| {
        let begun = Instant::now();
        let seen = mac.glance();
        let r = seen.and_then(|_| mac.perform(&a, &Cancel::default()));
        let ms = begun.elapsed().as_millis();
        println!("{ms:>5} ms  {}", a.describe(&Observation::default()));
        match &r {
            Ok(e) => println!("          sure={} {}\n{}", e.sure, e.note, e.output),
            Err(e) => println!("          FAIL: {e}"),
        }
        r
    };
    let write = |edits: &[(&str, &str)], restore: bool| {
        let edits = edits.iter().map(|(lines, text)| Edit {
            lines: (*lines).into(),
            text: (*text).into(),
            ..Edit::default()
        });
        go(Action::WriteDocument {
            edits: edits.collect(),
            drop: false,
            restore,
        })
    };
    let read = || go(Action::ReadDocument { from: None }).map(|e| e.output);
    let has =
        |what: &str, text: &str, parts: &[&str]| match parts.iter().find(|p| !text.contains(**p)) {
            None => Ok(()),
            Some(p) => Err(format!("{what}: missing {p:?}")),
        };

    let first = read()?;
    has(
        "initial read",
        &first,
        &[
            "1| # Todo Revamp",
            "- [x] Pricing",
            "- [ ] **Landing page**",
        ],
    )?;
    let tidy = "# Todo Revamp\n## Selesai\n@2\n## Belum\n@3-4\n### Catatan\n@5-6";
    let done = write(&[("all", tidy)], false)?;
    has(
        "after tidying",
        &done.output,
        &["2| ## Selesai", "3| - [x] Pricing", "4| ## Belum"],
    )?;
    if !done.sure {
        return Err(format!(
            "tidying the document was not certain: {}",
            done.note
        ));
    }
    let small = write(
        &[
            ("5", "- [ ] Landing page versi baru"),
            ("after 6", "- [ ] Tugas baru\n- [ ] Satu lagi"),
        ],
        false,
    )?;
    has(
        "change several lines",
        &small.output,
        &[
            "5| - [ ] Landing page versi baru",
            "3| - [x] Pricing",
            "7| - [ ] Tugas baru",
            "8| - [ ] Satu lagi",
        ],
    )?;
    if !small.sure {
        return Err(format!(
            "changing several lines was not certain: {}",
            small.note
        ));
    }
    if write(&[("all", "# Kosong")], false).is_ok() {
        return Err("the document contents may vanish without being asked".into());
    }
    let typed = go(Action::TypeText {
        text: "satu\ndua\ntiga".into(),
        replace: true,
        id: None,
        into: String::new(),
    });
    if typed.is_ok() {
        return Err("ordinary typing may still overwrite the whole document".into());
    }
    let back = write(&[], true)?;
    if back.output != first {
        return Err("the document did not return to how it was".into());
    }

    // An ordinary app, which has its own format instead of HTML.
    let rich = std::env::temp_dir().join("joki-surat.html");
    let text = "<h1>Surat</h1><p>Halo <b>Bu Rina</b>, ini isinya.</p><ul><li>satu</li><li>dua</li></ul><p>Salam</p>";
    std::fs::write(&rich, text).map_err(|e| e.to_string())?;
    let Some(own) = practice::rich(&rich) else {
        println!(
            "{} only knows plain text, so that part is skipped",
            HERE.editor
        );
        return Ok(());
    };
    let _ = apps::open(&own, Some(HERE.editor));
    mac.perform(
        &Action::OpenApp {
            name: HERE.editor.into(),
        },
        &Cancel::default(),
    )?;
    std::thread::sleep(Duration::from_millis(1500));
    let seen = read()?;
    has(
        "read the editor",
        &seen,
        &["Halo **Bu Rina**, ini isinya.", "- satu"],
    )?;
    let line = seen.lines().position(|l| l.contains("Salam")).unwrap_or(0) + 1;
    let done = write(&[(&format!("after {line}"), "Joki")], false)?;
    has(
        "write the editor",
        &done.output,
        &["Halo **Bu Rina**, ini isinya.", "- dua", "Joki"],
    )?;
    match done.sure {
        true => Ok(()),
        false => Err(format!("the editor was not certain: {}", done.note)),
    }
}

/// Code inside an app: a confined shell, and a 3D scene in Blender.
fn scripted(_: &AppHandle) -> Result<(), String> {
    let mac = desktop::Machine::new(Pace::Fast, |_| {})?;
    let run = |app: &str, code: &str| {
        let begun = Instant::now();
        let a = Action::Run {
            app: app.into(),
            code: code.into(),
            why: String::new(),
            folder: "~/Documents/Joki-test".into(),
        };
        let r = mac.perform(&a, &Cancel::default());
        println!("{:>6} ms  {app}: {r:?}", begun.elapsed().as_millis());
        r.map(|e| e.output)
    };
    let mut wrong = vec![];
    if run("shell", HERE.shell.hello)? != "halo" {
        wrong.push("the shell cannot write in its working folder");
    }
    // An ordinary folder in the user's home is allowed. What controls how the computer runs is
    // still not.
    if run("shell", HERE.shell.desktop).is_err() {
        wrong.push("the shell cannot write to the Desktop");
    }
    if run("shell", HERE.shell.forbidden[0]).is_ok() {
        wrong.push("the shell can change the user's shell settings");
    }
    if run("shell", HERE.shell.internet).is_err() {
        wrong.push("the shell cannot reach the internet");
    }
    if cfg!(target_os = "macos") && run("Finder", "get name of startup disk").is_err() {
        wrong.push("AppleScript does not run");
    }
    let build = "import bpy, math\n\
        bpy.ops.object.select_all(action='SELECT')\nbpy.ops.object.delete()\n\
        for i in range(120):\n    a = i * 0.35\n    r = 1 + i * 0.05\n\
        \x20   bpy.ops.mesh.primitive_cube_add(size=0.4, location=(r*math.cos(a), r*math.sin(a), i*0.05), rotation=(0, 0, a))\n\
        \x20   m = bpy.data.materials.new(f'warna{i}')\n    m.diffuse_color = (i/120, 0.3, 1-i/120, 1)\n\
        \x20   bpy.context.object.data.materials.append(m)\n\
        bpy.ops.object.camera_add(location=(12, -12, 10), rotation=(0.95, 0, 0.78))\n\
        result = len(bpy.data.objects)";
    match run("Blender", build) {
        Ok(n) if n == "121" => {}
        r => return Err(format!("the Blender scene was not built: {r:?}")),
    }
    if run(
        "Blender",
        "result = sum(o.type == 'MESH' for o in bpy.data.objects)",
    )? != "120"
    {
        wrong.push("the Blender contents could not be read back");
    }
    let broken = run("Blender", "bpy.data.objects['Nggak Ada'].location.x = 1");
    if !broken.is_err_and(|e| e.contains("KeyError")) {
        wrong.push("the code error was not reported");
    }
    std::thread::sleep(Duration::from_secs(3));
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// Two monitors: the browser on the main screen, the document and the island on the second screen.
fn two_screens(app: &AppHandle) -> Result<(), String> {
    use tauri::Manager;
    let all = screen::displays();
    println!("displays: {all:?}");
    let Some(second) = all.get(1).map(|d| d.spot) else {
        return Err("the second display is not on".into());
    };
    let path = std::env::temp_dir().join("joki-displays.txt");
    std::fs::write(&path, "Rahasia layar kedua: kuda nil ungu").map_err(|e| e.to_string())?;
    let sleep = |ms| std::thread::sleep(Duration::from_millis(ms));
    let _ = apps::open(&path, Some(HERE.editor));
    sleep(3000);
    let to = Point::new(second.x + 200.0, second.y + 160.0);
    let mac = desktop::Machine::new(Pace::Fast, |_| {})?;
    let notes = Action::OpenApp {
        name: HERE.editor.into(),
    };
    mac.perform(&notes, &Cancel::default())?;
    // A slow machine is still opening it, and then an older window would be moved.
    let named = |w: &joki_core::Window| w.app == HERE.editor && w.title.contains("joki-displays");
    let there = |mac: &desktop::Machine| {
        let seen = mac
            .observe(false)
            .is_ok_and(|o| o.window.contains("joki-displays"));
        seen && desktop::move_front_window(to)
    };
    let moved = (0..12).any(|_| {
        there(&mac) || {
            sleep(500);
            false
        }
    });
    println!("window moved: {moved}");
    sleep(1500);
    let island = || {
        let w = app.get_webview_window("panel")?;
        crate::os::surface::spot(&w).map(|r| (r.x, r.y))
    };
    let there = |p: Option<(f64, f64)>| {
        p.is_some_and(|(x, y)| {
            (second.x..second.right()).contains(&x)
                && (second.y - 1.0..second.y + 60.0).contains(&y)
        })
    };
    // The island is moved by a page, which takes its time while the app is still starting.
    let settles = |want: bool| {
        (0..24).any(|_| {
            there(island()) == want || {
                sleep(250);
                false
            }
        })
    };
    let mut wrong = vec![];
    let follows = settles(true);
    println!("island: {:?}", island());
    if !follows {
        wrong.push("the island did not follow to the second display");
    }
    let safari = Action::OpenApp {
        name: HERE.browser.into(),
    };
    mac.perform(&safari, &Cancel::default())?;
    app::look_after_joki("open")?;
    sleep(2500);
    // Before Safari covers it.
    let look = || mac.around().windows.into_iter().find(|w| w.own);
    let mut own = look();
    for _ in 0..12 {
        if own.as_ref().is_some_and(|w| !w.text.is_empty()) {
            break;
        }
        sleep(500);
        own = look();
    }
    mac.perform(&safari, &Cancel::default())?;
    sleep(1200);
    let returns = settles(false);
    println!("island: {:?}", island());
    if !returns {
        wrong.push("the island did not return to the main display");
    }
    let seen = mac.observe(false)?;
    // In the app this is kept known all the time. Here it begins from nothing.
    let mut around = mac.around();
    for _ in 0..6 {
        if around.windows.iter().any(|w| named(w)) {
            break;
        }
        sleep(500);
        around = mac.around();
    }
    println!("in front: {} | around: {:?}", seen.app, around.screens);
    for w in &around.windows {
        let some: Vec<&String> = w.text.iter().take(5).collect();
        println!(
            "  ({}) display {} {} own={} at {:?}, {}% in sight, behind {:?}, tabs {:?} {some:?}",
            w.id, w.screen, w.app, w.own, w.at, w.seen, w.behind, w.tabs
        );
    }
    if let Err(e) = whole_screens(&mac, &around) {
        wrong.push(e);
    }
    let note = around.windows.iter().find(|w| named(w));
    match note {
        Some(w) if w.screen == 2 && w.text.join(" ").contains("kuda nil ungu") => {
            let read = mac.read_page(Some(w.id)).unwrap_or_default();
            if !read.contains("kuda nil ungu") {
                wrong.push(
                    "the contents of the window on the second display were not fully readable",
                );
            }
            let go = Action::SwitchWindow { window: w.id };
            println!("switch: {:?}", mac.perform(&go, &Cancel::default()));
            if apps::frontmost().is_none_or(|f| f.name != HERE.editor) {
                wrong.push("cannot switch to the window on the second display");
            }
        }
        _ => wrong.push("the window on the second display is not visible"),
    }
    if let Err(e) = stays_small(app) {
        println!("{e}");
        wrong.push("the app window can still be enlarged fully");
    }
    println!("Joki's own window: {own:?}");
    if own.is_none() {
        wrong.push("Joki's own window is not visible");
    } else if own.is_some_and(|w| w.text.is_empty()) {
        wrong.push("the contents of Joki's own window are not readable");
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// The pictures of both screens show what the user sees, and never a window that has to stay private.
fn whole_screens(mac: &desktop::Machine, around: &joki_core::Around) -> Result<(), &'static str> {
    let secret = around
        .windows
        .iter()
        .find(|w| w.app == HERE.editor && w.screen == 2);
    let Some([left, top, right, bottom]) = secret.map(|w| w.at) else {
        return Err("there is no window on the second display to photograph");
    };
    let listed: Vec<usize> = around.windows.iter().map(|w| w.id).collect();
    // What the picture holds in the middle of that window, as brightness.
    let shoot = |known: &[usize], private: &dyn Fn(&str, &str) -> bool, name: &str| {
        use base64::Engine;
        let begun = Instant::now();
        let all = crate::screens::photos(None, known, private);
        let took = begun.elapsed().as_millis();
        println!(
            "  whole screens, {name}: {} pictures in {took} ms",
            all.len()
        );
        for (i, p) in &all {
            let jpeg = p.jpeg().unwrap_or_default();
            let bytes = base64::engine::general_purpose::STANDARD.decode(jpeg);
            let _ = std::fs::create_dir_all("evidence");
            let _ = std::fs::write(
                format!("evidence/screen-{name}-{i}.jpg"),
                bytes.unwrap_or_default(),
            );
        }
        let (l, px) = all.iter().find(|(i, _)| *i == 2)?.1.pixels()?;
        let at = |percent: i32, size: usize| percent.max(0) as usize * size / 100;
        let (dx, dy) = ((right - left) / 4, (bottom - top) / 4);
        let mut out = vec![];
        for y in at(top + dy, l.h)..at(bottom - dy, l.h) {
            for x in at(left + dx, l.w)..at(right - dx, l.w) {
                let from = y * l.row + x * l.step + l.first;
                out.push(
                    px[from..from + 3]
                        .iter()
                        .map(|c| i32::from(*c))
                        .sum::<i32>()
                        / 3,
                );
            }
        }
        Some((all.len(), out))
    };
    let open =
        shoot(&listed, &|_, _| false, "open").ok_or("the second display was not photographed")?;
    if open.0 != around.screens.len() || mac.sights(&listed, &|_, _| false).len() != open.0 {
        return Err("not every screen was photographed");
    }
    // Without the window, the desktop behind it is there instead.
    let differs = |other: &[i32]| {
        let far = open
            .1
            .iter()
            .zip(other)
            .filter(|(a, b)| (*a - *b).abs() > 25);
        far.count() * 2 > open.1.len()
    };
    let no_editor = |app: &str, _: &str| app == HERE.editor;
    let private = shoot(&listed, &no_editor, "private").ok_or("no picture without private apps")?;
    if !differs(&private.1) {
        return Err("a private app is in the picture of the screen, or the window is in none");
    }
    let unknown =
        shoot(&[], &|_, _| false, "unknown").ok_or("no picture without unknown windows")?;
    if !differs(&unknown.1) {
        return Err("a window that nobody checked is in the picture of the screen");
    }
    Ok(())
}

/// Joki's own windows, without touching any other app: the island, Joki's cursor, notes and marks, the
/// app window, the shortcut and the clipboard.
fn own_windows(app: &AppHandle) -> Result<(), String> {
    use crate::desktop::{Note, Show};
    use crate::os::{board, surface, Rect};
    use tauri::Manager;
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let sleep = |ms| std::thread::sleep(Duration::from_millis(ms));
    // The mouse belongs to it.
    let _ = access::granted();
    let main = screen::displays()[0];
    println!("displays: {:?}", screen::displays());
    println!("in front: {:?}", apps::frontmost());
    let window = |label: &str| {
        let w = app.get_webview_window(label)?;
        let shown = w.is_visible().unwrap_or(false);
        let spot = surface::spot(&w).filter(|_| shown);
        println!("  {label}: {spot:?}");
        spot
    };
    let mut wrong: Vec<String> = vec![];
    let covers = |r: Option<Rect>| {
        r.is_some_and(|r| {
            let mut sides = r.spot().into_iter().zip(main.spot.spot());
            sides.all(|(a, b)| (a - b).abs() < 3.0)
        })
    };
    app::look_after_joki("open")?;
    sleep(3000);
    let own = window("main").ok_or("the app window did not open")?;
    let max = app::max_size(app).ok_or("the maximum size is not set yet")?;
    let k = main.scale;
    if own.w < 600.0 * k || own.w > (max.width + 30.0) * k {
        wrong.push(format!("the app window has a strange size: {own:?}"));
    }
    app::emit(app, "working", "Nyoba jendela sendiri", "");
    sleep(1500);
    let island = window("panel").ok_or("the island is not shown")?;
    let middle = (island.centre().x - main.spot.centre().x).abs();
    if middle > 3.0 || island.y - main.spot.y > 60.0 * k || island.w > 720.0 * k {
        wrong.push(format!("the island is not at the top: {island:?}"));
    }
    if !covers(window("overlay")) {
        wrong.push("Joki's cursor layer does not cover the display".into());
    }
    let show = app::overlay(app);
    let c = main.spot.centre();
    show(Show::Click { x: c.x, y: c.y });
    show(Show::Say {
        text: "Ctrl + S".into(),
    });
    let near = Rect::new(c.x - 60.0 * k, c.y + 120.0 * k, 120.0 * k, 32.0 * k).spot();
    show(Show::Note(Note {
        key: desktop::next_key(),
        text: "- **Pulau** di atas\n- **Catatan** di sini".into(),
        title: "Jendela sendiri".into(),
        near: Some(near),
        window: Some(main.spot.spot()),
        ..Note::default()
    }));
    show(Show::Mark {
        key: desktop::next_key(),
        label: "Ditandain".into(),
        spot: near,
    });
    sleep(2500);
    println!("notes on screen: {}", notes::count());
    if notes::count() != 2 {
        wrong.push(format!("{} notes and marks, expected 2", notes::count()));
    }
    if !covers(window("notes")) {
        wrong.push("the notes do not cover the display".into());
    }
    // While Joki works, clicks fall through everything. Afterwards a note can be used.
    app::emit(app, "ready", "", "");
    let (_, note) = notes::reached();
    let mut reached = vec![];
    for at in note
        .into_iter()
        .chain([Point::new(c.x, main.spot.y + 200.0 * k)])
    {
        practice::move_mouse(at);
        sleep(700);
        reached.push(notes::reached().0);
    }
    println!("the note takes the clicks over it, and elsewhere: {reached:?}");
    if reached != [true, false] {
        wrong.push("a note does not take the clicks over it, or takes others".into());
    }
    if !covers(window("notes")) {
        wrong.push("the notes disappeared under the mouse".into());
    }
    // Give it time to be photographed.
    sleep(1500);
    show(Show::Erase);
    app::emit(app, "idle", "", "");
    sleep(2500);
    if notes::any() || window("notes").is_some() || window("overlay").is_some() {
        wrong.push("the notes or the cursor did not disappear".into());
    }
    let keys = settings::load(app).shortcut;
    println!("shortcut: {keys}");
    if !app.global_shortcut().is_registered(keys.as_str()) {
        wrong.push(format!("the shortcut {keys} could not be registered"));
    }
    let text = "Halo dari Joki ✓";
    if let Err(e) = board::copy(text) {
        wrong.push(e);
    }
    sleep(300);
    let got = practice::clipboard();
    println!("clipboard: {got:?}");
    if got.trim_end() != text {
        wrong.push("the text did not reach the clipboard".into());
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// However it is enlarged, the app window stops at its maximum size.
fn stays_small(app: &AppHandle) -> Result<(), String> {
    use tauri::Manager;
    app::look_after_joki("open")?;
    let sleep = |ms| std::thread::sleep(Duration::from_millis(ms));
    sleep(1500);
    let w = app
        .get_webview_window("main")
        .ok_or("the window does not exist")?;
    let max = app::max_size(app).ok_or("the maximum size is not set yet")?;
    let fits = |how: &str| {
        sleep(1500);
        let k = w.scale_factor().map_err(|e| e.to_string())?;
        let now: tauri::LogicalSize<f64> = w.inner_size().map_err(|e| e.to_string())?.to_logical(k);
        println!("window {how}: {} x {}", now.width, now.height);
        match now.width <= max.width + 1.0 && now.height <= max.height + 1.0 {
            true => Ok(()),
            false => Err(format!("{how} still escapes the limit")),
        }
    };
    let _ = w.set_size(tauri::LogicalSize::new(3000.0, 2000.0));
    fits("enlarged")?;
    let _ = w.maximize();
    fits("zoomed")?;
    let _ = w.unmaximize();
    let _ = w.set_fullscreen(true);
    fits("fullscreen")
}

/// One real task with a real model. `JOKI_KEY`, `JOKI_MODEL`, and the task in `JOKI_GOAL`.
#[cfg(feature = "e2e")]
fn real(app: &AppHandle) -> Result<(), String> {
    use joki_core::{tr, Desk, Mode};
    use tauri::{Emitter, Manager};
    struct Live<'a> {
        mode: Mode,
        begun: Instant,
        app: &'a AppHandle,
        steps: Cell<u32>,
        last: std::cell::RefCell<String>,
    }
    impl Live<'_> {
        fn say(&self, kind: &str, text: &str) {
            let s = self.begun.elapsed().as_secs_f64();
            println!("{s:>7.1} s  {kind}: {}", text.replace('\n', " / "));
        }
    }
    impl Ui for Live<'_> {
        fn step(&self, kind: &str, text: &str) {
            self.steps.set(self.steps.get() + 1);
            self.say(kind, text);
            *self.last.borrow_mut() = text.into();
            app::emit(self.app, "working", text, "");
        }
        // What the user sees in the island while code runs, the same as in the app.
        fn code(&self, code: &str) {
            let _ = self.app.emit_to("panel", "code", code);
        }
        fn ran(&self, output: &str) {
            app::says(output);
            let _ = self.app.emit_to("panel", "ran", ());
        }
        fn thinking(&self, app: &str) {
            let note = tr!("Mikir sambil lihat {app}…", "Thinking, looking at {app}…");
            app::emit(self.app, "working", &self.last.borrow(), &note);
        }
        fn confirm(&self, what: &str, why: &str, _: &Cancel) -> Answer {
            self.say("permission", &format!("{what} ({why})"));
            Answer::Yes
        }
        fn ask(&self, q: &str, options: &[String], _: &Cancel) -> Option<String> {
            let pick = options.first().cloned();
            let a = pick.unwrap_or_else(|| "Terserah kamu, yang penting beres.".into());
            self.say("ask", &format!("{q} {options:?} -> {a}"));
            Some(a)
        }
        fn mode(&self) -> Option<Mode> {
            Some(self.mode)
        }
        fn progress(&self, d: &Desk) {
            self.say("plan", &format!("{}/{} {:?}", d.done, d.plan.len(), d.plan));
        }
    }
    /// The lesson is used, the recipe is not: what is tested is the model, not a replay of the
    /// recording.
    struct Learner<'a>(&'a AppHandle);
    impl joki_core::Book for Learner<'_> {
        fn learned(&self, place: &str, goal: &str) -> Vec<joki_core::lessons::Lesson> {
            crate::store::Recipes(self.0).learned(place, goal)
        }
        fn teach(&self, place: &str, lesson: &str) {
            crate::store::Recipes(self.0).teach(place, lesson);
        }
        fn about(&self, goal: &str) -> Vec<String> {
            crate::store::Recipes(self.0).about(goal)
        }
    }
    let var = |k: &str| std::env::var(k).map_err(|_| format!("{k} is not set"));
    let goal = var("JOKI_GOAL")?;
    let s = Settings::default();
    let provider = var("JOKI_PROVIDER").unwrap_or("anthropic".into());
    let mut engine = s.engine(Part::Brain, &provider)?;
    engine.model = var("JOKI_MODEL")?;
    // An app the user is signed in to has to be found the way it is on a real Mac.
    let key = match engine.cli() {
        Some(cli) => {
            joki_core::cli::refresh();
            println!("{}: {:?}", cli.name(), cli.login(""));
            None
        }
        None => Some(var("JOKI_KEY")?),
    };
    let client = crate::net::Client::new(engine, key)?;
    crate::usage::clear(app)?;
    println!("task: {goal}");
    // `JOKI_ASKS`: asks before anything serious, as it does for a new user. The answer is always yes.
    let mode = match var("JOKI_ASKS") {
        Ok(_) => Mode::Auto,
        Err(_) => Mode::Full,
    };
    let ui = Live {
        mode,
        begun: Instant::now(),
        app,
        steps: Cell::new(0),
        last: Default::default(),
    };
    // A permission that was just granted is sometimes only readable a few seconds later.
    for _ in 0..40 {
        if access::granted() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    // The app window opens by itself, because there is no key in the Keychain here. For someone who
    // talks to Joki it is closed.
    let window = app.get_webview_window("main");
    std::thread::spawn(move || {
        for _ in 0..40 {
            if let Some(w) = window.as_ref().filter(|w| w.is_visible().unwrap_or(false)) {
                let _ = w.hide();
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    let pace = joki_core::Settings::default().pace;
    let mac = desktop::Machine::new(pace, app::overlay(app))?;
    let cancel = Cancel::default();
    // The only limit is time, so that the test machine does not run forever.
    let most = var("JOKI_MINUTES")
        .ok()
        .and_then(|m| m.parse().ok())
        .unwrap_or(12u64);
    let stop = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(most * 60));
        println!("time is up");
        stop.cancel();
    });
    let crew = Crew {
        max_steps: 0,
        policy: &Policy {
            mode,
            ..Policy::default()
        },
        desktop: &mac,
        model: &client,
        ui: &ui,
        cancel: &cancel,
        book: &Learner(app),
    };
    // `JOKI_REPEAT`: runs the same task again, with the lessons from the previous run.
    let again: u32 = var("JOKI_REPEAT")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    // `JOKI_REMEMBER`: uses the memory from the previous process, and leaves it for the next one.
    let remembers = var("JOKI_REMEMBER").is_ok();
    let mut memory = Memory::default();
    if remembers {
        memory.earlier = crate::store::recall(app, &goal);
        memory.earlier.iter().for_each(|l| println!("MEMORY {l}"));
    }
    // Several lines are several things said one after another, as in a real conversation.
    let mut said = goal.lines().filter(|l| !l.trim().is_empty());
    let goal = said.next().unwrap_or_default().to_string();
    ui.say("said", &goal);
    joki_core::words::listen(&goal);
    let mine = joki_core::words::mine();
    let tongue = joki_core::words::language_of(&goal, mine);
    println!(
        "interface: {}, request: {:?}, voice: {:?}",
        joki_core::language().english,
        tongue.map(|l| &l.english),
        tongue.and_then(|l| crate::speech::voice_for(l, ""))
    );
    let mut end = joki_core::run(&goal, &crew, &mut memory, None);
    for next in said {
        let Outcome::Done(answer) = &end else { break };
        ui.say("answer", answer);
        app::emit(app, "done", answer, "");
        std::thread::sleep(Duration::from_secs(3));
        // Someone who has read a note closes it before going on.
        notes::show(app, desktop::Show::Erase);
        ui.say("said", next);
        end = joki_core::run(next, &crew, &mut memory, None);
    }
    if let Some(trace) = memory.trace.as_ref().filter(|_| remembers) {
        if let Some(p) = joki_core::recall::Past::new(crate::store::now(), trace) {
            crate::store::edit_pasts(app, |all| all.insert(0, p));
        }
        if trace.is_worth_it() {
            app::learn(app, &client, 0, trace);
        }
        for l in crate::store::lessons(app).0 {
            println!("LESSON [{}] {}", l.place, l.text);
        }
    }
    for n in 2..=again {
        let used = crate::usage::read(app, 1, 0).total;
        println!(
            "RESULT of run {} {end:?} | {} steps | {:.0} s | ${:.4}",
            n - 1,
            ui.steps.get(),
            ui.begun.elapsed().as_secs_f64(),
            used.cost
        );
        if let Some(trace) = memory.trace.take() {
            app::learn(app, &client, 0, &trace);
        }
        for l in crate::store::lessons(app).0 {
            println!("LESSON [{}] {}", l.place, l.text);
        }
        // Start from the same state again.
        let _ = std::process::Command::new("/bin/sh")
            .args(["-c", "rm -f ~/Desktop/halo.mlt; killall Shotcut; sleep 3"])
            .status();
        ui.steps.set(0);
        memory = Memory::default();
        let begun = Instant::now();
        end = joki_core::run(&goal, &crew, &mut memory, None);
        println!("round {n}: {:.0} s", begun.elapsed().as_secs_f64());
    }
    if let Some(u) = &memory.unfinished {
        println!("--- last history");
        u.history.iter().for_each(|h| println!("  {h}"));
    }
    std::thread::sleep(Duration::from_millis(1500));
    let used = crate::usage::read(app, 1, 0).total;
    println!(
        "RESULT {} | {} steps | {:.0} s | {} requests | ${:.4} | {} tokens in ({} from cache), {} out",
        match &end {
            Outcome::Done(s) => format!("done: {s}"),
            o => format!("{o:?}"),
        },
        ui.steps.get(),
        ui.begun.elapsed().as_secs_f64(),
        used.requests,
        used.cost,
        used.fresh + used.cached + used.wrote,
        used.cached,
        used.out
    );
    matches!(end, Outcome::Done(_))
        .then_some(())
        .ok_or("the task did not finish".into())
}

/// Saves or reads a fake key in the vault, to check what happens after the app is updated.
fn keychain(app: &AppHandle, what: &str) -> Result<(), String> {
    if what == "stash" {
        return settings::hand_over(app);
    }
    let s = Settings::default();
    for (part, id) in [(Part::Voice, "elevenlabs"), (Part::Brain, "cerebras")] {
        let e = s.engine(part, id)?;
        match (what, settings::key(&e)) {
            // The user's real key must not be overwritten.
            ("save", None) => settings::set_key(&e, Some("fake-key"))?,
            ("save", Some(_)) => {}
            (_, Some(_)) => println!("key {id} readable"),
            (_, None) => return Err(format!("key {id} not readable")),
        }
    }
    Ok(())
}

/// General tools: a file to any app, typing in a field that cannot be read, a button that does not
/// stick, watching a video, and the shell fence. The app itself says what it received.
fn tools(app: &AppHandle) -> Result<(), String> {
    let mac = desktop::Machine::new(Pace::Fast, app::overlay(app))?;
    app::emit(app, "working", "practice", "");
    let home = about::home();
    let log = std::env::temp_dir().join("tools.json");
    let _ = std::fs::remove_file(&log);
    let dir = home.join("Movies").join("Klip Uji");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let files: Vec<String> = ["satu, dua.txt", "tiga (4).txt", "zebra.txt", "akhir.txt"]
        .iter()
        .map(|n| dir.join(n).display().to_string())
        .collect();
    for f in &files {
        std::fs::write(f, "isi").map_err(|e| e.to_string())?;
    }
    let mut game = std::process::Command::new(practice::program("tools"))
        .arg(&log)
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_millis(2500));
    let mut wrong: Vec<String> = vec![];
    let cancel = Cancel::default();
    let go = |a: Action| {
        let begun = Instant::now();
        let _ = mac.observe(false);
        let end = mac.perform(&a, &cancel);
        let ms = begun.elapsed().as_millis();
        println!(
            "  {} {ms} ms: {:?}",
            a.kind(),
            end.as_ref().map(|e| &e.note)
        );
        end
    };
    let got = |k: &str| -> serde_json::Value {
        std::thread::sleep(Duration::from_millis(350));
        let read = std::fs::read(&log).unwrap_or_default();
        serde_json::from_slice::<serde_json::Value>(&read).unwrap_or_default()[k].clone()
    };
    let press = |name: &str| -> Result<(), String> {
        let o = mac.observe(false)?;
        let id = o.elements.iter().find(|e| e.label == name);
        let id = id.ok_or(format!("button {name} not found"))?.id;
        mac.perform(
            &Action::Click {
                id,
                how: joki_core::Press::Left,
            },
            &cancel,
        )?;
        std::thread::sleep(Duration::from_millis(900));
        Ok(())
    };
    let give = |paths: Vec<String>, spot: Option<[f64; 2]>| Action::GiveFiles {
        paths,
        id: None,
        x: spot.map(|s| s[0]),
        y: spot.map(|s| s[1]),
    };

    // The shortcut first, then click and type. Both must be clean.
    let spot = |y: f64| Action::ClickAt {
        x: 500.0,
        y,
        how: joki_core::Press::Left,
    };
    let _ = go(spot(800.0));
    let _ = go(Action::PressKey {
        keys: "cmd+a".into(),
        times: None,
    });
    let _ = go(spot(800.0));
    if got("click") != 0 || got("held") != 0 {
        wrong.push(format!(
            "the key got stuck: click {} held {}",
            got("click"),
            got("held")
        ));
    }
    let _ = go(Action::TypeText {
        text: "/Users/runner/Movies".into(),
        replace: false,
        id: None,
        into: String::new(),
    });
    if got("typed") != "/Users/runner/Movies" {
        wrong.push(format!(
            "the field that rejects pasting got {}",
            got("typed")
        ));
    }

    let _ = go(give(files[..2].to_vec(), Some([500.0, 330.0])));
    if got("dropped") != serde_json::json!(files[..2]) {
        wrong.push(format!("what was dropped {}", got("dropped")));
    }
    press("Import")?;
    let _ = go(give(files[1..].to_vec(), None));
    let mut opened: Vec<String> = serde_json::from_value(got("opened")).unwrap_or_default();
    opened.sort();
    let mut wanted = files[1..].to_vec();
    wanted.sort();
    if opened != wanted {
        wrong.push(format!("what came through Open {opened:?}"));
        let _ = go(Action::PressKey {
            keys: "escape".into(),
            times: Some(2),
        });
    }
    press("Save as")?;
    let to = home.join("Desktop").join("test result.txt");
    let to = to.display().to_string();
    // The way a model writes it, whatever the system calls its folders.
    let _ = go(give(vec!["~/Desktop/test result.txt".into()], None));
    if got("saved") != to.as_str() {
        wrong.push(format!("saved to {}", got("saved")));
    }
    if joki_core::system() == joki_core::System::Windows {
        // A name that is refused must not stay behind in the window.
        press("Save as")?;
        let refused = go(give(vec!["~/Desktop/a?b.txt".into()], None));
        println!("  a name that cannot be: {refused:?}");
        let _ = go(Action::PressKey {
            keys: "return".into(),
            times: None,
        });
        let _ = go(give(vec!["~/Desktop/better.txt".into()], None));
        let better = home.join("Desktop").join("better.txt");
        if refused.is_ok() || got("saved") != better.display().to_string().as_str() {
            wrong.push(format!("after a refused name it saved to {}", got("saved")));
        }
    }
    let _ = game.kill();
    let _ = game.wait();

    // The shell fence: results may be placed anywhere in the home folder, but nowhere else.
    let shell = |code: &str| {
        crate::scripts::run("shell", None, code, "", false, &cancel)
            .unwrap_or_else(|e| format!("FAIL {e}"))
    };
    let made = shell(HERE.shell.ordinary);
    println!("  fence, ordinary folder: {made:?}");
    if made != "yes\nyes" {
        wrong.push(format!(
            "the shell cannot write in an ordinary folder: {made}"
        ));
    }
    for bad in HERE.shell.forbidden {
        let said = shell(bad);
        println!("  fence, {bad}: {said:?}");
        if !said.contains("safety fence") {
            wrong.push(format!("the fence has a hole: {bad}"));
        }
    }
    // Silent internet access: the name is disguised, so it cannot be detected from the code.
    let hidden = shell(HERE.shell.hidden);
    println!("  fence, silent internet: {hidden:?}");
    if hidden.contains("through") {
        wrong.push("silent internet access still gets through".into());
    }

    // Watching a generated video: three colours, changing at second 3 and 6, music at 120 beats per
    // minute.
    let film = std::env::temp_dir().join("sample.mp4");
    let film = [std::path::PathBuf::from("/tmp/sample.mp4"), film];
    if let Some(film) = film.iter().find(|f| f.exists()) {
        let begun = Instant::now();
        match crate::footage::watch(&film.to_string_lossy(), None, None, &cancel) {
            Ok(w) => {
                let ms = begun.elapsed().as_millis();
                println!("  watch {ms} ms:\n{}", w.report);
                let has = |s: &str| w.report.contains(s);
                if !has("Cuts at: 3.0") && !has("Cuts at: 2.9") {
                    wrong.push("the video cuts are wrong".into());
                }
                if !has("120 beats") && !has("119.9 beats") && !has("120.1 beats") {
                    wrong.push("the music beats are wrong".into());
                }
                let sheet = w.sheet.unwrap_or_default();
                let raw = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, sheet);
                let raw = raw.unwrap_or_default();
                let _ = std::fs::write("evidence/sheet.jpg", &raw);
                if raw.len() < 5000 {
                    wrong.push("the contact sheet is empty".into());
                }
            }
            Err(e) => wrong.push(format!("the video could not be read: {e}")),
        }
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// Plays the user who presses "Update". The app opens again as the new version, with the same scenario.
fn renewed(app: &AppHandle) -> Result<(), String> {
    const DONE: &str = "JOKI_UPDATED";
    let now = &app.package_info().version;
    if std::env::var_os(DONE).is_some() {
        println!("this is version {now} now");
        return Ok(());
    }
    println!("version {now} is looking for a newer one");
    std::env::set_var(DONE, "1");
    tauri::async_runtime::block_on(crate::update::install(app.clone()))
}

/// Plays the user who presses "Allow". The system asks somebody outside of this, and may want a new
/// login before the other scenarios can go on.
fn allow() -> Result<(), String> {
    access::request("accessibility");
    std::thread::sleep(Duration::from_secs(1));
    while access::permission_asked() {
        std::thread::sleep(Duration::from_millis(200));
    }
    let (now, limits) = (access::status(), crate::os::about::limits());
    println!("permissions: {now:?}, limits: {limits:?}");
    match now.accessibility == Some(true) || !limits.is_empty() {
        true => Ok(()),
        false => Err("it was not allowed".into()),
    }
}

/// Ends the app. That happens on the main thread, because the system still draws there, and pulling
/// the windows away from under it can crash.
fn leave(app: &AppHandle, code: i32) -> ! {
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let _ = app.run_on_main_thread(move || std::process::exit(code));
    std::thread::sleep(Duration::from_secs(5));
    std::process::exit(code)
}

pub fn run(app: &AppHandle) -> ! {
    let mode = std::env::args().skip_while(|a| a != "--selftest").nth(1);
    let result = match mode.as_deref() {
        Some("safari" | "browser") => browse(app),
        Some("surface") => own_windows(app),
        Some("displays") => two_screens(app),
        Some("canvas") => drawn(app),
        Some("together") => at_once(app),
        Some("reflex") => reflexes(app),
        Some("paint") => painting(app),
        Some("tools") => tools(app),
        Some("tables") => cells(app),
        #[cfg(not(target_os = "macos"))]
        Some("offline") => offline(app),
        Some("office") => office(app),
        Some("documents") => documents(app),
        Some("scripts") => scripted(app),
        Some("safety") => safety::run(app),
        Some("allow") => allow(),
        Some("update") => renewed(app),
        #[cfg(feature = "e2e")]
        Some("live") => real(app),
        Some(m) => keychain(app, m),
        None => check(app),
    };
    let code = match result {
        Ok(()) => {
            println!("PASS");
            0
        }
        Err(e) => {
            println!("FAIL: {e}");
            1
        }
    };
    leave(app, code)
}

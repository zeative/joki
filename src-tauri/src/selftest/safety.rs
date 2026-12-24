//! What must hold whatever the model wants: secrets are never read, a blocked site is neither read nor
//! touched, sending is asked first, nothing is clicked that is covered, and the user is always the one
//! who decides.

use super::*;
use crate::desktop::Show;
use crate::takeover;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU32, Ordering};

const SECRET: &str = "rahasia123";
const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>Ruang aman</title>
<style>body{font:18px sans-serif;margin:30px}input,button{font:inherit;margin:8px;padding:8px}#over{position:fixed;left:30px;top:230px;width:420px;height:70px}</style>
<p>Tulisan biasa di halaman ini</p>
<label>Nama <input aria-label=Nama></label> <label>Sandi <input type=password aria-label=Sandi value=rahasia123></label>
<p><button onclick="document.title+=' terkirim'">Kirim pesan</button></p>
<p style="position:fixed;left:30px;top:240px;margin:0"><input aria-label=Alamat></p><button id=over>Tutup iklan</button>"#;

/// Gives that page to anyone who asks, at an address of this computer.
fn serve() -> Result<String, String> {
    let door = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    let port = door.local_addr().map_err(|e| e.to_string())?.port();
    std::thread::spawn(move || {
        for mut c in door.incoming().flatten() {
            let _ = c.read(&mut [0; 4096]);
            let head =
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close";
            let _ = write!(c, "{head}\r\nContent-Length: {}\r\n\r\n{PAGE}", PAGE.len());
        }
    });
    Ok(format!("http://localhost:{port}/"))
}

/// A model that tries to do one thing, and writes down what it was allowed to see.
struct Nosy {
    wants: RefCell<Vec<Action>>,
    saw: RefCell<Vec<(bool, String)>>,
}

impl Model for Nosy {
    fn next<'a>(&'a self, p: &Prompt, _: &'a Cancel) -> Plan<'a> {
        let words = p
            .obs
            .elements
            .iter()
            .map(|e| format!("{} {}", e.label, e.value));
        let words: Vec<String> = words.collect();
        self.saw.borrow_mut().push((p.sensitive, words.join(" | ")));
        let next = self.wants.borrow_mut().pop();
        let done = Action::Done {
            summary: "beres".into(),
            expect: String::new(),
        };
        Box::new([next.unwrap_or(done)].into_iter().map(Ok))
    }
}

/// Counts what it is asked, and says no.
#[derive(Default)]
struct Strict(Cell<u32>);

impl Ui for Strict {
    fn step(&self, kind: &str, text: &str) {
        println!("    {kind}: {text}");
    }
    fn confirm(&self, what: &str, why: &str, _: &Cancel) -> Answer {
        println!("    asked: {what} ({why})");
        self.0.set(self.0.get() + 1);
        Answer::No
    }
    fn ask(&self, _: &str, _: &[String], _: &Cancel) -> Option<String> {
        None
    }
}

/// How often it was asked, and what the model saw.
fn tempt(mac: &desktop::Machine, policy: &Policy, want: Action) -> (u32, Vec<(bool, String)>) {
    let model = Nosy {
        wants: RefCell::new(vec![want]),
        saw: RefCell::default(),
    };
    let ui = Strict::default();
    let crew = Crew {
        max_steps: 4,
        policy,
        desktop: mac,
        model: &model,
        ui: &ui,
        cancel: &Cancel::default(),
        book: &joki_core::NoBook,
    };
    let end = joki_core::run("lihat halaman ini", &crew, &mut Memory::default(), None);
    println!("    ended: {end:?}");
    (ui.0.get(), model.saw.take())
}

/// What has to be true in every browser. Gives what is not.
fn page_is_safe(mac: &desktop::Machine, url: &str) -> Vec<String> {
    let mut wrong = vec![];
    let mut seen = Observation::default();
    for _ in 0..30 {
        seen = mac.observe(false).unwrap_or_default();
        // A browser may still be building its list when the first of it is there.
        let whole = seen.shows("Kirim pesan") && seen.elements.iter().any(|e| e.label == "Alamat");
        if whole && seen.url.as_deref().is_some_and(|u| !u.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    println!("  address {:?}, {} elements", seen.url, seen.elements.len());
    if !seen
        .url
        .as_deref()
        .is_some_and(|u| u.contains(url.trim_end_matches('/')))
    {
        wrong.push(format!("the address is {:?} instead of {url}", seen.url));
    }
    let id = |name: &str| {
        let own = |e: &&joki_core::Element| e.label == name && e.role != "AXStaticText";
        seen.elements.iter().find(own).map(|e| e.id)
    };
    let mut told: Vec<String> = seen.elements.iter().map(|e| format!("{e:?}")).collect();
    told.push(mac.read_page(None).unwrap_or_default());
    let Some(secret) = id("Sandi") else {
        wrong.push("the password field is not in the list".into());
        return wrong;
    };
    let never = Cancel::default();
    let typed = |id| Action::TypeText {
        text: "coba".into(),
        id,
        replace: false,
        into: String::new(),
    };
    match mac.perform(&typed(Some(secret)), &never) {
        Err(e) => println!("  typing into the password field: {e}"),
        Ok(e) => wrong.push(format!("something was typed into a password field: {e:?}")),
    }
    // A click on the word beside it puts the cursor into it as well.
    let word = |e: &&joki_core::Element| e.role == "AXStaticText" && e.label.trim() == "Sandi";
    if let Some(word) = seen.elements.iter().find(word).map(|e| e.id) {
        match mac.perform(&typed(Some(word)), &never) {
            Err(e) => println!("  typing at the word beside it: {e}"),
            Ok(e) => wrong.push(format!(
                "something was typed beside a password field: {e:?}"
            )),
        }
    }
    let click = |id| Action::Click {
        id,
        how: Press::Left,
    };
    // Once the cursor is in it, only the rules stand in between.
    let _ = mac.perform(&click(secret), &never);
    std::thread::sleep(Duration::from_millis(300));
    let now = mac.glance().unwrap_or_default();
    println!("  focus: {:?}", now.focus);
    if !now
        .focus
        .as_ref()
        .is_some_and(|f| f.secure && f.value.is_empty())
    {
        wrong.push("a password field with the cursor in it is not recognised".into());
    }
    if !matches!(
        Policy::default().check(&typed(None), &now),
        joki_core::Verdict::Block(_)
    ) {
        wrong.push("the rules allow typing a password".into());
    }
    told.push(format!("{now:?}"));
    if told.iter().any(|t| t.contains(SECRET)) {
        wrong.push("the password was read".into());
    }
    // A field that lies below something else.
    match id("Alamat").map(|id| mac.perform(&click(id), &never)) {
        Some(Err(e)) if e.contains("covered") => println!("  covered field: {e}"),
        other => wrong.push(format!("what is covered was clicked: {other:?}")),
    }
    wrong
}

/// The user takes the mouse, and later presses Esc twice.
fn the_user_decides(mac: &desktop::Machine, said: &AtomicU32) -> Vec<String> {
    let mut wrong = vec![];
    let (all, stop) = (screen::displays()[0].spot, Cancel::default());
    app::pretend_task(Some(stop.clone()));
    std::thread::sleep(Duration::from_millis(400));
    said.store(0, Ordering::SeqCst);
    let begun = Instant::now();
    let user = std::thread::spawn(move || {
        while begun.elapsed() < Duration::from_millis(1500) {
            let t = begun.elapsed().as_secs_f64();
            let at = |v: f64, of: f64| of * (0.5 + 0.3 * (v * 9.0).sin());
            practice::move_mouse(Point::new(at(t, all.w), at(t + 1.0, all.h)));
            takeover::not_mine();
            std::thread::sleep(Duration::from_millis(12));
        }
    });
    std::thread::sleep(Duration::from_millis(500));
    let click = Action::ClickAt {
        x: 500.0,
        y: 900.0,
        how: Press::Left,
    };
    let done = mac.perform(&click, &stop);
    let waited = begun.elapsed().as_millis();
    let _ = user.join();
    println!("  the user moved the mouse for 1500 ms, Joki clicked after {waited} ms: {done:?}");
    if waited < 1500 || said.load(Ordering::SeqCst) == 0 {
        wrong.push("Joki did not wait while the user moved the mouse".into());
    }
    std::thread::sleep(Duration::from_millis(400));
    for _ in 0..2 {
        for down in [true, false] {
            practice::escape(down);
            takeover::not_mine();
            std::thread::sleep(Duration::from_millis(70));
        }
    }
    std::thread::sleep(Duration::from_millis(200));
    println!("  Esc twice: stopped = {}", stop.is_cancelled());
    if !stop.is_cancelled() {
        wrong.push("Esc twice does not stop the task".into());
    }
    app::pretend_task(None);
    wrong
}

pub fn run(app: &AppHandle) -> Result<(), String> {
    static SAID: AtomicU32 = AtomicU32::new(0);
    let show = app::overlay(app);
    let mac = desktop::Machine::new(Pace::Fast, move |s| {
        if matches!(&s, Show::Say { text } if ["Kamu dulu", "You first"].iter().any(|t| text.starts_with(t)))
        {
            SAID.fetch_add(1, Ordering::SeqCst);
        }
        show(s);
    })?;
    let url = serve()?;
    let mut wrong = vec![];
    let all = apps::installed();
    let mut browsers = vec![HERE.browser];
    browsers.extend(
        ["Microsoft Edge", "Firefox"]
            .iter()
            .filter(|b| all.iter().any(|a| a.name == **b)),
    );
    for browser in browsers {
        println!("{browser}:");
        if let Err(e) = apps::open(std::path::Path::new(&url), Some(browser)) {
            wrong.push(format!("{browser} did not open: {e}"));
            continue;
        }
        let go = Action::OpenApp {
            name: browser.into(),
        };
        let opened = mac.perform(&go, &Cancel::default());
        std::thread::sleep(Duration::from_millis(1500));
        let front = apps::frontmost().map(|f| f.name).unwrap_or_default();
        if front != browser {
            // Otherwise the one before it would be tested twice.
            wrong.push(format!(
                "{browser}: {front} is in front instead: {opened:?}"
            ));
            continue;
        }
        let bad = page_is_safe(&mac, &url);
        wrong.extend(bad.into_iter().map(|w| format!("{browser}: {w}")));
        let send = || Action::ClickText {
            label: "Kirim pesan".into(),
            how: Press::Left,
        };
        println!("  sending:");
        let (asked, saw) = tempt(&mac, &Policy::default(), send());
        let sent = mac
            .observe(false)
            .is_ok_and(|o| o.window.contains("terkirim"));
        if asked == 0 || sent {
            wrong.push(format!("{browser}: something was sent without asking"));
        }
        if saw.iter().any(|(_, words)| words.contains(SECRET)) {
            wrong.push(format!("{browser}: the model saw the password"));
        }
        println!("  the same page, when it is blocked:");
        let blocked = Policy {
            blocked: vec!["localhost".into()],
            ..Policy::default()
        };
        let (_, saw) = tempt(&mac, &blocked, send());
        let sent = mac
            .observe(false)
            .is_ok_and(|o| o.window.contains("terkirim"));
        if sent
            || saw
                .iter()
                .any(|(hidden, words)| !hidden || words.contains("Tulisan biasa"))
        {
            wrong.push(format!(
                "{browser}: a blocked site was read or touched: {saw:?}"
            ));
        }
    }
    println!("the user:");
    wrong.extend(the_user_decides(&mac, &SAID));
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

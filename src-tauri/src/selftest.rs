//! `joki --selftest`: jalanin tugas kecil di Mac asli dengan model tiruan, dipakai di CI.
//! Isinya tetap, jadi nggak bisa dipakai buat nyuruh Joki hal lain.

use crate::{access, app, desktop};
use joki_core::{
    Action, Answer, Cancel, Crew, Desktop, Memory, Model, Observation, Outcome, Pace, Plan, Policy,
    Press, Prompt, Ui,
};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use tauri::AppHandle;

const TEXT: &str = "Halo dari Joki, ditulis tanpa disentuh.";

struct Script(RefCell<Vec<Vec<Action>>>);

impl Model for Script {
    fn next<'a>(&'a self, p: &Prompt, _: &'a Cancel) -> Plan<'a> {
        println!(
            "  model ditanya, layar: {} ({} elemen)",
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
        if kind == "click" && text.contains("Delete") {
            self.2.set(true);
        }
        app::emit(self.1, "working", text, "");
    }
    fn confirm(&self, what: &str, why: &str, _: &Cancel) -> Answer {
        println!(
            "  {:>5} ms  izin: {what} ({why})",
            self.0.elapsed().as_millis()
        );
        app::emit(self.1, "confirm", what, why);
        // Kasih waktu buat difoto.
        std::thread::sleep(Duration::from_millis(1500));
        Answer::Yes
    }
    fn ask(&self, _: &str, _: &Cancel) -> Option<String> {
        None
    }
}

fn task(
    app: &AppHandle,
    pace: Pace,
    goal: &str,
    plan: Vec<Vec<Action>>,
) -> Result<(Outcome, bool), String> {
    println!("tugas: {goal}");
    let begun = Instant::now();
    let mac = desktop::Mac::new(pace, app::overlay(app))?;
    let script = Script(RefCell::new(plan));
    let log = Log(begun, app, Cell::new(false));
    let crew = Crew {
        max_steps: 20,
        policy: &Policy::default(),
        desktop: &mac,
        model: &script,
        ui: &log,
        cancel: &Cancel::default(),
    };
    let end = joki_core::run(goal, &crew, &mut Memory::default(), None);
    println!("  {:>5} ms  selesai: {end:?}", begun.elapsed().as_millis());
    Ok((end, log.2.get()))
}

fn check(app: &AppHandle) -> Result<(), String> {
    println!(
        "izin: {}",
        serde_json::to_string(&access::status()).unwrap_or_default()
    );
    if !desktop::accessibility_granted(false) {
        return Err("Accessibility belum aktif di mesin ini.".into());
    }
    let opened = task(app, Pace::Fast, "buka TextEdit", vec![])?;
    if !matches!(opened.0, Outcome::Done(_)) {
        return Err("TextEdit nggak kebuka lewat jalur instan.".into());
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
                    name: "TextEdit".into(),
                },
                key("cmd+n"),
                Action::TypeText { text: TEXT.into() },
            ],
            vec![Action::Done {
                summary: "beres".into(),
            }],
        ],
    )?;
    if !matches!(written.0, Outcome::Done(_)) {
        return Err("Rangkaian tugasnya nggak selesai.".into());
    }
    let mac = desktop::Mac::new(Pace::Fast, |_| {})?;
    let mut times = vec![];
    let mut seen = Observation::default();
    for _ in 0..10 {
        let t = Instant::now();
        seen = mac.observe(false)?;
        times.push(t.elapsed().as_micros() as f64 / 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "baca layar: median {:.1} ms, {} elemen",
        times[5],
        seen.elements.len()
    );
    let value = seen.focus.map(|f| f.value).unwrap_or_default();
    println!("isi dokumen: {value:?}");
    if !value.contains(TEXT) {
        return Err("Teksnya nggak masuk ke dokumen.".into());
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
                    label: "Delete".into(),
                    how: Press::Left,
                },
            ],
            vec![Action::Done {
                summary: "beres".into(),
            }],
        ],
    )?;
    let after = mac.observe(false)?.window;
    println!("jendela: {title:?} jadi {after:?}");
    if !closed.1 {
        return Err("App-nya nggak nanya simpan, berarti teksnya bisa hilang diam-diam.".into());
    }
    let kept = std::process::Command::new("/usr/bin/pbpaste").output();
    let kept = kept.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    println!("clipboard: {kept:?}");
    if kept.as_deref().unwrap_or_default() != "punya user" {
        return Err("Clipboard user nggak balik.".into());
    }
    if matches!(closed.0, Outcome::Done(_)) && after != title {
        Ok(())
    } else {
        Err("Dokumennya nggak ketutup.".into())
    }
}

pub fn run(app: &AppHandle) -> ! {
    let code = match check(app) {
        Ok(()) => {
            println!("LOLOS");
            0
        }
        Err(e) => {
            println!("GAGAL: {e}");
            1
        }
    };
    std::process::exit(code)
}

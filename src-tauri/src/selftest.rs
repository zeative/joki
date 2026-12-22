//! `joki --selftest`: jalanin tugas kecil di Mac asli dengan model tiruan, dipakai di CI.
//! Isinya tetap, jadi nggak bisa dipakai buat nyuruh Joki hal lain.

use crate::{access, desktop};
use joki_core::{
    Action, Cancel, Desktop, Model, Observation, Outcome, Pace, Policy, Prompt, Reply, Ui,
};
use std::cell::RefCell;
use std::time::Instant;

const TEXT: &str = "Halo dari Joki, ditulis tanpa disentuh.";

struct Script(RefCell<Vec<Vec<Action>>>);

impl Model for Script {
    fn next(&self, p: &Prompt, _: &Cancel) -> Reply {
        println!(
            "  model ditanya, layar: {} ({} elemen)",
            p.obs.app,
            p.obs.elements.len()
        );
        for h in p.history {
            println!("    {h}");
        }
        let mut plan = self.0.borrow_mut();
        Ok(if plan.is_empty() {
            Err("skripnya habis".into())
        } else {
            Ok(plan.remove(0))
        })
    }
}

struct Log(Instant);

impl Ui for Log {
    fn step(&self, kind: &str, text: &str) {
        println!("  {:>5} ms  {kind}: {text}", self.0.elapsed().as_millis());
    }
    fn confirm(&self, what: &str, why: &str, _: &Cancel) -> bool {
        println!(
            "  {:>5} ms  izin: {what} ({why})",
            self.0.elapsed().as_millis()
        );
        true
    }
    fn ask(&self, _: &str, _: &Cancel) -> Option<String> {
        None
    }
}

fn task(goal: &str, plan: Vec<Vec<Action>>) -> Result<Outcome, String> {
    println!("tugas: {goal}");
    let begun = Instant::now();
    let mac = desktop::Mac::new(Pace::Fast)?;
    let script = Script(RefCell::new(plan));
    let log = Log(begun);
    let end = joki_core::run(
        goal,
        20,
        &Policy::default(),
        &mac,
        &script,
        &log,
        &Cancel::default(),
    );
    println!("  {:>5} ms  selesai: {end:?}", begun.elapsed().as_millis());
    Ok(end)
}

fn check() -> Result<(), String> {
    println!(
        "izin: {}",
        serde_json::to_string(&access::status()).unwrap_or_default()
    );
    if !desktop::accessibility_granted(false) {
        return Err("Accessibility belum aktif di mesin ini.".into());
    }
    let opened = task("buka TextEdit", vec![])?;
    if !matches!(opened, Outcome::Done(_)) {
        return Err("TextEdit nggak kebuka lewat jalur instan.".into());
    }
    let key = |k: &str| Action::PressKey { keys: k.into() };
    let written = task(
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
    if !matches!(written, Outcome::Done(_)) {
        return Err("Rangkaian tugasnya nggak selesai.".into());
    }
    let mac = desktop::Mac::new(Pace::Fast)?;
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
    if value.contains(TEXT) {
        Ok(())
    } else {
        Err("Teksnya nggak masuk ke dokumen.".into())
    }
}

pub fn run() -> ! {
    let code = match check() {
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

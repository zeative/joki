//! Catatan dan tanda di layar. Jendelanya selayar penuh dan tembus klik, kecuali tepat di atas
//! catatannya, jadi app di bawahnya tetap bisa dipakai seperti biasa.

use crate::desktop::{self, display_at, mouse_position, Note, Show, Spot};
use crate::island;
use objc2_core_foundation::CGPoint;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const WINDOW: &str = "notes";
/// Nomor catatan yang isinya pilihan jawaban. Cuma ada satu.
const ASKING: u64 = 0;

/// Letak catatan di dalam jendela, dikirim dari tampilannya.
static SPOTS: Mutex<Vec<Spot>> = Mutex::new(vec![]);
/// Layar yang lagi ditutupi jendelanya.
static SCREEN: Mutex<Spot> = Mutex::new([0.0; 4]);
static WATCHING: AtomicBool = AtomicBool::new(false);
static SHOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// Ke mana pilihan yang diklik dikirim.
static ANSWER: Mutex<Option<Sender<Result<String, String>>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Serialize)]
struct Place {
    key: u64,
    spot: Option<Spot>,
}

/// Ada catatan atau tanda yang lagi tampil.
pub fn any() -> bool {
    WATCHING.load(Ordering::SeqCst)
}

/// Banyaknya catatan dan tanda yang sudah kepasang di layar.
pub fn count() -> usize {
    lock(&SPOTS).len()
}

fn centre(s: &Spot) -> CGPoint {
    CGPoint {
        x: s[0] + s[2] / 2.0,
        y: s[1] + s[3] / 2.0,
    }
}

/// Tampilkan catatan atau tanda. Koordinatnya koordinat layar.
pub fn show(app: &AppHandle, mut s: Show) {
    let at = match &s {
        Show::Note(n) => n.near.or(n.window).as_ref().map(centre),
        Show::Mark { spot, .. } => Some(centre(spot)),
        _ => None,
    };
    if matches!(s, Show::Erase) {
        desktop::unmark();
        let _ = app.emit_to(WINDOW, "note", s);
        return;
    }
    let d = display_at(at.unwrap_or_else(mouse_position));
    let screen = [d.origin.x, d.origin.y, d.size.width, d.size.height];
    let moved = std::mem::replace(&mut *lock(&SCREEN), screen) != screen;
    if moved {
        // Catatan di monitor lain nggak bisa ikut, jadi dilepas.
        let _ = app.emit_to(WINDOW, "note", Show::Erase);
    }
    let local = |s: &mut Spot| {
        s[0] -= screen[0];
        s[1] -= screen[1];
    };
    match &mut s {
        Show::Note(n) => {
            n.near.iter_mut().for_each(local);
            n.window.iter_mut().for_each(local);
            for b in &mut n.blocks {
                b[0] -= screen[0];
                b[1] -= screen[1];
            }
        }
        Show::Mark { spot, .. } => local(spot),
        _ => {}
    }
    *lock(&SHOWN_AT) = Some(Instant::now());
    island::cover(app, WINDOW, screen);
    let _ = app.emit_to(WINDOW, "note", s);
    if !WATCHING.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::spawn(move || watch(&app));
    }
}

/// Selama ada catatan: klik cuma ditangkap di atasnya, dan tandanya ngikutin elemennya.
fn watch(app: &AppHandle) {
    let Some(w) = app.get_webview_window(WINDOW) else {
        return;
    };
    let mut caught = false;
    let mut last: Vec<(u64, Option<Spot>)> = vec![];
    for tick in 0u64.. {
        std::thread::sleep(Duration::from_millis(30));
        let screen = *lock(&SCREEN);
        let spots = lock(&SPOTS).clone();
        // Tampilannya butuh waktu sebentar buat ngukur catatan yang baru.
        let fresh = lock(&SHOWN_AT).is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        if spots.is_empty() && !fresh {
            break;
        }
        let p = mouse_position();
        let (x, y) = (p.x - screen[0], p.y - screen[1]);
        let inside = |s: &Spot| x >= s[0] && y >= s[1] && x < s[0] + s[2] && y < s[1] + s[3];
        // Selama Joki yang megang kursor, kliknya harus sampai ke app di bawahnya.
        let over = !island::riding() && spots.iter().any(inside);
        if over != caught {
            caught = over;
            let _ = w.set_ignore_cursor_events(!over);
        }
        if tick % 4 != 0 {
            continue;
        }
        let now = objc2::rc::autoreleasepool(|_| desktop::marks());
        if now != last {
            let places: Vec<Place> = now
                .iter()
                .map(|(key, spot)| Place {
                    key: *key,
                    spot: spot.map(|s| [s[0] - screen[0], s[1] - screen[1], s[2], s[3]]),
                })
                .collect();
            let _ = app.emit_to(WINDOW, "marks", places);
            last = now;
        }
    }
    desktop::unmark();
    let _ = w.set_ignore_cursor_events(true);
    island::uncover(app, WINDOW);
    WATCHING.store(false, Ordering::SeqCst);
}

/// Tulis pilihan jawaban di layar.
pub fn ask(app: &AppHandle, question: &str, options: &[String]) {
    let about = format!("{question} {}", options.join(" "));
    let place = desktop::Mac::new(joki_core::Pace::Normal, |_| {});
    let note = Note {
        key: ASKING,
        title: question.into(),
        choices: options.to_vec(),
        ..place
            .map(|m| m.note_about(&about, None))
            .unwrap_or_default()
    };
    show(app, Show::Note(note));
}

/// Pilihan yang diklik dikirim ke sini.
pub fn listen(to: Sender<Result<String, String>>) {
    *lock(&ANSWER) = Some(to);
}

/// Jawaban yang kepanjangan buat diucapkan, ditulis di dekat yang dibahas.
pub fn write(app: &AppHandle, text: String) {
    let place = desktop::Mac::new(joki_core::Pace::Normal, |_| {});
    let blank = place.map(|m| m.note_about(&text, None));
    let blank = blank.unwrap_or_else(|_| Note {
        key: desktop::next_key(),
        ..Default::default()
    });
    show(app, Show::Note(Note { text, ..blank }));
}

/// Pertanyaannya sudah dijawab.
pub fn answered(app: &AppHandle) {
    *lock(&ANSWER) = None;
    let _ = app.emit_to(WINDOW, "answered", ASKING);
}

/// Letak semua yang bisa diklik. Kosong berarti nggak ada catatan lagi.
#[tauri::command]
pub fn hold_notes(spots: Vec<Spot>) {
    *lock(&SPOTS) = spots;
}

#[tauri::command]
pub fn answer(text: String) {
    if let Some(tx) = lock(&ANSWER).take() {
        crate::app::silence();
        let _ = tx.send(Ok(text));
    }
}

#[tauri::command]
pub fn copy_note(text: String) {
    desktop::copy(&text);
}

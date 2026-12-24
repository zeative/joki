//! Notes and marks on the screen. The window covers the full screen and is click-through, except
//! right over the notes, so the apps underneath can still be used as usual.

use crate::desktop::{self, Note, Show, Spot};
use crate::island;
use crate::os::{about, board, input, screen, surface, Display, Point, Rect};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const WINDOW: &str = "notes";
/// The number of the note whose content is answer choices. There is only one.
const ASKING: u64 = 0;

/// The position of the notes inside the window in CSS pixels, sent from the view.
static SPOTS: Mutex<Vec<Spot>> = Mutex::new(vec![]);
/// The screen currently covered by the window.
static SCREEN: Mutex<Display> = Mutex::new(Display {
    spot: Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    },
    scale: 1.0,
});
static WATCHING: AtomicBool = AtomicBool::new(false);
/// The mouse is over a note, so the window takes the clicks.
static CAUGHT: AtomicBool = AtomicBool::new(false);
static SHOWN_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// The view was given a note or a mark, and has not said yet where it is.
static AWAITED: AtomicBool = AtomicBool::new(false);
/// Where the clicked choice is sent.
static ANSWER: Mutex<Option<Sender<Result<String, String>>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Serialize)]
struct Place {
    key: u64,
    spot: Option<Spot>,
}

/// There is a note or mark currently shown.
pub fn any() -> bool {
    WATCHING.load(Ordering::SeqCst)
}

/// The number of notes and marks already placed on the screen.
pub fn count() -> usize {
    lock(&SPOTS).len()
}

/// Whether clicks currently reach a note, and the middle of the first one on the screen. Used only by
/// tests.
pub fn reached() -> (bool, Option<Point>) {
    let screen = *lock(&SCREEN);
    let first = lock(&SPOTS).iter().find(|s| s[2] > 0.0).map(centre);
    let first = first.map(|p| {
        let k = screen.scale;
        Point::new(screen.spot.x + p.x * k, screen.spot.y + p.y * k)
    });
    (CAUGHT.load(Ordering::SeqCst), first)
}

fn centre(s: &Spot) -> Point {
    Rect::new(s[0], s[1], s[2], s[3]).centre()
}

/// From the whole screen to the inside of the window that covers this display.
fn inside(d: &Display, s: &Spot) -> Spot {
    let k = d.scale;
    [
        (s[0] - d.spot.x) / k,
        (s[1] - d.spot.y) / k,
        s[2] / k,
        s[3] / k,
    ]
}

/// Shows a note or mark. The coordinates are screen coordinates.
pub fn show(app: &AppHandle, mut s: Show) {
    let at = match &s {
        Show::Note(n) => n.near.or(n.window).as_ref().map(centre),
        Show::Mark { spot, .. } => Some(centre(spot)),
        _ => None,
    };
    if matches!(s, Show::Erase) {
        desktop::unmark();
        AWAITED.store(false, Ordering::SeqCst);
        let _ = app.emit_to(WINDOW, "note", s);
        return;
    }
    let screen = screen::display_at(at.unwrap_or_else(input::mouse_position));
    let moved = std::mem::replace(&mut *lock(&SCREEN), screen) != screen;
    if moved {
        // A note on another monitor cannot come along, so it is released.
        let _ = app.emit_to(WINDOW, "note", Show::Erase);
    }
    let local = |s: &mut Spot| *s = inside(&screen, s);
    match &mut s {
        Show::Note(n) => {
            n.near.iter_mut().for_each(local);
            n.window.iter_mut().for_each(local);
            for b in &mut n.blocks {
                let [x, y, w, h, weight] = *b;
                let [x, y, w, h] = inside(&screen, &[x, y, w, h]);
                *b = [x, y, w, h, weight];
            }
        }
        Show::Mark { spot, .. } => local(spot),
        _ => {}
    }
    AWAITED.store(true, Ordering::SeqCst);
    *lock(&SHOWN_AT) = Some(Instant::now());
    island::cover(app, WINDOW, screen.spot);
    let _ = app.emit_to(WINDOW, "note", s);
    if !WATCHING.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::spawn(move || watch(&app));
    }
}

/// While there are notes: clicks are only caught over them, and the marks follow their element.
fn watch(app: &AppHandle) {
    let Some(w) = app.get_webview_window(WINDOW) else {
        return;
    };
    let mut last: Vec<(u64, Option<Spot>)> = vec![];
    for tick in 0u64.. {
        std::thread::sleep(Duration::from_millis(30));
        let screen = *lock(&SCREEN);
        // The view needs a moment to measure a new note, and a busy computer makes that a long one. If
        // the window were gone by then, the note would exist without anyone seeing it. This is read
        // before the spots, which are written first.
        let patience = match AWAITED.load(Ordering::SeqCst) {
            true => 10_000,
            false => 1500,
        };
        let spots = lock(&SPOTS).clone();
        let fresh = lock(&SHOWN_AT).is_some_and(|t| t.elapsed() < Duration::from_millis(patience));
        if spots.is_empty() && !fresh {
            break;
        }
        let p = input::mouse_position();
        let [x, y, ..] = inside(&screen, &[p.x, p.y, 0.0, 0.0]);
        let under = |s: &Spot| x >= s[0] && y >= s[1] && x < s[0] + s[2] && y < s[1] + s[3];
        // While Joki is holding the cursor, the click must reach the app underneath.
        let over = !island::riding() && spots.iter().any(under);
        if over != CAUGHT.swap(over, Ordering::SeqCst) {
            surface::let_clicks_through(&w, !over);
        }
        if tick % 4 != 0 {
            continue;
        }
        let now = about::pool(desktop::marks);
        if now != last {
            let places: Vec<Place> = now
                .iter()
                .map(|(key, spot)| Place {
                    key: *key,
                    spot: spot.map(|s| inside(&screen, &s)),
                })
                .collect();
            let _ = app.emit_to(WINDOW, "marks", places);
            last = now;
        }
    }
    desktop::unmark();
    CAUGHT.store(false, Ordering::SeqCst);
    surface::let_clicks_through(&w, true);
    island::uncover(app, WINDOW);
    WATCHING.store(false, Ordering::SeqCst);
}

/// Writes the answer choices on the screen.
pub fn ask(app: &AppHandle, question: &str, options: &[String]) {
    let about = format!("{question} {}", options.join(" "));
    let place = desktop::Machine::new(joki_core::Pace::Normal, |_| {});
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

/// The clicked choice is sent here.
pub fn listen(to: Sender<Result<String, String>>) {
    *lock(&ANSWER) = Some(to);
}

/// An answer too long to be spoken, written near what is being discussed.
pub fn write(app: &AppHandle, text: String) {
    let place = desktop::Machine::new(joki_core::Pace::Normal, |_| {});
    let blank = place.map(|m| m.note_about(&text, None));
    let blank = blank.unwrap_or_else(|_| Note {
        key: desktop::next_key(),
        ..Default::default()
    });
    show(app, Show::Note(Note { text, ..blank }));
}

/// The question has been answered.
pub fn answered(app: &AppHandle) {
    *lock(&ANSWER) = None;
    let _ = app.emit_to(WINDOW, "answered", ASKING);
}

/// The position of everything that can be clicked. Empty means there are no more notes.
#[tauri::command]
pub fn hold_notes(spots: Vec<Spot>) {
    let any = !spots.is_empty();
    *lock(&SPOTS) = spots;
    if any {
        AWAITED.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
pub fn answer(text: String) {
    if let Some(tx) = lock(&ANSWER).take() {
        crate::app::silence();
        let _ = tx.send(Ok(text));
    }
}

#[tauri::command]
pub fn copy_note(text: String) -> Result<(), String> {
    board::copy(&text)
}

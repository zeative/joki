//! Runs simultaneous movements from their schedule: keys, joystick and taps. Whatever happens,
//! everything that was pressed is always released.

use super::*;
use crate::eyes::Eye;
use joki_core::draw::Drawing;
use joki_core::gesture::{timeline, Beat, Hand};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A background watcher, which stops by itself once the movement is finished.
#[derive(Default)]
struct Watch {
    stop: Arc<AtomicBool>,
    over: Arc<AtomicBool>,
    /// When the main key was pressed, and what obeyed that key.
    presses: Arc<Mutex<Vec<f64>>>,
    found: Arc<Mutex<Option<String>>>,
    film: Arc<Mutex<joki_core::Film>>,
}

impl Watch {
    fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    fn learned(&self) -> String {
        let found = self.found.lock().unwrap_or_else(|e| e.into_inner());
        found.as_ref().map(|f| format!(". {f}")).unwrap_or_default()
    }

    /// The result of the movement, together with the sequence of frames after the key was pressed.
    fn finish(&self, note: String, key: Option<&String>) -> Effect {
        let mut e = Effect::sure(note + &self.learned());
        let film = self.film.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((px, w, h, about)) = key.and_then(|k| film.strip(k)) {
            e.picture = crate::footage::jpeg(px, w, h);
            e.about = about;
        }
        e
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// How fast the app draws, measured until this is dropped.
#[derive(Default)]
struct Pulse {
    stop: Arc<AtomicBool>,
    tempo: Arc<Mutex<joki_core::draw::Tempo>>,
}

impl Pulse {
    /// How much slower than usual the app is, and when it last showed something new.
    fn read(&self) -> (f64, f64) {
        let tempo = self.tempo.lock().unwrap_or_else(|e| e.into_inner());
        (tempo.stretch(), tempo.seen())
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// What is currently pressed. All of it is released as soon as this goes away, also if stopped
/// midway.
#[derive(Default)]
pub(super) struct Held {
    keys: BTreeSet<String>,
    mouse: Option<(CGPoint, bool)>,
}

pub(super) fn modifier(key: &str) -> Option<(u16, CGEventFlags)> {
    Some(match key {
        "shift" => (56, CGEventFlags::MaskShift),
        "ctrl" | "control" => (59, CGEventFlags::MaskControl),
        "alt" | "option" => (58, CGEventFlags::MaskAlternate),
        "cmd" | "command" => (55, CGEventFlags::MaskCommand),
        _ => return None,
    })
}

/// The flags that are always attached to arrow keys and F keys on a real keyboard. Some apps check
/// this.
pub(super) fn natural(code: u16) -> CGEventFlags {
    match code {
        123..=126 => CGEventFlags::MaskSecondaryFn | CGEventFlags::MaskNumericPad,
        96..=101 | 103 | 109 | 111 | 115..=122 => CGEventFlags::MaskSecondaryFn,
        _ => CGEventFlags::empty(),
    }
}

fn code(key: &str) -> Option<u16> {
    modifier(key)
        .map(|m| m.0)
        .or_else(|| key_code(&joki_core::normalize_keys(key)))
}

impl Held {
    pub(super) fn is_down(&self) -> bool {
        self.mouse.is_some()
    }

    pub(super) fn hover(&mut self, p: CGPoint) {
        self.mouse(CGEventType::MouseMoved, p, false);
    }

    fn flags(&self) -> CGEventFlags {
        let each = self.keys.iter().filter_map(|k| modifier(k));
        each.fold(CGEventFlags::empty(), |f, m| f | m.1)
    }

    pub(super) fn key(&mut self, key: &str, down: bool) {
        let Some(code) = code(key) else { return };
        match down {
            true => self.keys.insert(key.into()),
            false => self.keys.remove(key),
        };
        let e = CGEvent::new_keyboard_event(None, code, down);
        CGEvent::set_flags(e.as_deref(), self.flags() | natural(code));
        post(e);
    }

    fn mouse(&mut self, kind: CGEventType, p: CGPoint, right: bool) {
        let button = if right {
            CGMouseButton::Right
        } else {
            CGMouseButton::Left
        };
        let e = CGEvent::new_mouse_event(None, kind, p, button);
        CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, 1);
        CGEvent::set_flags(e.as_deref(), self.flags());
        post(e);
    }

    pub(super) fn down(&mut self, p: CGPoint, right: bool) {
        use CGEventType as T;
        self.mouse(T::MouseMoved, p, right);
        let kind = if right {
            T::RightMouseDown
        } else {
            T::LeftMouseDown
        };
        self.mouse(kind, p, right);
        self.mouse = Some((p, right));
    }

    pub(super) fn drag(&mut self, p: CGPoint) {
        use CGEventType as T;
        let Some((_, right)) = self.mouse else { return };
        let kind = if right {
            T::RightMouseDragged
        } else {
            T::LeftMouseDragged
        };
        self.mouse(kind, p, right);
        self.mouse = Some((p, right));
    }

    pub(super) fn up(&mut self, p: CGPoint) {
        use CGEventType as T;
        let Some((_, right)) = self.mouse.take() else {
            return;
        };
        let kind = if right {
            T::RightMouseUp
        } else {
            T::LeftMouseUp
        };
        self.mouse(kind, p, right);
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some((p, _)) = self.mouse {
            self.up(p);
        }
        let keys: Vec<String> = self.keys.iter().cloned().collect();
        // Shift and its siblings come last.
        let (last, first): (Vec<_>, Vec<_>) = keys.into_iter().partition(|k| modifier(k).is_some());
        for k in first.iter().chain(&last) {
            self.key(k, false);
        }
    }
}

impl Mac {
    pub(super) fn gesture(
        &self,
        hands: &[Hand],
        times: u32,
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        for h in hands {
            for k in h.keys.split('+').map(str::trim).filter(|k| !k.is_empty()) {
                if code(&k.to_lowercase()).is_none() {
                    return Err(format!("unknown key {k:?}"));
                }
            }
        }
        let beats = timeline(hands, times);
        let Some(end) = beats.last().map(|b| b.0) else {
            return Err("there is nothing to do in this gesture".into());
        };
        self.still_front()?;
        self.yield_mouse(cancel);
        let place = |p: [f64; 2]| self.at(p[0], p[1]).ok_or("no active window");
        self.show(self.hands_shown(hands, times));
        let mut held = Held::default();
        let begun = Instant::now();
        let mut checked = Instant::now();
        let main = joki_core::main_key(&beats);
        let watch = (end > 1500).then(|| self.watch_for_the_end(main.clone(), begun));
        for (at, beat) in beats {
            if watch.as_ref().is_some_and(Watch::is_over) {
                drop(held);
                let note = format!(
                    "stopped by itself after {} ms, because everything stopped moving: the round is \
                     probably over, or something is in the way",
                    begun.elapsed().as_millis()
                );
                return Ok(match &watch {
                    Some(w) => w.finish(note, main.as_ref()),
                    None => Effect::sure(note),
                });
            }
            let due = Duration::from_millis(at);
            while begun.elapsed() < due {
                if cancel.is_cancelled() {
                    return Err("stopped by the user".into());
                }
                let left = due.saturating_sub(begun.elapsed());
                std::thread::sleep(left.min(Duration::from_millis(12)));
            }
            if checked.elapsed() > Duration::from_millis(250) {
                checked = Instant::now();
                self.still_front()?;
                if user_is_moving() {
                    return Err("the user took the mouse, so everything was let go".into());
                }
            }
            match beat {
                Beat::KeyDown(k) => {
                    if let Some(w) = watch.as_ref().filter(|_| main.as_ref() == Some(&k)) {
                        let at = begun.elapsed().as_secs_f64() * 1000.0;
                        w.presses.lock().unwrap_or_else(|e| e.into_inner()).push(at);
                    }
                    held.key(&k, true);
                }
                Beat::KeyUp(k) => held.key(&k, false),
                Beat::Down(p, right) => held.down(place(p)?, right),
                Beat::Move(p) => held.drag(place(p)?),
                Beat::Up(p, _) => held.up(place(p)?),
                Beat::Color(_) => {}
            }
        }
        drop(held);
        let note = format!("it took {end} ms");
        Ok(match &watch {
            Some(w) => w.finish(note, main.as_ref()),
            None => Effect::sure(note),
        })
    }

    /// Paints according to its strokes. If stopped midway, it reports up to which stroke it got.
    pub(super) fn draw(&self, d: &Drawing, cancel: &Cancel) -> Result<Effect, String> {
        let area = (*self.window.borrow()).ok_or("no active window")?;
        let window = [area.size.width, area.size.height];
        let plan = d.schedule(window)?;
        self.still_front()?;
        self.yield_mouse(cancel);
        self.show(Show::Say { text: d.told() });
        let mut held = Held::default();
        let begun = Instant::now();
        let mut checked = Instant::now();
        let all = d.strokes.len();
        let tempo = self.watch_the_tempo(begun);
        let mut colors = super::colors::Panel::default();
        let mut leash = joki_core::draw::Leash::default();
        // The schedule is stretched as we go, by how fast the app turns out to be.
        let (mut due, mut before) = (0.0, 0);
        for (at, stroke, beat) in plan {
            // Whatever took longer than planned is not caught up on. A burst of movements would cut
            // the corners.
            let late = begun.elapsed().as_secs_f64() * 1000.0 - due;
            due += (at - before) as f64 * tempo.read().0 + if late > 4.0 { late } else { 0.0 };
            before = at;
            let so_far = |why: String| {
                format!(
                    "{why}. Strokes 1 to {stroke} of {all} are on the canvas, continue after them"
                )
            };
            let due = Duration::from_secs_f64(due / 1000.0);
            while begun.elapsed() < due {
                if cancel.is_cancelled() {
                    return Err("stopped by the user".into());
                }
                let left = due.saturating_sub(begun.elapsed());
                std::thread::sleep(left.min(Duration::from_millis(12)));
            }
            if checked.elapsed() > Duration::from_millis(250) {
                checked = Instant::now();
                self.still_front().map_err(so_far)?;
                if user_is_moving() {
                    return Err(so_far("the user took the mouse".into()));
                }
            }
            let place = |p: [f64; 2]| self.at(p[0], p[1]).ok_or("no active window");
            let ms = || begun.elapsed().as_secs_f64() * 1000.0;
            if matches!(beat, Beat::Move(_) | Beat::Up(..)) {
                while !cancel.is_cancelled() && {
                    let (slow, seen) = tempo.read();
                    leash.holds(ms(), seen, slow)
                } {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            match beat {
                Beat::Down(p, right) => {
                    held.down(place(p)?, right);
                    leash.start();
                }
                Beat::Move(p) => {
                    held.drag(place(p)?);
                    leash.moved(ms());
                }
                Beat::Up(p, _) => held.up(place(p)?),
                Beat::KeyDown(_) | Beat::KeyUp(_) => {}
                Beat::Color(hex) => {
                    colors.set(self.front.get(), &hex).map_err(so_far)?;
                }
            }
        }
        drop(held);
        Ok(Effect::sure(format!(
            "drew all {all} in {:.1} s; {}",
            begun.elapsed().as_secs_f64(),
            d.about(window)
        )))
    }

    /// Measures from the background how often the window shows something new.
    fn watch_the_tempo(&self, begun: Instant) -> Pulse {
        let pulse = Pulse::default();
        let (stop, tempo) = (pulse.stop.clone(), pulse.tempo.clone());
        let area = *self.window.borrow();
        std::thread::spawn(move || {
            let Some(Ok(eye)) = area.map(Eye::open) else {
                return;
            };
            let mut last = 0;
            while !stop.load(Ordering::Relaxed) {
                if let Some(shot) = eye.next(last, Duration::from_millis(100)) {
                    last = shot.id;
                    let at = begun.elapsed().as_secs_f64() * 1000.0 - shot.age();
                    tempo.lock().unwrap_or_else(|e| e.into_inner()).frame(at);
                }
            }
        });
        pulse
    }

    /// Watches the picture from the background so the taps are not disturbed: when the game ends,
    /// and what obeys the key `key`.
    fn watch_for_the_end(&self, key: Option<String>, begun: Instant) -> Watch {
        let watch = Watch::default();
        let (stop, over) = (watch.stop.clone(), watch.over.clone());
        let (presses, found) = (watch.presses.clone(), watch.found.clone());
        let film = watch.film.clone();
        let area = *self.window.borrow();
        std::thread::spawn(move || {
            let Some(Ok(eye)) = area.map(Eye::open) else {
                return;
            };
            let mut lull = joki_core::Lull::default();
            let mut agency = joki_core::Agency::default();
            let (mut last, mut looked) = (0, begun);
            while !stop.load(Ordering::Relaxed) {
                let Some(shot) = eye.next(last, Duration::from_millis(100)) else {
                    continue;
                };
                last = shot.id;
                let f = shot.frame();
                let now = joki_core::Picture::new(f.px, f.w, f.h, f.row, 4, 0, 4);
                if let Some(key) = &key {
                    let mut all = presses.lock().unwrap_or_else(|e| e.into_inner());
                    let mut film = film.lock().unwrap_or_else(|e| e.into_inner());
                    for t in all.drain(..) {
                        agency.press(t);
                        film.press(t);
                    }
                    drop(all);
                    let at = begun.elapsed().as_secs_f64() * 1000.0 - shot.age().min(200.0);
                    film.frame(at, &f, &now);
                    drop(film);
                    agency.frame(at, now.clone());
                    *found.lock().unwrap_or_else(|e| e.into_inner()) = agency.told(key);
                }
                if looked.elapsed() >= Duration::from_millis(500) {
                    looked = Instant::now();
                    if lull.is_over(now) {
                        over.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
        });
        watch
    }

    /// One cursor or key per hand, to be drawn on the screen.
    fn hands_shown(&self, hands: &[Hand], times: u32) -> Show {
        let window = self.window.borrow().unwrap_or(CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: 800.0,
                height: 600.0,
            },
        });
        let each = hands.iter().map(|h| Track {
            points: h
                .path
                .iter()
                .filter_map(|p| self.at(p[0], p[1]))
                .map(|p| [p.x, p.y])
                .collect(),
            keys: match h.keys.trim() {
                "" => String::new(),
                k => pretty_keys(k),
            },
            at: h.at,
            ms: h.ms.max(120),
            hold: h.hold,
            times: h.times.max(1) * times.max(1),
            every: h.every,
        });
        Show::Hands {
            tracks: each.collect(),
            x: window.origin.x + window.size.width / 2.0,
            y: window.origin.y + window.size.height - 34.0,
        }
    }
}

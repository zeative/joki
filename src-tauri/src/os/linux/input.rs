//! The mouse and the keyboard: through the XTest extension, and under Wayland through the portal.

use super::about::on_wayland;
use super::portal::{portal, Portal};
use super::x::{x, X};
use super::{desk, portal};
use crate::os::absent::missing;
use crate::os::{Mods, Point, Stroke, Unit};
use crate::takeover::mark_own_event;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::{
    ConnectionExt as _, GetKeyboardMappingReply, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT,
    KEY_PRESS_EVENT, KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::wrapper::ConnectionExt as _;

pub fn ready() -> Result<(), String> {
    if on_wayland() {
        return portal::ready();
    }
    let works = || {
        let x = x()?;
        x.conn.xtest_get_version(2, 2).ok()?.reply().ok()
    };
    match works().is_none() {
        true => Err(missing(
            "gerakin mouse dan keyboard",
            "use the mouse and the keyboard",
        )),
        false => Ok(()),
    }
}

/// The way for every event under Wayland.
fn wayland() -> Option<Arc<Portal>> {
    let p = on_wayland().then(portal).flatten()?;
    mark_own_event();
    Some(p)
}

/// One event, right now and in order.
fn post(x: &X, kind: u8, detail: u8, at: Option<Point>) {
    let (px, py) = at.map_or((0, 0), |p| (p.x.round() as i16, p.y.round() as i16));
    mark_own_event();
    let _ = x.conn.xtest_fake_input(kind, detail, 0, x.root, px, py, 0);
    let _ = x.conn.flush();
}

pub fn mouse_position() -> Point {
    if let Some(p) = on_wayland().then(wayland_mouse).flatten() {
        return p;
    }
    let at = || {
        let x = x()?;
        x.conn.query_pointer(x.root).ok()?.reply().ok()
    };
    at().map_or(Point::default(), |p| {
        Point::new(p.root_x.into(), p.root_y.into())
    })
}

/// It comes with the pictures while they flow. Otherwise the desktop is asked, but not all the time.
fn wayland_mouse() -> Option<Point> {
    static LAST: Mutex<Option<(Instant, Point)>> = Mutex::new(None);
    if let Some(p) = portal().and_then(|p| p.mouse()) {
        return Some(p);
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, p)) = last.filter(|(at, _)| at.elapsed() < Duration::from_millis(100)) {
        return Some(p);
    }
    let new = desk::look()?.mouse?;
    *last = Some((Instant::now(), new));
    Some(new)
}

/// The real cursor is hidden while Joki's cursor is drawn.
pub fn hide_cursor(hide: bool) {
    if on_wayland() {
        return desk::show_mouse(!hide);
    }
    static HIDDEN: Mutex<bool> = Mutex::new(false);
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(x) = x().filter(|_| *hidden != hide) else {
        return;
    };
    // The server only listens after it has been told which version is spoken.
    let known = x.conn.xfixes_query_version(5, 0);
    if known.is_ok_and(|v| v.reply().is_ok()) {
        let _ = match hide {
            true => x.conn.xfixes_hide_cursor(x.root),
            false => x.conn.xfixes_show_cursor(x.root),
        };
        let _ = x.conn.flush();
        *hidden = hide;
    }
}

/// Under Wayland no app hears the keys that are pressed in another one, so the desktop has to pass the
/// shortcuts on. `pressed` gets the one that was pressed.
pub fn listen(shortcuts: Vec<String>, pressed: fn(&str)) {
    if !on_wayland() {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = desk::keys(&shortcuts, pressed) {
            crate::log::write(&format!("shortcuts {shortcuts:?}: {e}"));
        }
    });
}

pub fn escape_is_down() -> bool {
    if on_wayland() {
        return desk::escaped();
    }
    let down = || {
        let x = x()?;
        let code = usize::from(place(ESCAPE)?.0);
        let keys = x.conn.query_keymap().ok()?.reply().ok()?.keys;
        Some(keys[code / 8] & (1 << (code % 8)) != 0)
    };
    down().unwrap_or(false)
}

/// A plain move, for gliding to a place.
pub fn glide(to: Point) {
    if let Some(p) = wayland() {
        return p.move_mouse(to);
    }
    if let Some(x) = x() {
        post(x, MOTION_NOTIFY_EVENT, 0, Some(to));
    }
}

/// The modifiers that Joki holds down itself, through `key`.
static HELD: Mutex<Mods> = Mutex::new(Mods::NONE);

pub fn mouse(stroke: Stroke, at: Point, right: bool, _clicks: i64, held: Mods) {
    // A key that belongs to this event alone is pressed around it.
    let own = *HELD.lock().unwrap_or_else(|e| e.into_inner());
    let extra: Vec<&str> = [
        ("shift", held.shift && !own.shift),
        ("cmd", held.cmd && !own.cmd),
        ("alt", held.alt && !own.alt),
        ("win", held.win && !own.win),
    ]
    .into_iter()
    .filter_map(|(name, needed)| needed.then_some(name))
    .collect();
    if let Some(p) = wayland() {
        let press = |down: bool| {
            let all = extra.iter().filter_map(|k| keysym(k));
            all.for_each(|k| p.key(k, down));
        };
        press(true);
        p.move_mouse(at);
        match stroke {
            Stroke::Move | Stroke::Drag => {}
            Stroke::Down => p.button(right, true),
            Stroke::Up => p.button(right, false),
        }
        return press(false);
    }
    let Some(x) = x() else { return };
    let button = if right { 3 } else { 1 };
    let press = |down: bool| {
        for code in extra.iter().filter_map(|k| place(keysym(k)?)) {
            let kind = if down {
                KEY_PRESS_EVENT
            } else {
                KEY_RELEASE_EVENT
            };
            post(x, kind, code.0, None);
        }
    };
    press(true);
    // The server counts double clicks itself, from the time and the place.
    post(x, MOTION_NOTIFY_EVENT, 0, Some(at));
    match stroke {
        Stroke::Move | Stroke::Drag => {}
        Stroke::Down => post(x, BUTTON_PRESS_EVENT, button, None),
        Stroke::Up => post(x, BUTTON_RELEASE_EVENT, button, None),
    }
    press(false);
}

/// One plain click there.
pub(super) fn tap(at: Point) {
    for stroke in [Stroke::Move, Stroke::Down, Stroke::Up] {
        mouse(stroke, at, false, 1, Mods::NONE);
        std::thread::sleep(Duration::from_millis(12));
    }
}

/// A wheel only knows notches here. What is left over counts for the next time.
pub fn wheel(unit: Unit, down: i32, right: i32) {
    static REST: Mutex<[f64; 2]> = Mutex::new([0.0; 2]);
    let notch = match unit {
        Unit::Line => 3.0,
        Unit::Pixel => 53.0,
    };
    let mut rest = REST.lock().unwrap_or_else(|e| e.into_inner());
    for (i, (by, [back, on])) in [(down, [4, 5]), (right, [6, 7])].into_iter().enumerate() {
        // Turning around does not use up what was left over in the other direction.
        if f64::from(by) * rest[i] < 0.0 {
            rest[i] = 0.0;
        }
        rest[i] += f64::from(by) / notch;
        while rest[i].abs() >= 1.0 {
            let button = if rest[i] > 0.0 { on } else { back };
            if let Some(p) = wayland() {
                p.wheel(i == 1, rest[i].signum() as i32);
            } else if let Some(x) = x() {
                post(x, BUTTON_PRESS_EVENT, button, None);
                post(x, BUTTON_RELEASE_EVENT, button, None);
            }
            rest[i] -= rest[i].signum();
        }
    }
}

const ESCAPE: u32 = 0xff1b;

/// The number that X11 has for what is on a key.
fn keysym(name: &str) -> Option<u32> {
    const NAMED: &[(&str, u32)] = &[
        ("alt", 0xffe9),
        // Joki's main modifier is Ctrl here.
        ("cmd", 0xffe3),
        ("ctrl", 0xffe3),
        ("delete", 0xff08),
        ("down", 0xff54),
        ("end", 0xff57),
        ("escape", ESCAPE),
        ("forwarddelete", 0xffff),
        ("home", 0xff50),
        ("left", 0xff51),
        ("pagedown", 0xff56),
        ("pageup", 0xff55),
        ("return", 0xff0d),
        ("right", 0xff53),
        ("shift", 0xffe1),
        ("space", 0x20),
        ("tab", 0xff09),
        ("up", 0xff52),
        ("win", 0xffeb),
    ];
    if let Some((_, sym)) = NAMED.iter().find(|(n, _)| *n == name) {
        return Some(*sym);
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=12).contains(&n).then(|| 0xffbe + n - 1);
    }
    let mut all = name.chars();
    match (all.next(), all.next()) {
        (Some(c), None) => Some(symbol(c)),
        _ => None,
    }
}

/// The same for a letter or a sign.
fn symbol(c: char) -> u32 {
    match u32::from(c) {
        n @ (0x20..=0x7e | 0xa0..=0xff) => n,
        n => 0x0100_0000 | n,
    }
}

fn mapping(x: &X) -> Option<(u8, GetKeyboardMappingReply)> {
    let setup = x.conn.setup();
    let (first, last) = (setup.min_keycode, setup.max_keycode);
    let ask = x.conn.get_keyboard_mapping(first, last - first + 1).ok()?;
    Some((first, ask.reply().ok()?))
}

/// The key that this is on in the user's layout, and whether it needs Shift.
fn place(sym: u32) -> Option<(u8, bool)> {
    let (first, all) = mapping(x()?)?;
    let each = usize::from(all.keysyms_per_keycode);
    let on = |level: usize| {
        let mut keys = all.keysyms.chunks(each);
        keys.position(|k| k.get(level) == Some(&sym))
    };
    let found = on(0).map(|i| (i, false)).or(on(1).map(|i| (i, true)))?;
    Some((first + found.0 as u8, found.1))
}

pub fn knows(key: &str) -> bool {
    keysym(key).is_some_and(|s| on_wayland() || place(s).is_some())
}

pub fn key(name: &str, down: bool, held: Mods) {
    let Some(symbol) = keysym(name) else { return };
    if let Some(p) = wayland() {
        *HELD.lock().unwrap_or_else(|e| e.into_inner()) = held;
        if symbol == ESCAPE && down {
            desk::own_escape();
        }
        return p.key(symbol, down);
    }
    let (Some((code, _)), Some(x)) = (place(symbol), x()) else {
        return;
    };
    *HELD.lock().unwrap_or_else(|e| e.into_inner()) = held;
    let kind = if down {
        KEY_PRESS_EVENT
    } else {
        KEY_RELEASE_EVENT
    };
    post(x, kind, code, None);
}

/// Sends text as keyboard typing. What is not on the user's keyboard is put on a free key for a
/// moment.
pub fn write(text: &str) {
    if let Some(p) = wayland() {
        for c in text.chars() {
            let symbol = match c {
                '\n' => 0xff0d,
                '\t' => 0xff09,
                c => symbol(c),
            };
            for down in [true, false] {
                mark_own_event();
                p.key(symbol, down);
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        return;
    }
    let Some(x) = x() else { return };
    let Some((first, all)) = mapping(x) else {
        return;
    };
    let each = all.keysyms_per_keycode;
    let free: Vec<u8> = all
        .keysyms
        .chunks(usize::from(each))
        .enumerate()
        .filter(|(_, k)| k.iter().all(|s| *s == 0))
        .map(|(i, _)| first + i as u8)
        .collect();
    let shift = place(0xffe1).map(|p| p.0);
    let tap = |code: u8| {
        for kind in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
            post(x, kind, code, None);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let put = |code: u8, sym: u32| {
        let syms = vec![sym; usize::from(each)];
        let _ = x.conn.change_keyboard_mapping(1, code, each, &syms);
        let _ = x.conn.sync();
        // Every app has to hear about the new key before it is pressed.
        std::thread::sleep(Duration::from_millis(12));
    };
    let mut lent = free.iter().cycle();
    let mut used = vec![];
    for c in text.chars() {
        let sym = match c {
            '\n' => 0xff0d,
            '\t' => 0xff09,
            c => symbol(c),
        };
        match (place(sym), shift) {
            (Some((code, false)), _) => tap(code),
            (Some((code, true)), Some(shift)) => {
                post(x, KEY_PRESS_EVENT, shift, None);
                tap(code);
                post(x, KEY_RELEASE_EVENT, shift, None);
            }
            _ => {
                let Some(code) = lent.next() else { continue };
                put(*code, sym);
                tap(*code);
                used.push(*code);
            }
        }
    }
    if !used.is_empty() {
        // A slow app still looks up the last one.
        std::thread::sleep(Duration::from_millis(60));
        used.sort_unstable();
        used.dedup();
        used.into_iter().for_each(|code| put(code, 0));
    }
}

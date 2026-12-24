//! The mouse and the keyboard, through CGEvent.

use crate::os::{Mods, Point, Stroke, Unit};
use crate::takeover::mark_own_event;
use objc2_core_foundation::{CFBoolean, CFRetained, CFString, CGPoint};
use objc2_core_graphics::{
    CGDisplayHideCursor, CGDisplayShowCursor, CGEvent, CGEventField, CGEventFlags, CGEventSource,
    CGEventSourceStateID, CGEventTapLocation, CGEventType, CGMainDisplayID, CGMouseButton,
    CGScrollEventUnit,
};
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The same permission as reading the screen, so it is not asked for here again.
pub fn ready() -> Result<(), String> {
    match super::tree::trusted(false) {
        true => Ok(()),
        false => Err("Accessibility is off, so nothing can be clicked or typed".into()),
    }
}

fn post(e: Option<CFRetained<CGEvent>>) {
    mark_own_event();
    CGEvent::post(CGEventTapLocation::SessionEventTap, e.as_deref());
}

pub fn mouse_position() -> Point {
    CGEvent::location(CGEvent::new(None).as_deref()).into()
}

/// The real cursor is hidden while Joki's cursor is drawn. Only allowed from the main thread.
pub fn hide_cursor(hide: bool) {
    static HIDDEN: AtomicBool = AtomicBool::new(false);
    if HIDDEN.swap(hide, Ordering::SeqCst) == hide {
        return;
    }
    let display = CGMainDisplayID();
    if !hide {
        CGDisplayShowCursor(display);
        return;
    }
    // macOS lets only the active app hide the cursor, unless this private property is enabled.
    // Looked up at runtime: if it ever disappears, the real cursor just stays visible too.
    type Connection = unsafe extern "C" fn() -> i32;
    type SetProperty = unsafe extern "C" fn(i32, i32, *const CFString, *const CFBoolean) -> i32;
    extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const DEFAULT: *mut c_void = -2isize as *mut c_void;
    unsafe {
        let main = dlsym(DEFAULT, c"_CGSDefaultConnection".as_ptr());
        let set = dlsym(DEFAULT, c"CGSSetConnectionProperty".as_ptr());
        if !main.is_null() && !set.is_null() {
            let main: Connection = std::mem::transmute(main);
            let set: SetProperty = std::mem::transmute(set);
            let key = CFString::from_static_str("SetsCursorInBackground");
            set(main(), main(), &*key, CFBoolean::new(true));
        }
    }
    CGDisplayHideCursor(display);
}

/// The shortcuts already work in every app here.
pub fn listen(_: Vec<String>, _: fn(&str)) {}

pub fn escape_is_down() -> bool {
    const ESC: u16 = 53;
    CGEventSource::key_state(CGEventSourceStateID::HIDSystemState, ESC)
}

/// A plain move, for gliding to a place.
pub fn glide(to: Point) {
    let left = CGMouseButton::Left;
    post(CGEvent::new_mouse_event(
        None,
        CGEventType::MouseMoved,
        to.into(),
        left,
    ));
}

pub fn mouse(stroke: Stroke, at: Point, right: bool, clicks: i64, held: Mods) {
    use CGEventType as T;
    let kind = match (stroke, right) {
        (Stroke::Move, _) => T::MouseMoved,
        (Stroke::Down, false) => T::LeftMouseDown,
        (Stroke::Down, true) => T::RightMouseDown,
        (Stroke::Drag, false) => T::LeftMouseDragged,
        (Stroke::Drag, true) => T::RightMouseDragged,
        (Stroke::Up, false) => T::LeftMouseUp,
        (Stroke::Up, true) => T::RightMouseUp,
    };
    let button = match right {
        true => CGMouseButton::Right,
        false => CGMouseButton::Left,
    };
    let at: CGPoint = at.into();
    let e = CGEvent::new_mouse_event(None, kind, at, button);
    CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, clicks);
    // Without this, leftover modifiers from the shortcut just sent carry over, and a plain click
    // becomes cmd+click.
    CGEvent::set_flags(e.as_deref(), flags(held));
    post(e);
}

/// Positive moves the content up and to the left, as when scrolling down and to the right.
pub fn wheel(unit: Unit, down: i32, right: i32) {
    let unit = match unit {
        Unit::Line => CGScrollEventUnit::Line,
        Unit::Pixel => CGScrollEventUnit::Pixel,
    };
    let e = CGEvent::new_scroll_wheel_event2(None, unit, 2, -down, -right, 0);
    CGEvent::set_flags(e.as_deref(), CGEventFlags::empty());
    post(e);
}

fn flags(m: Mods) -> CGEventFlags {
    let mut out = CGEventFlags::empty();
    for (on, flag) in [
        (m.shift, CGEventFlags::MaskShift),
        (m.ctrl, CGEventFlags::MaskControl),
        (m.alt, CGEventFlags::MaskAlternate),
        (m.cmd, CGEventFlags::MaskCommand),
    ] {
        if on {
            out |= flag;
        }
    }
    out
}

/// The flags that are always attached to arrow keys and F keys on a real keyboard. Some apps check
/// this.
fn natural(code: u16) -> CGEventFlags {
    match code {
        123..=126 => CGEventFlags::MaskSecondaryFn | CGEventFlags::MaskNumericPad,
        96..=101 | 103 | 109 | 111 | 115..=122 => CGEventFlags::MaskSecondaryFn,
        _ => CGEventFlags::empty(),
    }
}

pub fn knows(key: &str) -> bool {
    code(key).is_some()
}

/// `held`: the modifiers that are down after this event. An unknown key does nothing, so ask `knows`
/// first.
pub fn key(name: &str, down: bool, held: Mods) {
    let Some(code) = code(name) else { return };
    let e = CGEvent::new_keyboard_event(None, code, down);
    CGEvent::set_flags(e.as_deref(), flags(held) | natural(code));
    post(e);
}

/// Sends text as keyboard typing, for fields that reject pasting.
pub fn write(text: &str) {
    let all: Vec<u16> = text.encode_utf16().collect();
    // macOS accepts only a few characters per keystroke.
    for part in all.chunks(16) {
        for down in [true, false] {
            let e = CGEvent::new_keyboard_event(None, 0, down);
            CGEvent::set_flags(e.as_deref(), CGEventFlags::empty());
            unsafe {
                CGEvent::keyboard_set_unicode_string(e.as_deref(), part.len() as _, part.as_ptr());
            }
            post(e);
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

fn code(key: &str) -> Option<u16> {
    // US layout.
    const LETTERS: &[(&str, u16)] = &[
        ("a", 0),
        ("s", 1),
        ("d", 2),
        ("f", 3),
        ("h", 4),
        ("g", 5),
        ("z", 6),
        ("x", 7),
        ("c", 8),
        ("v", 9),
        ("b", 11),
        ("q", 12),
        ("w", 13),
        ("e", 14),
        ("r", 15),
        ("y", 16),
        ("t", 17),
        ("1", 18),
        ("2", 19),
        ("3", 20),
        ("4", 21),
        ("6", 22),
        ("5", 23),
        ("=", 24),
        ("9", 25),
        ("7", 26),
        ("-", 27),
        ("8", 28),
        ("0", 29),
        ("]", 30),
        ("o", 31),
        ("u", 32),
        ("[", 33),
        ("i", 34),
        ("p", 35),
        ("return", 36),
        ("l", 37),
        ("j", 38),
        ("'", 39),
        ("k", 40),
        (";", 41),
        ("\\", 42),
        (",", 43),
        ("/", 44),
        ("n", 45),
        ("m", 46),
        (".", 47),
        ("tab", 48),
        ("space", 49),
        ("`", 50),
        ("delete", 51),
        ("escape", 53),
        ("home", 115),
        ("pageup", 116),
        ("forwarddelete", 117),
        ("end", 119),
        ("pagedown", 121),
        ("left", 123),
        ("right", 124),
        ("down", 125),
        ("up", 126),
        ("f1", 122),
        ("f2", 120),
        ("f3", 99),
        ("f4", 118),
        ("f5", 96),
        ("f6", 97),
        ("f7", 98),
        ("f8", 100),
        ("f9", 101),
        ("f10", 109),
        ("f11", 103),
        ("f12", 111),
        ("cmd", 55),
        ("shift", 56),
        ("alt", 58),
        ("ctrl", 59),
    ];
    LETTERS.iter().find(|(k, _)| *k == key).map(|(_, c)| *c)
}

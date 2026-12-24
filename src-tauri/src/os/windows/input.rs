//! The mouse and the keyboard, through SendInput.

use crate::os::{Mods, Point, Stroke, Unit};
use crate::takeover::mark_own_event;
use joki_core::tr;
use std::sync::Mutex;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

/// Every app of the user may do this. Only the windows of an administrator refuse it.
pub fn ready() -> Result<(), String> {
    let front = super::apps::frontmost();
    match front.filter(|f| super::apps::is_out_of_reach(f.pid)) {
        Some(f) => Err(tr!(
            "{} jalan sebagai admin, jadi Windows nolak klik dan ketikan dari Joki.",
            "{} runs as administrator, so Windows refuses clicks and typing from Joki.",
            f.name
        )),
        None => Ok(()),
    }
}

/// One event, right now and in order.
fn post(input: INPUT) {
    mark_own_event();
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}

fn post_mouse(flags: MOUSE_EVENT_FLAGS, at: Option<Point>, data: i32) {
    let (mut dx, mut dy, mut place) = (0, 0, MOUSE_EVENT_FLAGS(0));
    if let Some(p) = at {
        // Windows divides all displays together into 65536 steps and rounds down, so this rounds up to
        // land on exactly that pixel.
        let step = |v: f64, start, size| {
            let (start, size) = unsafe { (GetSystemMetrics(start), GetSystemMetrics(size)) };
            ((v.round() - f64::from(start)) * 65536.0 / f64::from(size.max(1))).ceil() as i32
        };
        dx = step(p.x, SM_XVIRTUALSCREEN, SM_CXVIRTUALSCREEN);
        dy = step(p.y, SM_YVIRTUALSCREEN, SM_CYVIRTUALSCREEN);
        // Without the last one, moves that follow quickly are merged into one.
        place = MOUSEEVENTF_MOVE
            | MOUSEEVENTF_ABSOLUTE
            | MOUSEEVENTF_VIRTUALDESK
            | MOUSEEVENTF_MOVE_NOCOALESCE;
    }
    post(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags | place,
                ..Default::default()
            },
        },
    });
}

fn post_key(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) {
    post(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    });
}

pub fn mouse_position() -> Point {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    Point::new(p.x.into(), p.y.into())
}

/// Hides or shows the real cursor everywhere, while Joki draws its own.
pub fn hide_cursor(hide: bool) {
    super::cursor::hide(hide);
}

/// The shortcuts already work in every app here.
pub fn listen(_: Vec<String>, _: fn(&str)) {}

pub fn escape_is_down() -> bool {
    // One thread asks this all the time. On a busy computer it would otherwise come too late, and two
    // presses would look like one.
    thread_local!(static EAGER: () = {
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    });
    EAGER.with(|()| ());
    // The highest bit says that it is down right now, the lowest that it was since the last time.
    unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) != 0 }
}

/// A plain move, for gliding to a place.
pub fn glide(to: Point) {
    post_mouse(MOUSE_EVENT_FLAGS(0), Some(to), 0);
}

/// The modifiers that Joki holds down itself, through `key`.
static HELD: Mutex<Mods> = Mutex::new(Mods::NONE);

pub fn mouse(stroke: Stroke, at: Point, right: bool, _clicks: i64, held: Mods) {
    // A key that belongs to this event alone is pressed around it.
    let own = *HELD.lock().unwrap_or_else(|e| e.into_inner());
    let extra: Vec<VIRTUAL_KEY> = [
        (VK_SHIFT, held.shift && !own.shift),
        (VK_CONTROL, held.cmd && !own.cmd),
        (VK_MENU, held.alt && !own.alt),
        (VK_LWIN, held.win && !own.win),
    ]
    .into_iter()
    .filter_map(|(key, needed)| needed.then_some(key))
    .collect();
    extra.iter().for_each(|k| tell(*k, true));
    // Windows counts double clicks itself, from the time and the place.
    let button = match (stroke, right) {
        (Stroke::Move | Stroke::Drag, _) => MOUSE_EVENT_FLAGS(0),
        (Stroke::Down, false) => MOUSEEVENTF_LEFTDOWN,
        (Stroke::Down, true) => MOUSEEVENTF_RIGHTDOWN,
        (Stroke::Up, false) => MOUSEEVENTF_LEFTUP,
        (Stroke::Up, true) => MOUSEEVENTF_RIGHTUP,
    };
    post_mouse(button, Some(at), 0);
    extra.iter().rev().for_each(|k| tell(*k, false));
}

/// A notch of 120 is three lines, or about 100 pixels on a page. Less than a notch is allowed.
pub fn wheel(unit: Unit, down: i32, right: i32) {
    let steps = |by: i32| match unit {
        Unit::Line => by * 40,
        Unit::Pixel => by * 120 / 100,
    };
    if down != 0 {
        post_mouse(MOUSEEVENTF_WHEEL, None, -steps(down));
    }
    if right != 0 {
        post_mouse(MOUSEEVENTF_HWHEEL, None, steps(right));
    }
}

fn code(key: &str) -> Option<VIRTUAL_KEY> {
    const NAMED: &[(&str, VIRTUAL_KEY)] = &[
        ("'", VK_OEM_7),
        (",", VK_OEM_COMMA),
        ("-", VK_OEM_MINUS),
        (".", VK_OEM_PERIOD),
        ("/", VK_OEM_2),
        (";", VK_OEM_1),
        ("=", VK_OEM_PLUS),
        ("[", VK_OEM_4),
        ("\\", VK_OEM_5),
        ("]", VK_OEM_6),
        ("`", VK_OEM_3),
        ("alt", VK_MENU),
        // Joki's main modifier is Ctrl here.
        ("cmd", VK_CONTROL),
        ("ctrl", VK_CONTROL),
        ("delete", VK_BACK),
        ("down", VK_DOWN),
        ("end", VK_END),
        ("escape", VK_ESCAPE),
        ("forwarddelete", VK_DELETE),
        ("home", VK_HOME),
        ("left", VK_LEFT),
        ("pagedown", VK_NEXT),
        ("pageup", VK_PRIOR),
        ("return", VK_RETURN),
        ("right", VK_RIGHT),
        ("shift", VK_SHIFT),
        ("space", VK_SPACE),
        ("tab", VK_TAB),
        ("up", VK_UP),
        ("win", VK_LWIN),
    ];
    if let Some((_, code)) = NAMED.iter().find(|(n, _)| *n == key) {
        return Some(*code);
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=12).contains(&n).then(|| VIRTUAL_KEY(VK_F1.0 + n - 1));
    }
    match key.as_bytes() {
        // Letters and digits have the number of their capital.
        [c] if c.is_ascii_alphanumeric() => Some(VIRTUAL_KEY(c.to_ascii_uppercase().into())),
        _ => None,
    }
}

/// One key goes down or up, with the number of the real key too, which games look at.
fn tell(key: VIRTUAL_KEY, down: bool) {
    // These share their number with the keys of the number pad.
    const APART: &[VIRTUAL_KEY] = &[
        VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_DELETE, VK_LWIN,
    ];
    let scan = unsafe { MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_VSC) } as u16;
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if APART.contains(&key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    post_key(key, scan, flags);
}

pub fn knows(key: &str) -> bool {
    code(key).is_some()
}

pub fn key(name: &str, down: bool, held: Mods) {
    let Some(code) = code(name) else { return };
    *HELD.lock().unwrap_or_else(|e| e.into_inner()) = held;
    tell(code, down);
}

/// Sends text as keyboard typing, whatever the layout is.
pub fn write(text: &str) {
    for unit in text.encode_utf16() {
        if matches!(unit, 0x0a | 0x09) {
            // As a letter, many apps ignore these two.
            let key = if unit == 0x0a { VK_RETURN } else { VK_TAB };
            tell(key, true);
            tell(key, false);
            continue;
        }
        for up in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
            post_key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | up);
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_their_number() {
        assert_eq!(code("a"), Some(VK_A));
        assert_eq!(code("cmd"), Some(VK_CONTROL));
        assert_eq!(code("f12"), Some(VK_F12));
        assert_eq!(code("f"), Some(VK_F));
        assert!(!knows("f13") && !knows("nothing"));
    }
}

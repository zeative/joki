//! Joki's own layers on KDE under Wayland. KWin does not let clicks fall through a window that still uses
//! X11, so there the whole app speaks Wayland itself. A Wayland window cannot choose its place, except as a
//! layer of the desktop, which a small library adds to GTK.

use super::x::x;
use crate::os::Rect;
use gtk::gdk;
use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use std::ffi::{c_char, c_int, c_void};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use x11rb::protocol::randr::ConnectionExt as _;

type Ptr = *mut c_void;

struct Library {
    init: unsafe extern "C" fn(Ptr),
    set_layer: unsafe extern "C" fn(Ptr, c_int),
    set_monitor: unsafe extern "C" fn(Ptr, Ptr),
    set_anchor: unsafe extern "C" fn(Ptr, c_int, c_int),
    set_margin: unsafe extern "C" fn(Ptr, c_int, c_int),
    set_zone: unsafe extern "C" fn(Ptr, c_int),
    set_keys: unsafe extern "C" fn(Ptr, c_int),
    set_name: unsafe extern "C" fn(Ptr, *const c_char),
}

fn library() -> Option<&'static Library> {
    static KEPT: OnceLock<Option<Library>> = OnceLock::new();
    // SAFETY: opens a library of the system, and every function has the shape it has there.
    let open = || unsafe {
        let all = libc::dlopen(c"libgtk-layer-shell.so.0".as_ptr(), libc::RTLD_NOW);
        if all.is_null() {
            return None;
        }
        macro_rules! function {
            ($name:literal) => {{
                let f = libc::dlsym(all, $name.as_ptr());
                if f.is_null() {
                    return None;
                }
                std::mem::transmute::<Ptr, _>(f)
            }};
        }
        Some(Library {
            init: function!(c"gtk_layer_init_for_window"),
            set_layer: function!(c"gtk_layer_set_layer"),
            set_monitor: function!(c"gtk_layer_set_monitor"),
            set_anchor: function!(c"gtk_layer_set_anchor"),
            set_margin: function!(c"gtk_layer_set_margin"),
            set_zone: function!(c"gtk_layer_set_exclusive_zone"),
            set_keys: function!(c"gtk_layer_set_keyboard_mode"),
            set_name: function!(c"gtk_layer_set_namespace"),
        })
    };
    KEPT.get_or_init(open).as_ref()
}

/// This desktop needs it. `Some(false)`: but the library is missing.
pub fn needed() -> Option<bool> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let kde = desktop.to_uppercase().contains("KDE") && super::about::on_wayland();
    kde.then(|| library().is_some())
}

/// Joki's windows are such layers. Decided once, before GTK starts.
pub fn is_on() -> bool {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    *KNOWN.get_or_init(|| {
        let chosen = std::env::var("GDK_BACKEND").is_ok_and(|b| b == "wayland");
        chosen && needed() == Some(true)
    })
}

const LEFT: c_int = 0;
const TOP: c_int = 2;

/// Lays that window over everything. Only on the main thread, before it is shown.
pub fn lift(w: &gtk::Window) {
    const OVER_ALL: c_int = 3;
    /// Bars of the desktop do not push it away.
    const ANYWHERE: c_int = -1;
    const NO_KEYS: c_int = 0;
    let Some(l) = library() else { return };
    let p = pointer(w);
    // SAFETY: a living window of GTK, on its own thread.
    unsafe {
        (l.init)(p);
        (l.set_layer)(p, OVER_ALL);
        // KWin takes this for something of its own that is not a window.
        (l.set_name)(p, c"on-screen-display".as_ptr());
        (l.set_zone)(p, ANYWHERE);
        (l.set_keys)(p, NO_KEYS);
        for edge in [LEFT, TOP] {
            (l.set_anchor)(p, edge, 1);
        }
    }
    note_monitors();
}

fn pointer(w: &gtk::Window) -> Ptr {
    let p: *mut gtk::ffi::GtkWindow = w.to_glib_none().0;
    p.cast()
}

/// Puts it there. The place is counted from the corner of a display.
pub fn place(w: &gtk::Window, at: Rect) {
    let Some(l) = library() else { return };
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let c = at.centre();
    let Some(m) = display.monitor_at_point(c.x as i32, c.y as i32) else {
        return;
    };
    let on = m.geometry();
    let [x, y, wide, tall] = at.spot().map(|v| v.round() as i32);
    let monitor: *mut gdk::ffi::GdkMonitor = m.to_glib_none().0;
    // SAFETY: as above.
    unsafe {
        (l.set_monitor)(pointer(w), monitor.cast());
        (l.set_margin)(pointer(w), LEFT, x - on.x());
        (l.set_margin)(pointer(w), TOP, y - on.y());
    }
    w.set_size_request(wide.max(1), tall.max(1));
    w.resize(wide.max(1), tall.max(1));
}

static MONITORS: Mutex<Vec<Rect>> = Mutex::new(vec![]);

/// Every display as the desktop counts, the main one first. Only the main thread may ask GTK.
fn note_monitors() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let all = (0..display.n_monitors()).filter_map(|i| display.monitor(i));
    let all = all.map(|m| {
        let g = m.geometry();
        let [x, y, w, h] = [g.x(), g.y(), g.width(), g.height()].map(f64::from);
        (!m.is_primary(), Rect::new(x, y, w, h))
    });
    let mut all: Vec<(bool, Rect)> = all.collect();
    all.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.x.total_cmp(&b.1.x)));
    let new = all.into_iter().map(|(_, r)| r).collect();
    *MONITORS.lock().unwrap_or_else(|e| e.into_inner()) = new;
    static FOLLOWED: OnceLock<()> = OnceLock::new();
    if FOLLOWED.set(()).is_ok() {
        display.connect_monitor_added(|_, _| note_monitors());
        display.connect_monitor_removed(|_, _| note_monitors());
    }
}

pub fn monitors() -> Vec<Rect> {
    MONITORS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// A place that the X server told, for an app that still uses it. KWin makes its displays larger there
/// when everything on them is.
pub fn from_x(r: Rect) -> Rect {
    type Pairs = Vec<(Rect, Rect)>;
    static KNOWN: Mutex<Option<(Instant, Pairs)>> = Mutex::new(None);
    if !is_on() {
        return r;
    }
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = known
        .as_ref()
        .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(3));
    if !fresh {
        let all = || {
            let x = x()?;
            let all = x.conn.randr_get_monitors(x.root, true).ok()?.reply().ok()?;
            let all = all.monitors.iter();
            let spot = |m: &x11rb::protocol::randr::MonitorInfo| {
                Rect::new(m.x.into(), m.y.into(), m.width.into(), m.height.into())
            };
            Some(all.map(spot).collect::<Vec<_>>())
        };
        let (mut there, mut here) = (all().unwrap_or_default(), monitors());
        let by_place = |a: &Rect, b: &Rect| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y));
        there.sort_by(by_place);
        here.sort_by(by_place);
        let pairs = match there.len() == here.len() {
            true => there.into_iter().zip(here).collect(),
            false => vec![],
        };
        *known = Some((Instant::now(), pairs));
    }
    let pairs = known.as_ref().map(|(_, p)| p.clone()).unwrap_or_default();
    super::portal::carried(r, pairs.into_iter())
}

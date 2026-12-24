//! The windows of all apps. X11 tells everybody about them, and under Wayland `desk` does.

use super::x::{x, X};
use super::{desk, layer};
use crate::os::Rect;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask, MapState, StackMode,
};

/// The number that the X server or the desktop has for it.
pub type Id = i64;

/// Asks the desktop under Wayland, or else the X server.
fn ask<T>(
    id: Id,
    wayland: impl FnOnce(desk::Win) -> Option<T>,
    x11: impl FnOnce(&X, u32) -> Option<T>,
) -> Option<T> {
    match desk::look() {
        Some(_) => wayland(desk::find(id)?),
        None => x11(x()?, u32::try_from(id).ok()?),
    }
}

/// The windows of apps, frontmost first.
pub fn all() -> Vec<Id> {
    match desk::look() {
        Some(l) => l.windows.iter().map(|w| w.id).collect(),
        None => x().map_or(vec![], |x| x.windows().into_iter().map(Id::from).collect()),
    }
}

/// The window that gets the keys.
pub fn active() -> Option<Id> {
    match desk::look() {
        Some(l) => l.front,
        None => x()?.active().map(Id::from),
    }
}

pub fn pid(id: Id) -> Option<i32> {
    ask(id, |w| Some(w.pid).filter(|p| *p > 0), |x, n| x.pid(n))
}

/// The two names of the program that it belongs to.
pub fn class(id: Id) -> Option<(String, String)> {
    ask(id, |w| Some(w.class), |x, n| x.class(n))
}

pub fn title(id: Id) -> String {
    ask(id, |w| Some(w.title), |x, n| Some(x.title(n))).unwrap_or_default()
}

/// What its app draws, with its shadow. A title bar that the desktop puts around it is not a part of it.
pub fn outer(id: Id) -> Option<Rect> {
    let own = |w: desk::Win| match w.in_x {
        Some(n) => x()?.spot(n).map(layer::from_x),
        None => Some(w.outer),
    };
    ask(id, own, |x, n| x.spot(n))
}

/// The same without the shadow, which is what the user sees as the window.
pub fn body(id: Id) -> Option<Rect> {
    let own = |w: desk::Win| match w.in_x {
        Some(n) => x()?.body(n).map(layer::from_x),
        None => Some(w.body),
    };
    ask(id, own, |x, n| x.body(n))
}

/// Its app is told where it is on the screen. Under Wayland none is, except those that still use X11.
pub fn knows_its_place(id: Id) -> bool {
    ask(id, |w| Some(w.in_x.is_some()), |_, _| Some(true)).unwrap_or(false)
}

/// The window that it belongs to, for a dialog.
pub fn over(id: Id) -> Option<Id> {
    let x11 = |x: &X, n| {
        let all = x.numbers(n, "WM_TRANSIENT_FOR")?;
        all.first().copied().map(Id::from)
    };
    ask(id, |w| w.over, x11)
}

/// What lies over the windows of the same app for a moment: menus, and lists to choose from. Not every
/// toolkit needs a window of its own for that.
pub fn popups(of: Id) -> Vec<Id> {
    if let Some(l) = desk::look().filter(|_| !knows_its_place(of)) {
        let own = l.windows.iter().find(|w| w.id == of).map(|w| w.pid);
        let all = l.windows.iter();
        let all = all.filter(|w| !w.regular && w.id != of && Some(w.pid) == own);
        return all.map(|w| w.id).collect();
    }
    let read = || {
        let (x, own) = (x()?, pid(of)?);
        let all = x.conn.query_tree(x.root).ok()?.reply().ok()?.children;
        let ask = |w: &u32| x.conn.get_window_attributes(*w).ok();
        let asked: Vec<_> = all.iter().map(ask).collect();
        let mut out = vec![];
        for (w, a) in all.into_iter().zip(asked).rev() {
            let Some(a) = a.and_then(|a| a.reply().ok()) else {
                continue;
            };
            let up = a.map_state == MapState::VIEWABLE && a.override_redirect;
            if up && x.pid(w) == Some(own) {
                out.push(Id::from(w));
            }
        }
        Some(out)
    };
    read().unwrap_or_default()
}

/// The user can see it, and it is a window and not a panel.
pub fn is_regular(id: Id) -> bool {
    let x11 = |x: &X, n| {
        let shown = x.conn.get_window_attributes(n).ok()?.reply().ok()?;
        if shown.map_state != MapState::VIEWABLE {
            return None;
        }
        let kind = x.numbers(n, "_NET_WM_WINDOW_TYPE");
        let Some(kind) = kind.and_then(|k| k.first().copied()) else {
            return Some(true);
        };
        let all = ["NORMAL", "DIALOG"];
        let mut all = all.iter().map(|k| format!("_NET_WM_WINDOW_TYPE_{k}"));
        Some(all.any(|k| x.atom(&k) == Some(kind)))
    };
    ask(id, |w| Some(w.regular), x11).unwrap_or(false)
}

/// Brings it to the front. The window manager is asked as a panel would, because it may ignore an
/// ordinary app.
pub fn show(id: Id) {
    const PANEL: u32 = 2;
    if desk::look().is_some() {
        return desk::show(id);
    }
    let ask = || {
        let (x, window) = (x()?, u32::try_from(id).ok()?);
        let kind = x.atom("_NET_ACTIVE_WINDOW")?;
        let event = ClientMessageEvent::new(32, window, kind, [PANEL, 0, 0, 0, 0]);
        let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        x.conn.send_event(false, x.root, to, event).ok()?;
        x.conn.flush().ok()
    };
    ask();
}

/// Puts it on top itself, where that is allowed, and asks again.
pub fn lift(id: Id) {
    if let (None, Some(x), Ok(n)) = (desk::look(), x(), u32::try_from(id)) {
        let top = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        let _ = x.conn.configure_window(n, &top);
    }
    show(id);
}

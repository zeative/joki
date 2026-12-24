//! The displays and the windows, through X11.

use super::x::x;
use crate::os::{Brim, Display, Pane, Point, Rect};
use std::sync::atomic::{AtomicU64, Ordering};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, MapState};

/// How many pixels of the screen go into one CSS pixel. GTK has the same scale for every display, and
/// only tells it on the main thread.
static SCALE: AtomicU64 = AtomicU64::new(0);

pub(super) fn note_scale(scale: f64) {
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

pub(super) fn scale() -> f64 {
    match f64::from_bits(SCALE.load(Ordering::Relaxed)) {
        k if k > 0.0 => k,
        _ => 1.0,
    }
}

/// All monitors. The first is the main screen.
pub fn displays() -> Vec<Display> {
    let read = || {
        let x = x()?;
        let all = x.conn.randr_get_monitors(x.root, true).ok()?.reply().ok()?;
        let mut all = all.monitors;
        all.sort_by_key(|m| !m.primary);
        let spot = |m: &x11rb::protocol::randr::MonitorInfo| {
            Rect::new(m.x.into(), m.y.into(), m.width.into(), m.height.into())
        };
        Some(all.iter().map(spot).collect::<Vec<_>>())
    };
    let known = read().unwrap_or_default();
    let known = match known.is_empty() {
        true => vec![Rect::new(0.0, 0.0, 1920.0, 1080.0)],
        false => known,
    };
    let scale = scale();
    known
        .iter()
        .map(|spot| Display { spot: *spot, scale })
        .collect()
}

/// The display that place is on, or the main one.
pub fn display_at(p: Point) -> Display {
    let all = displays();
    *all.iter().find(|d| d.spot.holds(p)).unwrap_or(&all[0])
}

/// Regular windows currently shown, frontmost first, without panels and Joki's own layers.
pub fn panes() -> Vec<Pane> {
    let Some(x) = x() else { return vec![] };
    let list = x.numbers(x.root, "_NET_CLIENT_LIST_STACKING");
    let normal = x.atom("_NET_WM_WINDOW_TYPE_NORMAL");
    let dialog = x.atom("_NET_WM_WINDOW_TYPE_DIALOG");
    let read = |window: &u32| {
        let shown = x.conn.get_window_attributes(*window).ok()?.reply().ok()?;
        if shown.map_state != MapState::VIEWABLE {
            return None;
        }
        let kind = x.numbers(*window, "_NET_WM_WINDOW_TYPE");
        let kind = kind.and_then(|k| k.first().copied());
        if kind.is_some() && kind != normal && kind != dialog {
            return None;
        }
        let size = x.conn.get_geometry(*window).ok()?.reply().ok()?;
        let at = x.conn.translate_coordinates(*window, x.root, 0, 0);
        let at = at.ok()?.reply().ok()?;
        let spot = Rect::new(
            at.dst_x.into(),
            at.dst_y.into(),
            size.width.into(),
            size.height.into(),
        );
        let pid = x.numbers(*window, "_NET_WM_PID");
        let pid = pid.and_then(|p| p.first().copied()).unwrap_or(0) as i32;
        (spot.w > 120.0 && spot.h > 80.0).then(|| Pane {
            id: i64::from(*window),
            pid,
            app: super::apps::name_of(*window, pid),
            spot,
        })
    };
    let list = list.unwrap_or_default();
    list.iter().rev().filter_map(read).collect()
}

/// The top edge of the display with that bounds, or of the main one. A bar at the top belongs to the
/// desktop and stays above every window, so the island hangs from its lower edge. Main thread only.
pub fn brim(active: Option<Rect>) -> Option<Brim> {
    use gtk::prelude::MonitorExt;
    let all = displays();
    let found = active.and_then(|a| all.iter().find(|d| d.spot.starts_at(&a, 2.0)));
    let d = found.unwrap_or(&all[0]);
    let k = d.scale;
    let middle = d.spot.centre();
    let screen = gtk::gdk::Display::default()
        .and_then(|g| g.monitor_at_point((middle.x / k) as i32, (middle.y / k) as i32));
    let top = screen.map_or(0.0, |m| {
        let (all, free) = (m.geometry(), m.workarea());
        f64::from((free.y() - all.y()).clamp(0, 200)) * k
    });
    Some(Brim {
        screen: Rect::new(d.spot.x, d.spot.y + top, d.spot.w, d.spot.h - top),
        scale: k,
        notch: 0.0,
        bar: 0.0,
        below: 0.0,
    })
}

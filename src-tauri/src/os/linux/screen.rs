//! The displays and the windows. X11 knows the displays under Wayland too.

use super::x::x;
use super::{layer, wins};
use crate::os::{Brim, Display, Pane, Point, Rect};
use std::sync::atomic::{AtomicU64, Ordering};
use x11rb::protocol::randr::ConnectionExt as _;

/// How many pixels of the screen go into one CSS pixel. GTK has the same scale for every display, and
/// only tells it on the main thread.
static SCALE: AtomicU64 = AtomicU64::new(0);

pub(super) fn note_scale(scale: f64) {
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

pub(super) fn scale() -> f64 {
    // There the desktop counts like CSS does.
    if layer::is_on() {
        return 1.0;
    }
    match f64::from_bits(SCALE.load(Ordering::Relaxed)) {
        k if k > 0.0 => k,
        _ => 1.0,
    }
}

/// All monitors. The first is the main screen.
pub fn displays() -> Vec<Display> {
    if layer::is_on() {
        let all = layer::monitors();
        if !all.is_empty() {
            let scale = 1.0;
            return all.iter().map(|s| Display { spot: *s, scale }).collect();
        }
    }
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
    let read = |id: wins::Id| {
        let spot = wins::is_regular(id).then(|| wins::body(id)).flatten()?;
        let pid = wins::pid(id).unwrap_or(0);
        (spot.w > 120.0 && spot.h > 80.0).then(|| Pane {
            id,
            pid,
            app: super::apps::name_of(id, pid),
            spot,
        })
    };
    wins::all().into_iter().filter_map(read).collect()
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

//! Pictures of windows, through the Composite extension. The server keeps the whole content of every
//! window, so one can be seen on its own, whatever lies over it.

use super::screen;
use super::x::{x, X};
use crate::eyes::Feed;
use crate::os::absent::missing;
use crate::os::photo::Photo;
use crate::os::{Pane, Point, Rect};
use joki_core::t;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::composite::{ConnectionExt as _, Redirect};
use x11rb::protocol::xproto::{ConnectionExt as _, Drawable, ImageFormat, Window};

fn blind() -> String {
    missing("motret layar", "take pictures of the screen")
}

pub fn ready(_prompt: bool) -> Result<(), String> {
    let works = || {
        let x = x()?;
        x.conn.composite_query_version(0, 4).ok()?.reply().ok()
    };
    match super::about::on_wayland() || works().is_none() {
        true => Err(blind()),
        false => Ok(()),
    }
}

/// The pixels of a part of a window or of the whole screen.
fn grab(x: &X, from: Drawable, part: Rect) -> Option<Photo> {
    let [left, top, w, h] = part.spot().map(|v| v.round());
    let (w, h) = (w as u16, h as u16);
    let ask = x.conn.get_image(
        ImageFormat::Z_PIXMAP,
        from,
        left as i16,
        top as i16,
        w,
        h,
        !0,
    );
    let got = ask.ok()?.reply().ok()?;
    // Four bytes per pixel, blue first, as every server of the last decades does.
    let row = got.data.len() / usize::from(h.max(1));
    (got.depth >= 24)
        .then(|| Photo::new(w.into(), h.into(), row, &got.data))
        .flatten()
}

/// A part of one window, in units of the whole screen.
fn part_of(x: &X, window: Window, spot: Rect, part: Rect) -> Option<Photo> {
    let part = part.meet(&spot)?;
    let inside = Rect::new(part.x - spot.x, part.y - spot.y, part.w, part.h);
    // With a compositor this is already so, and then the server says no, which is fine.
    let asked = x
        .conn
        .composite_redirect_window(window, Redirect::AUTOMATIC);
    let _ = asked.ok()?.check();
    let pixmap = x.conn.generate_id().ok()?;
    let named = x.conn.composite_name_window_pixmap(window, pixmap).ok()?;
    named.check().ok()?;
    let photo = grab(x, pixmap, inside);
    let _ = x.conn.free_pixmap(pixmap);
    photo
}

/// This part of the screen, but only the window of that app.
pub fn snap(area: Rect, pid: i32, most: f64) -> Result<Photo, String> {
    ready(false)?;
    let mut own = screen::panes().into_iter().filter(|p| p.pid == pid);
    let pane = own.find(|p| p.spot.overlaps(&area));
    let pane = pane.ok_or("that app has no window on screen")?;
    let photo = x().and_then(|x| part_of(x, pane.id as Window, pane.spot, area));
    Ok(photo.ok_or_else(blind)?.within(most))
}

/// One window by its number, also when it is behind another one.
pub fn window(id: i64) -> Result<Photo, String> {
    ready(false)?;
    let pane = screen::panes().into_iter().find(|p| p.id == id);
    let pane = pane.ok_or("that window is not on screen any more")?;
    let photo = x().and_then(|x| part_of(x, pane.id as Window, pane.spot, pane.spot));
    photo.ok_or_else(blind)
}

pub fn window_jpeg(id: i64) -> Result<String, String> {
    window(id)?.jpeg_within(1280.0)
}

pub fn window_at(pid: i32, area: &Rect) -> Result<String, String> {
    let mut own = screen::panes().into_iter().filter(|p| p.pid == pid);
    let pane = own.find(|p| p.spot.starts_at(area, 6.0));
    let pane = pane.ok_or(t("Jendela aktif nggak ketemu.", "No active window found."))?;
    window_jpeg(pane.id)
}

/// Everything the user sees around the mouse.
pub fn around(at: Point) -> Result<Photo, String> {
    ready(false)?;
    let all = screen::display_at(at).spot;
    let part = Rect::new(at.x - 160.0, at.y - 60.0, 460.0, 190.0);
    let part = part.meet(&all).ok_or_else(blind)?;
    x().and_then(|x| grab(x, x.root, part)).ok_or_else(blind)
}

/// The live picture of a part of the screen. It stops when dropped.
pub struct Stream(Arc<AtomicBool>);

impl Drop for Stream {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Stream {
    /// Joki's own layers are left out by looking at the window below them.
    pub fn open(area: Rect, wide: f64, feed: Arc<Feed>) -> Result<Self, String> {
        ready(false)?;
        let own = std::process::id() as i32;
        let under = |p: &Pane| p.pid != own && p.spot.holds(area.centre());
        let pane = screen::panes().into_iter().find(under);
        let pane = pane.ok_or("there is no window there")?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            const EVERY: Duration = Duration::from_micros(16_667);
            let mut last = vec![];
            let mut next = Instant::now();
            while !stopped.load(Ordering::Relaxed) {
                let at = Instant::now();
                let photo = x().and_then(|x| part_of(x, pane.id as Window, pane.spot, area));
                let Some(photo) = photo else { break };
                let photo = photo.within(wide);
                if let Some((l, px)) = photo.pixels() {
                    if px != last {
                        last = px.to_vec();
                        feed.show(l.w, l.h, l.row, last.clone(), at);
                    }
                }
                next = (next + EVERY).max(Instant::now());
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        Ok(Self(stop))
    }
}

//! Pictures of windows, through the Composite extension. The server keeps the whole content of every
//! window, so one can be seen on its own, whatever lies over it. Under Wayland the desktop gives such a
//! picture, and the live one comes from the portal.

use super::about::on_wayland;
use super::portal::{self, portal};
use super::x::{x, X};
use super::{desk, screen, wins};
use crate::eyes::Feed;
use crate::os::photo::Photo;
use crate::os::plain::eyes::blind;
use crate::os::{about, Pane, Point, Rect};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::composite::{ConnectionExt as _, Redirect};
use x11rb::protocol::damage::{ConnectionExt as _, ReportLevel};
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::{ConnectionExt as _, Drawable, ImageFormat, Pixmap, Window};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::NONE;

pub use crate::os::plain::eyes::{closer, screens, window, window_at, window_jpeg};

/// This part of the screen, but only what belongs to that app, with its open menus and lists.
pub fn snap(area: Rect, pid: i32, most: f64) -> Result<Photo, String> {
    ready(false)?;
    let own = |p: &Pane| p.pid == pid && p.spot.overlaps(&area);
    let pane = screen::panes().into_iter().find(own);
    let pane = pane.ok_or("that app has no window on screen")?;
    let part = area.meet(&pane.spot).ok_or_else(blind)?;
    let mut photo = part_of(&pane, part).ok_or_else(blind)?;
    // From the lowest to the one that lies on top.
    for id in wins::popups(pane.id).into_iter().rev() {
        let Some(spot) = wins::body(id).filter(|b| b.w > 8.0 && b.h > 8.0) else {
            continue;
        };
        let popup = Pane {
            id,
            pid,
            app: String::new(),
            spot,
        };
        let Some(there) = spot.meet(&part) else {
            continue;
        };
        if let Some(p) = part_of(&popup, there) {
            let at = [there.x - part.x, there.y - part.y, there.w, there.h];
            photo.lay(p, at.map(|v| v.round().max(0.0) as usize));
        }
    }
    Ok(photo.within(most))
}

pub fn ready(_prompt: bool) -> Result<(), String> {
    if on_wayland() {
        return portal::ready();
    }
    let works = || {
        let x = x()?;
        x.conn.composite_query_version(0, 4).ok()?.reply().ok()
    };
    match works().is_none() {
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
pub(in crate::os) fn part_of(pane: &Pane, part: Rect) -> Option<Photo> {
    if on_wayland() {
        return match desk::has_pictures() {
            true => desk::picture(pane.id, part),
            false => uncovered(pane, part),
        };
    }
    let x = x()?;
    let window = pane.id as Window;
    let part = part.meet(&pane.spot)?;
    // The picture has the whole window, with the shadow around it.
    let [left, _, top, _] = x.shadow(window);
    let (x0, y0) = (pane.spot.x - left, pane.spot.y - top);
    let inside = Rect::new(part.x - x0, part.y - y0, part.w, part.h);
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

/// From the picture of the display. Nothing if another window lies over it, because that one may be
/// private.
fn uncovered(pane: &Pane, part: Rect) -> Option<Photo> {
    let part = part.meet(&pane.spot)?;
    let own = std::process::id() as i32;
    let above = wins::all().into_iter().take_while(|w| *w != pane.id);
    let mut above = above.filter(|w| wins::pid(*w) != Some(own));
    let hidden = above.any(|w| wins::body(w).is_some_and(|b| b.overlaps(&part)));
    let p = (!hidden).then(portal).flatten()?;
    p.screen_at(part.centre())?.take(part)
}

/// Everything the user sees around the mouse.
pub fn around(at: Point) -> Result<Photo, String> {
    ready(false)?;
    let all = screen::display_at(at).spot;
    let part = Rect::new(at.x - 160.0, at.y - 60.0, 460.0, 190.0);
    let part = part.meet(&all).ok_or_else(blind)?;
    if on_wayland() {
        let photo = portal().and_then(|p| p.screen_at(at)?.take(part));
        return photo.ok_or_else(blind);
    }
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
    /// Joki's own layers are left out by looking at the window below them. The server says when that
    /// window was drawn, so a picture is taken right then and not at the next beat of a clock.
    pub fn open(area: Rect, wide: f64, feed: Arc<Feed>) -> Result<Self, String> {
        ready(false)?;
        if on_wayland() {
            return Self::from_portal(area, wide, feed);
        }
        let own = std::process::id() as i32;
        let under = |p: &Pane| p.pid != own && p.spot.holds(area.centre());
        let pane = screen::panes().into_iter().find(under);
        let pane = pane.ok_or("there is no window there")?;
        let mut watch = Watch::new(&pane, area).ok_or_else(blind)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            const LEAST: Duration = Duration::from_micros(14_000);
            let _alert = about::Alert::new();
            let mut last: Vec<u8> = vec![];
            let mut at = Instant::now();
            while !stopped.load(Ordering::Relaxed) {
                let begun = Instant::now();
                if let Some(photo) = watch.take().map(|p| p.within(wide)) {
                    if let Some((l, px)) = photo.pixels() {
                        if px != last {
                            last = px.to_vec();
                            feed.show(l.w, l.h, l.row, last.clone(), at);
                        }
                    }
                }
                std::thread::sleep(LEAST.saturating_sub(begun.elapsed()));
                match watch.wait(&stopped) {
                    Some(when) => at = when,
                    None => break,
                }
            }
        });
        Ok(Self(stop))
    }
}

impl Stream {
    /// The picture of the display as the user sees it, whenever the desktop has drawn a new one.
    fn from_portal(area: Rect, wide: f64, feed: Arc<Feed>) -> Result<Self, String> {
        let p = portal().ok_or_else(blind)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            let _alert = about::Alert::new();
            let (mut seen, mut last) = (0, vec![]);
            while !stopped.load(Ordering::Relaxed) {
                let Some(s) = p.screen_at(area.centre()) else {
                    break;
                };
                let Some((count, at)) = s.wait(seen, Duration::from_millis(100)) else {
                    continue;
                };
                seen = count;
                let Some(photo) = s.take(area).map(|p| p.within(wide)) else {
                    continue;
                };
                if let Some((l, px)) = photo.pixels() {
                    if px != last {
                        last = px.to_vec();
                        feed.show(l.w, l.h, l.row, last.clone(), at);
                    }
                }
            }
        });
        Ok(Self(stop))
    }
}

/// Memory that the server writes a picture into, so it does not have to be sent.
struct Shared {
    at: *mut u8,
    size: usize,
    number: u32,
}

// SAFETY: only the thread that has it reads it, after the server has said that it is done.
unsafe impl Send for Shared {}

impl Shared {
    fn new(conn: &RustConnection, size: usize) -> Option<Self> {
        conn.shm_query_version().ok()?.reply().ok()?;
        // SAFETY: plain calls for a piece of memory that belongs to nobody else.
        unsafe {
            let id = libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o600);
            if id < 0 {
                return None;
            }
            let at = libc::shmat(id, std::ptr::null(), 0);
            let number = conn.generate_id().ok();
            let known = number.is_some_and(|n| {
                let asked = conn.shm_attach(n, id as u32, false);
                asked.is_ok_and(|a| a.check().is_ok())
            });
            // It goes away by itself once both sides have let go of it.
            libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
            if at as isize == -1 {
                return None;
            }
            let this = Self {
                at: at.cast(),
                size,
                number: number?,
            };
            known.then_some(this)
        }
    }

    fn pixels(&self) -> &[u8] {
        // SAFETY: the memory has this size for as long as this lives.
        unsafe { std::slice::from_raw_parts(self.at, self.size) }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: it is not used after this.
        unsafe { libc::shmdt(self.at.cast()) };
    }
}

/// One window that is watched, on a connection of its own, so nothing else is in the way.
struct Watch {
    conn: RustConnection,
    window: Window,
    pixmap: Pixmap,
    /// Its part, in the pixels of the window.
    part: [u16; 4],
    shared: Option<Shared>,
}

impl Watch {
    fn new(pane: &Pane, area: Rect) -> Option<Self> {
        let x = x()?;
        let window = pane.id as Window;
        let part = area.meet(&pane.spot)?;
        let [left, _, top, _] = x.shadow(window);
        let (x0, y0) = (pane.spot.x - left, pane.spot.y - top);
        let part = [part.x - x0, part.y - y0, part.w, part.h].map(|v| v.round().max(0.0) as u16);
        let (conn, _) = x11rb::connect(None).ok()?;
        conn.composite_query_version(0, 4).ok()?.reply().ok()?;
        conn.damage_query_version(1, 1).ok()?.reply().ok()?;
        let asked = conn.composite_redirect_window(window, Redirect::AUTOMATIC);
        let _ = asked.ok()?.check();
        let damage = conn.generate_id().ok()?;
        // Told once, until the damage is taken away again.
        conn.damage_create(damage, window, ReportLevel::NON_EMPTY)
            .ok()?
            .check()
            .ok()?;
        let size = usize::from(part[2]) * usize::from(part[3]) * 4;
        let shared = Shared::new(&conn, size);
        let mut this = Self {
            conn,
            window,
            pixmap: NONE,
            part,
            shared,
        };
        this.name()?;
        Some(this)
    }

    /// The content of a window gets another number whenever its size changes.
    fn name(&mut self) -> Option<()> {
        if self.pixmap != NONE {
            let _ = self.conn.free_pixmap(self.pixmap);
        }
        self.pixmap = self.conn.generate_id().ok()?;
        let named = self
            .conn
            .composite_name_window_pixmap(self.window, self.pixmap);
        named.ok()?.check().ok()
    }

    fn take(&mut self) -> Option<Photo> {
        let [left, top, w, h] = self.part;
        let (x, y) = (left as i16, top as i16);
        let kind: u8 = ImageFormat::Z_PIXMAP.into();
        for _ in 0..2 {
            let photo = match &self.shared {
                Some(s) => {
                    let asked =
                        self.conn
                            .shm_get_image(self.pixmap, x, y, w, h, !0, kind, s.number, 0);
                    let done = asked.ok()?.reply().is_ok();
                    let row = usize::from(w) * 4;
                    done.then(|| Photo::new(w.into(), h.into(), row, s.pixels()))
                }
                None => {
                    let asked =
                        self.conn
                            .get_image(ImageFormat::Z_PIXMAP, self.pixmap, x, y, w, h, !0);
                    let got = asked.ok()?.reply().ok();
                    got.map(|g| {
                        let row = g.data.len() / usize::from(h.max(1));
                        Photo::new(w.into(), h.into(), row, &g.data)
                    })
                }
            };
            if let Some(p) = photo {
                return p;
            }
            self.name()?;
        }
        None
    }

    /// Until something is drawn in the window. Tells when that was, or `None` when it is over.
    fn wait(&self, stopped: &AtomicBool) -> Option<Instant> {
        loop {
            if stopped.load(Ordering::Relaxed) {
                return None;
            }
            let mut drawn = false;
            while let Some(event) = self.conn.poll_for_event().ok()? {
                if let Event::DamageNotify(d) = event {
                    drawn = true;
                    let _ = self.conn.damage_subtract(d.damage, NONE, NONE);
                }
            }
            let _ = self.conn.flush();
            if drawn {
                return Some(Instant::now());
            }
            let mut fd = libc::pollfd {
                fd: self.conn.stream().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one entry, which lives during the call.
            unsafe { libc::poll(&mut fd, 1, 20) };
        }
    }
}

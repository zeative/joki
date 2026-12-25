//! Pictures of windows. Windows lets every window draw itself into a picture on request, whatever lies
//! over it, so other apps and Joki's own layers are never in there. What moves is watched in another
//! way, see `capture`.

use super::{capture, picture, screen};
use crate::eyes::Feed;
use crate::os::photo::Photo;
use crate::os::plain::eyes::{blind, Stream as Slow};
use crate::os::{Pane, Point, Rect};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, CAPTUREBLT, DIB_RGB_COLORS, HDC, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsHungAppWindow};

pub use crate::os::plain::eyes::{closer, screens, window, window_at, window_jpeg};

pub fn ready(_prompt: bool) -> Result<(), String> {
    Ok(())
}

/// A picture of that size, filled by `draw`.
fn paint(w: i32, h: i32, draw: impl FnOnce(HDC, HDC) -> bool) -> Option<Photo> {
    unsafe {
        let screen = GetDC(None);
        let paper = CreateCompatibleDC(Some(screen));
        let about = picture::head(w, h);
        let mut px = std::ptr::null_mut();
        let made = CreateDIBSection(Some(paper), &about, DIB_RGB_COLORS, &mut px, None, 0).ok();
        let photo = made.and_then(|bitmap| {
            let old = SelectObject(paper, bitmap.into());
            let done = draw(paper, screen) && !px.is_null();
            let row = w as usize * 4;
            // The length is what was asked for, and the bitmap is still there.
            let photo = done.then(|| {
                let raw = std::slice::from_raw_parts(px.cast::<u8>(), row * h as usize);
                Photo::new(w as usize, h as usize, row, raw)
            });
            SelectObject(paper, old);
            let _ = DeleteObject(bitmap.into());
            photo.flatten()
        });
        let _ = DeleteDC(paper);
        ReleaseDC(None, screen);
        photo
    }
}

/// The whole window, with the invisible border that Windows adds, and where that lies.
fn print(window: HWND) -> Option<(Photo, Rect)> {
    // Also what is drawn by the graphics card, as in browsers.
    const FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
    let mut r = RECT::default();
    unsafe { GetWindowRect(window, &mut r) }.ok()?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    // It would wait for an app that hangs.
    if w < 1 || h < 1 || unsafe { IsHungAppWindow(window) }.as_bool() {
        return None;
    }
    let photo = paint(w, h, |paper, _| {
        unsafe { PrintWindow(window, paper, FULL_CONTENT) }.as_bool()
    })?;
    Some((photo, screen::rect(r)))
}

/// Nothing was drawn at all.
fn is_blank(photo: &Photo) -> bool {
    let Some((l, px)) = photo.pixels() else {
        return true;
    };
    let rows = px.chunks(l.row).step_by(3);
    rows.flat_map(|r| r.chunks_exact(l.step).step_by(5))
        .all(|p| p[..3] == [0, 0, 0])
}

/// One window by itself, and where it lies. Some games do not draw themselves on request, and what
/// Windows enlarges for an old app would come out small.
fn whole(window: HWND) -> Option<(Photo, Rect)> {
    let middle = screen::bounds(window)?.centre();
    let own = f64::from(unsafe { GetDpiForWindow(window) }) / 96.0;
    let enlarged = own > 0.0 && (screen::display_at(middle).scale - own).abs() > 0.01;
    let printed = match enlarged {
        true => None,
        false => print(window).filter(|(p, _)| !is_blank(p)),
    };
    printed
        .or_else(|| capture::once(window))
        .or_else(|| print(window))
}

/// Lays these windows over each other as they lie on the screen, the last one on top, and cuts out that
/// part. What none of them covers stays black.
fn together(windows: &[HWND], part: Rect) -> Option<Photo> {
    let [x, y, w, h] = part.spot().map(|v| v.round() as i64);
    if w < 1 || h < 1 {
        return None;
    }
    let row = w as usize * 4;
    let mut out = vec![0u8; row * h as usize];
    let mut any = false;
    for (photo, at) in windows.iter().filter_map(|w| whole(*w)) {
        let (l, px) = photo.pixels()?;
        let (left, top) = (at.x.round() as i64 - x, at.y.round() as i64 - y);
        let across = left.max(0)..(left + l.w as i64).min(w);
        for to in top.max(0)..(top + l.h as i64).min(h) {
            if across.is_empty() {
                break;
            }
            let from = (to - top) as usize * l.row + (across.start - left) as usize * 4;
            let long = (across.end - across.start) as usize * 4;
            let to = to as usize * row + across.start as usize * 4;
            out[to..to + long].copy_from_slice(&px[from..from + long]);
            any = true;
        }
    }
    any.then(|| Photo::new(w as usize, h as usize, row, &out))
        .flatten()
}

/// A part of one window, in units of the whole screen.
pub(in crate::os) fn part_of(pane: &Pane, part: Rect) -> Option<Photo> {
    together(&[HWND(pane.id as *mut _)], part.meet(&pane.spot)?)
}

/// This part of the screen, but only what belongs to that app, with its open menus and dialogs.
pub fn snap(area: Rect, pid: i32, most: f64) -> Result<Photo, String> {
    const MOST: usize = 6;
    let mut own: Vec<HWND> = vec![];
    for w in screen::stack() {
        let there = screen::bounds(w).filter(|b| b.overlaps(&area));
        let Some(b) = there.filter(|_| super::apps::pid_of(w) == pid && !screen::is_shadow(w))
        else {
            continue;
        };
        own.push(w);
        // Nothing behind this one can be seen.
        let covers = [
            area.x - b.x,
            area.y - b.y,
            b.right() - area.right(),
            b.bottom() - area.bottom(),
        ];
        if screen::is_regular(w) && covers.iter().all(|d| *d >= -2.0) || own.len() >= MOST {
            break;
        }
    }
    own.reverse();
    let photo = together(&own, area).ok_or_else(blind)?;
    Ok(photo.within(most))
}

/// Everything the user sees around the mouse.
pub fn around(at: Point) -> Result<Photo, String> {
    let all = screen::display_at(at).spot;
    let part = Rect::new(at.x - 160.0, at.y - 60.0, 460.0, 190.0);
    let part = part.meet(&all).ok_or_else(blind)?;
    let [x, y, w, h] = part.spot().map(|v| v.round() as i32);
    paint(w, h, |paper, screen| {
        unsafe { BitBlt(paper, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT) }.is_ok()
    })
    .ok_or_else(blind)
}

/// The live picture of a part of the screen. It stops when dropped.
pub enum Stream {
    Live(Arc<AtomicBool>),
    /// Where Windows cannot do that, one picture after the other.
    Slow {
        _it: Slow,
    },
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Self::Live(stop) = self {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Stream {
    /// Joki's own layers are left out by looking at the window below them.
    pub fn open(area: Rect, wide: f64, feed: Arc<Feed>) -> Result<Self, String> {
        let own = std::process::id() as i32;
        let under = |p: &Pane| p.pid != own && p.spot.holds(area.centre());
        let pane = screen::panes().into_iter().find(under);
        let pane = pane.ok_or("there is no window there")?;
        let stop = Arc::new(AtomicBool::new(false));
        let to = feed.clone();
        let live = capture::follow(
            HWND(pane.id as *mut _),
            area,
            stop.clone(),
            move |photo, at| {
                let photo = photo.within(wide);
                if let Some((l, px)) = photo.pixels() {
                    to.show(l.w, l.h, l.row, px.to_vec(), at);
                }
            },
        );
        match live {
            Ok(()) => Ok(Self::Live(stop)),
            Err(e) => {
                stop.store(true, Ordering::Relaxed);
                crate::log::write(&format!("no live picture: {e}"));
                std::thread::sleep(Duration::from_millis(20));
                Slow::open(area, wide, feed).map(|it| Self::Slow { _it: it })
            }
        }
    }
}

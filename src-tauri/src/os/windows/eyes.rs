//! Pictures of windows. Windows lets every window draw itself into a picture on request, whatever lies
//! over it, so other apps and Joki's own layers are never in there.

use super::screen;
use crate::os::photo::Photo;
use crate::os::plain::eyes::blind;
use crate::os::{Pane, Point, Rect};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, DIB_RGB_COLORS, HDC, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

pub use crate::os::plain::eyes::{screens, snap, window, window_at, window_jpeg, Stream};

pub fn ready(_prompt: bool) -> Result<(), String> {
    Ok(())
}

/// A picture of that size, filled by `draw`.
fn paint(w: i32, h: i32, draw: impl FnOnce(HDC, HDC) -> bool) -> Option<Photo> {
    unsafe {
        let screen = GetDC(None);
        let paper = CreateCompatibleDC(Some(screen));
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // Upside down is the usual way, and a minus says that it is not.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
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

/// A part of one window, in units of the whole screen.
pub(in crate::os) fn part_of(pane: &Pane, part: Rect) -> Option<Photo> {
    // Also what is drawn by the graphics card, as in browsers.
    const FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
    let window = HWND(pane.id as *mut _);
    let mut r = RECT::default();
    unsafe { GetWindowRect(window, &mut r) }.ok()?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 1 || h < 1 {
        return None;
    }
    let all = paint(w, h, |paper, _| {
        unsafe { PrintWindow(window, paper, FULL_CONTENT) }.as_bool()
    })?;
    let whole = Rect::new(r.left.into(), r.top.into(), w.into(), h.into());
    let part = part.meet(&whole)?;
    let [x, y, w, h] = [part.x - whole.x, part.y - whole.y, part.w, part.h];
    let [x, y, w, h] = [x, y, w, h].map(|v| v.round() as usize);
    let (l, px) = all.pixels()?;
    let from = y * l.row + x * 4;
    Photo::new(w, h.min(l.h - y), l.row, &px[from..])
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

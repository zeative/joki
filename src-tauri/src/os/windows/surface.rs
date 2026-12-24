//! What Joki's own windows need from Win32. Unless it says otherwise, this runs on the main thread.
//!
//! The layers are shown, hidden and changed here only, and never through Tauri: it does not know that
//! they are visible, and hides them again with the next thing it changes.

use super::screen;
use crate::os::Rect;
use tauri::{AppHandle, Manager, WebviewWindow};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, WINDOW_EX_STYLE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

fn hwnd(w: &WebviewWindow) -> Option<HWND> {
    // Tauri may use another version of the same library, so only the number is taken over.
    w.hwnd().ok().map(|h| HWND(h.0.cast()))
}

/// Turns properties of a window on or off, and leaves the others as they are.
fn style(h: HWND, what: WINDOW_EX_STYLE, on: bool) {
    unsafe {
        let old = GetWindowLongW(h, GWL_EXSTYLE);
        let new = match on {
            true => old | what.0 as i32,
            false => old & !(what.0 as i32),
        };
        if new != old {
            SetWindowLongW(h, GWL_EXSTYLE, new);
            let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, same);
        }
    }
}

/// Above everything, never in front of the user's app, and not something to switch to.
pub fn float(w: &WebviewWindow) {
    let Some(h) = hwnd(w) else { return };
    style(h, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, true);
    let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, still) };
}

/// The app window stops at its maximum size, which Tauri already guards.
pub fn keep_small(_: &WebviewWindow) {}

/// Shows it above everything, without taking the focus from the app the user works in.
pub fn show(w: &WebviewWindow) {
    let Some(h) = hwnd(w) else { return };
    let quietly = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, quietly) };
}

pub fn hide(w: &WebviewWindow) {
    let Some(h) = hwnd(w) else { return };
    let _ = unsafe { ShowWindow(h, SW_HIDE) };
}

/// Clicks go through it to whatever lies below, or not any more. From any thread.
pub fn let_clicks_through(w: &WebviewWindow, through: bool) {
    let handle = w.clone();
    let _ = w.run_on_main_thread(move || {
        if let Some(h) = hwnd(&handle) {
            style(h, WS_EX_TRANSPARENT | WS_EX_LAYERED, through);
        }
    });
}

/// Puts it exactly there, in units of the screen, in one move so it does not flicker.
pub fn place(w: &WebviewWindow, at: Rect) {
    let Some(h) = hwnd(w) else { return };
    let [x, y, wide, tall] = at.spot().map(|v| v.round() as i32);
    let _ = unsafe { SetWindowPos(h, Some(HWND_TOPMOST), x, y, wide, tall, SWP_NOACTIVATE) };
}

/// Where it is now, in units of the screen.
pub fn spot(w: &WebviewWindow) -> Option<Rect> {
    screen::bounds(hwnd(w)?)
}

/// The taskbar shows the app window by itself while it is open.
pub fn dock(_: &AppHandle, _shown: bool) {}

/// The icon while Joki is running, as a PNG. A broken or empty image means the default icon.
pub fn dress_icon(app: &AppHandle, png: &[u8]) {
    let new = tauri::image::Image::from_bytes(png).ok();
    let icon = new.or_else(|| app.default_window_icon().cloned());
    if let (Some(w), Some(icon)) = (app.get_webview_window("main"), icon) {
        let _ = w.set_icon(icon);
    }
}

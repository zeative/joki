//! What Joki's own windows need from Win32. Everything here runs on the main thread.

use super::screen;
use crate::os::Rect;
use tauri::{AppHandle, Manager, WebviewWindow};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};

fn hwnd(w: &WebviewWindow) -> Option<HWND> {
    // Tauri may use another version of the same library, so only the number is taken over.
    w.hwnd().ok().map(|h| HWND(h.0.cast()))
}

/// Above everything, never in front of the user's app, and not something to switch to.
pub fn float(w: &WebviewWindow) {
    let Some(h) = hwnd(w) else { return };
    unsafe {
        let style = GetWindowLongW(h, GWL_EXSTYLE);
        let layer = (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as i32;
        SetWindowLongW(h, GWL_EXSTYLE, style | layer);
        let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, still);
    }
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
    let _ = w.set_ignore_cursor_events(through);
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

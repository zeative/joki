//! What Joki's own windows need from GTK. Everything here runs on the main thread.

use super::screen;
use crate::os::Rect;
use gtk::gdk::WindowTypeHint;
use gtk::prelude::*;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

/// Above everything, on all workspaces, and never something to switch to.
pub fn float(w: &WebviewWindow) {
    screen::note_scale(w.scale_factor().unwrap_or(1.0));
    if let Ok(g) = w.gtk_window() {
        // As a dock it may lie over panels and is not pushed into the free part of the screen. A
        // window manager only looks at this when a window appears.
        let shown = g.is_visible();
        g.hide();
        g.set_type_hint(WindowTypeHint::Dock);
        g.set_accept_focus(false);
        if shown {
            g.show();
        }
    }
}

/// The app window stops at its maximum size, which GTK already guards.
pub fn keep_small(_: &WebviewWindow) {}

/// Shows it above everything, without taking the focus from the app the user works in.
pub fn show(w: &WebviewWindow) {
    let _ = w.show();
}

pub fn hide(w: &WebviewWindow) {
    let _ = w.hide();
}

/// Puts it exactly there, in units of the screen.
pub fn place(w: &WebviewWindow, at: Rect) {
    let _ = w.set_size(PhysicalSize::new(at.w.round() as u32, at.h.round() as u32));
    let _ = w.set_position(PhysicalPosition::new(
        at.x.round() as i32,
        at.y.round() as i32,
    ));
}

/// Where it is now, in units of the screen.
pub fn spot(w: &WebviewWindow) -> Option<Rect> {
    let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
    Some(Rect::new(
        p.x.into(),
        p.y.into(),
        s.width.into(),
        s.height.into(),
    ))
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

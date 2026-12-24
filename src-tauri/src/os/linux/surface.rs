//! What Joki's own windows need from GTK. Unless it says otherwise, this runs on the main thread.

use super::screen;
use crate::os::Rect;
use gtk::cairo::Region;
use gtk::gdk::WindowTypeHint;
use gtk::prelude::*;
use std::collections::BTreeSet;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};

/// Above everything, on all workspaces, and never something to switch to.
pub fn float(w: &WebviewWindow) {
    screen::note_scale(w.scale_factor().unwrap_or(1.0));
    let Ok(g) = w.gtk_window() else { return };
    // As a dock it may lie over panels and is not pushed into the free part of the screen. A window
    // manager only looks at this when a window appears.
    let shown = g.is_visible();
    g.hide();
    g.set_type_hint(WindowTypeHint::Dock);
    g.set_accept_focus(false);
    // A window manager puts its own frame around a window when it appears, and only hears about the
    // hole for the clicks if that is made afterwards.
    let label = w.label().to_string();
    g.connect_map_event(move |g, _| {
        punch(g, open().contains(&label));
        gtk::glib::Propagation::Proceed
    });
    if shown {
        g.show();
    }
}

/// The app window stops at its maximum size, which GTK already guards.
pub fn keep_small(_: &WebviewWindow) {}

/// Shows it above everything, without taking the focus from the app the user works in.
pub fn show(w: &WebviewWindow) {
    if let Ok(g) = w.gtk_window() {
        g.show_all();
    }
}

pub fn hide(w: &WebviewWindow) {
    if let Ok(g) = w.gtk_window() {
        g.hide();
    }
}

/// The windows that let clicks through.
fn open() -> std::sync::MutexGuard<'static, BTreeSet<String>> {
    static OPEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

fn punch(g: &impl IsA<gtk::Widget>, through: bool) {
    g.input_shape_combine_region(None);
    if through {
        g.input_shape_combine_region(Some(&Region::create()));
    }
}

/// Clicks go through it to whatever lies below, or not any more. From any thread.
pub fn let_clicks_through(w: &WebviewWindow, through: bool) {
    match through {
        true => open().insert(w.label().into()),
        false => open().remove(w.label()),
    };
    let handle = w.clone();
    let _ = w.run_on_main_thread(move || {
        if let Ok(g) = handle.gtk_window() {
            punch(&g, through);
        }
    });
}

/// Puts it exactly there, in units of the screen.
pub fn place(w: &WebviewWindow, at: Rect) {
    let Ok(g) = w.gtk_window() else { return };
    let k = screen::scale();
    let [x, y, wide, tall] = at.spot().map(|v| (v / k).round() as i32);
    // Nobody can grab its edge anyway, and GTK gives a fixed window a size of its own.
    g.set_resizable(true);
    g.resize(wide.max(1), tall.max(1));
    g.move_(x, y);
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

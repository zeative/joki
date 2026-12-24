//! The island window: attached to the top edge of the screen, wrapping around the notch if there is
//! one. It can also float.

use crate::os::{input, screen, surface, Rect};
use serde::Serialize;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

/// In CSS pixels.
#[derive(Clone, Copy, Default, Serialize)]
pub struct Shape {
    /// Width of the notch, 0 if the screen has none.
    notch: f64,
    /// Height of the menu bar, 0 if it is hidden.
    bar: f64,
}

/// Joki's cursor on the screen.
#[derive(Clone, Copy, PartialEq)]
pub enum Hat {
    Off,
    /// Visible but stays still, because the mouse is being used by the user to answer.
    Waiting,
    Riding,
}

static HAT: AtomicU8 = AtomicU8::new(Hat::Off as u8);

#[derive(Clone, Copy, PartialEq, Serialize)]
struct Spot {
    x: f64,
    y: f64,
}

/// The corner of the screen that the layer covers, and the size of a CSS pixel there. Everything else
/// is sent in units of the screen.
#[derive(Clone, Copy, PartialEq, Serialize)]
struct Origin {
    x: f64,
    y: f64,
    scale: f64,
}

pub fn hat(app: &AppHandle, to: Hat) {
    let before = HAT.swap(to as u8, Ordering::SeqCst);
    if before == to as u8 {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // Read again because it may have changed while queued.
        let now = HAT.load(Ordering::SeqCst);
        input::hide_cursor(now == Hat::Riding as u8);
        let Some(w) = handle.get_webview_window("overlay") else {
            return;
        };
        match now == Hat::Off as u8 {
            true => surface::hide(&w),
            false => surface::show(&w),
        }
    });
    if before == Hat::Off as u8 {
        let app = app.clone();
        std::thread::spawn(move || follow(&app));
    }
}

/// The cursor is currently held by Joki.
pub fn riding() -> bool {
    HAT.load(Ordering::SeqCst) == Hat::Riding as u8
}

/// Covers one entire screen with that window, without taking focus from the app in use.
pub fn cover(app: &AppHandle, label: &'static str, screen: Rect) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = handle.get_webview_window(label) {
            surface::place(&w, screen);
            surface::show(&w);
        }
    });
}

pub fn uncover(app: &AppHandle, label: &'static str) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = handle.get_webview_window(label) {
            surface::hide(&w);
        }
    });
}

/// Sends the cursor position, and moves the layer if the cursor moves to another monitor.
fn follow(app: &AppHandle) {
    let mut last = None;
    let mut display = None;
    while HAT.load(Ordering::SeqCst) != Hat::Off as u8 {
        let p = input::mouse_position();
        let now = screen::display_at(p);
        if display != Some(now) {
            display = Some(now);
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(w) = handle.get_webview_window("overlay") {
                    surface::place(&w, now.spot);
                }
            });
            let at = Origin {
                x: now.spot.x,
                y: now.spot.y,
                scale: now.scale,
            };
            let _ = app.emit_to("overlay", "origin", at);
            last = None;
        }
        let riding = HAT.load(Ordering::SeqCst) == Hat::Riding as u8;
        let spot = Spot { x: p.x, y: p.y };
        if riding && last != Some(spot) {
            let _ = app.emit_to("overlay", "cursor", spot);
            last = Some(spot);
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// The screen the user is currently using.
static ACTIVE: Mutex<Option<Rect>> = Mutex::new(None);

/// Moves the island to the screen currently in use. The reference is the active window, not the
/// mouse: the mouse is often left behind on another screen.
pub fn follow_user(app: AppHandle) {
    std::thread::spawn(move || {
        let mut seen = None;
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let now = Some(crate::desktop::active_display(&app));
            // Must be the same twice, so it does not jump when the user is only passing through.
            let settled = now == seen;
            seen = now;
            if !settled {
                continue;
            }
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            if *active != now {
                *active = now;
                drop(active);
                let _ = app.emit_to("panel", "screen", ());
            }
        }
    });
}

/// Fits the window to the island's size so clicks around it still reach other apps.
pub fn fit(w: &WebviewWindow, width: f64, height: f64, floating: bool) -> Option<Shape> {
    let active = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    let brim = screen::brim(active)?;
    let k = brim.scale;
    let y = if floating { brim.below } else { 0.0 };
    let width = width.clamp(60.0, 700.0) * k;
    let height = height.clamp(20.0, 600.0) * k;
    let at = brim.screen;
    let x = at.x + (at.w - width) / 2.0;
    surface::place(w, Rect::new(x, at.y + y, width, height));
    Some(Shape {
        notch: brim.notch / k,
        bar: brim.bar / k,
    })
}

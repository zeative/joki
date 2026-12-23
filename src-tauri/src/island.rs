//! The island window: attached to the top edge of the screen, wrapping around the notch if there is
//! one. It can also float.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior};
use serde::Serialize;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewWindow};

#[derive(Clone, Copy, Default, Serialize)]
pub struct Shape {
    /// Width of the notch in points, 0 if the screen has none.
    notch: f64,
    /// Height of the menu bar, 0 if it is hidden.
    bar: f64,
}

/// The AppKit window behind the Tauri window. May only be used on the main thread.
fn ns_window(w: &WebviewWindow) -> Option<&NSWindow> {
    MainThreadMarker::new()?;
    // Joki's window is never closed, only hidden, so the pointer stays alive.
    Some(unsafe { &*w.ns_window().ok()?.cast() })
}

/// Above the menu bar, and follows to all Spaces including fullscreen apps.
pub fn float(w: &WebviewWindow) {
    let Some(ns) = ns_window(w) else { return };
    ns.setLevel(NSStatusWindowLevel);
    ns.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
}

/// The app window cannot go fullscreen. The green button stops at the maximum size.
pub fn keep_small(w: &WebviewWindow) {
    let Some(ns) = ns_window(w) else { return };
    ns.setCollectionBehavior(
        NSWindowCollectionBehavior::FullScreenNone
            | NSWindowCollectionBehavior::FullScreenDisallowsTiling,
    );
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

pub fn hat(app: &AppHandle, to: Hat) {
    let before = HAT.swap(to as u8, Ordering::SeqCst);
    if before == to as u8 {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        // Read again because it may have changed while queued.
        let now = HAT.load(Ordering::SeqCst);
        crate::desktop::hide_cursor(now == Hat::Riding as u8);
        let Some(w) = handle.get_webview_window("overlay") else {
            return;
        };
        // Directly through AppKit so focus does not move away from the app being worked on.
        if let Some(ns) = ns_window(&w) {
            if now == Hat::Off as u8 {
                ns.orderOut(None);
            } else {
                ns.orderFrontRegardless();
            }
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
pub fn cover(app: &AppHandle, label: &'static str, screen: [f64; 4]) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = handle.get_webview_window(label) {
            let _ = w.set_size(LogicalSize::new(screen[2], screen[3]));
            let _ = w.set_position(LogicalPosition::new(screen[0], screen[1]));
            if let Some(ns) = ns_window(&w) {
                ns.orderFrontRegardless();
            }
        }
    });
}

pub fn uncover(app: &AppHandle, label: &'static str) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let w = handle.get_webview_window(label);
        if let Some(ns) = w.as_ref().and_then(ns_window) {
            ns.orderOut(None);
        }
    });
}

/// Sends the cursor position, and moves the layer if the cursor moves to another monitor.
fn follow(app: &AppHandle) {
    let mut last = None;
    let mut screen = None;
    while HAT.load(Ordering::SeqCst) != Hat::Off as u8 {
        let p = crate::desktop::mouse_position();
        let b = crate::desktop::display_at(p);
        let bounds = (b.origin.x, b.origin.y, b.size.width, b.size.height);
        if screen != Some(bounds) {
            screen = Some(bounds);
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(w) = handle.get_webview_window("overlay") {
                    let _ = w.set_size(LogicalSize::new(bounds.2, bounds.3));
                    let _ = w.set_position(LogicalPosition::new(bounds.0, bounds.1));
                }
            });
            let at = Spot {
                x: bounds.0,
                y: bounds.1,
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

/// The screen the user is currently using: x, y, width, height, counted from the top-left corner of
/// the main screen.
static ACTIVE: Mutex<Option<[f64; 4]>> = Mutex::new(None);

/// Moves the island to the screen currently in use. The reference is the active window, not the
/// mouse: the mouse is often left behind on another screen.
pub fn follow_user(app: AppHandle) {
    std::thread::spawn(move || {
        let mut seen = None;
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let now = crate::desktop::active_display(&app);
            // Must be the same twice, so it does not jump when the user is only passing through.
            let settled = now.is_some() && now == seen;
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
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    // The first screen is the main screen. AppKit measures from the bottom, the rest from the top.
    let first = screens.firstObject()?;
    let tall = first.frame().size.height;
    let active = *ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    let from_top = |s: &NSScreen| {
        let f = s.frame();
        let y = tall - f.origin.y - f.size.height;
        [f.origin.x, y, f.size.width, f.size.height]
    };
    let same = |a: &[f64; 4], b: &[f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2.0);
    let screen = active
        .and_then(|a| screens.iter().find(|s| same(&from_top(s), &a)))
        .unwrap_or(first);
    let at = from_top(&screen);
    let full = screen.frame().size;
    let inset = screen.safeAreaInsets().top;
    let visible = screen.visibleFrame();
    let menu_bar = screen.frame().origin.y + full.height - visible.origin.y - visible.size.height;
    let shape = if inset > 0.0 {
        let ears =
            screen.auxiliaryTopLeftArea().size.width + screen.auxiliaryTopRightArea().size.width;
        Shape {
            notch: full.width - ears,
            bar: inset,
        }
    } else {
        Shape {
            notch: 0.0,
            bar: menu_bar,
        }
    };
    let y = if floating { menu_bar.max(inset) } else { 0.0 };
    let (width, height) = (width.clamp(60.0, 700.0), height.clamp(20.0, 600.0));
    let _ = w.set_size(LogicalSize::new(width, height));
    let _ = w.set_position(LogicalPosition::new(
        at[0] + (full.width - width) / 2.0,
        at[1] + y,
    ));
    Some(shape)
}

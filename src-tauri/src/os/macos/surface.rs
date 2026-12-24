//! What Joki's own windows need from AppKit. Everything here runs on the main thread.

use crate::os::Rect;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSImage, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior,
};
use tauri::{ActivationPolicy, AppHandle, LogicalPosition, LogicalSize, WebviewWindow};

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

/// Shows it above everything, without taking the focus from the app the user works in.
pub fn show(w: &WebviewWindow) {
    if let Some(ns) = ns_window(w) {
        ns.orderFrontRegardless();
    }
}

pub fn hide(w: &WebviewWindow) {
    if let Some(ns) = ns_window(w) {
        ns.orderOut(None);
    }
}

/// Clicks go through it to whatever lies below, or not any more. From any thread.
pub fn let_clicks_through(w: &WebviewWindow, through: bool) {
    let _ = w.set_ignore_cursor_events(through);
}

/// Puts it exactly there, in units of the screen.
pub fn place(w: &WebviewWindow, at: Rect) {
    let _ = w.set_size(LogicalSize::new(at.w, at.h));
    let _ = w.set_position(LogicalPosition::new(at.x, at.y));
}

/// Where it is now, in units of the screen.
pub fn spot(w: &WebviewWindow) -> Option<Rect> {
    let k = w.scale_factor().ok()?;
    let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
    Some(Rect::new(
        f64::from(p.x) / k,
        f64::from(p.y) / k,
        f64::from(s.width) / k,
        f64::from(s.height) / k,
    ))
}

/// The Dock icon exists only while the app window is open.
pub fn dock(app: &AppHandle, shown: bool) {
    let _ = app.set_activation_policy(match shown {
        true => ActivationPolicy::Regular,
        false => ActivationPolicy::Accessory,
    });
}

/// The icon while Joki is running, as a PNG. A broken or empty image means the default icon.
pub fn dress_icon(_: &AppHandle, png: &[u8]) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = objc2_foundation::NSData::with_bytes(png);
    let image = NSImage::initWithData(NSImage::alloc(), &data);
    unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(image.as_deref()) };
}

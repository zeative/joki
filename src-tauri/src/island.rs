//! Jendela island: nempel di notch kalau ada, melayang di bawah menu bar kalau nggak.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior};
use serde::Serialize;
use tauri::{LogicalPosition, LogicalSize, WebviewWindow};

#[derive(Clone, Copy, Default, Serialize)]
pub struct Shape {
    /// Lebar notch dalam point, 0 kalau layarnya nggak punya.
    notch: f64,
    bar: f64,
}

pub fn setup(w: &WebviewWindow) {
    let Ok(ptr) = w.ns_window() else { return };
    // Dipanggil dari `setup`, jadi sudah di main thread dan jendelanya masih hidup.
    let ns: &NSWindow = unsafe { &*ptr.cast() };
    // Di atas menu bar, dan ikut ke semua Space termasuk app fullscreen.
    ns.setLevel(NSStatusWindowLevel);
    ns.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
}

/// Pas-in jendela ke ukuran island supaya klik di sekitarnya tetap sampai ke app lain.
pub fn fit(w: &WebviewWindow, width: f64, height: f64) -> Option<Shape> {
    // Layar pertama selalu yang punya menu bar.
    let screen = NSScreen::screens(MainThreadMarker::new()?).firstObject()?;
    let full = screen.frame().size;
    let inset = screen.safeAreaInsets().top;
    let shape = if inset > 0.0 {
        let ears =
            screen.auxiliaryTopLeftArea().size.width + screen.auxiliaryTopRightArea().size.width;
        Shape {
            notch: full.width - ears,
            bar: inset,
        }
    } else {
        Shape::default()
    };
    let visible = screen.visibleFrame();
    let menu_bar = full.height - visible.origin.y - visible.size.height;
    let y = if shape.notch > 0.0 { 0.0 } else { menu_bar };
    let (width, height) = (width.clamp(60.0, 700.0), height.clamp(20.0, 600.0));
    let _ = w.set_size(LogicalSize::new(width, height));
    let _ = w.set_position(LogicalPosition::new((full.width - width) / 2.0, y));
    Some(shape)
}

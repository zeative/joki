//! Jendela island: nempel di notch kalau ada, melayang di bawah menu bar kalau nggak.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewWindow};

#[derive(Clone, Copy, Default, Serialize)]
pub struct Shape {
    /// Lebar notch dalam point, 0 kalau layarnya nggak punya.
    notch: f64,
    bar: f64,
}

/// Jendela AppKit di balik jendela Tauri. Cuma boleh dipakai di main thread.
fn ns_window(w: &WebviewWindow) -> Option<&NSWindow> {
    MainThreadMarker::new()?;
    // Jendela Joki nggak pernah ditutup, cuma disembunyikan, jadi pointer-nya tetap hidup.
    Some(unsafe { &*w.ns_window().ok()?.cast() })
}

/// Di atas menu bar, dan ikut ke semua Space termasuk app fullscreen.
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

static HAT_ON: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Serialize)]
struct Spot {
    x: f64,
    y: f64,
}

/// Pasang atau lepas topi di kursor. Selama terpasang, posisi kursor dikirim ke lapisannya.
pub fn hat(app: &AppHandle, on: bool) {
    if HAT_ON.swap(on, Ordering::SeqCst) == on {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(w) = handle.get_webview_window("overlay") else {
            return;
        };
        if on {
            let main = MainThreadMarker::new().and_then(|m| NSScreen::screens(m).firstObject());
            if let Some(s) = main {
                let size = s.frame().size;
                let _ = w.set_size(LogicalSize::new(size.width, size.height));
                let _ = w.set_position(LogicalPosition::new(0.0, 0.0));
            }
        }
        // Lewat AppKit langsung supaya fokusnya nggak pindah dari app yang lagi dikerjain.
        if let Some(ns) = ns_window(&w) {
            if on {
                ns.orderFrontRegardless();
            } else {
                ns.orderOut(None);
            }
        }
    });
    if on {
        let app = app.clone();
        std::thread::spawn(move || {
            let mut last = None;
            while HAT_ON.load(Ordering::SeqCst) {
                let p = crate::desktop::mouse_position();
                let spot = Spot { x: p.x, y: p.y };
                if last != Some(spot) {
                    let _ = app.emit_to("overlay", "cursor", spot);
                    last = Some(spot);
                }
                std::thread::sleep(Duration::from_millis(16));
            }
        });
    }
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

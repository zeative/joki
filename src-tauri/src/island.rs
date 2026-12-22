//! Jendela island: nempel di pinggir atas layar, membungkus notch kalau ada. Bisa juga melayang.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior};
use serde::Serialize;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewWindow};

#[derive(Clone, Copy, Default, Serialize)]
pub struct Shape {
    /// Lebar notch dalam point, 0 kalau layarnya nggak punya.
    notch: f64,
    /// Tinggi menu bar, 0 kalau lagi disembunyikan.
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

/// Kursor Joki di layar.
#[derive(Clone, Copy, PartialEq)]
pub enum Hat {
    Off,
    /// Kelihatan tapi diam di tempat, mouse-nya lagi dipakai user buat jawab.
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
        // Dibaca ulang karena bisa berubah lagi selama antre.
        let now = HAT.load(Ordering::SeqCst);
        crate::desktop::hide_cursor(now == Hat::Riding as u8);
        let Some(w) = handle.get_webview_window("overlay") else {
            return;
        };
        // Lewat AppKit langsung supaya fokusnya nggak pindah dari app yang lagi dikerjain.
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

/// Kursornya lagi dipegang Joki.
pub fn riding() -> bool {
    HAT.load(Ordering::SeqCst) == Hat::Riding as u8
}

/// Tutupi satu layar penuh dengan jendela itu, tanpa ngambil fokus dari app yang lagi dipakai.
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

/// Kirim posisi kursor, dan pindahkan lapisannya kalau kursornya pindah monitor.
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

/// Pas-in jendela ke ukuran island supaya klik di sekitarnya tetap sampai ke app lain.
pub fn fit(w: &WebviewWindow, width: f64, height: f64, floating: bool) -> Option<Shape> {
    // Layar pertama selalu yang punya menu bar.
    let screen = NSScreen::screens(MainThreadMarker::new()?).firstObject()?;
    let full = screen.frame().size;
    let inset = screen.safeAreaInsets().top;
    let visible = screen.visibleFrame();
    let menu_bar = full.height - visible.origin.y - visible.size.height;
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
    let _ = w.set_position(LogicalPosition::new((full.width - width) / 2.0, y));
    Some(shape)
}

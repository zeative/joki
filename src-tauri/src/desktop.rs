//! Mata dan tangan Joki di macOS: Accessibility buat baca dan klik, CGEvent buat keyboard.

use crate::takeover::{mark_own_event, mark_user, user_is_moving, LAST_TARGET};
use base64::Engine;
use joki_core::{t, tr};
use joki_core::{Action, Cancel, Desktop, Element, Focus, Observation, Pace, Press};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::AnyThread;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSBitmapImageFileType,
    NSBitmapImageRep, NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSRunningApplication,
    NSWorkspace,
};
use objc2_application_services::{
    kAXTrustedCheckOptionPrompt, AXCopyMultipleAttributeOptions, AXError,
    AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType,
};
use objc2_core_foundation::{
    kCFBooleanTrue, CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType,
    CGPoint, CGRect, CGSize, CFURL,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGDisplayHideCursor, CGDisplayShowCursor, CGEvent, CGEventField, CGEventFlags,
    CGEventTapLocation, CGEventType, CGGetDisplaysWithPoint, CGMainDisplayID, CGMouseButton,
    CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess, CGScrollEventUnit,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MAX_ELEMENTS: usize = 250;
const MAX_NODES: usize = 4000;
const WALK_BUDGET: Duration = Duration::from_millis(1200);
const CHROMIUM: &[&str] = &[
    "com.google.Chrome",
    "com.brave.Browser",
    "com.microsoft.edgemac",
    "company.thebrowser.Browser",
];
const INTERACTIVE: &[&str] = &[
    "AXButton",
    "AXLink",
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "AXCheckBox",
    "AXRadioButton",
    "AXPopUpButton",
    "AXMenuButton",
    "AXMenuItem",
    "AXMenuBarItem",
    "AXTab",
    "AXSlider",
    "AXDisclosureTriangle",
    "AXIncrementor",
    "AXRow",
    "AXCell",
    "AXImage",
];

pub fn accessibility_granted(prompt: bool) -> bool {
    unsafe {
        let value = CFBoolean::new(prompt);
        let opts = CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[value]);
        AXIsProcessTrustedWithOptions(Some(opts.as_opaque()))
    }
}

pub fn screen_granted(prompt: bool) -> bool {
    CGPreflightScreenCaptureAccess() || (prompt && CGRequestScreenCaptureAccess())
}

/// Batas nunggu jawaban app lain, berlaku buat semua panggilan Accessibility dari Joki.
/// Bawaannya 6 detik per panggilan, jadi satu app macet bisa bikin Joki ikut macet.
pub fn limit_patience() {
    unsafe { AXUIElement::new_system_wide().set_messaging_timeout(0.4) };
}

/// Ikon asli app yang kepasang, sebagai data URL. `browser` berarti browser bawaan user.
pub fn app_icon(id: &str) -> Option<String> {
    autoreleasepool(|_| {
        let ws = NSWorkspace::sharedWorkspace();
        let url = if id == "browser" {
            let web = NSURL::URLWithString(&NSString::from_str("https://example.com"))?;
            ws.URLForApplicationToOpenURL(&web)?
        } else {
            ws.URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?
        };
        let icon = ws.iconForFile(&*url.path()?);
        // Dua kali ukuran tampilnya, supaya tajam di layar Retina.
        let mut size = CGRect {
            origin: CGPoint::default(),
            size: CGSize {
                width: 96.0,
                height: 96.0,
            },
        };
        let image = unsafe { icon.CGImageForProposedRect_context_hints(&mut size, None, None) }?;
        let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
        let png = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(png.to_vec());
        Some(format!("data:image/png;base64,{b64}"))
    })
}

/// Taruh teks di clipboard user.
pub fn copy(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

/// Layar tempat titik itu berada: x, y, lebar, tinggi.
pub fn display_at(p: CGPoint) -> CGRect {
    let (mut id, mut count) = (CGMainDisplayID(), 0);
    unsafe { CGGetDisplaysWithPoint(p, 1, &mut id, &mut count) };
    CGDisplayBounds(id)
}

/// Kursor asli disembunyikan selama kursor Joki digambar. Cuma boleh dari main thread.
pub fn hide_cursor(hide: bool) {
    static HIDDEN: AtomicBool = AtomicBool::new(false);
    if HIDDEN.swap(hide, Ordering::SeqCst) == hide {
        return;
    }
    let display = CGMainDisplayID();
    if !hide {
        CGDisplayShowCursor(display);
        return;
    }
    // macOS cuma ngizinin app yang aktif menyembunyikan kursor, kecuali properti privat ini dinyalain.
    // Dicari saat jalan: kalau suatu saat hilang, kursor asli cuma ikut kelihatan.
    type Connection = unsafe extern "C" fn() -> i32;
    type SetProperty = unsafe extern "C" fn(i32, i32, *const CFString, *const CFBoolean) -> i32;
    extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const DEFAULT: *mut c_void = -2isize as *mut c_void;
    unsafe {
        let main = dlsym(DEFAULT, c"_CGSDefaultConnection".as_ptr());
        let set = dlsym(DEFAULT, c"CGSSetConnectionProperty".as_ptr());
        if !main.is_null() && !set.is_null() {
            let main: Connection = std::mem::transmute(main);
            let set: SetProperty = std::mem::transmute(set);
            let key = CFString::from_static_str("SetsCursorInBackground");
            set(main(), main(), &*key, CFBoolean::new(true));
        }
    }
    CGDisplayHideCursor(display);
}

pub fn mouse_position() -> CGPoint {
    CGEvent::location(CGEvent::new(None).as_deref())
}

/// (pid, bundle id, nama app)
pub fn frontmost() -> Option<(i32, String, String)> {
    // Dipanggil terus dari thread tanpa run loop, jadi pool-nya dikuras sendiri.
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let text = |s: Option<Retained<NSString>>| s.map(|s| s.to_string()).unwrap_or_default();
        Some((
            app.processIdentifier(),
            text(app.bundleIdentifier()),
            text(app.localizedName()),
        ))
    })
}

fn attr(el: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let mut out: *const CFType = std::ptr::null();
    let err =
        unsafe { el.copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut out)) };
    if err != AXError::Success {
        return None;
    }
    NonNull::new(out.cast_mut()).map(|p| unsafe { CFRetained::from_raw(p) })
}

fn element_attr(el: &AXUIElement, name: &str) -> Option<CFRetained<AXUIElement>> {
    attr(el, name)?.downcast::<AXUIElement>().ok()
}

fn text_attr(el: &AXUIElement, name: &str) -> String {
    attr(el, name).as_deref().map(text_of).unwrap_or_default()
}

fn text_of(v: &CFType) -> String {
    if let Some(s) = v.downcast_ref::<CFString>() {
        s.to_string()
    } else if let Some(u) = v.downcast_ref::<CFURL>() {
        u.string().to_string()
    } else if let Some(n) = v.downcast_ref::<CFNumber>() {
        n.as_f64().map(|n| n.to_string()).unwrap_or_default()
    } else {
        String::new()
    }
}

fn elements_of(v: &CFType) -> Vec<CFRetained<AXUIElement>> {
    let Some(list) = v.downcast_ref::<CFArray>() else {
        return vec![];
    };
    // Cuma dipanggil buat AXChildren, yang selalu berisi AXUIElement.
    let list = unsafe { &*std::ptr::from_ref(list).cast::<CFArray<AXUIElement>>() };
    list.iter().collect()
}

fn children(el: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    attr(el, "AXChildren")
        .as_deref()
        .map(elements_of)
        .unwrap_or_default()
}

fn frame(el: &AXUIElement) -> Option<CGRect> {
    rect(&*attr(el, "AXPosition")?, &*attr(el, "AXSize")?)
}

fn rect(position: &CFType, dimension: &CFType) -> Option<CGRect> {
    let mut origin = CGPoint::default();
    let mut size = CGSize::default();
    let pos = position.downcast_ref::<AXValue>()?;
    let dim = dimension.downcast_ref::<AXValue>()?;
    let ok = unsafe {
        pos.value(AXValueType::CGPoint, NonNull::from(&mut origin).cast())
            && dim.value(AXValueType::CGSize, NonNull::from(&mut size).cast())
    };
    ok.then_some(CGRect { origin, size })
}

/// Atribut yang dibaca buat tiap elemen. Urutannya dipakai `Node`.
const NODE: [&str; 11] = [
    "AXRole",
    "AXSubrole",
    "AXPosition",
    "AXSize",
    "AXTitle",
    "AXDescription",
    "AXPlaceholderValue",
    "AXHelp",
    "AXValue",
    "AXURL",
    "AXChildren",
];

/// Satu elemen, semua atributnya diambil sekali jalan. Tiap panggilan Accessibility
/// harus bolak-balik ke app lain, jadi ini jauh lebih murah daripada satu-satu.
struct Node(Vec<Option<CFRetained<CFType>>>);

impl Node {
    fn read(el: &AXUIElement, names: &CFArray) -> Self {
        let mut out: *const CFArray = std::ptr::null();
        let err = unsafe {
            el.copy_multiple_attribute_values(
                names,
                AXCopyMultipleAttributeOptions::empty(),
                NonNull::from(&mut out),
            )
        };
        let Some(list) = NonNull::new(out.cast_mut()).filter(|_| err == AXError::Success) else {
            return Self(vec![]);
        };
        // Atribut yang nggak ada diisi AXValue bertipe error, dan gagal di-downcast nanti.
        let list = unsafe { CFRetained::from_raw(list.cast::<CFArray<CFType>>()) };
        Self(list.iter().map(Some).collect())
    }
    fn get(&self, i: usize) -> Option<&CFType> {
        self.0.get(i)?.as_deref()
    }
    fn text(&self, i: usize) -> String {
        self.get(i).map(text_of).unwrap_or_default()
    }
    fn role(&self) -> String {
        self.text(0)
    }
    fn secure(&self) -> bool {
        self.text(1) == "AXSecureTextField"
    }
    fn frame(&self) -> Option<CGRect> {
        rect(self.get(2)?, self.get(3)?)
    }
    fn label(&self) -> String {
        (4..8)
            .map(|i| clip(&self.text(i)))
            .find(|s| !s.is_empty())
            .unwrap_or_default()
    }
    fn value(&self) -> String {
        clip(&self.text(8))
    }
    fn children(&self) -> Vec<CFRetained<AXUIElement>> {
        self.get(10).map(elements_of).unwrap_or_default()
    }
}

fn overlaps(a: &CGRect, b: &CGRect) -> bool {
    a.size.width > 1.0
        && a.size.height > 1.0
        && a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

fn clip(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

fn label(el: &AXUIElement) -> String {
    ["AXTitle", "AXDescription", "AXPlaceholderValue", "AXHelp"]
        .iter()
        .map(|a| clip(&text_attr(el, a)))
        .find(|s| !s.is_empty())
        .or_else(|| element_attr(el, "AXTitleUIElement").map(|t| clip(&text_attr(&t, "AXValue"))))
        .unwrap_or_default()
}

/// Link dan baris sering cuma punya nama di teks anaknya.
fn label_from_children(el: &AXUIElement, depth: u8) -> String {
    let mut parts = Vec::new();
    for c in children(el).iter().take(6) {
        let own = match text_attr(c, "AXRole").as_str() {
            "AXStaticText" => clip(&text_attr(c, "AXValue")),
            _ => label(c),
        };
        if !own.is_empty() {
            parts.push(own);
        } else if depth > 0 {
            parts.push(label_from_children(c, depth - 1));
        }
    }
    clip(&parts.join(" "))
}

fn is_secure(el: &AXUIElement) -> bool {
    text_attr(el, "AXSubrole") == "AXSecureTextField"
}

/// Yang ditampilkan lapisan di atas layar. Koordinatnya koordinat layar.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Show {
    Target {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Click {
        x: f64,
        y: f64,
    },
    Scroll {
        dx: i32,
        dy: i32,
    },
    /// Aksi tanpa gerakan kursor, misalnya shortcut.
    Say {
        text: String,
    },
}

pub struct Mac {
    pace: Pace,
    on_show: Box<dyn Fn(Show)>,
    targets: RefCell<Vec<CFRetained<AXUIElement>>>,
    window: RefCell<Option<CGRect>>,
    page: RefCell<Option<Page>>,
}

/// Halaman web terakhir yang ketemu, supaya alamatnya bisa dibaca lagi tanpa menelusuri semuanya.
struct Page {
    pid: i32,
    title: String,
    /// Kosong kalau jendelanya memang bukan halaman web.
    area: Option<CFRetained<AXUIElement>>,
}

impl Mac {
    pub fn new(pace: Pace, on_show: impl Fn(Show) + 'static) -> Result<Self, String> {
        if !accessibility_granted(true) {
            return Err(t(
                "Accessibility belum aktif. Nyalain di System Settings, terus coba lagi.",
                "Accessibility is off. Turn it on in System Settings, then try again.",
            )
            .into());
        }
        Ok(Self {
            pace,
            on_show: Box::new(on_show),
            targets: RefCell::default(),
            window: RefCell::default(),
            page: RefCell::default(),
        })
    }

    /// Kalau panel Joki lagi di depan, balikin fokus ke app yang tadi dipakai user.
    fn target_app(&self) -> Result<(i32, String, String), String> {
        let _slow = Slow("cari app-nya", Instant::now());
        let own = std::process::id() as i32;
        for tick in 0..30 {
            match frontmost() {
                Some(app) if app.0 != own => return Ok(app),
                _ => {}
            }
            let last = LAST_TARGET.load(Ordering::SeqCst);
            let app = NSRunningApplication::runningApplicationWithProcessIdentifier(last);
            match tick {
                0 => {
                    if let Some(app) = &app {
                        app.activateWithOptions(NSApplicationActivationOptions::empty());
                    }
                }
                // macOS boleh mengabaikan permintaan di atas. `open` selalu diturutin, dan Finder selalu ada.
                5 => {
                    let id = app
                        .and_then(|a| a.bundleIdentifier())
                        .map(|s| s.to_string());
                    open(&["-b", id.as_deref().unwrap_or("com.apple.finder")])?;
                }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        Err(t(
            "Nggak nemu app yang mau dikerjain. Klik app-nya dulu, terus ulangi.",
            "No app to work in. Click the app first, then try again.",
        )
        .into())
    }

    fn walk(
        &self,
        root: CFRetained<AXUIElement>,
        menu: Option<CFRetained<AXUIElement>>,
        area: &CGRect,
    ) -> (Vec<Element>, Option<CFRetained<AXUIElement>>) {
        let _slow = Slow("telusuri elemen", Instant::now());
        let begun = Instant::now();
        let mut queue: VecDeque<_> = VecDeque::from([root]);
        let mut out: Vec<Element> = Vec::new();
        let mut targets = Vec::new();
        let mut page = None;
        let mut seen = 0;
        if let Some(bar) = menu {
            for item in children(&bar) {
                // App yang baru dibuka bisa lama jawabnya.
                if begun.elapsed() > WALK_BUDGET / 2 {
                    break;
                }
                // Isi menu cuma dibaca kalau menunya lagi kebuka.
                if attr(&item, "AXSelected")
                    .and_then(|v| v.downcast::<CFBoolean>().ok())
                    .is_some_and(|b| b.as_bool())
                {
                    queue.push_front(item);
                } else {
                    out.push(Element {
                        id: out.len(),
                        role: "AXMenuBarItem".into(),
                        label: label(&item),
                        value: String::new(),
                    });
                    targets.push(item);
                }
            }
        }
        let names: Vec<_> = NODE.iter().map(|n| CFString::from_static_str(n)).collect();
        let names = CFArray::from_retained_objects(&names);
        while let Some(el) = queue.pop_front() {
            seen += 1;
            if seen > MAX_NODES || out.len() >= MAX_ELEMENTS || begun.elapsed() > WALK_BUDGET {
                break;
            }
            let node = Node::read(&el, names.as_opaque());
            let role = node.role();
            if role == "AXWebArea" && page.is_none() && !node.text(9).is_empty() {
                page = Some(el.clone());
            }
            let in_menu = role.starts_with("AXMenu");
            let visible = in_menu || node.frame().is_none_or(|f| overlaps(&f, area));
            if !visible {
                continue;
            }
            let text = role == "AXStaticText";
            if text || INTERACTIVE.contains(&role.as_str()) {
                let mut name = if text { node.value() } else { node.label() };
                if name.is_empty() && !text {
                    name = element_attr(&el, "AXTitleUIElement")
                        .map(|t| clip(&text_attr(&t, "AXValue")))
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| label_from_children(&el, 2));
                }
                let value = match role.as_str() {
                    _ if text || node.secure() => String::new(),
                    "AXButton" | "AXLink" | "AXImage" | "AXRow" | "AXCell" => String::new(),
                    _ => node.value(),
                };
                let decoration = matches!(
                    role.as_str(),
                    "AXStaticText" | "AXImage" | "AXRow" | "AXCell"
                );
                if !(name.is_empty() && decoration) {
                    out.push(Element {
                        id: out.len(),
                        role,
                        label: name,
                        value,
                    });
                    targets.push(el.clone());
                }
            }
            queue.extend(node.children());
        }
        *self.targets.borrow_mut() = targets;
        (out, page)
    }

    /// Kursor meluncur ke target lewat lengkungan kecil, supaya gerakannya bisa diikuti mata.
    /// `false` kalau user keburu megang mouse-nya.
    fn glide(&self, to: CGPoint, cancel: &Cancel) -> bool {
        let from = mouse_position();
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let far = dx.hypot(dy);
        let ms = match self.pace {
            Pace::Slow => (450.0 + far * 0.7).min(1500.0),
            Pace::Normal => (70.0 + far * 0.12).min(190.0),
            Pace::Fast => 40.0,
        };
        const TICK: u64 = 8;
        let ticks = (ms / TICK as f64) as u32;
        let bend = (far * 0.12).min(70.0) * if dx < 0.0 { -1.0 } else { 1.0 };
        let mut expected = from;
        for i in 1..=ticks {
            if cancel.is_cancelled() {
                return true;
            }
            let real = mouse_position();
            if (real.x - expected.x).hypot(real.y - expected.y) > 160.0 {
                mark_user();
                return false;
            }
            let t = f64::from(i) / f64::from(ticks);
            let t = t * t * (3.0 - 2.0 * t);
            let arc = 4.0 * t * (1.0 - t) * bend / far.max(1.0);
            let at = CGPoint {
                x: from.x + dx * t + dy * arc,
                y: from.y + dy * t - dx * arc,
            };
            let left = CGMouseButton::Left;
            post(CGEvent::new_mouse_event(
                None,
                CGEventType::MouseMoved,
                at,
                left,
            ));
            expected = at;
            std::thread::sleep(Duration::from_millis(TICK));
        }
        true
    }

    fn show(&self, s: Show) {
        (self.on_show)(s);
    }

    /// Kursor ke elemen. Gagal kalau elemennya nggak punya posisi atau tugasnya dihentikan.
    fn point_at(&self, el: &AXUIElement, cancel: &Cancel) -> Result<CGPoint, String> {
        let f = frame(el).ok_or("element has no position")?;
        let centre = CGPoint {
            x: f.origin.x + f.size.width / 2.0,
            y: f.origin.y + f.size.height / 2.0,
        };
        self.go(centre, cancel)
    }

    /// Tunggu sampai user nggak megang mouse.
    fn yield_mouse(&self, cancel: &Cancel) {
        let mut told = false;
        while user_is_moving() && !cancel.is_cancelled() {
            if !told {
                self.show(Show::Say {
                    text: t("Kamu dulu, aku tunggu", "You first").into(),
                });
                told = true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn go(&self, p: CGPoint, cancel: &Cancel) -> Result<CGPoint, String> {
        // Kalau mouse-nya direbut di tengah jalan, tunggu dulu baru meluncur lagi.
        for _ in 0..5 {
            self.yield_mouse(cancel);
            if self.glide(p, cancel) {
                break;
            }
        }
        if cancel.is_cancelled() {
            return Err("stopped by the user".into());
        }
        Ok(p)
    }

    fn click(&self, p: CGPoint, how: Press) {
        use CGEventType as T;
        let (button, down, up) = match how {
            Press::Right => (CGMouseButton::Right, T::RightMouseDown, T::RightMouseUp),
            _ => (CGMouseButton::Left, T::LeftMouseDown, T::LeftMouseUp),
        };
        mouse(T::MouseMoved, p, button, 0);
        let count = match how {
            Press::Double => 2,
            Press::Triple => 3,
            _ => 1,
        };
        self.show(Show::Click { x: p.x, y: p.y });
        for n in 1..=count {
            mouse(down, p, button, n);
            mouse(up, p, button, n);
        }
    }

    fn drag(&self, from: CGPoint, to: CGPoint, cancel: &Cancel) {
        use CGEventType as T;
        let left = CGMouseButton::Left;
        mouse(T::MouseMoved, from, left, 0);
        mouse(T::LeftMouseDown, from, left, 1);
        const TICKS: u32 = 24;
        for i in 1..=TICKS {
            // Tombolnya tetap dilepas walaupun dihentikan di tengah jalan.
            if cancel.is_cancelled() {
                break;
            }
            let t = f64::from(i) / f64::from(TICKS);
            let at = CGPoint {
                x: from.x + (to.x - from.x) * t,
                y: from.y + (to.y - from.y) * t,
            };
            mouse(T::LeftMouseDragged, at, left, 1);
        }
        mouse(T::LeftMouseUp, mouse_position(), left, 1);
    }

    /// Diam sebentar di tempat, supaya menu atau keterangannya sempat muncul.
    fn linger(&self, p: CGPoint, cancel: &Cancel) {
        for nudge in [1.0, 0.0] {
            let at = CGPoint {
                x: p.x + nudge,
                y: p.y,
            };
            mouse(CGEventType::MouseMoved, at, CGMouseButton::Left, 0);
        }
        pause(300, cancel);
    }

    /// Digulir sedikit-sedikit supaya halus dan bisa dihentikan di tengah.
    fn wheel(&self, unit: CGScrollEventUnit, dy: i32, dx: i32, step: i32, cancel: &Cancel) {
        let (mut dy, mut dx) = (dy, dx);
        while (dy, dx) != (0, 0) && !cancel.is_cancelled() {
            let (y, x) = (dy.clamp(-step, step), dx.clamp(-step, step));
            post(CGEvent::new_scroll_wheel_event2(None, unit, 2, -y, -x, 0));
            (dy, dx) = (dy - y, dx - x);
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    /// Gulir, lalu ukur sejauh apa isinya beneran bergeser.
    fn scroll(&self, lines: i32, across: i32, at: CGPoint, cancel: &Cancel) -> String {
        let (dy, dx) = (lines.clamp(-200, 200), across.clamp(-200, 200));
        self.show(Show::Scroll { dx, dy });
        let ruler = self.ruler(at);
        // Jauh dekat lamanya hampir sama.
        let step = (dy.abs().max(dx.abs()) / 24).max(3);
        self.wheel(CGScrollEventUnit::Line, dy, dx, step, cancel);
        let window = self.window.borrow().map_or(0.0, |w| w.size.height);
        match ruler {
            Some(r) if dy != 0 => r.report(window, cancel),
            _ => String::new(),
        }
    }

    /// Halaman web jadi patokan yang paling pasti. Di app lain, yang ada di bawah kursor.
    fn ruler(&self, p: CGPoint) -> Option<Ruler> {
        let page = self.page.borrow().as_ref().and_then(|p| p.area.clone());
        page.map(Ruler::on).or_else(|| Ruler::at(p))
    }

    /// Elemen dengan teks itu di mana pun di jendela, termasuk yang belum kelihatan.
    fn find(&self, text: &str) -> Option<CFRetained<AXUIElement>> {
        let want = text.trim().to_lowercase();
        let (pid, ..) = frontmost()?;
        let ax = unsafe { AXUIElement::new_application(pid) };
        let window = element_attr(&ax, "AXFocusedWindow")?;
        let begun = Instant::now();
        let names: Vec<_> = NODE.iter().map(|n| CFString::from_static_str(n)).collect();
        let names = CFArray::from_retained_objects(&names);
        let mut queue = VecDeque::from([window]);
        let mut close: Option<(usize, CFRetained<AXUIElement>)> = None;
        for _ in 0..MAX_NODES {
            let Some(el) = queue.pop_front().filter(|_| begun.elapsed() < WALK_BUDGET) else {
                break;
            };
            let node = Node::read(&el, names.as_opaque());
            let said = match node.role().as_str() {
                "AXStaticText" => node.text(8),
                _ => node.label(),
            };
            let said = said.trim().to_lowercase();
            if said == want {
                return Some(el);
            }
            // Yang paling pendek biasanya yang paling tepat.
            if said.contains(&want) && close.as_ref().is_none_or(|(l, _)| said.len() < *l) {
                close = Some((said.len(), el.clone()));
            }
            queue.extend(node.children());
        }
        close.map(|(_, el)| el)
    }

    /// Gulir sampai teksnya kelihatan. Tiap geseran diukur, jadi yang berikutnya langsung pas.
    fn scroll_to(&self, text: &str, cancel: &Cancel) -> Result<String, String> {
        let area = (*self.window.borrow()).ok_or("no active window")?;
        let top = area.origin.y + (area.size.height * 0.16).min(140.0);
        let bottom = area.origin.y + area.size.height - 60.0;
        let middle = self.at(500.0, 520.0).ok_or("no active window")?;
        self.go(middle, cancel)?;
        // Piksel yang bergeser per piksel yang diminta. Tiap app beda, jadi dipelajari sambil jalan.
        let mut gain = 1.0;
        let mut down = true;
        let mut turned = false;
        let mut asked_nicely = false;
        for _ in 0..60 {
            if cancel.is_cancelled() {
                return Err("stopped by the user".into());
            }
            let found = self
                .find(text)
                .and_then(|el| Some((frame(&el)?, el)))
                .filter(|(f, _)| f.size.height > 0.0);
            if let Some((f, el)) = found {
                let y = f.origin.y + f.size.height.min(80.0) / 2.0;
                if (top..=bottom).contains(&y) {
                    return Ok(format!("{text:?} is on screen now"));
                }
                if !asked_nicely {
                    // Banyak app bisa langsung lompat ke elemennya.
                    asked_nicely = true;
                    unsafe { el.perform_action(&CFString::from_static_str("AXScrollToVisible")) };
                    pause(60, cancel);
                    continue;
                }
                let need = y - (top + bottom) / 2.0;
                let ask = (need / gain).clamp(-6000.0, 6000.0);
                self.show(Show::Scroll {
                    dx: 0,
                    dy: ask.signum() as i32,
                });
                self.wheel(CGScrollEventUnit::Pixel, ask as i32, 0, 240, cancel);
                still(&el, cancel);
                let moved =
                    y - frame(&el).map_or(y, |f| f.origin.y + f.size.height.min(80.0) / 2.0);
                if moved.abs() < 2.0 {
                    return Err(format!(
                        "{text:?} exists but this page will not scroll to it"
                    ));
                }
                gain = (moved / ask).clamp(0.05, 20.0);
                continue;
            }
            // Belum dimuat. Geser hampir selayar, siapa tahu muncul.
            let ruler = self.ruler(middle);
            let page = area.size.height * 0.8 * if down { 1.0 } else { -1.0 };
            self.show(Show::Scroll {
                dx: 0,
                dy: page as i32,
            });
            self.wheel(CGScrollEventUnit::Pixel, page as i32, 0, 240, cancel);
            let stuck = ruler.is_none_or(|r| r.moved(cancel).abs() < 2.0);
            if stuck {
                // Halaman yang nambah sendiri butuh waktu sebentar.
                pause(250, cancel);
                if turned {
                    break;
                }
                (down, turned) = (!down, true);
            }
        }
        Err(format!(
            "{text:?} is not on this page, checked from end to end"
        ))
    }

    /// Pilih menu tanpa membukanya. Kalau namanya salah, pilihan yang ada ikut dikasih tahu.
    fn menu(&self, path: &str) -> Result<String, String> {
        let (pid, ..) = frontmost().ok_or("no active app")?;
        let ax = unsafe { AXUIElement::new_application(pid) };
        let mut here = element_attr(&ax, "AXMenuBar").ok_or("this app has no menu bar")?;
        let same = |s: &str| {
            let s = s.trim().trim_end_matches(['…', '.']).to_lowercase();
            s.trim().to_string()
        };
        let parts: Vec<&str> = path.split(['>', '→']).map(str::trim).collect();
        for part in &parts {
            let mut items = children(&here);
            // Isi menu dibungkus satu AXMenu lagi.
            if items.len() == 1 && text_attr(&items[0], "AXRole") == "AXMenu" {
                items = children(&items[0]);
            }
            let next = items
                .iter()
                .find(|i| same(&text_attr(i, "AXTitle")) == same(part));
            let Some(next) = next else {
                let names: Vec<String> = items
                    .iter()
                    .map(|i| clip(&text_attr(i, "AXTitle")))
                    .filter(|n| !n.is_empty())
                    .take(40)
                    .collect();
                return Err(format!("no {part:?} here, there is: {}", names.join(", ")));
            };
            here = next.clone();
        }
        let on = attr(&here, "AXEnabled").and_then(|v| v.downcast::<CFBoolean>().ok());
        if on.is_some_and(|b| !b.as_bool()) {
            return Err("that menu item is greyed out right now".into());
        }
        match unsafe { here.perform_action(&CFString::from_static_str("AXPress")) } {
            // App yang langsung buka dialog sering nggak sempat ngejawab.
            AXError::Success | AXError::CannotComplete => Ok(String::new()),
            e => Err(format!("the menu item did not respond ({})", e.0)),
        }
    }

    fn set_value(&self, el: &AXUIElement, value: f64) -> Result<String, String> {
        // Halaman web ngasih angkanya sebagai teks.
        let number = |name: &str| text_attr(el, name).trim().parse::<f64>().ok();
        let old = number("AXValue").ok_or("this element has no number to set")?;
        let least = number("AXMinValue").unwrap_or(f64::MIN);
        let most = number("AXMaxValue").unwrap_or(f64::MAX);
        let goal = value.clamp(least, most);
        let name = CFString::from_static_str("AXValue");
        unsafe { el.set_attribute_value(&name, &CFNumber::new_f64(goal)) };
        std::thread::sleep(Duration::from_millis(40));
        let mut now = number("AXValue").unwrap_or(old);
        // Sebagian slider cuma mau digeser selangkah-selangkah.
        for _ in 0..200 {
            let left = goal - now;
            if left.abs() < 1e-6 {
                break;
            }
            let way = if left > 0.0 {
                "AXIncrement"
            } else {
                "AXDecrement"
            };
            unsafe { el.perform_action(&CFString::from_static_str(way)) };
            let next = number("AXValue").unwrap_or(now);
            let closer = (goal - next).abs() < left.abs();
            now = next;
            if !closer {
                break;
            }
        }
        if now == old && (now - goal).abs() > 1e-6 {
            return Err(format!("it stayed at {old}; drag it instead"));
        }
        Ok(format!(
            "it went from {old} to {now} (range {least} to {most})"
        ))
    }

    /// Taruh kursor teks di kolom itu. Kalau app-nya nggak nurut, kolomnya diklik.
    fn focus(&self, el: &AXUIElement, cancel: &Cancel) -> Result<(), String> {
        let p = self.point_at(el, cancel)?;
        if is_secure(el) {
            return Err("that is a password field".into());
        }
        let focused = || {
            attr(el, "AXFocused")
                .and_then(|v| v.downcast::<CFBoolean>().ok())
                .is_some_and(|b| b.as_bool())
        };
        if !focused() {
            if let Some(yes) = unsafe { kCFBooleanTrue } {
                unsafe { el.set_attribute_value(&CFString::from_static_str("AXFocused"), yes) };
            }
        }
        if !focused() {
            self.click(p, Press::Left);
            pause(60, cancel);
        }
        Ok(())
    }

    /// 0..1000 di jendela aktif ke koordinat layar.
    fn at(&self, x: f64, y: f64) -> Option<CGPoint> {
        let a = (*self.window.borrow())?;
        Some(CGPoint {
            x: a.origin.x + a.size.width * x.clamp(0.0, 1000.0) / 1000.0,
            y: a.origin.y + a.size.height * y.clamp(0.0, 1000.0) / 1000.0,
        })
    }

    /// Tunggu sampai app dan fokusnya berhenti berubah.
    fn settle(&self, least: u64, most: u64, cancel: &Cancel) {
        let _slow = Slow("nunggu app tenang", Instant::now());
        let begun = Instant::now();
        pause(least, cancel);
        let glance = || {
            let (pid, ..) = frontmost()?;
            let ax = unsafe { AXUIElement::new_application(pid) };
            unsafe { ax.set_messaging_timeout(0.2) };
            let window = element_attr(&ax, "AXFocusedWindow")?;
            let focus = element_attr(&ax, "AXFocusedUIElement");
            Some((
                pid,
                text_attr(&window, "AXTitle"),
                children(&window).len(),
                focus.map(|f| (text_attr(&f, "AXRole"), text_attr(&f, "AXTitle"))),
            ))
        };
        let mut last = glance();
        while begun.elapsed() < Duration::from_millis(most) && !cancel.is_cancelled() {
            pause(15, cancel);
            let now = glance();
            // App tanpa jendela nggak ngasih apa-apa, jadi cukup ditunggu sebentar.
            if now == last && (now.is_some() || begun.elapsed() > Duration::from_millis(600)) {
                return;
            }
            last = now;
        }
    }
}

/// Pengukur geseran: elemen di bawah kursor dan semua induknya, plus scroll bar-nya kalau ada.
struct Ruler {
    marks: Vec<(CFRetained<AXUIElement>, f64)>,
    bar: Option<CFRetained<AXUIElement>>,
}

impl Ruler {
    fn at(p: CGPoint) -> Option<Self> {
        let (pid, ..) = frontmost()?;
        let ax = unsafe { AXUIElement::new_application(pid) };
        let mut out: *const AXUIElement = std::ptr::null();
        let err =
            unsafe { ax.copy_element_at_position(p.x as f32, p.y as f32, NonNull::from(&mut out)) };
        let first = NonNull::new(out.cast_mut()).filter(|_| err == AXError::Success)?;
        Some(Self::on(unsafe { CFRetained::from_raw(first) }))
    }

    fn on(first: CFRetained<AXUIElement>) -> Self {
        let mut up = Some(first);
        let mut marks = vec![];
        let mut bar = None;
        for _ in 0..30 {
            let Some(el) = up else { break };
            bar = element_attr(&el, "AXVerticalScrollBar");
            if bar.is_some() {
                break;
            }
            up = element_attr(&el, "AXParent");
            if let Some(f) = frame(&el) {
                marks.push((el, f.origin.y));
            }
        }
        // Yang paling dalam dan yang paling luar sudah cukup buat patokan.
        let last = marks.pop();
        marks.truncate(2);
        marks.extend(last);
        Self { marks, bar }
    }

    /// Berapa piksel isinya naik. Negatif berarti turun.
    fn moved(&self, cancel: &Cancel) -> f64 {
        if let Some((el, _)) = self.marks.last() {
            still(el, cancel);
        }
        let shift = |(el, y): &(CFRetained<AXUIElement>, f64)| Some(y - frame(el)?.origin.y);
        let shifts = self.marks.iter().filter_map(shift);
        shifts.fold(0.0, |a, b| if b.abs() > a.abs() { b } else { a })
    }

    fn report(&self, window: f64, cancel: &Cancel) -> String {
        let moved = self.moved(cancel);
        let place = self.bar.as_ref().and_then(|b| {
            let v = attr(b, "AXValue")?.downcast::<CFNumber>().ok()?;
            v.as_f64()
        });
        let place = place.map(|v| {
            let v = (v * 100.0).round();
            format!("; now {v}% of the way down, {}% left below", 100.0 - v)
        });
        let place = place.unwrap_or_default();
        if moved.abs() < 2.0 {
            // Elemen patokannya bisa saja nggak ikut bergeser, misalnya kanvas.
            return match self.bar.is_some() {
                true => format!("it did not move, that is the end{place}"),
                false => String::new(),
            };
        }
        let way = if moved > 0.0 { "down" } else { "up" };
        let part = moved.abs() / window.max(1.0);
        format!(
            "moved {way} {:.0} px, {part:.1} of a screen{place}",
            moved.abs()
        )
    }
}

/// Tunggu sampai elemennya berhenti bergeser.
fn still(el: &AXUIElement, cancel: &Cancel) {
    let y = || frame(el).map(|f| f.origin.y);
    let begun = Instant::now();
    let mut last = y();
    let mut same = 0;
    while same < 2 && begun.elapsed() < Duration::from_millis(450) && !cancel.is_cancelled() {
        std::thread::sleep(Duration::from_millis(14));
        let now = y();
        same = if now == last { same + 1 } else { 0 };
        last = now;
    }
}

fn mouse(kind: CGEventType, p: CGPoint, button: CGMouseButton, clicks: i64) {
    let e = CGEvent::new_mouse_event(None, kind, p, button);
    CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, clicks);
    post(e);
    std::thread::sleep(Duration::from_millis(6));
}

/// Tempat kursor waktu ngetik: dekat awal kolom yang aktif.
fn focus_spot() -> Option<CGPoint> {
    let (pid, ..) = frontmost()?;
    let ax = unsafe { AXUIElement::new_application(pid) };
    let f = frame(&*element_attr(&ax, "AXFocusedUIElement")?)?;
    (f.size.width > 1.0).then(|| CGPoint {
        x: f.origin.x + (f.size.width / 2.0).min(46.0),
        y: f.origin.y + (f.size.height / 2.0).min(34.0),
    })
}

fn pretty_keys(keys: &str) -> String {
    let keys = joki_core::normalize_keys(keys);
    let parts = keys.split('+').map(|k| match k {
        "cmd" => "⌘".into(),
        "shift" => "⇧".into(),
        "alt" => "⌥".into(),
        "ctrl" => "⌃".into(),
        "return" => "↩".into(),
        "delete" => "⌫".into(),
        "escape" => "Esc".into(),
        "tab" => "Tab".into(),
        "space" => "Spasi".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        k => k.to_uppercase(),
    });
    parts.collect::<Vec<String>>().join(" ")
}

fn volume(to: &str) -> Result<(), String> {
    let now = "(output volume of (get volume settings))";
    let script = match to {
        "up" => format!("set volume output volume ({now} + 15)"),
        "down" => format!("set volume output volume ({now} - 15)"),
        "mute" => "set volume with output muted".into(),
        "unmute" => "set volume without output muted".into(),
        n => {
            let n: u8 = n
                .parse()
                .map_err(|_| "volume must be up, down, mute, unmute or 0-100")?;
            format!("set volume output volume {}", n.min(100))
        }
    };
    let ok = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .status();
    match ok {
        Ok(s) if s.success() => Ok(()),
        _ => Err("could not change the volume".into()),
    }
}

/// App yang kepasang: nama yang dibaca user, dan alamatnya. Yang lagi jalan ada di depan.
fn installed() -> Vec<(String, PathBuf)> {
    let mut all = running();
    let home = std::env::var("HOME").unwrap_or_default();
    let mut folders: Vec<PathBuf> = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
        "/System/Library/CoreServices/Applications",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    folders.push(PathBuf::from(home).join("Applications"));
    while let Some(folder) = folders.pop() {
        let Ok(items) = std::fs::read_dir(&folder) else {
            continue;
        };
        for item in items.flatten() {
            let path = item.path();
            let is_app = path.extension().is_some_and(|e| e == "app");
            if is_app && !all.iter().any(|(_, p)| *p == path) {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                all.push((name.into_owned(), path));
            } else if !is_app && path.is_dir() && folder == Path::new("/Applications") {
                // Adobe dan sejenisnya naruh app-nya di folder sendiri.
                folders.push(path);
            }
        }
    }
    let finder = PathBuf::from("/System/Library/CoreServices/Finder.app");
    if !all.iter().any(|(_, p)| *p == finder) {
        all.push(("Finder".into(), finder));
    }
    all
}

/// App biasa yang lagi jalan, bukan proses di belakang layar.
fn running() -> Vec<(String, PathBuf)> {
    autoreleasepool(|_| {
        let own = std::process::id() as i32;
        let apps = NSWorkspace::sharedWorkspace().runningApplications();
        let seen = apps.iter().filter(|a| {
            a.activationPolicy() == NSApplicationActivationPolicy::Regular
                && a.processIdentifier() != own
        });
        seen.filter_map(|a| {
            let path = a.bundleURL()?.path()?.to_string();
            Some((a.localizedName()?.to_string(), PathBuf::from(path)))
        })
        .collect()
    })
}

/// Buka app dari nama yang diucapkan, lalu tunggu sampai beneran di depan.
fn open_app(name: &str, cancel: &Cancel) -> Result<String, String> {
    let apps = installed();
    // Nama di Finder dan nama yang tampil bisa beda, jadi dua-duanya dicocokkan.
    let mut names: Vec<String> = apps.iter().map(|(n, _)| n.clone()).collect();
    let files = apps.iter().map(|(_, p)| {
        let stem = p.file_stem().unwrap_or_default();
        stem.to_string_lossy().into_owned()
    });
    names.extend(files);
    let Some(i) = joki_core::find_app(name, &names) else {
        names.sort();
        names.dedup();
        return Err(format!(
            "no app called {name:?} on this Mac. Closest ones: {}",
            joki_core::similar(name, &names, 8).join(", ")
        ));
    };
    let (shown, path) = &apps[i % apps.len()];
    open(&[&path.to_string_lossy()])?;
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(8) && !cancel.is_cancelled() {
        let front = autoreleasepool(|_| {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            Some(PathBuf::from(app.bundleURL()?.path()?.to_string()))
        });
        if front.as_ref() == Some(path) {
            return Ok(format!("{shown} is in front"));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    Err(format!("{shown} was opened but did not come to the front"))
}

fn post(e: Option<CFRetained<CGEvent>>) {
    mark_own_event();
    CGEvent::post(CGEventTapLocation::SessionEventTap, e.as_deref());
}

/// Screenshot satu jendela saja, supaya app lain di layar nggak ikut kekirim.
fn window_shot(pid: i32) -> Result<String, String> {
    if !screen_granted(true) {
        return Err(t("Screen Recording belum aktif.", "Screen Recording is off.").into());
    }
    let list = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    )
    .ok_or(t("Daftar jendela nggak kebaca.", "Could not list windows."))?;
    // CFArray berisi CFDictionary, toll-free bridged ke Foundation.
    let list: &NSArray<NSDictionary<NSString, AnyObject>> =
        unsafe { &*CFRetained::as_ptr(&list).as_ptr().cast() };
    let num = |d: &NSDictionary<NSString, AnyObject>, k: &str| {
        d.objectForKey(&NSString::from_str(k))
            .and_then(|v| v.downcast::<NSNumber>().ok())
            .map(|n| n.as_i64())
    };
    let id = list
        .iter()
        .find(|d| {
            num(d, "kCGWindowOwnerPID") == Some(pid as i64) && num(d, "kCGWindowLayer") == Some(0)
        })
        .and_then(|d| num(&d, "kCGWindowNumber"))
        .ok_or(t("Jendela aktif nggak ketemu.", "No active window found."))?;

    // Folder temp macOS privat per user; filenya langsung dihapus setelah dibaca.
    let path = std::env::temp_dir().join(format!("joki-{}.jpg", std::process::id()));
    let shot = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-t", "jpg", &format!("-l{id}")])
        .arg(&path)
        .status();
    let _ = Command::new("/usr/bin/sips")
        .args(["-Z", "1280"])
        .arg(&path)
        .output();
    let bytes = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    match (shot, bytes) {
        (Ok(s), Ok(b)) if s.success() => Ok(base64::engine::general_purpose::STANDARD.encode(b)),
        _ => Err(t("Screenshot gagal.", "Screenshot failed.").into()),
    }
}

fn key_code(key: &str) -> Option<u16> {
    // Layout US.
    const LETTERS: &[(&str, u16)] = &[
        ("a", 0),
        ("s", 1),
        ("d", 2),
        ("f", 3),
        ("h", 4),
        ("g", 5),
        ("z", 6),
        ("x", 7),
        ("c", 8),
        ("v", 9),
        ("b", 11),
        ("q", 12),
        ("w", 13),
        ("e", 14),
        ("r", 15),
        ("y", 16),
        ("t", 17),
        ("1", 18),
        ("2", 19),
        ("3", 20),
        ("4", 21),
        ("6", 22),
        ("5", 23),
        ("=", 24),
        ("9", 25),
        ("7", 26),
        ("-", 27),
        ("8", 28),
        ("0", 29),
        ("]", 30),
        ("o", 31),
        ("u", 32),
        ("[", 33),
        ("i", 34),
        ("p", 35),
        ("return", 36),
        ("l", 37),
        ("j", 38),
        ("'", 39),
        ("k", 40),
        (";", 41),
        ("\\", 42),
        (",", 43),
        ("/", 44),
        ("n", 45),
        ("m", 46),
        (".", 47),
        ("tab", 48),
        ("space", 49),
        ("`", 50),
        ("delete", 51),
        ("escape", 53),
        ("home", 115),
        ("pageup", 116),
        ("forwarddelete", 117),
        ("end", 119),
        ("pagedown", 121),
        ("left", 123),
        ("right", 124),
        ("down", 125),
        ("up", 126),
        ("f1", 122),
        ("f2", 120),
        ("f3", 99),
        ("f4", 118),
        ("f5", 96),
        ("f6", 97),
        ("f7", 98),
        ("f8", 100),
        ("f9", 101),
        ("f10", 109),
        ("f11", 103),
        ("f12", 111),
    ];
    LETTERS.iter().find(|(k, _)| *k == key).map(|(_, c)| *c)
}

fn press(keys: &str) -> Result<(), String> {
    let keys = joki_core::normalize_keys(keys);
    let mut parts: Vec<&str> = keys.split('+').collect();
    let key = parts.pop().unwrap_or_default();
    let code = key_code(key).ok_or_else(|| format!("unknown key {key:?}"))?;
    let mut flags = CGEventFlags::empty();
    for m in parts {
        flags |= match m {
            "cmd" => CGEventFlags::MaskCommand,
            "shift" => CGEventFlags::MaskShift,
            "alt" => CGEventFlags::MaskAlternate,
            "ctrl" => CGEventFlags::MaskControl,
            _ => return Err(format!("unknown modifier {m:?}")),
        };
    }
    for down in [true, false] {
        let e = CGEvent::new_keyboard_event(None, code, down);
        CGEvent::set_flags(e.as_deref(), flags);
        post(e);
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

/// Isi clipboard user, dibalikin setelah Joki selesai menempel.
struct Clipboard {
    board: Retained<NSPasteboard>,
    saved: Vec<Retained<NSPasteboardItem>>,
    ours: isize,
}

impl Clipboard {
    fn borrow_for(text: &str) -> Self {
        let board = NSPasteboard::generalPasteboard();
        let copy = |item: Retained<NSPasteboardItem>| {
            let new = NSPasteboardItem::new();
            for kind in item.types() {
                if let Some(data) = item.dataForType(&kind) {
                    new.setData_forType(&data, &kind);
                }
            }
            new
        };
        let saved = board
            .pasteboardItems()
            .map(|l| l.iter().map(copy).collect());
        board.clearContents();
        let empty = NSString::from_str("");
        board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
        // Tanda buat app riwayat clipboard supaya isinya nggak dicatat.
        for mark in [
            "org.nspasteboard.TransientType",
            "org.nspasteboard.ConcealedType",
        ] {
            board.setString_forType(&empty, &NSString::from_str(mark));
        }
        Self {
            ours: board.changeCount(),
            saved: saved.unwrap_or_default(),
            board,
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // User keburu nyalin hal lain, jadi jangan ditimpa.
        if self.board.changeCount() != self.ours {
            return;
        }
        self.board.clearContents();
        if !self.saved.is_empty() {
            let items: Vec<_> = self
                .saved
                .iter()
                .map(|i| ProtocolObject::from_ref(&**i))
                .collect();
            self.board.writeObjects(&NSArray::from_slice(&items));
        }
    }
}

/// Tempel teks di posisi kursor. Seketika, nggak diutak-atik autocorrect, dan app-nya tetap
/// tahu dokumennya berubah. Menulis lewat Accessibility nggak begitu, jadi teksnya bisa hilang.
fn paste(text: &str) -> Result<(), String> {
    // Kolomnya dicari ulang tiap kali, karena jendela baru bisa muncul di tengah jalan.
    let value = || {
        let (pid, ..) = frontmost()?;
        let ax = unsafe { AXUIElement::new_application(pid) };
        let field = element_attr(&ax, "AXFocusedUIElement")?;
        Some(text_attr(&field, "AXValue"))
    };
    let before = value();
    let _clipboard = Clipboard::borrow_for(text);
    let _slow = Slow("tempel teks", Instant::now());
    press("cmd+v")?;
    // Clipboard baru boleh dibalikin setelah app-nya selesai membaca.
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(8));
        let now = value();
        let readable = now.as_deref().is_some_and(|v| !v.is_empty());
        if now != before || !readable && begun.elapsed() > Duration::from_millis(500) {
            return Ok(());
        }
    }
    Err("the text did not show up in the field".into())
}

fn type_text(text: &str, cancel: &Cancel) -> Result<(), String> {
    for (i, line) in text.split('\n').enumerate() {
        if cancel.is_cancelled() {
            return Err("stopped by the user".into());
        }
        if i > 0 {
            press("return")?;
        }
        let line = line.trim_end_matches('\r');
        if !line.is_empty() {
            autoreleasepool(|_| paste(line))?;
        }
    }
    Ok(())
}

fn open(args: &[&str]) -> Result<(), String> {
    let out = Command::new("/usr/bin/open")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn pause(ms: u64, cancel: &Cancel) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end && !cancel.is_cancelled() {
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl Mac {
    /// App, jendela, dan kolom yang aktif. Elemen dan alamatnya belum diisi.
    #[allow(clippy::type_complexity)]
    fn outline(
        &self,
    ) -> Result<
        (
            i32,
            CFRetained<AXUIElement>,
            Option<CFRetained<AXUIElement>>,
            Observation,
        ),
        String,
    > {
        let (pid, bundle_id, app) = self.target_app()?;
        let ax = unsafe { AXUIElement::new_application(pid) };
        unsafe {
            ax.set_messaging_timeout(0.3);
            // Tanpa ini, app Electron dan Chromium nggak membuka isi halamannya.
            let flag = if CHROMIUM.contains(&bundle_id.as_str()) {
                "AXEnhancedUserInterface"
            } else {
                "AXManualAccessibility"
            };
            if let Some(yes) = kCFBooleanTrue {
                ax.set_attribute_value(&CFString::from_str(flag), yes);
            }
        }
        let window =
            element_attr(&ax, "AXFocusedWindow").or_else(|| element_attr(&ax, "AXMainWindow"));
        let mut obs = Observation {
            app,
            bundle_id,
            ..Default::default()
        };

        if let Some(f) = element_attr(&ax, "AXFocusedUIElement") {
            let secure = is_secure(&f);
            let role = match text_attr(&f, "AXSubrole").as_str() {
                "AXSearchField" => "AXSearchField".to_string(),
                _ => text_attr(&f, "AXRole"),
            };
            let value = if secure {
                String::new()
            } else {
                text_attr(&f, "AXValue")
            };
            obs.focus = Some(Focus {
                role,
                label: label(&f),
                value,
                secure,
            });
        }

        *self.window.borrow_mut() = None;
        if let Some(w) = &window {
            obs.window = clip(&text_attr(w, "AXTitle"));
            // App yang baru dibuka kadang belum bisa jawab. Anggap jendelanya belum ada.
            *self.window.borrow_mut() = frame(w);
        }
        Ok((pid, ax, window, obs))
    }
}

/// Catat yang kelamaan, supaya kelihatan di laporan kenapa Joki terasa lambat.
struct Slow(&'static str, Instant);

impl Drop for Slow {
    fn drop(&mut self) {
        let took = self.1.elapsed().as_millis();
        if took > 250 {
            crate::log::write(&format!("lambat: {} {took} ms", self.0));
        }
    }
}

impl Desktop for Mac {
    fn observe(&self, screenshot: bool) -> Result<Observation, String> {
        let _slow = Slow("baca layar", Instant::now());
        let (pid, ax, window, mut obs) = self.outline()?;
        self.targets.borrow_mut().clear();
        *self.page.borrow_mut() = None;
        let area = *self.window.borrow();
        let (Some(window), Some(area)) = (window, area) else {
            return Ok(obs);
        };
        let page;
        (obs.elements, page) = self.walk(window, element_attr(&ax, "AXMenuBar"), &area);
        obs.url = page.as_ref().map(|p| text_attr(p, "AXURL"));
        obs.running = running().into_iter().map(|(n, _)| n).collect();
        *self.page.borrow_mut() = Some(Page {
            pid,
            title: obs.window.clone(),
            area: page,
        });
        if screenshot {
            obs.screenshot = Some(window_shot(pid)?);
        }
        Ok(obs)
    }

    fn glance(&self) -> Result<Observation, String> {
        let (pid, _, _, mut obs) = self.outline()?;
        // Alamat halaman nentuin boleh nggaknya disentuh, jadi kalau ragu dibaca ulang semuanya.
        let known = match &*self.page.borrow() {
            Some(p) if p.pid == pid && p.title == obs.window => match &p.area {
                None => true,
                Some(area) => {
                    obs.url = Some(text_attr(area, "AXURL")).filter(|u| !u.is_empty());
                    obs.url.is_some()
                }
            },
            _ => false,
        };
        if known {
            Ok(obs)
        } else {
            self.observe(false)
        }
    }

    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<String, String> {
        let _slow = Slow(action.kind(), Instant::now());
        if matches!(action, Action::TypeText { .. } | Action::PressKey { .. }) {
            self.yield_mouse(cancel);
        }
        let mut effect = String::new();
        match action {
            Action::Click { id, how } => {
                let targets = self.targets.borrow();
                let el = targets.get(*id).ok_or("element is gone")?;
                let role = text_attr(el, "AXRole");
                let is_text = matches!(
                    role.as_str(),
                    "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox"
                );
                // Tombol di luar layar tetap bisa ditekan lewat Accessibility.
                let p = match self.point_at(el, cancel) {
                    Err(e) if cancel.is_cancelled() => return Err(e),
                    p => p,
                };
                let pressed = *how == Press::Left
                    && !is_text
                    && unsafe { el.perform_action(&CFString::from_str("AXPress")) }
                        == AXError::Success;
                match p {
                    Ok(p) if pressed => self.show(Show::Click { x: p.x, y: p.y }),
                    Ok(p) => self.click(p, *how),
                    Err(_) if pressed => {}
                    Err(e) => return Err(e),
                }
            }
            Action::ClickAt { x, y, how } => {
                let p = self.at(*x, *y).ok_or("no active window")?;
                let p = self.go(p, cancel)?;
                self.click(p, *how);
            }
            Action::Hover { id } => {
                let targets = self.targets.borrow();
                let el = targets.get(*id).ok_or("element is gone")?;
                let p = self.point_at(el, cancel)?;
                self.linger(p, cancel);
            }
            Action::HoverAt { x, y } => {
                let p = self.at(*x, *y).ok_or("no active window")?;
                let p = self.go(p, cancel)?;
                self.linger(p, cancel);
            }
            Action::Drag { x1, y1, x2, y2 } => {
                let from = self.at(*x1, *y1).ok_or("no active window")?;
                let to = self.at(*x2, *y2).ok_or("no active window")?;
                let from = self.go(from, cancel)?;
                self.show(Show::Click {
                    x: from.x,
                    y: from.y,
                });
                self.drag(from, to, cancel);
            }
            Action::TypeText { text, id } => {
                if let Some(id) = id {
                    let targets = self.targets.borrow();
                    self.focus(targets.get(*id).ok_or("element is gone")?, cancel)?;
                } else if let Some(p) = focus_spot() {
                    self.go(p, cancel)?;
                }
                self.show(Show::Say { text: text.clone() });
                type_text(text, cancel)?;
            }
            Action::PressKey { keys, times } => {
                self.show(Show::Say {
                    text: pretty_keys(keys),
                });
                for _ in 0..times.unwrap_or(1).clamp(1, 50) {
                    if cancel.is_cancelled() {
                        return Err("stopped by the user".into());
                    }
                    press(keys)?;
                }
            }
            Action::Scroll { lines, across, id } => {
                let targets = self.targets.borrow();
                let p = match id.and_then(|id| targets.get(id)) {
                    Some(el) => self.point_at(el, cancel)?,
                    None => self.go(self.at(500.0, 500.0).ok_or("no active window")?, cancel)?,
                };
                effect = self.scroll(*lines, *across, p, cancel);
            }
            Action::ScrollTo { text } => effect = self.scroll_to(text, cancel)?,
            Action::Menu { path } => {
                self.show(Show::Say { text: path.clone() });
                effect = self.menu(path)?;
            }
            Action::SetValue { id, value } => {
                let targets = self.targets.borrow();
                let el = targets.get(*id).ok_or("element is gone")?;
                self.point_at(el, cancel)?;
                effect = self.set_value(el, *value)?;
            }
            Action::Volume { to } => volume(to)?,
            Action::OpenApp { name } => {
                self.show(Show::Say {
                    text: tr!("Buka {name}", "Open {name}"),
                });
                effect = open_app(name, cancel)?;
            }
            Action::OpenUrl { url } => open(&[url])?,
            Action::Wait { ms } => pause((*ms).min(5000), cancel),
            Action::ClickText { .. }
            | Action::Look {}
            | Action::Read {}
            | Action::WaitFor { .. }
            | Action::Ask { .. }
            | Action::Done { .. } => {}
        }
        // Kasih waktu UI bereaksi sebelum dibaca lagi.
        match action {
            Action::OpenApp { .. } => self.settle(40, 2000, cancel),
            Action::OpenUrl { .. } => self.settle(400, 3000, cancel),
            Action::Wait { .. } => {}
            Action::Hover { .. } | Action::HoverAt { .. } | Action::Volume { .. } => {}
            _ if self.pace == Pace::Slow => pause(800, cancel),
            // Teksnya sudah dipastikan masuk waktu ditempel.
            Action::TypeText { .. } => {}
            Action::Scroll { .. } | Action::ScrollTo { .. } => pause(20, cancel),
            Action::SetValue { .. } => {}
            _ => self.settle(50, 500, cancel),
        }
        Ok(effect)
    }

    fn read_page(&self) -> Result<String, String> {
        const MOST: usize = 24_000;
        let (_, ax, window, _) = self.outline()?;
        // Dokumen teks nyimpen semua isinya di satu kolom.
        let field = element_attr(&ax, "AXFocusedUIElement").filter(|f| !is_secure(f));
        let typed = field.map(|f| text_attr(&f, "AXValue")).unwrap_or_default();
        if typed.len() > 400 {
            return Ok(typed.chars().take(MOST).collect());
        }
        let page = self.page.borrow().as_ref().and_then(|p| p.area.clone());
        let root = page.or(window).ok_or("no active window")?;
        let names: Vec<_> = NODE.iter().map(|n| CFString::from_static_str(n)).collect();
        let names = CFArray::from_retained_objects(&names);
        let begun = Instant::now();
        let mut stack = vec![root];
        let mut out = String::new();
        // Urutannya sama dengan urutan baca di layar.
        while let Some(el) = stack.pop() {
            if out.len() > MOST || begun.elapsed() > Duration::from_secs(2) {
                out.push_str("\n(cut off here)");
                break;
            }
            let node = Node::read(&el, names.as_opaque());
            let role = node.role();
            if node.secure() || role == "AXMenuBar" {
                continue;
            }
            if matches!(role.as_str(), "AXStaticText" | "AXTextArea") {
                let text = node.text(8);
                if !text.trim().is_empty() {
                    out.push_str(text.trim());
                    out.push('\n');
                }
                continue;
            }
            stack.extend(node.children().into_iter().rev());
        }
        Ok(out)
    }

    fn show_target(&self, action: &Action) {
        let rect = match action {
            Action::Click { id, .. }
            | Action::Hover { id }
            | Action::Scroll { id: Some(id), .. } => {
                self.targets.borrow().get(*id).and_then(|el| frame(el))
            }
            Action::ClickAt { x, y, .. }
            | Action::HoverAt { x, y }
            | Action::Drag { x1: x, y1: y, .. } => self.at(*x, *y).map(|p| CGRect {
                origin: CGPoint {
                    x: p.x - 14.0,
                    y: p.y - 14.0,
                },
                size: CGSize {
                    width: 28.0,
                    height: 28.0,
                },
            }),
            _ => None,
        };
        if let Some(r) = rect {
            self.show(Show::Target {
                x: r.origin.x,
                y: r.origin.y,
                w: r.size.width,
                h: r.size.height,
            });
        }
    }

    fn label_at(&self, x: f64, y: f64) -> Option<String> {
        let p = self.at(x, y)?;
        let (pid, ..) = frontmost()?;
        let ax = unsafe { AXUIElement::new_application(pid) };
        let mut out: *const AXUIElement = std::ptr::null();
        let err =
            unsafe { ax.copy_element_at_position(p.x as f32, p.y as f32, NonNull::from(&mut out)) };
        let el = NonNull::new(out.cast_mut()).filter(|_| err == AXError::Success)?;
        let el = unsafe { CFRetained::from_raw(el) };
        let own = label(&el);
        Some(if own.is_empty() {
            label_from_children(&el, 1)
        } else {
            own
        })
    }
}

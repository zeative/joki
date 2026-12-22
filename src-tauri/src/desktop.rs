//! Mata dan tangan Joki di macOS: Accessibility buat baca dan klik, CGEvent buat keyboard.

use crate::takeover::{mark_own_event, LAST_TARGET};
use base64::Engine;
use joki_core::{Action, Cancel, Desktop, Element, Focus, Observation, Pace, Press};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSPasteboardItem, NSPasteboardTypeString,
    NSRunningApplication, NSWorkspace,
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
    CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton,
    CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess, CGScrollEventUnit,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::process::Command;
use std::ptr::NonNull;
use std::sync::atomic::Ordering;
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

/// Kotak di layar: x, y, lebar, tinggi.
pub type Rect = (f64, f64, f64, f64);

pub struct Mac {
    pace: Pace,
    on_target: Box<dyn Fn(Rect)>,
    targets: RefCell<Vec<CFRetained<AXUIElement>>>,
    window: RefCell<Option<CGRect>>,
}

impl Mac {
    pub fn new(pace: Pace, on_target: impl Fn(Rect) + 'static) -> Result<Self, String> {
        if !accessibility_granted(true) {
            return Err(
                "Izin Accessibility belum aktif. Nyalain di System Settings, terus coba lagi."
                    .into(),
            );
        }
        Ok(Self {
            pace,
            on_target: Box::new(on_target),
            targets: RefCell::default(),
            window: RefCell::default(),
        })
    }

    /// Kalau panel Joki lagi di depan, balikin fokus ke app yang tadi dipakai user.
    fn target_app(&self) -> Result<(i32, String, String), String> {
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
        Err("Nggak nemu app yang mau dikerjain. Klik app-nya dulu, terus ulangi.".into())
    }

    fn walk(
        &self,
        root: CFRetained<AXUIElement>,
        menu: Option<CFRetained<AXUIElement>>,
        area: &CGRect,
    ) -> (Vec<Element>, Option<String>) {
        let begun = Instant::now();
        let mut queue: VecDeque<_> = VecDeque::from([root]);
        let mut out: Vec<Element> = Vec::new();
        let mut targets = Vec::new();
        let mut url = None;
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
            if role == "AXWebArea" && url.is_none() {
                url = Some(node.text(9)).filter(|u| !u.is_empty());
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
        (out, url)
    }

    /// Kursor meluncur ke target supaya langkahnya bisa diikuti mata.
    fn glide(&self, to: CGPoint, cancel: &Cancel) {
        let ticks = match self.pace {
            Pace::Slow => 55,
            Pace::Normal => 18,
            Pace::Fast => return,
        };
        let from = mouse_position();
        for i in 1..=ticks {
            if cancel.is_cancelled() {
                return;
            }
            let t = i as f64 / ticks as f64;
            let t = t * t * (3.0 - 2.0 * t);
            let at = CGPoint {
                x: from.x + (to.x - from.x) * t,
                y: from.y + (to.y - from.y) * t,
            };
            post(CGEvent::new_mouse_event(
                None,
                CGEventType::MouseMoved,
                at,
                CGMouseButton::Left,
            ));
            std::thread::sleep(Duration::from_millis(12));
        }
    }

    fn click(&self, p: CGPoint, how: Press) {
        use CGEventType as T;
        let (button, down, up) = match how {
            Press::Right => (CGMouseButton::Right, T::RightMouseDown, T::RightMouseUp),
            _ => (CGMouseButton::Left, T::LeftMouseDown, T::LeftMouseUp),
        };
        mouse(T::MouseMoved, p, button, 0);
        let count = if how == Press::Double { 2 } else { 1 };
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
            pause(40, cancel);
            let now = glance();
            // App tanpa jendela nggak ngasih apa-apa, jadi cukup ditunggu sebentar.
            if now == last && (now.is_some() || begun.elapsed() > Duration::from_millis(600)) {
                return;
            }
            last = now;
        }
    }
}

fn mouse(kind: CGEventType, p: CGPoint, button: CGMouseButton, clicks: i64) {
    let e = CGEvent::new_mouse_event(None, kind, p, button);
    CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, clicks);
    post(e);
    std::thread::sleep(Duration::from_millis(12));
}

/// App-nya harus beneran di depan sebelum langkah berikutnya, supaya nggak ngetik di app lain.
fn wait_for_app(name: &str, cancel: &Cancel) -> Result<(), String> {
    let want = name.trim().trim_end_matches(".app").to_lowercase();
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(8) && !cancel.is_cancelled() {
        let front = autoreleasepool(|_| {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            // Nama yang tampil bisa diterjemahkan macOS, nama filenya nggak.
            let file = app
                .bundleURL()
                .and_then(|u| u.lastPathComponent())
                .map(|s| s.to_string().trim_end_matches(".app").to_lowercase());
            let shown = app.localizedName().map(|s| s.to_string().to_lowercase());
            Some(file.as_deref() == Some(want.as_str()) || shown.as_deref() == Some(want.as_str()))
        });
        if front == Some(true) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    Err("the app did not come to the front".into())
}

fn post(e: Option<CFRetained<CGEvent>>) {
    mark_own_event();
    CGEvent::post(CGEventTapLocation::SessionEventTap, e.as_deref());
}

/// Screenshot satu jendela saja, supaya app lain di layar nggak ikut kekirim.
fn window_shot(pid: i32) -> Result<String, String> {
    if !screen_granted(true) {
        return Err("Izin Screen Recording belum aktif.".into());
    }
    let list = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    )
    .ok_or("Daftar jendela nggak kebaca.")?;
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
        .ok_or("Jendela aktif nggak ketemu.")?;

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
        _ => Err("Screenshot gagal.".into()),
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
        std::thread::sleep(Duration::from_millis(10));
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
    let field = frontmost().and_then(|(pid, ..)| {
        let ax = unsafe { AXUIElement::new_application(pid) };
        element_attr(&ax, "AXFocusedUIElement")
    });
    let value = || field.as_ref().map(|f| text_attr(f, "AXValue"));
    let before = value();
    let _clipboard = Clipboard::borrow_for(text);
    press("cmd+v")?;
    // Clipboard baru boleh dibalikin setelah app-nya selesai membaca.
    for tick in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        let now = value();
        let readable = now.as_deref().is_some_and(|v| !v.is_empty());
        if (tick >= 4 && now != before) || (tick >= 25 && !readable) {
            break;
        }
    }
    Ok(())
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

impl Desktop for Mac {
    fn observe(&self, screenshot: bool) -> Result<Observation, String> {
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

        self.targets.borrow_mut().clear();
        *self.window.borrow_mut() = None;
        let Some(window) = window else { return Ok(obs) };
        obs.window = clip(&text_attr(&window, "AXTitle"));
        let area = frame(&window).ok_or("Ukuran jendela nggak kebaca.")?;
        *self.window.borrow_mut() = Some(area);
        (obs.elements, obs.url) = self.walk(window, element_attr(&ax, "AXMenuBar"), &area);
        if screenshot {
            obs.screenshot = Some(window_shot(pid)?);
        }
        Ok(obs)
    }

    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<(), String> {
        let area = *self.window.borrow();
        match action {
            Action::Click { id } => {
                let targets = self.targets.borrow();
                let el = targets.get(*id).ok_or("element is gone")?;
                let role = text_attr(el, "AXRole");
                let is_text = matches!(
                    role.as_str(),
                    "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox"
                );
                let centre = frame(el).map(|f| CGPoint {
                    x: f.origin.x + f.size.width / 2.0,
                    y: f.origin.y + f.size.height / 2.0,
                });
                if let Some(c) = centre {
                    self.glide(c, cancel);
                }
                if cancel.is_cancelled() {
                    return Err("stopped by the user".into());
                }
                let pressed = !is_text
                    && unsafe { el.perform_action(&CFString::from_str("AXPress")) }
                        == AXError::Success;
                if !pressed {
                    self.click(centre.ok_or("element has no position")?, Press::Left);
                }
            }
            Action::ClickAt { x, y, how } => {
                let p = self.at(*x, *y).ok_or("no active window")?;
                self.glide(p, cancel);
                if cancel.is_cancelled() {
                    return Err("stopped by the user".into());
                }
                self.click(p, *how);
            }
            Action::Drag { x1, y1, x2, y2 } => {
                let from = self.at(*x1, *y1).ok_or("no active window")?;
                let to = self.at(*x2, *y2).ok_or("no active window")?;
                self.glide(from, cancel);
                if cancel.is_cancelled() {
                    return Err("stopped by the user".into());
                }
                self.drag(from, to, cancel);
            }
            Action::TypeText { text } => type_text(text, cancel)?,
            Action::PressKey { keys } => press(keys)?,
            Action::Scroll { lines } => {
                let a = area.ok_or("no active window")?;
                let centre = CGPoint {
                    x: a.origin.x + a.size.width / 2.0,
                    y: a.origin.y + a.size.height / 2.0,
                };
                post(CGEvent::new_mouse_event(
                    None,
                    CGEventType::MouseMoved,
                    centre,
                    CGMouseButton::Left,
                ));
                post(CGEvent::new_scroll_wheel_event2(
                    None,
                    CGScrollEventUnit::Line,
                    1,
                    -(*lines).clamp(-50, 50),
                    0,
                    0,
                ));
            }
            Action::OpenApp { name } => {
                open(&["-a", name])?;
                wait_for_app(name, cancel)?;
            }
            Action::OpenUrl { url } => open(&[url])?,
            Action::Wait { ms } => pause((*ms).min(5000), cancel),
            Action::ClickText { .. }
            | Action::Look {}
            | Action::Ask { .. }
            | Action::Done { .. } => {}
        }
        // Kasih waktu UI bereaksi sebelum dibaca lagi.
        match action {
            Action::OpenApp { .. } => self.settle(150, 2000, cancel),
            Action::OpenUrl { .. } => self.settle(700, 3000, cancel),
            Action::Wait { .. } => {}
            _ if self.pace == Pace::Slow => pause(800, cancel),
            _ => self.settle(60, 500, cancel),
        }
        Ok(())
    }

    fn show_target(&self, action: &Action) {
        let rect = match action {
            Action::Click { id } => {
                let f = self.targets.borrow().get(*id).and_then(|el| frame(el));
                f.map(|f| (f.origin.x, f.origin.y, f.size.width, f.size.height))
            }
            Action::ClickAt { x, y, .. } | Action::Drag { x1: x, y1: y, .. } => self
                .at(*x, *y)
                .map(|p| (p.x - 14.0, p.y - 14.0, 28.0, 28.0)),
            _ => None,
        };
        if let Some(r) = rect {
            (self.on_target)(r);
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

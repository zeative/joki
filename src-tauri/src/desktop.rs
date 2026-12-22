//! Mata dan tangan Joki di macOS: Accessibility buat baca dan klik, CGEvent buat keyboard.

use crate::takeover::{mark_own_event, LAST_TARGET};
use base64::Engine;
use joki_core::{Action, Cancel, Desktop, Element, Focus, Observation, Pace};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};
use objc2_application_services::{
    kAXTrustedCheckOptionPrompt, AXError, AXIsProcessTrustedWithOptions, AXUIElement, AXValue,
    AXValueType,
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
    let Some(v) = attr(el, name) else {
        return String::new();
    };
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

fn children(el: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    let Some(list) = attr(el, "AXChildren").and_then(|v| v.downcast::<CFArray>().ok()) else {
        return vec![];
    };
    // AXChildren selalu berisi AXUIElement.
    let list = unsafe { CFRetained::cast_unchecked::<CFArray<AXUIElement>>(list) };
    list.iter().collect()
}

fn frame(el: &AXUIElement) -> Option<CGRect> {
    let mut origin = CGPoint::default();
    let mut size = CGSize::default();
    let pos = attr(el, "AXPosition")?.downcast::<AXValue>().ok()?;
    let dim = attr(el, "AXSize")?.downcast::<AXValue>().ok()?;
    let ok = unsafe {
        pos.value(AXValueType::CGPoint, NonNull::from(&mut origin).cast())
            && dim.value(AXValueType::CGSize, NonNull::from(&mut size).cast())
    };
    ok.then_some(CGRect { origin, size })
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

pub struct Mac {
    pace: Pace,
    targets: RefCell<Vec<CFRetained<AXUIElement>>>,
    window: RefCell<Option<CGRect>>,
}

impl Mac {
    pub fn new(pace: Pace) -> Result<Self, String> {
        if !accessibility_granted(true) {
            return Err(
                "Izin Accessibility belum aktif. Nyalain di System Settings, terus coba lagi."
                    .into(),
            );
        }
        Ok(Self {
            pace,
            targets: RefCell::default(),
            window: RefCell::default(),
        })
    }

    /// Kalau panel Joki lagi di depan, balikin fokus ke app yang tadi dipakai user.
    fn target_app(&self) -> Result<(i32, String, String), String> {
        let own = std::process::id() as i32;
        for _ in 0..10 {
            match frontmost() {
                Some(app) if app.0 != own => return Ok(app),
                _ => {}
            }
            let last = LAST_TARGET.load(Ordering::SeqCst);
            if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(last) {
                app.activateWithOptions(NSApplicationActivationOptions::empty());
            }
            std::thread::sleep(Duration::from_millis(100));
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
        while let Some(el) = queue.pop_front() {
            seen += 1;
            if seen > MAX_NODES || out.len() >= MAX_ELEMENTS || begun.elapsed() > WALK_BUDGET {
                break;
            }
            let role = text_attr(&el, "AXRole");
            if role == "AXWebArea" && url.is_none() {
                url = Some(text_attr(&el, "AXURL")).filter(|u| !u.is_empty());
            }
            let in_menu = role.starts_with("AXMenu");
            let visible = in_menu || frame(&el).is_none_or(|f| overlaps(&f, area));
            if !visible {
                continue;
            }
            let text = role == "AXStaticText";
            if text || INTERACTIVE.contains(&role.as_str()) {
                let mut name = if text {
                    clip(&text_attr(&el, "AXValue"))
                } else {
                    label(&el)
                };
                if name.is_empty() && !text {
                    name = label_from_children(&el, 2);
                }
                let value = match role.as_str() {
                    _ if text || is_secure(&el) => String::new(),
                    "AXButton" | "AXLink" | "AXImage" | "AXRow" | "AXCell" => String::new(),
                    _ => clip(&text_attr(&el, "AXValue")),
                };
                if !(name.is_empty()
                    && matches!(
                        role.as_str(),
                        "AXStaticText" | "AXImage" | "AXRow" | "AXCell"
                    ))
                {
                    out.push(Element {
                        id: out.len(),
                        role,
                        label: name,
                        value,
                    });
                    targets.push(el.clone());
                }
            }
            queue.extend(children(&el));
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

    fn click(&self, p: CGPoint) {
        for kind in [
            CGEventType::MouseMoved,
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
        ] {
            let e = CGEvent::new_mouse_event(None, kind, p, CGMouseButton::Left);
            CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, 1);
            post(e);
            std::thread::sleep(Duration::from_millis(15));
        }
    }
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

fn type_text(text: &str, cancel: &Cancel) -> Result<(), String> {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            press("return")?;
        }
        let chars: Vec<char> = line.chars().filter(|c| *c != '\r').collect();
        for chunk in chars.chunks(8) {
            if cancel.is_cancelled() {
                return Err("stopped by the user".into());
            }
            let utf16: Vec<u16> = chunk.iter().collect::<String>().encode_utf16().collect();
            for down in [true, false] {
                let e = CGEvent::new_keyboard_event(None, 0, down);
                CGEvent::set_flags(e.as_deref(), CGEventFlags::empty());
                unsafe {
                    CGEvent::keyboard_set_unicode_string(
                        e.as_deref(),
                        utf16.len() as _,
                        utf16.as_ptr(),
                    )
                };
                post(e);
            }
            std::thread::sleep(Duration::from_millis(12));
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
            ax.set_messaging_timeout(0.5);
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
                    self.click(centre.ok_or("element has no position")?);
                }
            }
            Action::ClickAt { x, y } => {
                let a = area.ok_or("no active window")?;
                let p = CGPoint {
                    x: a.origin.x + a.size.width * x.clamp(0.0, 1000.0) / 1000.0,
                    y: a.origin.y + a.size.height * y.clamp(0.0, 1000.0) / 1000.0,
                };
                self.glide(p, cancel);
                if cancel.is_cancelled() {
                    return Err("stopped by the user".into());
                }
                self.click(p);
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
            Action::OpenApp { name } => open(&["-a", name])?,
            Action::OpenUrl { url } => open(&[url])?,
            Action::Wait { ms } => pause((*ms).min(5000), cancel),
            Action::Look {} | Action::Ask { .. } | Action::Done { .. } => {}
        }
        // Kasih waktu UI bereaksi sebelum dibaca lagi.
        pause(
            if matches!(action, Action::OpenApp { .. } | Action::OpenUrl { .. }) {
                1200
            } else if self.pace == Pace::Slow {
                800
            } else {
                250
            },
            cancel,
        );
        Ok(())
    }
}

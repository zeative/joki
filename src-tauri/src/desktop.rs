//! Joki's eyes and hands on macOS: Accessibility for reading and clicking, CGEvent for the
//! keyboard.

use crate::takeover::{mark_own_event, mark_user, user_is_moving, LAST_TARGET};
use base64::Engine;
use joki_core::{t, table, tr};
use joki_core::{Action, Cancel, Desktop, Effect, Element, Focus, Observation, Pace, Press};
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
    CGPoint, CGRect, CGSize, Type, CFURL,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGDisplayHideCursor, CGDisplayShowCursor, CGEvent, CGEventField, CGEventFlags,
    CGEventTapLocation, CGEventType, CGGetDisplaysWithPoint, CGMainDisplayID, CGMouseButton,
    CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess, CGScrollEventUnit,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSArray, NSBundle, NSData, NSDictionary, NSNumber, NSString, NSURL};
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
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

/// The wait limit for other apps' answers, applying to all Accessibility calls from Joki. The
/// default is 6 seconds per call, so one hung app could make Joki hang too.
pub fn limit_patience() {
    unsafe { AXUIElement::new_system_wide().set_messaging_timeout(0.4) };
}

/// The real icon of an installed app, as a data URL. `browser` means the user's default browser.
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
        // Twice the displayed size, so it is sharp on Retina screens.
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

/// Puts text on the user's clipboard.
pub fn copy(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

/// The screen the point is on: x, y, width, height.
pub fn display_at(p: CGPoint) -> CGRect {
    let (mut id, mut count) = (CGMainDisplayID(), 0);
    unsafe { CGGetDisplaysWithPoint(p, 1, &mut id, &mut count) };
    CGDisplayBounds(id)
}

/// Moves the window of the frontmost app. Used only by tests.
pub fn move_front_window(to: CGPoint) -> bool {
    let Some((pid, ..)) = frontmost() else {
        return false;
    };
    let ax = app_ax(pid);
    let window = element_attr(&ax, "AXFocusedWindow");
    let place = unsafe { AXValue::new(AXValueType::CGPoint, NonNull::from(&to).cast()) };
    let (Some(w), Some(place)) = (window, place) else {
        return false;
    };
    let name = CFString::from_static_str("AXPosition");
    unsafe { w.set_attribute_value(&name, &place) == AXError::Success }
}

/// The last time the user was in Joki's window when Joki was about to start working.
static IN_JOKI: Mutex<Option<Instant>> = Mutex::new(None);

/// The user was just in Joki's window. Focus has already been moved to another app so the work can
/// be done, but what the user sees is still Joki's window.
pub fn user_was_in_joki() -> bool {
    let at = *IN_JOKI.lock().unwrap_or_else(|e| e.into_inner());
    at.is_some_and(|t| t.elapsed() < Duration::from_secs(30))
}

/// The screen of the active window. If there is no window, the screen the mouse is on.
pub fn active_display(app: &tauri::AppHandle) -> Option<[f64; 4]> {
    use tauri::Manager;
    let centre = |f: CGRect| CGPoint {
        x: f.origin.x + f.size.width / 2.0,
        y: f.origin.y + f.size.height / 2.0,
    };
    let at = autoreleasepool(|_| {
        let (pid, ..) = frontmost()?;
        if pid == std::process::id() as i32 {
            // Joki's own window is queried through Tauri. Going through Accessibility could
            // deadlock.
            let w = app.get_webview_window("main")?;
            if !w.is_visible().unwrap_or(false) {
                return None;
            }
            let k = w.scale_factor().ok()?;
            let (p, s) = (w.outer_position().ok()?, w.outer_size().ok()?);
            return Some(CGPoint {
                x: (f64::from(p.x) + f64::from(s.width) / 2.0) / k,
                y: (f64::from(p.y) + f64::from(s.height) / 2.0) / k,
            });
        }
        let ax = app_ax(pid);
        unsafe { ax.set_messaging_timeout(0.2) };
        let window =
            element_attr(&ax, "AXFocusedWindow").or_else(|| element_attr(&ax, "AXMainWindow"))?;
        frame(&window).map(centre)
    });
    let d = display_at(at.unwrap_or_else(mouse_position));
    Some([d.origin.x, d.origin.y, d.size.width, d.size.height])
}

/// The real cursor is hidden while Joki's cursor is drawn. Only allowed from the main thread.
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
    // macOS lets only the active app hide the cursor, unless this private property is enabled.
    // Looked up at runtime: if it ever disappears, the real cursor just stays visible too.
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

/// (pid, bundle id, app name)
pub fn frontmost() -> Option<(i32, String, String)> {
    // Called repeatedly from a thread with no run loop, so the pool is drained manually.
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

/// That app through Accessibility. Joki itself is never queried through here: macOS performs the
/// work directly on the calling thread, and AppKit kills an app that is touched off the main
/// thread.
pub(crate) fn app_ax(pid: i32) -> CFRetained<AXUIElement> {
    // A process number that cannot exist, so all the queries simply fail.
    const NOBODY: i32 = 999_999;
    let own = pid == std::process::id() as i32;
    unsafe { AXUIElement::new_application(if own { NOBODY } else { pid }) }
}

pub(crate) fn attr(el: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let mut out: *const CFType = std::ptr::null();
    let err =
        unsafe { el.copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut out)) };
    if err != AXError::Success {
        return None;
    }
    NonNull::new(out.cast_mut()).map(|p| unsafe { CFRetained::from_raw(p) })
}

pub(crate) fn element_attr(el: &AXUIElement, name: &str) -> Option<CFRetained<AXUIElement>> {
    attr(el, name)?.downcast::<AXUIElement>().ok()
}

pub(crate) fn text_attr(el: &AXUIElement, name: &str) -> String {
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

pub(crate) fn elements_of(v: &CFType) -> Vec<CFRetained<AXUIElement>> {
    let Some(list) = v.downcast_ref::<CFArray>() else {
        return vec![];
    };
    // Called only for AXChildren, which always contains AXUIElement.
    let list = unsafe { &*std::ptr::from_ref(list).cast::<CFArray<AXUIElement>>() };
    list.iter().collect()
}

fn children(el: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    attr(el, "AXChildren")
        .as_deref()
        .map(elements_of)
        .unwrap_or_default()
}

pub(crate) fn frame(el: &AXUIElement) -> Option<CGRect> {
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

/// The attributes read for each element. `Node` uses this order.
pub(crate) const NODE: [&str; 11] = [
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

/// One element, with all its attributes fetched in one go. Each Accessibility call has to make a
/// round trip to the other app, so this is much cheaper than one by one.
pub(crate) struct Node(Vec<Option<CFRetained<CFType>>>);

impl Node {
    pub(crate) fn read(el: &AXUIElement, names: &CFArray) -> Self {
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
        // A missing attribute is filled with an AXValue of error type, and fails to downcast later.
        let list = unsafe { CFRetained::from_raw(list.cast::<CFArray<CFType>>()) };
        Self(list.iter().map(Some).collect())
    }
    pub(crate) fn get(&self, i: usize) -> Option<&CFType> {
        self.0.get(i)?.as_deref()
    }
    pub(crate) fn text(&self, i: usize) -> String {
        self.get(i).map(text_of).unwrap_or_default()
    }
    pub(crate) fn role(&self) -> String {
        self.text(0)
    }
    pub(crate) fn secure(&self) -> bool {
        self.text(1) == "AXSecureTextField"
    }
    pub(crate) fn frame(&self) -> Option<CGRect> {
        rect(self.get(2)?, self.get(3)?)
    }
    pub(crate) fn label(&self) -> String {
        (4..8)
            .map(|i| clip(&self.text(i)))
            .find(|s| !s.is_empty())
            .unwrap_or_default()
    }
    pub(crate) fn value(&self) -> String {
        clip(&self.text(8))
    }
    pub(crate) fn children(&self) -> Vec<CFRetained<AXUIElement>> {
        self.get(10).map(elements_of).unwrap_or_default()
    }
}

pub(crate) fn overlaps(a: &CGRect, b: &CGRect) -> bool {
    a.size.width > 1.0
        && a.size.height > 1.0
        && a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

pub(crate) fn clip(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

pub(crate) fn label(el: &AXUIElement) -> String {
    ["AXTitle", "AXDescription", "AXPlaceholderValue", "AXHelp"]
        .iter()
        .map(|a| clip(&text_attr(el, a)))
        .find(|s| !s.is_empty())
        .or_else(|| element_attr(el, "AXTitleUIElement").map(|t| clip(&text_attr(&t, "AXValue"))))
        .unwrap_or_default()
}

/// Links and rows often have a name only in the text of their children.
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

/// A name for a button that is only an image, taken from a hint that is usually invisible to the
/// user.
fn hidden_name(el: &AXUIElement, subrole: &str) -> String {
    let known = match subrole {
        "AXCloseButton" => "close window",
        "AXMinimizeButton" => "minimize window",
        "AXFullScreenButton" | "AXZoomButton" => "full screen",
        "AXIncrementArrow" | "AXIncrementPage" => "increase",
        "AXDecrementArrow" | "AXDecrementPage" => "decrease",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    ["AXIdentifier", "AXDOMIdentifier"]
        .iter()
        .find_map(|n| joki_core::readable(&text_attr(el, n)))
        .unwrap_or_default()
}

fn is_field(role: &str) -> bool {
    matches!(
        role,
        "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox"
    )
}

/// The part of `a` that lies inside `b`.
fn meet(a: &CGRect, b: &CGRect) -> Option<CGRect> {
    if !overlaps(a, b) {
        return None;
    }
    let (x, y) = (a.origin.x.max(b.origin.x), a.origin.y.max(b.origin.y));
    let right = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let bottom = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    Some(CGRect {
        origin: CGPoint { x, y },
        size: CGSize {
            width: right - x,
            height: bottom - y,
        },
    })
}

/// The element of that app at point `p`.
pub(crate) fn hit(pid: i32, p: CGPoint) -> Option<CFRetained<AXUIElement>> {
    let ax = app_ax(pid);
    let mut out: *const AXUIElement = std::ptr::null();
    let err =
        unsafe { ax.copy_element_at_position(p.x as f32, p.y as f32, NonNull::from(&mut out)) };
    let el = NonNull::new(out.cast_mut()).filter(|_| err == AXError::Success)?;
    Some(unsafe { CFRetained::from_raw(el) })
}

/// `el` is inside `outer`, or is the same element.
fn within(el: &AXUIElement, outer: &AXUIElement) -> bool {
    let mut up = Some(el.retain());
    for _ in 0..20 {
        let Some(x) = up else { return false };
        if *x == *outer {
            return true;
        }
        up = element_attr(&x, "AXParent");
    }
    false
}

pub(crate) fn is_secure(el: &AXUIElement) -> bool {
    text_attr(el, "AXSubrole") == "AXSecureTextField"
}

/// What the overlay layer displays. Coordinates are screen coordinates.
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
    /// An action without cursor movement, for example a shortcut.
    Say {
        text: String,
    },
    /// Several hands at once. `x` and `y`: where the keyboard key is drawn.
    Hands {
        tracks: Vec<Track>,
        x: f64,
        y: f64,
    },
    Note(Note),
    /// A circle around an element.
    Mark {
        key: u64,
        label: String,
        spot: Spot,
    },
    Erase,
}

/// One hand on the screen.
#[derive(Clone, Serialize)]
pub struct Track {
    points: Vec<[f64; 2]>,
    keys: String,
    at: u64,
    ms: u64,
    hold: u64,
    times: u32,
    every: u64,
}

/// x, y, width, height.
pub type Spot = [f64; 4];

#[derive(Clone, Default, Serialize)]
pub struct Note {
    pub key: u64,
    pub text: String,
    pub title: String,
    /// The screen corner requested by the user.
    pub place: String,
    pub keep: bool,
    /// The element being discussed, and the window it is in.
    pub near: Option<Spot>,
    pub window: Option<Spot>,
    /// Answer choices that can be clicked.
    pub choices: Vec<String>,
    /// What should preferably not be covered: text, buttons, and fields in the window, with their
    /// weights.
    pub blocks: Vec<[f64; 5]>,
}

/// An element that is currently circled. It is tracked continuously, because the page can scroll.
struct Marked {
    key: u64,
    pid: i32,
    el: CFRetained<AXUIElement>,
}
// AXUIElement is only a handle to another app, and may be used from any thread.
unsafe impl Send for Marked {}

static MARKED: Mutex<Vec<Marked>> = Mutex::new(vec![]);
static KEY: AtomicU64 = AtomicU64::new(1);

pub fn next_key() -> u64 {
    KEY.fetch_add(1, Ordering::SeqCst)
}

pub fn unmark() {
    MARKED.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn spot(r: CGRect) -> Spot {
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
}

/// The position of everything that is currently circled. `None` if it is not visible right now.
pub fn marks() -> Vec<(u64, Option<Spot>)> {
    let all = MARKED.lock().unwrap_or_else(|e| e.into_inner());
    if all.is_empty() {
        return vec![];
    }
    let own = std::process::id() as i32;
    let front = frontmost().map_or(0, |f| f.0);
    all.iter()
        .map(|m| {
            let here = front == m.pid || front == own;
            let place = here.then(|| frame(&m.el)).flatten().filter(|f| {
                let window = element_attr(&m.el, "AXWindow").and_then(|w| frame(&w));
                window.is_none_or(|w| meet(f, &w).is_some_and(|p| p.size.height > 6.0))
            });
            (m.key, place.map(spot))
        })
        .collect()
}

pub struct Mac {
    pace: Pace,
    on_show: Box<dyn Fn(Show)>,
    targets: RefCell<Vec<CFRetained<AXUIElement>>>,
    window: RefCell<Option<CGRect>>,
    page: RefCell<Option<Page>>,
    /// The app that was read last. Only this app may be touched.
    front: Cell<i32>,
    /// Elements found from the image, so they have only a position.
    spots: RefCell<HashMap<usize, CGRect>>,
    /// What was just pressed through Accessibility, not with the mouse.
    pressed: RefCell<Option<CFRetained<AXUIElement>>>,
    papers: RefCell<joki_core::paper::Desk>,
    /// The last shortcut pressed, to prevent the whole document from being deleted.
    last_key: RefCell<String>,
    /// A copy of the original document before it was changed, with all the forms that only its app
    /// understands.
    original: RefCell<clipboard::Items>,
    /// In this app `shift+alt+down` stops at the end of the paragraph, not at the start of the next
    /// one.
    stops_at_end: Cell<Option<bool>>,
    /// How many times the document has been changed since this writing began. Undoing must not go
    /// further than this, because the rest belongs to the user.
    touched: Cell<u32>,
    /// Whether the app being worked on is still alive or has died by itself.
    alive: RefCell<Alive>,
}

/// The last web page found, so its address can be read again without traversing everything.
struct Page {
    pid: i32,
    title: String,
    /// Empty if the window is not a web page at all.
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
            front: Cell::new(0),
            pressed: RefCell::default(),
            spots: RefCell::default(),
            papers: RefCell::default(),
            last_key: RefCell::default(),
            original: RefCell::default(),
            stops_at_end: Cell::new(None),
            touched: Cell::new(0),
            alive: RefCell::default(),
        })
    }

    /// If Joki's panel is in front, returns focus to the app the user was using before.
    fn target_app(&self) -> Result<(i32, String, String), String> {
        let _slow = Slow("find the app", Instant::now());
        let own = std::process::id() as i32;
        for tick in 0..30 {
            match frontmost() {
                Some(app) if app.0 != own => return Ok(app),
                Some(_) if tick == 0 => *IN_JOKI.lock().unwrap() = Some(Instant::now()),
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
                // macOS may ignore the request above. `open` is always obeyed, and Finder is always
                // there.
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
    ) -> (Vec<Element>, Option<CFRetained<AXUIElement>>, bool) {
        let _slow = Slow("walk the elements", Instant::now());
        let begun = Instant::now();
        let mut queue: VecDeque<_> = VecDeque::from([root]);
        let mut out: Vec<Element> = Vec::new();
        let mut targets = Vec::new();
        let mut page = None;
        let mut seen = 0;
        let mut cut = false;
        let mut nameless = 0;
        let place = |f: CGRect| {
            let (o, s) = (f.origin, f.size);
            [o.x as i32, o.y as i32, s.width as i32, s.height as i32]
        };
        if let Some(bar) = menu {
            for item in children(&bar) {
                // A newly opened app can take a long time to answer.
                if begun.elapsed() > WALK_BUDGET / 2 {
                    break;
                }
                // The menu contents are read only if the menu is open.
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
                        ..Default::default()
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
                cut = true;
                break;
            }
            let node = Node::read(&el, names.as_opaque());
            let role = node.role();
            if role == "AXWebArea" && page.is_none() && !node.text(9).is_empty() {
                page = Some(el.clone());
            }
            let in_menu = role.starts_with("AXMenu");
            let frame = node.frame();
            let visible = in_menu || frame.is_none_or(|f| overlaps(&f, area));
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
                    // Each query makes a round trip to the app, so it is limited.
                    if name.is_empty() && role.ends_with("Button") && nameless < 30 {
                        nameless += 1;
                        name = hidden_name(&el, &node.text(1));
                    }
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
                        at: frame.map(place),
                    });
                    targets.push(el.clone());
                }
            }
            queue.extend(node.children());
        }
        *self.targets.borrow_mut() = targets;
        (out, page, cut)
    }

    /// The cursor glides to the target along a small curve, so the movement can be followed by eye.
    /// `false` if the user grabbed the mouse in the meantime.
    fn glide(&self, to: CGPoint, cancel: &Cancel) -> bool {
        let from = mouse_position();
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let far = dx.hypot(dy);
        if far < 2.0 {
            return true;
        }
        if self.pace == Pace::Fast {
            // Straight to the destination. Joki's cursor on the screen still glides, but the work
            // does not wait for it.
            let left = CGMouseButton::Left;
            post(CGEvent::new_mouse_event(
                None,
                CGEventType::MouseMoved,
                to,
                left,
            ));
            std::thread::sleep(Duration::from_millis(3));
            return true;
        }
        let ms = match self.pace {
            Pace::Slow => (450.0 + far * 0.7).min(1500.0),
            _ => (70.0 + far * 0.12).min(190.0),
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

    /// Moves the cursor to the element. Fails if the element has no position or the task was
    /// stopped.
    fn point_at(&self, el: &AXUIElement, cancel: &Cancel) -> Result<CGPoint, String> {
        let mut f = frame(el).ok_or("element has no position")?;
        // An element cut off at the window edge is clicked on its visible part.
        if let Some(w) = *self.window.borrow() {
            if meet(&f, &w).is_none() && self.reveal(el, cancel) {
                f = frame(el).unwrap_or(f);
            }
            f = meet(&f, &w).unwrap_or(f);
        }
        let centre = CGPoint {
            x: f.origin.x + f.size.width / 2.0,
            y: f.origin.y + f.size.height / 2.0,
        };
        self.go(centre, cancel)
    }

    /// Asks the app to scroll until the element is visible.
    fn reveal(&self, el: &AXUIElement, cancel: &Cancel) -> bool {
        let ask = CFString::from_static_str("AXScrollToVisible");
        let ok = unsafe { el.perform_action(&ask) } == AXError::Success;
        if ok {
            still(el, cancel);
        }
        ok
    }

    /// The name of another element covering `el` at that point. `None` if it is safe to click, or
    /// unclear.
    fn covered(&self, el: &AXUIElement, p: CGPoint) -> Option<String> {
        let top = hit(self.front.get(), p)?;
        // Some apps give only the wrapper, and that is not an obstacle.
        if within(&top, el) || within(el, &top) {
            return None;
        }
        let name = label(&top);
        let real = INTERACTIVE.contains(&text_attr(&top, "AXRole").as_str());
        (real && !name.is_empty() && name != label(el)).then_some(name)
    }

    /// Clicks with the mouse, but only if what is at that point really is the element.
    fn click_on(&self, el: &AXUIElement, how: Press, cancel: &Cancel) -> Result<(), String> {
        let mut p = self.point_at(el, cancel)?;
        if self.covered(el, p).is_some() && self.reveal(el, cancel) {
            p = self.point_at(el, cancel)?;
        }
        if let Some(name) = self.covered(el, p) {
            return Err(format!("it is covered by {name:?} right now"));
        }
        self.click(p, how);
        Ok(())
    }

    fn sheet(&self) -> Option<Sheet> {
        let url = self
            .page
            .borrow()
            .as_ref()
            .and_then(|p| p.area.as_ref())
            .map(|p| text_attr(p, "AXURL"));
        let url = url.unwrap_or_default();
        let app = frontmost().map(|f| f.1).unwrap_or_default();
        match app.as_str() {
            _ if url.contains("docs.google.com/spreadsheets") => Some(Sheet::Google),
            "com.microsoft.Excel" => Some(Sheet::Excel),
            "com.apple.iWork.Numbers" | "com.apple.Numbers" => Some(Sheet::Numbers),
            _ => None,
        }
    }

    /// Selects those cells. If the app reports its selection, it is verified that this is what got
    /// selected.
    fn go_to_cells(&self, range: &str, cancel: &Cancel) -> Result<(), String> {
        self.still_front()?;
        // First leave the cell that is being edited or the box that is open.
        press("escape")?;
        pause(60, cancel);
        press("ctrl+g")?;
        pause(320, cancel);
        clipboard::borrow(range);
        press("cmd+v")?;
        pause(160, cancel);
        press("return")?;
        pause(260, cancel);
        let Some(now) = self.name_box() else {
            return Ok(());
        };
        let flat = |s: &str| {
            let s = s.rsplit('!').next().unwrap_or(s);
            s.replace('$', "").to_uppercase()
        };
        // A full column is written out in full by the app, for example C1:C1000.
        let (want, got) = (flat(range), flat(&now));
        let head = |s: &str| s.split(':').next().unwrap_or_default().to_string();
        match got == want || head(&got).starts_with(&head(&want)) {
            true => Ok(()),
            false => {
                press("escape")?;
                Err(format!("could not select {range}, the selection is {now}"))
            }
        }
    }

    /// The name box in Google Sheets, holding the current selection.
    fn name_box(&self) -> Option<String> {
        let ax = app_ax(self.front.get());
        let window = element_attr(&ax, "AXFocusedWindow")?;
        let begun = Instant::now();
        let mut queue = VecDeque::from([window]);
        while let Some(el) = queue.pop_front() {
            if begun.elapsed() > Duration::from_millis(500) {
                return None;
            }
            let role = text_attr(&el, "AXRole");
            if is_field(&role) && text_attr(&el, "AXDOMIdentifier") == "t-name-box" {
                return Some(text_attr(&el, "AXValue"));
            }
            queue.extend(children(&el));
        }
        None
    }

    /// Copies what is currently selected, then restores the user's clipboard.
    fn copied(&self, cancel: &Cancel) -> Result<String, String> {
        self.still_front()?;
        clipboard::borrow("");
        let board = NSPasteboard::generalPasteboard();
        let before = board.changeCount();
        press("cmd+c")?;
        let begun = Instant::now();
        while board.changeCount() == before {
            if begun.elapsed() > Duration::from_secs(3) || cancel.is_cancelled() {
                clipboard::give_back();
                return Err("nothing was copied, maybe nothing is selected".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(60));
        let text = board.stringForType(unsafe { NSPasteboardTypeString });
        clipboard::take_over();
        clipboard::give_back();
        Ok(text.map(|t| t.to_string()).unwrap_or_default())
    }

    fn read_cells(
        &self,
        range: &str,
        cancel: &Cancel,
    ) -> Result<(table::Rows, (usize, usize)), String> {
        const NONE: &str = "no spreadsheet is in front. Open it first, or use `read`";
        let kind = self.sheet().ok_or(NONE)?;
        let first = range.split(':').next().unwrap_or_default();
        let mut start = table::cell(first).unwrap_or((1, 1));
        if range.trim().is_empty() {
            // Select everything that has contents, starting from the top left corner.
            if kind != Sheet::Numbers {
                self.go_to_cells("A1", cancel)?;
            }
            press("cmd+a")?;
            pause(200, cancel);
        } else if kind == Sheet::Numbers {
            return Err("in Numbers read the whole table, or use `run` with AppleScript".into());
        } else {
            self.go_to_cells(range, cancel)?;
        }
        let text = self.copied(cancel)?;
        let mut rows = table::parse(&text);
        // "C:C" does not mention the rows, so it starts from one.
        if table::cell(first).is_none() && !first.trim().is_empty() {
            let column = table::cell(&format!(
                "{}1",
                first.trim_matches(|c: char| c.is_ascii_digit())
            ));
            start = (column.map_or(1, |c| c.0), first.trim().parse().unwrap_or(1));
        }
        while rows.len() > 1 && rows.last().is_some_and(|r| r.iter().all(|c| c.is_empty())) {
            rows.pop();
        }
        Ok((rows, start))
    }

    fn write_cells(
        &self,
        start: &str,
        rows: &[Vec<String>],
        cancel: &Cancel,
    ) -> Result<Effect, String> {
        let kind = self
            .sheet()
            .ok_or("no spreadsheet is in front, open it first")?;
        if kind == Sheet::Numbers {
            return Err("in Numbers use `run` with AppleScript to set the value of cells".into());
        }
        if rows.is_empty() {
            return Err("there are no rows to write".into());
        }
        let at = table::cell(start).ok_or(format!("{start:?} is not a cell address"))?;
        let sheet = start
            .rsplit_once('!')
            .map(|(s, _)| format!("{s}!"))
            .unwrap_or_default();
        self.go_to_cells(start, cancel)?;
        clipboard::borrow(&table::join(rows));
        press("cmd+v")?;
        // A large table needs time to be calculated.
        pause(500 + 2 * rows.len().min(500) as u64, cancel);
        let area = format!("{sheet}{}", table::span(at, rows));
        self.go_to_cells(&area, cancel)?;
        let got = table::parse(&self.copied(cancel)?);
        let wrong = table::differences(rows, &got, at);
        press("escape")?;
        Ok(match wrong.is_empty() {
            true => Effect::sure(format!("{area} is filled and checked")),
            false => {
                let some = wrong
                    .iter()
                    .take(12)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ");
                Effect::unsure(format!("but {} cells are not right: {some}", wrong.len()))
            }
        })
    }

    /// If the app draws its own contents, the text and icons are found from the image and added to
    /// the element list, complete with numbers that can be clicked.
    fn read_picture(&self, pid: i32, area: &CGRect, obs: &mut Observation, screenshot: bool) {
        const TEXTS: usize = 260;
        const ICONS: usize = 80;
        obs.area = Some(spot(*area).map(|v| v as i32));
        if obs.elements.len() >= 8 && !obs.is_drawn() {
            return;
        }
        let Some((id, _)) = crate::screens::window_at(pid, Some(area)) else {
            return;
        };
        let known: Vec<CGRect> = obs
            .elements
            .iter()
            .filter_map(|e| e.at)
            // A wrapper as big as the window does not mean its contents are already known.
            .filter(|a| {
                f64::from(a[2]) * f64::from(a[3]) < area.size.width * area.size.height / 4.0
            })
            .map(|[x, y, w, h]| CGRect {
                origin: CGPoint {
                    x: f64::from(x),
                    y: f64::from(y),
                },
                size: CGSize {
                    width: f64::from(w),
                    height: f64::from(h),
                },
            })
            .collect();
        let view = match crate::sight::look(id, pid, area, &known) {
            Ok(v) => v,
            Err(e) => {
                obs.drawn = Some(Err(e));
                return;
            }
        };
        let mut spots = self.spots.borrow_mut();
        let mut add = |role: &str, label: String, r: CGRect| {
            let id = obs.elements.len();
            obs.elements.push(Element {
                id,
                role: role.into(),
                label: clip(&label),
                value: String::new(),
                at: Some(spot(r).map(|v| v as i32)),
            });
            spots.insert(id, r);
            id
        };
        for (text, r) in view.texts.into_iter().take(TEXTS) {
            add("AXSeenText", text, r);
        }
        let mut icons = vec![];
        for (name, r) in view.icons.into_iter().take(ICONS) {
            icons.push((add("AXSeenIcon", name, r), r));
        }
        obs.drawn = Some(Ok(()));
        if screenshot {
            obs.screenshot = crate::sight::marked(id, pid, area, &icons).ok();
        }
    }

    /// The center of an element found from the image.
    fn seen(&self, id: usize) -> Option<CGPoint> {
        self.spots.borrow().get(&id).map(|r| CGPoint {
            x: r.origin.x + r.size.width / 2.0,
            y: r.origin.y + r.size.height / 2.0,
        })
    }

    /// An empty note that already knows its place: near what is being discussed, and what must not
    /// be covered around it.
    pub fn note_about(&self, text: &str, id: Option<usize>) -> Note {
        // The number from the model still matches the current reading. If not, it is looked up
        // independently on the most recent screen.
        let seen = match id {
            Some(_) => None,
            None => self.observe(false).ok(),
        };
        let id = id.or_else(|| seen.as_ref().and_then(|o| o.subject(text)));
        let targets = self.targets.borrow();
        let key = next_key();
        let el = id.and_then(|id| targets.get(id));
        let near = el.and_then(|e| frame(e)).filter(|f| f.size.height > 1.0);
        if let (Some(el), Some(_)) = (el, near) {
            MARKED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Marked {
                    key,
                    pid: self.front.get(),
                    el: el.clone(),
                });
        }
        let blocks = seen.iter().flat_map(|o| &o.elements).filter_map(|e| {
            let [x, y, w, h] = e.at?;
            let weight = match e.role.as_str() {
                "AXMenuBarItem" => return None,
                "AXImage" | "AXRow" | "AXCell" => 0.4,
                "AXStaticText" => 1.0,
                r if is_field(r) => 3.0,
                _ => 1.6,
            };
            Some([x, y, w, h].map(f64::from)).map(|[x, y, w, h]| [x, y, w, h, weight])
        });
        Note {
            key,
            near: near.map(spot),
            window: self.window.borrow().map(spot),
            blocks: blocks.collect(),
            ..Default::default()
        }
    }

    /// The app that was read earlier is still in front. A notification or a call can barge in at
    /// any time.
    fn still_front(&self) -> Result<(), String> {
        match frontmost() {
            Some((pid, _, name)) if self.front.get() != 0 && pid != self.front.get() => {
                Err(format!("{name} came to the front, so nothing was touched"))
            }
            _ => Ok(()),
        }
    }

    /// Waits until the user is not holding the mouse.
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
        // If the mouse is taken over midway, wait first and then glide again.
        for _ in 0..5 {
            self.yield_mouse(cancel);
            if self.glide(p, cancel) {
                break;
            }
        }
        if cancel.is_cancelled() {
            return Err("stopped by the user".into());
        }
        self.still_front()?;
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
        // Many apps only treat this as a drag after it is held briefly and moved slightly.
        std::thread::sleep(Duration::from_millis(60));
        let far = (to.x - from.x).hypot(to.y - from.y).max(1.0);
        let ticks = if self.pace == Pace::Fast { 16 } else { 28 };
        let slow = [3.0, 7.0, 12.0].into_iter().map(|px| (px / far).min(1.0));
        let rest = (1..=ticks).map(|i| f64::from(i) / f64::from(ticks));
        for t in slow.chain(rest) {
            // The button is still released even if it is stopped midway.
            if cancel.is_cancelled() {
                break;
            }
            let at = CGPoint {
                x: from.x + (to.x - from.x) * t,
                y: from.y + (to.y - from.y) * t,
            };
            mouse(T::LeftMouseDragged, at, left, 1);
        }
        // The drop target needs time to realize something is coming.
        for nudge in [1.0, 0.0, -1.0, 0.0] {
            let at = CGPoint {
                x: to.x + nudge,
                y: to.y,
            };
            if !cancel.is_cancelled() {
                mouse(T::LeftMouseDragged, at, left, 1);
                std::thread::sleep(Duration::from_millis(28));
            }
        }
        mouse(T::LeftMouseUp, mouse_position(), left, 1);
    }

    /// Stays still for a moment, so that a menu or tooltip has time to appear.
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

    /// Scrolled a little at a time so it is smooth and can be stopped midway.
    fn wheel(&self, unit: CGScrollEventUnit, dy: i32, dx: i32, step: i32, cancel: &Cancel) {
        let (mut dy, mut dx) = (dy, dx);
        while (dy, dx) != (0, 0) && !cancel.is_cancelled() {
            let (y, x) = (dy.clamp(-step, step), dx.clamp(-step, step));
            let e = CGEvent::new_scroll_wheel_event2(None, unit, 2, -y, -x, 0);
            CGEvent::set_flags(e.as_deref(), CGEventFlags::empty());
            post(e);
            (dy, dx) = (dy - y, dx - x);
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    /// Scrolls, then measures how far the contents actually moved.
    fn scroll(&self, lines: i32, across: i32, at: CGPoint, cancel: &Cancel) -> String {
        let (dy, dx) = (lines.clamp(-200, 200), across.clamp(-200, 200));
        self.show(Show::Scroll { dx, dy });
        let ruler = self.ruler(at);
        // Far or near takes almost the same time.
        let step = (dy.abs().max(dx.abs()) / 24).max(3);
        self.wheel(CGScrollEventUnit::Line, dy, dx, step, cancel);
        let window = self.window.borrow().map_or(0.0, |w| w.size.height);
        match ruler {
            Some(r) if dy != 0 => r.report(window, cancel),
            _ => String::new(),
        }
    }

    /// A web page is the most reliable reference. In other apps, whatever is under the cursor.
    fn ruler(&self, p: CGPoint) -> Option<Ruler> {
        let page = self.page.borrow().as_ref().and_then(|p| p.area.clone());
        page.map(Ruler::on).or_else(|| Ruler::at(p))
    }

    /// The element with that text anywhere in the window, including ones that are not visible yet.
    fn find(&self, text: &str) -> Option<CFRetained<AXUIElement>> {
        let want = text.trim().to_lowercase();
        let (pid, ..) = frontmost()?;
        let ax = app_ax(pid);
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
            // The shortest one is usually the most accurate.
            if said.contains(&want) && close.as_ref().is_none_or(|(l, _)| said.len() < *l) {
                close = Some((said.len(), el.clone()));
            }
            queue.extend(node.children());
        }
        close.map(|(_, el)| el)
    }

    /// Scrolls until the text is visible. Each shift is measured, so the next one lands right.
    fn scroll_to(&self, text: &str, cancel: &Cancel) -> Result<String, String> {
        let area = (*self.window.borrow()).ok_or("no active window")?;
        let top = area.origin.y + (area.size.height * 0.16).min(140.0);
        let bottom = area.origin.y + area.size.height - 60.0;
        let middle = self.at(500.0, 520.0).ok_or("no active window")?;
        self.go(middle, cancel)?;
        // Pixels moved per pixel requested. Every app differs, so it is learned as it goes.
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
                    // Many apps can jump straight to the element.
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
            // Not loaded yet. Move almost a full screen, in case it shows up.
            let ruler = self.ruler(middle);
            let page = area.size.height * 0.8 * if down { 1.0 } else { -1.0 };
            self.show(Show::Scroll {
                dx: 0,
                dy: page as i32,
            });
            self.wheel(CGScrollEventUnit::Pixel, page as i32, 0, 240, cancel);
            let stuck = ruler.is_none_or(|r| r.moved(cancel).abs() < 2.0);
            if stuck {
                // A page that adds content by itself needs a moment.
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

    /// Selects a menu item without opening it. If the name is wrong, the available choices are
    /// reported too.
    fn menu(&self, path: &str) -> Result<String, String> {
        let (pid, ..) = frontmost().ok_or("no active app")?;
        let ax = app_ax(pid);
        let mut here = element_attr(&ax, "AXMenuBar").ok_or("this app has no menu bar")?;
        let same = |s: &str| {
            let s = s.trim().trim_end_matches(['…', '.']).to_lowercase();
            s.trim().to_string()
        };
        let parts: Vec<&str> = path.split(['>', '→']).map(str::trim).collect();
        for part in &parts {
            let mut items = children(&here);
            // The menu contents are wrapped in one more AXMenu.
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
            // An app that opens a dialog right away often cannot answer in time.
            AXError::Success | AXError::CannotComplete => Ok(String::new()),
            e => Err(format!("the menu item did not respond ({})", e.0)),
        }
    }

    fn set_value(&self, el: &AXUIElement, value: f64) -> Result<String, String> {
        // Web pages give the number as text.
        let number = |name: &str| text_attr(el, name).trim().parse::<f64>().ok();
        let old = number("AXValue").ok_or("this element has no number to set")?;
        let least = number("AXMinValue").unwrap_or(f64::MIN);
        let most = number("AXMaxValue").unwrap_or(f64::MAX);
        let goal = value.clamp(least, most);
        let name = CFString::from_static_str("AXValue");
        unsafe { el.set_attribute_value(&name, &CFNumber::new_f64(goal)) };
        std::thread::sleep(Duration::from_millis(40));
        let mut now = number("AXValue").unwrap_or(old);
        // Some sliders can only be moved one step at a time.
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

    /// Puts the text cursor in that field. If the app does not comply, the field is clicked.
    fn focus(&self, el: &AXUIElement, cancel: &Cancel) -> Result<(), String> {
        self.point_at(el, cancel)?;
        if is_secure(el) {
            return Err("that is a password field".into());
        }
        let ax = app_ax(self.front.get());
        // What is trusted is the app's answer about which field is active. The field itself often
        // already claims to be active when it is not, and the typing lands in the previous field.
        let state = || {
            let Some(f) = element_attr(&ax, "AXFocusedUIElement") else {
                return Aim::Unsure;
            };
            let field = is_field(&text_attr(&f, "AXRole"));
            let inside = |a: CGRect, b: CGRect| {
                let (x, y) = (
                    a.origin.x + a.size.width / 2.0,
                    a.origin.y + a.size.height / 2.0,
                );
                (b.origin.x..=b.origin.x + b.size.width).contains(&x)
                    && (b.origin.y..=b.origin.y + b.size.height).contains(&y)
            };
            let near = || {
                let both = frame(&f).zip(frame(el));
                both.is_some_and(|(a, b)| inside(a, b) || inside(b, a))
            };
            match field {
                _ if *f == *el => Aim::Here,
                true if near() => Aim::Here,
                true => Aim::Other(label(&f)),
                false => Aim::Unsure,
            }
        };
        let arrive = |most: u64| {
            let begun = Instant::now();
            loop {
                let now = state();
                let late = begun.elapsed() >= Duration::from_millis(most);
                if matches!(now, Aim::Here) || late || cancel.is_cancelled() {
                    return now;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        if matches!(state(), Aim::Here) {
            return Ok(());
        }
        if let Some(yes) = unsafe { kCFBooleanTrue } {
            unsafe { el.set_attribute_value(&CFString::from_static_str("AXFocused"), yes) };
        }
        if matches!(arrive(180), Aim::Here) {
            return Ok(());
        }
        self.click_on(el, Press::Left, cancel)?;
        match arrive(450) {
            Aim::Other(name) => Err(format!(
                "the text cursor is in {name:?} instead, nothing was typed"
            )),
            // An app that does not say where the focus is. The field has already been clicked.
            _ => Ok(()),
        }
    }

    /// Types into the active field, and verifies that the text actually went in.
    fn type_text(&self, text: &str, wipe: bool, cancel: &Cancel) -> Result<Effect, String> {
        self.still_front()?;
        if cancel.is_cancelled() {
            return Err("stopped by the user".into());
        }
        let body = text.trim_end_matches(['\n', '\r']);
        if wipe {
            let ax = app_ax(self.front.get());
            let now = element_attr(&ax, "AXFocusedUIElement").map(|f| text_attr(&f, "AXValue"));
            if !body.is_empty() && now.as_deref() == Some(body) {
                return Ok(Effect::sure("the field already says exactly that"));
            }
            press("cmd+a")?;
            std::thread::sleep(Duration::from_millis(30));
            if body.is_empty() {
                press("delete")?;
            }
        }
        let mut effect = Effect::sure("");
        if !body.is_empty() {
            effect = autoreleasepool(|_| self.paste(body, wipe))?;
        }
        // Enter comes only from a newline at the end. Those in the middle are pasted along, so a
        // long message is not sent in pieces.
        for _ in text[body.len()..].matches('\n') {
            self.still_front()?;
            press("return")?;
        }
        Ok(effect)
    }

    /// Pastes text at the cursor position. Instant, not touched by autocorrect, and the app still
    /// knows the document changed. Writing through Accessibility does not do that, so the text
    /// could be lost.
    fn paste(&self, text: &str, wiped: bool) -> Result<Effect, String> {
        // The field is looked up again each time, because a new window can appear midway.
        let value = || {
            let ax = app_ax(self.front.get());
            let field = element_attr(&ax, "AXFocusedUIElement")?;
            // Web editors tend to leave invisible characters in their empty fields.
            let text = text_attr(&field, "AXValue");
            let hollow = text
                .chars()
                .all(|c| c.is_whitespace() || "\u{200b}\u{feff}\u{2060}\u{200c}".contains(c));
            Some(if hollow { String::new() } else { text })
        };
        let plain = {
            let ax = app_ax(self.front.get());
            let field = element_attr(&ax, "AXFocusedUIElement");
            field.is_none_or(|f| is_field(&text_attr(&f, "AXRole")))
        };
        let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let want = flat(text);
        let before = value();
        // A field that cannot be read back is checked visually, in the field's own area when its
        // position is known. Secret fields are never looked at.
        let look = {
            let ax = app_ax(self.front.get());
            let field = element_attr(&ax, "AXFocusedUIElement");
            let secret = field
                .as_ref()
                .is_some_and(|f| text_attr(f, "AXSubrole") == "AXSecureTextField");
            let own = field.filter(|_| plain).and_then(|f| frame(&f));
            let own = own.filter(|f| f.size.width > 24.0 && f.size.height > 8.0);
            let short = text.chars().count() <= 300 && !text.contains(['\t', '\n']);
            (short && !secret)
                .then(|| own.or(*self.window.borrow()))
                .flatten()
        };
        let sightings = || {
            let words = crate::sight::words(self.front.get(), look.as_ref()?)?;
            Some(joki_core::sightings(text, &words))
        };
        let already = match &before {
            Some(b) if plain && b.is_empty() => Some(0),
            None | Some(_) if before.as_deref().unwrap_or("").is_empty() => sightings(),
            _ => None,
        };
        let visible = || match (already, sightings()) {
            (Some(old), Some(now)) => Some(now > old),
            _ => None,
        };
        let verdict = |most: u64| {
            let begun = Instant::now();
            let mut moved: Option<Instant> = None;
            while begun.elapsed() < Duration::from_millis(most) {
                std::thread::sleep(Duration::from_millis(8));
                // A failed read proves nothing.
                let Some(now) = value() else {
                    if begun.elapsed() > Duration::from_millis(900) {
                        return Landed::Unknown;
                    }
                    continue;
                };
                let changed = before.as_ref().is_none_or(|b| *b != now);
                if changed && flat(&now).contains(&want) {
                    return Landed::Yes(now);
                }
                if changed && !now.is_empty() {
                    let since = *moved.get_or_insert_with(Instant::now);
                    if since.elapsed() > Duration::from_millis(200) {
                        return Landed::Different(now);
                    }
                }
                // A normal field always reports its content, so if it is still empty the app is
                // just slow. Others may never report anything.
                let empty = now.is_empty() && before.as_deref().unwrap_or("").is_empty();
                let enough = if plain { 700 } else { 400 };
                if empty && begun.elapsed() > Duration::from_millis(enough) {
                    return Landed::Unknown;
                }
            }
            match before.as_deref() {
                None | Some("") => Landed::Unknown,
                Some(_) => Landed::No,
            }
        };
        clipboard::borrow(text);
        let slow = Slow("paste text", Instant::now());
        press("cmd+v")?;
        let mut landed = verdict(2000);
        drop(slow);
        if matches!(landed, Landed::Unknown) {
            match visible() {
                Some(true) => landed = Landed::Seen,
                // Some apps refuse pasting, for example because their Paste menu is custom-built.
                Some(false) => {
                    landed = verdict(900);
                    if matches!(landed, Landed::Unknown | Landed::No) && visible() == Some(false) {
                        clipboard::blank();
                        self.still_front()?;
                        write_out(text);
                        std::thread::sleep(Duration::from_millis(180));
                        landed = match visible() {
                            Some(true) => Landed::Seen,
                            _ => match verdict(300) {
                                Landed::No => Landed::Unknown,
                                l => l,
                            },
                        };
                    }
                }
                None => {}
            }
        }
        match landed {
            Landed::Yes(_) | Landed::Seen => clipboard::give_back(),
            // Tables and long text typed character by character would come out garbled.
            Landed::No if !plain || text.contains(['\t', '\n']) || text.len() > 300 => {
                clipboard::give_back_later();
            }
            Landed::No => {
                // The field rejected the paste. Type it character by character like a keyboard.
                clipboard::blank();
                self.still_front()?;
                write_out(text);
                landed = verdict(700);
                clipboard::give_back();
            }
            _ => clipboard::give_back_later(),
        }
        let old = before.unwrap_or_default();
        let brief = |s: &str| {
            let s = flat(s);
            match s.chars().count() {
                0..=160 => format!("{s:?}"),
                n => format!("…{:?}", s.chars().skip(n - 160).collect::<String>()),
            }
        };
        match landed {
            // For a long document it is enough to report that the text went in.
            Landed::Yes(now) if flat(&now) == want || now.len() > 600 => {
                Ok(Effect::sure("the text is in"))
            }
            Landed::Yes(now) if wiped || old.trim().is_empty() => {
                Ok(Effect::sure(format!("the field now reads {}", brief(&now))))
            }
            Landed::Yes(now) => Ok(Effect::sure(format!(
                "the field already had text and now reads {}. If that is wrong, type again with replace",
                brief(&now)
            ))),
            Landed::Different(now) => Ok(Effect::unsure(format!(
                "but the field now reads {}, not exactly what was typed",
                brief(&now)
            ))),
                        Landed::Seen => Ok(Effect::sure("the text is visible on screen")),
            Landed::Unknown if already.is_some() => Ok(Effect::unsure(
                "but the text is not visible on screen. Check what has the focus before typing again",
            )),
            Landed::Unknown => Ok(Effect::unsure("this field cannot be read back")),
            Landed::No => Err("the field did not take the text".into()),
        }
    }

    /// Maps 0..1000 in the active window to screen coordinates.
    fn at(&self, x: f64, y: f64) -> Option<CGPoint> {
        let a = (*self.window.borrow())?;
        Some(CGPoint {
            x: a.origin.x + a.size.width * x.clamp(0.0, 1000.0) / 1000.0,
            y: a.origin.y + a.size.height * y.clamp(0.0, 1000.0) / 1000.0,
        })
    }

    /// Waits until the app and its focus stop changing.
    fn settle(&self, least: u64, most: u64, cancel: &Cancel) {
        let _slow = Slow("wait for the app to settle", Instant::now());
        let begun = Instant::now();
        pause(least, cancel);
        let glance = || {
            let (pid, ..) = frontmost()?;
            let ax = app_ax(pid);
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
            // An app without a window reports nothing, so a short wait is enough.
            if now == last && (now.is_some() || begun.elapsed() > Duration::from_millis(600)) {
                return;
            }
            last = now;
        }
    }
}

/// A spreadsheet whose way of use is already known.
#[derive(Clone, Copy, PartialEq)]
enum Sheet {
    Google,
    Excel,
    Numbers,
}

/// Where the text cursor is right now.
enum Aim {
    Here,
    /// In another field, and this is its name.
    Other(String),
    Unsure,
}

/// What became of the text that was just pasted.
enum Landed {
    Yes(String),
    /// The content changed, but not into that text. For example the app formatted or truncated it.
    Different(String),
    /// Cannot be read back, but is visible on screen.
    Seen,
    No,
    Unknown,
}

/// Scroll gauge: the element under the cursor and all its parents, plus their scroll bar if there
/// is one.
struct Ruler {
    marks: Vec<(CFRetained<AXUIElement>, f64)>,
    bar: Option<CFRetained<AXUIElement>>,
}

impl Ruler {
    fn at(p: CGPoint) -> Option<Self> {
        let (pid, ..) = frontmost()?;
        hit(pid, p).map(Self::on)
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
        // The innermost and the outermost are enough as reference points.
        let last = marks.pop();
        marks.truncate(2);
        marks.extend(last);
        Self { marks, bar }
    }

    /// How many pixels the content moved up. Negative means it moved down.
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
            // The reference element may not move along with the content, for example a canvas.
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

/// Waits until the element stops moving.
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
    // Without this, leftover modifiers from the shortcut just sent carry over, and a plain click
    // becomes cmd+click.
    CGEvent::set_flags(e.as_deref(), CGEventFlags::empty());
    post(e);
    std::thread::sleep(Duration::from_millis(6));
}

/// Where the cursor goes when typing: near the start of the active field.
fn focus_spot() -> Option<CGPoint> {
    let (pid, ..) = frontmost()?;
    let ax = app_ax(pid);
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

/// Installed apps: the name the user reads, and its path. Running ones come first.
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
                // Adobe and similar vendors put their apps in their own folders.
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

/// Regular apps that are running, not background processes.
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

/// Names of the apps that are currently open.
pub fn open_apps() -> Vec<String> {
    running().into_iter().map(|(n, _)| n).collect()
}

/// The app whose name matches best, and its location.
fn app_called(name: &str) -> Option<(String, PathBuf)> {
    let apps = installed();
    let mut names: Vec<String> = apps.iter().map(|(n, _)| n.clone()).collect();
    names.extend(apps.iter().map(|(_, p)| {
        let stem = p.file_stem().unwrap_or_default();
        stem.to_string_lossy().into_owned()
    }));
    let i = joki_core::find_app(name, &names)?;
    apps.get(i % apps.len()).cloned()
}

/// Opens an app from the spoken name, then waits until it is actually in front.
fn open_app(name: &str, cancel: &Cancel) -> Result<String, String> {
    let apps = installed();
    // The name in Finder and the displayed name can differ, so both are matched.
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
    let bridged = joki_core::tongue(shown) == joki_core::Tongue::Python;
    match bridged && !crate::scripts::blender_is_open() {
        true => crate::scripts::start_blender(path)?,
        false => open(&[&path.to_string_lossy()])?,
    }
    match in_front(path, cancel) {
        true => Ok(format!("{shown} is in front")),
        false => Err(format!("{shown} was opened but did not come to the front")),
    }
}

/// Opens an address, then waits until the app that handles it is in front.
fn open_url(url: &str, cancel: &Cancel) -> Result<String, String> {
    open(&[url])?;
    let app = autoreleasepool(|_| {
        let url = NSURL::URLWithString(&NSString::from_str(url))?;
        let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url)?;
        Some(PathBuf::from(app.path()?.to_string()))
    });
    let Some(app) = app else {
        return Ok(String::new());
    };
    let name = app.file_stem().unwrap_or_default().to_string_lossy();
    match in_front(&app, cancel) {
        true => Ok(format!("{name} is in front")),
        false => Err(format!("{name} did not come to the front")),
    }
}

/// Waits until that app is in front. A big app may take long, as long as it is still launching. One
/// that is running but not in front is nudged.
fn in_front(path: &Path, cancel: &Cancel) -> bool {
    enum At {
        Front,
        Behind(i32),
        Starting,
        Away,
    }
    // An app's location can have two names, for example Safari. The identifier is always one.
    let id = autoreleasepool(|_| {
        let path = NSString::from_str(&path.to_string_lossy());
        Some(
            NSBundle::bundleWithPath(&path)?
                .bundleIdentifier()?
                .to_string(),
        )
    });
    let look = |all: bool| {
        autoreleasepool(|_| {
            let front = NSWorkspace::sharedWorkspace().frontmostApplication();
            let same = |a: &NSRunningApplication| match &id {
                Some(id) => a.bundleIdentifier().is_some_and(|b| b.to_string() == *id),
                None => a
                    .bundleURL()
                    .and_then(|u| u.path())
                    .is_some_and(|p| Path::new(&p.to_string()) == path),
            };
            if let Some(a) = front.filter(|a| same(a)) {
                // If the Joki window happens to appear, the work still returns to this app.
                LAST_TARGET.store(a.processIdentifier(), Ordering::SeqCst);
                return At::Front;
            }
            let Some(id) = &id else { return At::Away };
            if !all {
                return At::Starting;
            }
            let id = NSString::from_str(id);
            let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
            match running.firstObject() {
                Some(a) if a.isFinishedLaunching() => At::Behind(a.processIdentifier()),
                Some(_) => At::Starting,
                None => At::Away,
            }
        })
    };
    let begun = Instant::now();
    let mut ready: Option<Instant> = None;
    let mut pushed = 0;
    let mut tick = 0u32;
    while !cancel.is_cancelled() {
        tick += 1;
        // The frontmost app is checked continuously, the rest only occasionally.
        match look(tick.is_multiple_of(10)) {
            At::Front => return true,
            At::Behind(pid) => {
                let waited = ready.get_or_insert_with(Instant::now).elapsed();
                if waited > Duration::from_secs(7) {
                    return false;
                }
                if waited > Duration::from_millis(400 + 900 * pushed) {
                    pushed += 1;
                    // macOS may ignore the first one. `open` is almost always obeyed.
                    match pushed % 2 {
                        1 => crate::screens::raise(pid),
                        _ => drop(open(&[&path.to_string_lossy()])),
                    }
                }
            }
            At::Starting if begun.elapsed() > Duration::from_secs(75) => return false,
            At::Away if begun.elapsed() > Duration::from_secs(12) => return false,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    false
}

fn post(e: Option<CFRetained<CGEvent>>) {
    mark_own_event();
    CGEvent::post(CGEventTapLocation::SessionEventTap, e.as_deref());
}

/// Screenshot of a single window, so that other apps on the screen are not sent along.
fn window_shot(pid: i32, area: &CGRect) -> Result<String, String> {
    if !screen_granted(true) {
        return Err(t("Screen Recording belum aktif.", "Screen Recording is off.").into());
    }
    if let Some(shot) = crate::sight::plain(pid, area) {
        return Ok(shot);
    }
    let list = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    )
    .ok_or(t("Daftar jendela nggak kebaca.", "Could not list windows."))?;
    // A CFArray of CFDictionary, toll-free bridged to Foundation.
    let list: &NSArray<NSDictionary<NSString, AnyObject>> =
        unsafe { &*CFRetained::as_ptr(&list).as_ptr().cast() };
    let num = |d: &NSDictionary<NSString, AnyObject>, k: &str| {
        d.objectForKey(&NSString::from_str(k))
            .and_then(|v| v.downcast::<NSNumber>().ok())
            .map(|n| n.as_i64())
    };
    // The window whose element is being read, not merely the frontmost one. Dialogs are often
    // separate windows.
    let fits = |d: &NSDictionary<NSString, AnyObject>| {
        let bounds = d
            .objectForKey(&NSString::from_str("kCGWindowBounds"))
            .and_then(|v| v.downcast::<NSDictionary>().ok());
        let side = |k: &str, want: f64| {
            let v = bounds
                .as_ref()
                .and_then(|b| b.objectForKey(&NSString::from_str(k)))
                .and_then(|v| v.downcast::<NSNumber>().ok());
            v.is_some_and(|v| (v.as_f64() - want).abs() < 4.0)
        };
        side("X", area.origin.x)
            && side("Y", area.origin.y)
            && side("Width", area.size.width)
            && side("Height", area.size.height)
    };
    let own =
        |d: &NSDictionary<NSString, AnyObject>| num(d, "kCGWindowOwnerPID") == Some(i64::from(pid));
    let id = list
        .iter()
        .find(|d| own(d) && fits(d))
        .or_else(|| {
            list.iter()
                .find(|d| own(d) && num(d, "kCGWindowLayer") == Some(0))
        })
        .and_then(|d| num(&d, "kCGWindowNumber"))
        .ok_or(t("Jendela aktif nggak ketemu.", "No active window found."))?;

    shoot(id)
}

/// Screenshot of one window from its number.
pub(crate) fn shoot(id: i64) -> Result<String, String> {
    // The macOS temp folder is private per user; the file is deleted right after it is read.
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
    // US layout.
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
    // Exactly like a real keyboard: shift and its siblings are pressed first, and released
    // afterwards. If they were only flagged on the letter, some apps would think the key is still
    // held down.
    let mut held: Vec<(u16, CGEventFlags)> = vec![];
    for m in parts {
        held.push(hands::modifier(m).ok_or_else(|| format!("unknown modifier {m:?}"))?);
    }
    let send = |code: u16, down: bool, flags: CGEventFlags| {
        let e = CGEvent::new_keyboard_event(None, code, down);
        CGEvent::set_flags(e.as_deref(), flags);
        post(e);
    };
    let mut flags = CGEventFlags::empty();
    for (code, mask) in &held {
        flags |= *mask;
        send(*code, true, flags);
    }
    for down in [true, false] {
        send(code, down, flags | hands::natural(code));
        std::thread::sleep(Duration::from_millis(5));
    }
    for (code, mask) in held.iter().rev() {
        flags.remove(*mask);
        send(*code, false, flags);
    }
    Ok(())
}

/// The clipboard is borrowed briefly for pasting, then its content is given back to the user.
mod colors;
mod files;
mod hands;

mod papers;
mod reflexes;

mod clipboard {
    use super::*;

    /// The user's clipboard content: each item, with all of its data types.
    pub type Items = Vec<Vec<(String, Vec<u8>)>>;
    struct Kept {
        items: Items,
        /// The change count while the content still belonged to Joki.
        ours: isize,
        since: Instant,
    }
    static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

    fn kept() -> std::sync::MutexGuard<'static, Option<Kept>> {
        KEPT.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The current clipboard content, in all its original forms.
    pub fn snapshot() -> Items {
        read(&NSPasteboard::generalPasteboard())
    }

    /// Puts back the content that was captured earlier. The user's clipboard content stays saved.
    pub fn borrow_items(items: &Items) {
        borrow("");
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        write(&board, items);
        take_over();
    }

    fn write(board: &NSPasteboard, items: &Items) {
        let items: Vec<Retained<NSPasteboardItem>> = items
            .iter()
            .map(|kinds| {
                let item = NSPasteboardItem::new();
                for (kind, data) in kinds {
                    item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
                }
                item
            })
            .collect();
        if !items.is_empty() {
            let items: Vec<_> = items
                .iter()
                .map(|i| ProtocolObject::from_ref(&**i))
                .collect();
            board.writeObjects(&NSArray::from_slice(&items));
        }
    }

    fn read(board: &NSPasteboard) -> Items {
        let copy = |item: Retained<NSPasteboardItem>| {
            let kinds = item.types();
            let data = kinds
                .iter()
                .filter_map(|k| Some((k.to_string(), item.dataForType(&k)?.to_vec())));
            data.collect()
        };
        let items = board.pasteboardItems();
        items
            .map(|l| l.iter().map(copy).collect())
            .unwrap_or_default()
    }

    /// Puts `text` on the clipboard. The user's content is saved first, also if a previous loan has
    /// not been given back yet.
    pub fn borrow(text: &str) {
        borrow_rich(text, &[]);
    }

    /// Same, but with other forms of the same content, for example HTML.
    pub fn borrow_rich(text: &str, more: &[(&str, Vec<u8>)]) {
        let board = NSPasteboard::generalPasteboard();
        let mut kept = kept();
        let items = match kept.take() {
            Some(k) if k.ours == board.changeCount() => k.items,
            _ => read(&board),
        };
        board.clearContents();
        board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
        for (kind, data) in more {
            board.setData_forType(Some(&NSData::with_bytes(data)), &NSString::from_str(kind));
        }
        // Markers telling clipboard history apps not to record the content.
        for mark in [
            "org.nspasteboard.TransientType",
            "org.nspasteboard.ConcealedType",
        ] {
            board.setString_forType(&NSString::from_str(""), &NSString::from_str(mark));
        }
        *kept = Some(Kept {
            items,
            ours: board.changeCount(),
            since: Instant::now(),
        });
    }

    /// The clipboard content was just replaced by another app on Joki's instruction, so it is still
    /// treated as borrowed.
    pub fn take_over() {
        if let Some(k) = kept().as_mut() {
            k.ours = NSPasteboard::generalPasteboard().changeCount();
        }
    }

    /// Empties it, so that a late-processed paste adds nothing.
    pub fn blank() {
        if let Some(k) = kept().as_mut() {
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            k.ours = board.changeCount();
        }
    }

    pub fn give_back() {
        let Some(k) = kept().take() else { return };
        let board = NSPasteboard::generalPasteboard();
        // The user copied something else in the meantime, so it must not be overwritten.
        if board.changeCount() != k.ours {
            return;
        }
        board.clearContents();
        write(&board, &k.items);
    }

    /// It is not known whether the paste has been processed yet. A slow app can be a second late or
    /// more, and if it is given back now, the user's clipboard content gets pasted instead.
    pub fn give_back_later() {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(4));
            let old = |k: &Kept| k.since.elapsed() >= Duration::from_secs(4);
            let due = kept().as_ref().is_some_and(old);
            if due {
                autoreleasepool(|_| give_back());
            }
        });
    }

    /// The user asks to paste their own clipboard content, so it must have been given back already.
    pub fn ready_for_user() {
        let since = kept().as_ref().map(|k| k.since);
        if let Some(t) = since {
            std::thread::sleep(Duration::from_millis(1200).saturating_sub(t.elapsed()));
            give_back();
        }
    }
}

/// Sends text as keyboard typing, for fields that reject pasting.
fn write_out(text: &str) {
    let all: Vec<u16> = text.encode_utf16().collect();
    // macOS accepts only a few characters per keystroke.
    for part in all.chunks(16) {
        for down in [true, false] {
            let e = CGEvent::new_keyboard_event(None, 0, down);
            CGEvent::set_flags(e.as_deref(), CGEventFlags::empty());
            unsafe {
                CGEvent::keyboard_set_unicode_string(e.as_deref(), part.len() as _, part.as_ptr());
            }
            post(e);
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

/// Never waits forever: an app that hangs while opening would make this command never return.
fn open(args: &[&str]) -> Result<(), String> {
    const MOST: Duration = Duration::from_secs(25);
    let mut child = Command::new("/usr/bin/open")
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let begun = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(_)) => {
                let mut said = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut e, &mut said);
                }
                return Err(said.trim().to_string());
            }
            Ok(None) if begun.elapsed() > MOST => {
                // The app itself is not killed, only the process waiting on it.
                let _ = child.kill();
                let _ = child.wait();
                return Err(match permission_asked() {
                    true => "macOS is asking on screen whether this may be opened. Only the user \
                             can answer that. Tell them with `ask`"
                        .into(),
                    false => "it did not finish opening within 25 seconds. It may hang: look at \
                              the screen, wait for it, or use another app"
                        .into(),
                });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// macOS is asking the user for permission. Joki never clicks the answer itself.
fn permission_asked() -> bool {
    const ASKS: &[&str] = &[
        "UserNotificationCenter",
        "universalAccessAuthWarn",
        "CoreServicesUIAgent",
    ];
    crate::screens::owners()
        .iter()
        .any(|o| ASKS.contains(&o.as_str()))
}

fn pause(ms: u64, cancel: &Cancel) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end && !cancel.is_cancelled() {
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl Mac {
    /// The active app, window and field. The element and the address are not filled in yet.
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
        self.front.set(pid);
        let ax = app_ax(pid);
        unsafe {
            ax.set_messaging_timeout(0.3);
            // Without this, Electron and Chromium apps do not expose the page content.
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
            if !secure {
                let marked = text_attr(&f, "AXSelectedText");
                obs.selected = marked.trim().chars().take(2000).collect();
            }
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
            // A newly opened app sometimes cannot answer yet. Treat the window as not existing yet.
            *self.window.borrow_mut() = frame(w);
        }
        Ok((pid, ax, window, obs))
    }
}

/// All the text inside that element, in reading order.
fn read_all(root: CFRetained<AXUIElement>, most: usize) -> String {
    let names: Vec<_> = NODE.iter().map(|n| CFString::from_static_str(n)).collect();
    let names = CFArray::from_retained_objects(&names);
    let begun = Instant::now();
    let mut stack = vec![root];
    let mut out = String::new();
    // The order is the same as the reading order on screen.
    while let Some(el) = stack.pop() {
        if out.len() > most || begun.elapsed() > Duration::from_secs(2) {
            out.push_str("\n(cut off here)");
            break;
        }
        let node = Node::read(&el, names.as_opaque());
        let role = node.role();
        if node.secure() || role == "AXMenuBar" {
            continue;
        }
        // Form fields and checkboxes are read together with their names, otherwise the value is
        // lost.
        if matches!(
            role.as_str(),
            "AXTextField"
                | "AXCheckBox"
                | "AXRadioButton"
                | "AXPopUpButton"
                | "AXComboBox"
                | "AXSlider"
                | "AXSearchField"
        ) {
            let (name, value) = (node.label(), node.text(8));
            if !name.is_empty() || !value.trim().is_empty() {
                out.push_str(&format!("{name}: {}\n", value.trim()));
            }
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
    out
}

/// Records anything that took too long, so a report shows why Joki felt slow.
struct Slow(&'static str, Instant);

impl Drop for Slow {
    fn drop(&mut self) {
        let took = self.1.elapsed().as_millis();
        if took > 250 {
            crate::log::write(&format!("slow: {} {took} ms", self.0));
        }
    }
}

/// The app being worked on, and how many times each app died on its own.
#[derive(Default)]
struct Alive {
    app: Option<(i32, String)>,
    /// Joki closed it itself, so its death is not a surprise.
    meant: bool,
    falls: HashMap<String, u32>,
}

impl Mac {
    /// Remembers the app being worked on, so that a sudden death is noticed.
    fn watch_over(&self, action: &Action) {
        let mut a = self.alive.borrow_mut();
        let quits = |s: &str| {
            let s = s.to_lowercase();
            ["quit", "keluar", "tutup", "kill", "terminate"]
                .iter()
                .any(|w| s.contains(w))
        };
        a.meant = match action {
            Action::PressKey { keys, .. } => joki_core::normalize_keys(keys) == "cmd+q",
            Action::Menu { path } => quits(path),
            Action::Run { code, .. } => quits(code),
            Action::ClickText { label, .. } => quits(label),
            _ => a.meant && matches!(action, Action::Wait { .. }),
        };
        if let Some((pid, _, name)) = frontmost().filter(|f| f.0 != std::process::id() as i32) {
            a.app = Some((pid, name));
        }
    }

    /// Apps that died suddenly. Repeating the same step would only kill them again, so the model
    /// must know.
    fn fallen(&self) -> Vec<String> {
        let mut a = self.alive.borrow_mut();
        let Some((pid, name)) = a.app.clone() else {
            return vec![];
        };
        if NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some() {
            return vec![];
        }
        a.app = None;
        if a.meant {
            return vec![];
        }
        let n = a.falls.entry(name.clone()).or_default();
        *n += 1;
        vec![match *n {
            1 => format!(
                "{name} CRASHED: it quit by itself after your last step. Open it again and look at \
                 what survived before you go on."
            ),
            n => format!(
                "{name} CRASHED again, {n} times now. The step before it is what kills it, so do \
                 not repeat that step. Get this part done another way: another menu or button, \
                 smaller or converted files, `run`, or another app. If only this app will do, tell \
                 the user that it keeps crashing."
            ),
        }]
    }
}

impl Desktop for Mac {
    fn observe(&self, screenshot: bool) -> Result<Observation, String> {
        let _slow = Slow("read screen", Instant::now());
        let (pid, ax, window, mut obs) = self.outline()?;
        self.targets.borrow_mut().clear();
        self.spots.borrow_mut().clear();
        *self.page.borrow_mut() = None;
        let mut area = *self.window.borrow();
        if area.is_none() {
            // Some games and 3D apps do not report their window at all.
            area = crate::screens::window_at(pid, None).map(|(_, r)| r);
            *self.window.borrow_mut() = area;
        }
        let Some(area) = area else { return Ok(obs) };
        let Some(window) = window else {
            self.read_picture(pid, &area, &mut obs, screenshot);
            return Ok(obs);
        };
        let page;
        (obs.elements, page, obs.cut) = self.walk(window, element_attr(&ax, "AXMenuBar"), &area);
        obs.url = page.as_ref().map(|p| text_attr(p, "AXURL"));
        obs.running = open_apps();
        *self.page.borrow_mut() = Some(Page {
            pid,
            title: obs.window.clone(),
            area: page,
        });
        self.read_picture(pid, &area, &mut obs, screenshot);
        if screenshot && obs.screenshot.is_none() {
            // A newly opened app often cannot be photographed yet. That is no reason to stop.
            for wait in [0, 250, 600] {
                std::thread::sleep(Duration::from_millis(wait));
                match window_shot(pid, &area) {
                    Ok(s) => {
                        obs.screenshot = Some(s);
                        obs.blur = None;
                        break;
                    }
                    Err(e) => obs.blur = Some(e),
                }
            }
        }
        Ok(obs)
    }

    fn glance(&self) -> Result<Observation, String> {
        let (pid, _, _, mut obs) = self.outline()?;
        // The page address decides whether it may be touched, so when in doubt everything is read
        // again.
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

    fn news(&self) -> Vec<String> {
        self.fallen()
    }

    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<Effect, String> {
        self.watch_over(action);
        let _slow = Slow(action.kind(), Instant::now());
        if matches!(action, Action::TypeText { .. } | Action::PressKey { .. }) {
            self.yield_mouse(cancel);
        }
        self.pressed.borrow_mut().take();
        let mut effect = Effect::sure("");
        match action {
            Action::Click { id, how } if self.seen(*id).is_some() => {
                let p = self.seen(*id).ok_or("element is gone")?;
                let p = self.go(p, cancel)?;
                self.click(p, *how);
            }
            Action::Hover { id } if self.seen(*id).is_some() => {
                let p = self.seen(*id).ok_or("element is gone")?;
                let p = self.go(p, cancel)?;
                self.linger(p, cancel);
                // An icon's tooltip usually appears only after almost a second.
                pause(700, cancel);
                effect = match crate::sight::tooltip(p) {
                    Some(name) => {
                        let area = *self.window.borrow();
                        if let (Some(r), Some(a)) = (self.spots.borrow().get(id), area) {
                            crate::sight::learn(r, &a, &name);
                        }
                        Effect::sure(format!("its tooltip says {name:?}"))
                    }
                    None => Effect::unsure("no tooltip appeared"),
                };
            }
            Action::Click { id, how } => {
                let targets = self.targets.borrow();
                let el = targets.get(*id).ok_or("element is gone")?;
                let plain = *how == Press::Left && !is_field(&text_attr(el, "AXRole"));
                // A button off screen can still be pressed through Accessibility.
                let p = match self.point_at(el, cancel) {
                    Err(e) if cancel.is_cancelled() => return Err(e),
                    p => p,
                };
                self.still_front()?;
                let press = CFString::from_static_str("AXPress");
                // An app that opens a dialog right away often cannot answer in time. It was still
                // pressed, so do not click twice.
                let pressed = plain
                    && matches!(
                        unsafe { el.perform_action(&press) },
                        AXError::Success | AXError::CannotComplete
                    );
                match p {
                    _ if !pressed => self.click_on(el, *how, cancel)?,
                    Ok(p) => self.show(Show::Click { x: p.x, y: p.y }),
                    Err(_) => {}
                }
                *self.pressed.borrow_mut() = pressed.then(|| el.clone());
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
            Action::TypeText {
                text, id, replace, ..
            } => {
                let mut wipe = *replace;
                if let Some(p) = id.and_then(|id| self.seen(id)) {
                    let p = self.go(p, cancel)?;
                    self.click(p, Press::Left);
                    pause(120, cancel);
                } else if let Some(id) = id {
                    let targets = self.targets.borrow();
                    let el = targets.get(*id).ok_or("element is gone")?;
                    self.focus(el, cancel)?;
                    // An earlier search in a search field never wants to be appended to.
                    let search = text_attr(el, "AXSubrole") == "AXSearchField"
                        || text_attr(el, "AXRole") == "AXSearchField";
                    wipe |= search && !text_attr(el, "AXValue").is_empty();
                } else if let Some(p) = focus_spot() {
                    self.go(p, cancel)?;
                }
                if self.in_drawn_document() {
                    effect = self.jot(text, wipe, cancel)?;
                    return Ok(effect);
                }
                self.show(Show::Say { text: text.clone() });
                // In a spreadsheet grid, "select all" means the entire table.
                wipe &= self.sheet().is_none();
                effect = self.type_text(text, wipe, cancel)?;
            }
            Action::PressKey { keys, times } => {
                let now = joki_core::normalize_keys(keys);
                if now.ends_with("+v") {
                    clipboard::ready_for_user();
                }
                let last = self.last_key.replace(now.clone());
                let erases = ["delete", "forwarddelete", "cmd+x", "cmd+v"].contains(&now.as_str());
                if erases && last == "cmd+a" && self.in_drawn_document() {
                    return Err("this would erase the whole document. Use write_document".into());
                }
                self.show(Show::Say {
                    text: pretty_keys(keys),
                });
                for _ in 0..times.unwrap_or(1).clamp(1, 100_000) {
                    if cancel.is_cancelled() {
                        return Err("stopped by the user".into());
                    }
                    self.still_front()?;
                    press(keys)?;
                }
            }
            Action::Scroll { lines, across, id } => {
                let targets = self.targets.borrow();
                let p = match id.and_then(|id| targets.get(id)) {
                    _ if id.and_then(|id| self.seen(id)).is_some() => {
                        let p = id.and_then(|id| self.seen(id)).ok_or("element is gone")?;
                        self.go(p, cancel)?
                    }
                    Some(el) => self.point_at(el, cancel)?,
                    None => self.go(self.at(500.0, 500.0).ok_or("no active window")?, cancel)?,
                };
                effect = Effect::sure(self.scroll(*lines, *across, p, cancel));
            }
            Action::ScrollTo { text } => effect = Effect::sure(self.scroll_to(text, cancel)?),
            Action::Menu { path } => {
                clipboard::ready_for_user();
                self.show(Show::Say { text: path.clone() });
                self.still_front()?;
                effect = Effect::sure(self.menu(path)?);
            }
            Action::SetValue { id, value } => {
                let targets = self.targets.borrow();
                let el = targets.get(*id).ok_or("element is gone")?;
                self.point_at(el, cancel)?;
                effect = Effect::sure(self.set_value(el, *value)?);
            }
            Action::Write {
                text,
                title,
                id,
                place,
                keep,
            } => {
                let note = Note {
                    text: text.clone(),
                    title: title.clone(),
                    place: place.clone(),
                    keep: *keep,
                    ..self.note_about(&format!("{title} {text}"), *id)
                };
                self.show(Show::Note(note));
                effect = Effect::sure("the note is on screen");
            }
            Action::Mark { id, label } if self.seen(*id).is_some() => {
                let r = *self.spots.borrow().get(id).ok_or("element is gone")?;
                self.show(Show::Mark {
                    key: next_key(),
                    label: label.clone(),
                    spot: spot(r),
                });
                effect = Effect::sure("it is circled on screen");
            }
            Action::Mark { id, label } => {
                let targets = self.targets.borrow();
                let el = targets.get(*id).ok_or("element is gone")?;
                let area = *self.window.borrow();
                let hidden = |f: &CGRect| area.is_some_and(|a| meet(f, &a).is_none());
                if frame(el).is_none_or(|f| hidden(&f)) {
                    self.reveal(el, cancel);
                }
                let f = frame(el).ok_or("element has no position")?;
                let key = next_key();
                MARKED
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(Marked {
                        key,
                        pid: self.front.get(),
                        el: el.clone(),
                    });
                self.show(Show::Mark {
                    key,
                    label: label.clone(),
                    spot: spot(f),
                });
                effect = Effect::sure("it is circled on screen");
            }
            Action::Run {
                app, code, folder, ..
            } => {
                self.show(Show::Say {
                    text: tr!("Kode di {app}", "Code in {app}"),
                });
                let free = crate::app::full_control();
                let (place, named) = (app_called(app), app.clone());
                let (code, folder) = (code.clone(), folder.clone());
                let scripted = joki_core::tongue(app) != joki_core::Tongue::Shell;
                // macOS asks first the first time Joki commands that app, and only the user may
                // give the answer.
                let stuck =
                    |t: Duration| scripted && t > Duration::from_secs(4) && permission_asked();
                let what = action.describe(&Observation::default());
                let work = move |cancel: &Cancel| {
                    crate::scripts::run(&named, place, &code, &folder, free, cancel)
                };
                let most = Duration::from_secs(45);
                match crate::jobs::start(&what, most, cancel, stuck, work) {
                    crate::jobs::Now::Finished(out) => {
                        let out = out?;
                        effect = Effect::sure(match out.is_empty() {
                            true => "it finished without output".to_string(),
                            false => format!("it returned {} characters", out.chars().count()),
                        });
                        effect.output = out;
                    }
                    crate::jobs::Now::Later if permission_asked() => {
                        effect = Effect::unsure(
                            "it is waiting: macOS is asking the user on screen whether Joki may \
                             control that app. Only they can click Allow. Tell them with `ask`, \
                             or do it another way",
                        );
                    }
                    crate::jobs::Now::Later => {
                        effect = Effect::sure(
                            "it is still running in the background. Its output comes to you by \
                             itself when it ends. Do other parts meanwhile, or `wait`",
                        );
                    }
                }
            }
            Action::GiveFiles { paths, id, x, y } => {
                let own = |id: &usize| {
                    self.seen(*id).or_else(|| {
                        let f = frame(self.targets.borrow().get(*id)?)?;
                        Some(CGPoint {
                            x: f.origin.x + f.size.width / 2.0,
                            y: f.origin.y + f.size.height / 2.0,
                        })
                    })
                };
                let at = id.as_ref().and_then(own);
                let at = at.or_else(|| self.at((*x)?, (*y)?));
                effect = self.give_files(paths, at, cancel)?;
            }
            Action::WatchFile { path, from, to } => {
                self.show(Show::Say {
                    text: action.describe(&Observation::default()),
                });
                let seen = crate::footage::watch(path, *from, *to, cancel)?;
                effect = Effect::sure("its report and frames are below");
                effect.output = seen.report;
                effect.picture = seen.sheet;
            }
            Action::Reflex { rule } => {
                effect = self.reflex(rule, cancel)?;
            }
            Action::Gesture { hands, times } => {
                effect = self.gesture(hands, *times, cancel)?;
            }
            Action::Draw { drawing } => {
                effect = self.draw(drawing, cancel)?;
            }
            Action::ReadDocument { from } => {
                effect = self.read_document(from.unwrap_or(1), cancel)?;
            }
            Action::WriteDocument {
                edits,
                drop,
                restore,
            } => {
                self.show(Show::Say {
                    text: action.describe(&Observation::default()),
                });
                effect = self.write_document(edits, *drop, *restore, cancel)?;
            }
            Action::ReadCells { range } => {
                let (rows, start) = self.read_cells(range, cancel)?;
                effect = Effect::sure(format!("read {} rows", rows.len()));
                effect.output = joki_core::table::show(&rows, start);
            }
            Action::WriteCells { start, rows } => {
                effect = self.write_cells(start, rows, cancel)?;
            }
            Action::Joki { what } => {
                effect = Effect::sure(crate::app::look_after_joki(what)?);
            }
            Action::Erase {} => {
                if !crate::notes::any() {
                    return Err("there are no notes on the screen".into());
                }
                self.show(Show::Erase);
            }
            Action::Volume { to } => volume(to)?,
            Action::OpenApp { name } => {
                self.show(Show::Say {
                    text: tr!("Buka {name}", "Open {name}"),
                });
                effect = Effect::sure(open_app(name, cancel)?);
            }
            Action::SwitchWindow { window } => {
                effect = Effect::sure(crate::screens::switch(*window)?);
            }
            Action::OpenUrl { url } => effect = Effect::sure(open_url(url, cancel)?),
            // Can be stopped at any time, so it does not need a limit.
            Action::Wait { ms } => {
                let end = Instant::now() + Duration::from_millis(*ms);
                let begun = Instant::now();
                while Instant::now() < end && !cancel.is_cancelled() && !crate::jobs::any_ready() {
                    std::thread::sleep(Duration::from_millis(40));
                }
                if crate::jobs::any_ready() {
                    let s = begun.elapsed().as_secs();
                    effect = Effect::sure(format!("the background work finished after {s} s"));
                }
            }
            Action::ClickText { .. }
            | Action::Look { .. }
            | Action::Read { .. }
            | Action::WaitFor { .. }
            | Action::Ask { .. }
            | Action::Plan { .. }
            | Action::Remember { .. }
            | Action::Learn { .. }
            | Action::Done { .. } => {}
        }
        // Gives the UI time to react before it is read again.
        match action {
            Action::OpenApp { .. } => self.settle(40, 2000, cancel),
            Action::SwitchWindow { .. } => self.settle(30, 600, cancel),
            Action::OpenUrl { .. } => self.settle(400, 3000, cancel),
            Action::Wait { .. } => {}
            Action::Hover { .. } | Action::HoverAt { .. } | Action::Volume { .. } => {}
            Action::Write { .. } | Action::Mark { .. } | Action::Joki { .. } | Action::Erase {} => {
            }
            _ if self.pace == Pace::Slow => pause(800, cancel),
            // The text was already confirmed to have gone in when it was pasted.
            Action::TypeText { .. } => {}
            Action::Scroll { .. } | Action::ScrollTo { .. } => pause(20, cancel),
            Action::SetValue { .. } => {}
            // The rest is waited for when the result is checked.
            _ if self.pace == Pace::Fast => self.settle(12, 350, cancel),
            _ => self.settle(35, 350, cancel),
        }
        Ok(effect)
    }

    fn insist(&self, _: &Action, cancel: &Cancel) -> Result<bool, String> {
        let Some(el) = self.pressed.borrow_mut().take() else {
            return Ok(false);
        };
        // Covered or already gone, so let the model figure it out.
        if self.click_on(&el, Press::Left, cancel).is_err() {
            return Ok(false);
        }
        self.settle(35, 350, cancel);
        Ok(true)
    }

    fn reveal(&self, text: &str, cancel: &Cancel) -> bool {
        // It is in the tree but off screen. If it is not there, do not scroll the page around.
        self.find(text).is_some() && self.scroll_to(text, cancel).is_ok()
    }

    fn pulse(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        autoreleasepool(|_| {
            let mut h = DefaultHasher::new();
            let Some((pid, ..)) = frontmost() else {
                return 0;
            };
            pid.hash(&mut h);
            let ax = app_ax(pid);
            unsafe { ax.set_messaging_timeout(0.1) };
            if let Some(w) = element_attr(&ax, "AXFocusedWindow") {
                text_attr(&w, "AXTitle").hash(&mut h);
                children(&w).len().hash(&mut h);
            }
            if let Some(f) = element_attr(&ax, "AXFocusedUIElement") {
                for name in ["AXRole", "AXTitle", "AXValue"] {
                    text_attr(&f, name).hash(&mut h);
                }
            }
            // A web page has its own title, and its height changes as its content grows.
            if let Some(page) = self.page.borrow().as_ref().and_then(|p| p.area.as_ref()) {
                text_attr(page, "AXURL").hash(&mut h);
                let tall = frame(page).map(|f| (f.origin.y as i64, f.size.height as i64));
                tall.hash(&mut h);
            }
            h.finish()
        })
    }

    fn face(&self) -> u64 {
        self.scene().map_or(0, |p| p.print())
    }

    fn scene(&self) -> Option<joki_core::Picture> {
        let area = *self.window.borrow();
        let pid = self.front.get();
        let (id, r) = crate::screens::window_at(pid, area.as_ref())?;
        autoreleasepool(|_| crate::sight::scene(id, pid, &r))
    }

    fn around(&self) -> joki_core::Around {
        let _slow = Slow("look at another screen", Instant::now());
        crate::screens::around_soon(*self.window.borrow())
    }

    fn jobs(&self) -> (Vec<(String, String)>, Vec<String>) {
        let done = crate::jobs::finished().into_iter().map(|(what, s, out)| {
            let out = match out {
                Ok(o) if o.is_empty() => "it finished without output".into(),
                Ok(o) => o,
                Err(e) => format!("FAILED: {e}"),
            };
            (format!("{what} (took {s} s)"), out)
        });
        let going = crate::jobs::running();
        let going = going
            .iter()
            .map(|(what, s)| format!("{what} ({s} s so far)"));
        (done.collect(), going.collect())
    }

    fn shot_of(&self, window: usize) -> Result<String, String> {
        crate::screens::shot(window)
    }

    fn read_page(&self, other: Option<usize>) -> Result<String, String> {
        const MOST: usize = 24_000;
        if let Some(id) = other {
            return match crate::screens::own_text(id) {
                Some(text) => Ok(text),
                None => Ok(read_all(crate::screens::root(id)?, MOST)),
            };
        }
        let (_, ax, window, _) = self.outline()?;
        // A text document keeps all its content in a single field.
        let field = element_attr(&ax, "AXFocusedUIElement").filter(|f| !is_secure(f));
        let typed = field.map(|f| text_attr(&f, "AXValue")).unwrap_or_default();
        if typed.len() > 400 {
            let whole = typed.chars().count();
            let mut text: String = typed.chars().take(MOST).collect();
            if whole > MOST {
                text += &format!(
                    "\n(cut here, {} more characters. Use read_document)",
                    whole - MOST
                );
            }
            return Ok(text);
        }
        let page = self.page.borrow().as_ref().and_then(|p| p.area.clone());
        let root = page.or(window).ok_or("no active window")?;
        Ok(read_all(root, MOST))
    }

    fn show_target(&self, action: &Action) {
        let rect = match action {
            Action::Click { id, .. }
            | Action::Hover { id }
            | Action::Scroll { id: Some(id), .. } => {
                let seen = self.spots.borrow().get(id).copied();
                seen.or_else(|| self.targets.borrow().get(*id).and_then(|el| frame(el)))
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
        let el = hit(self.front.get(), p)?;
        let own = label(&el);
        Some(if own.is_empty() {
            label_from_children(&el, 1)
        } else {
            own
        })
    }
}

//! The elements of other apps, through Accessibility.

use crate::os::{clip, Number, Pane, Point, Rect, Selection};
use joki_core::t;
use objc2_application_services::{
    kAXTrustedCheckOptionPrompt, AXCopyMultipleAttributeOptions, AXError,
    AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType,
};
use objc2_core_foundation::{
    kCFBooleanTrue, CFArray, CFBoolean, CFDictionary, CFNumber, CFRange, CFRetained, CFString,
    CFType, CGPoint, CGRect, CGSize, CFURL,
};
use std::ptr::NonNull;

/// These do not expose the page until they are asked with their own flag.
const CHROMIUM: &[&str] = &[
    "com.google.Chrome",
    "com.brave.Browser",
    "com.microsoft.edgemac",
    "company.thebrowser.Browser",
];

pub(super) fn trusted(prompt: bool) -> bool {
    unsafe {
        let value = CFBoolean::new(prompt);
        let opts = CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[value]);
        AXIsProcessTrustedWithOptions(Some(opts.as_opaque()))
    }
}

/// The permission is asked for if it is missing.
pub fn ready() -> Result<(), String> {
    match trusted(true) {
        true => Ok(()),
        false => Err(t(
            "Accessibility belum aktif. Nyalain di System Settings, terus coba lagi.",
            "Accessibility is off. Turn it on in System Settings, then try again.",
        )
        .into()),
    }
}

/// The wait limit for other apps' answers, applying to all Accessibility calls from Joki. The
/// default is 6 seconds per call, so one hung app could make Joki hang too.
pub fn limit_patience() {
    unsafe { AXUIElement::new_system_wide().set_messaging_timeout(0.4) };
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

fn elements_of(v: &CFType) -> Vec<El> {
    let Some(list) = v.downcast_ref::<CFArray>() else {
        return vec![];
    };
    // Called only for lists that always contain AXUIElement.
    let list = unsafe { &*std::ptr::from_ref(list).cast::<CFArray<AXUIElement>>() };
    list.iter().map(El).collect()
}

fn rect(position: &CFType, dimension: &CFType) -> Option<Rect> {
    let mut origin = CGPoint::default();
    let mut size = CGSize::default();
    let pos = position.downcast_ref::<AXValue>()?;
    let dim = dimension.downcast_ref::<AXValue>()?;
    let ok = unsafe {
        pos.value(AXValueType::CGPoint, NonNull::from(&mut origin).cast())
            && dim.value(AXValueType::CGSize, NonNull::from(&mut size).cast())
    };
    ok.then_some(CGRect { origin, size }.into())
}

/// The attributes read for each element. `Node` uses this order.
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

/// Reads elements one after the other, with all their attributes fetched in one go. Each
/// Accessibility call has to make a round trip to the other app, so this is much cheaper than one by
/// one.
pub struct Reader(CFRetained<CFArray<CFString>>);

impl Reader {
    pub fn new() -> Self {
        let names: Vec<_> = NODE.iter().map(|n| CFString::from_static_str(n)).collect();
        Self(CFArray::from_retained_objects(&names))
    }

    pub fn read(&self, el: &El) -> Node {
        let mut out: *const CFArray = std::ptr::null();
        let err = unsafe {
            el.0.copy_multiple_attribute_values(
                self.0.as_opaque(),
                AXCopyMultipleAttributeOptions::empty(),
                NonNull::from(&mut out),
            )
        };
        let Some(list) = NonNull::new(out.cast_mut()).filter(|_| err == AXError::Success) else {
            return Node(vec![]);
        };
        // A missing attribute is filled with an AXValue of error type, and fails to downcast later.
        let list = unsafe { CFRetained::from_raw(list.cast::<CFArray<CFType>>()) };
        Node(list.iter().map(Some).collect())
    }
}

/// What was read about one element.
pub struct Node(Vec<Option<CFRetained<CFType>>>);

impl Node {
    fn get(&self, i: usize) -> Option<&CFType> {
        self.0.get(i)?.as_deref()
    }
    fn text(&self, i: usize) -> String {
        self.get(i).map(text_of).unwrap_or_default()
    }
    pub fn role(&self) -> String {
        self.text(0)
    }
    pub fn is_secret(&self) -> bool {
        self.text(1) == "AXSecureTextField"
    }
    /// What the button does, if it is one that every window or scroll bar has.
    pub fn usual(&self) -> &'static str {
        match self.text(1).as_str() {
            "AXCloseButton" => "close window",
            "AXMinimizeButton" => "minimize window",
            "AXFullScreenButton" | "AXZoomButton" => "full screen",
            "AXIncrementArrow" | "AXIncrementPage" => "increase",
            "AXDecrementArrow" | "AXDecrementPage" => "decrease",
            _ => "",
        }
    }
    pub fn frame(&self) -> Option<Rect> {
        rect(self.get(2)?, self.get(3)?)
    }
    pub fn label(&self) -> String {
        (4..8)
            .map(|i| clip(&self.text(i)))
            .find(|s| !s.is_empty())
            .unwrap_or_default()
    }
    /// The whole text or value.
    pub fn value(&self) -> String {
        self.text(8)
    }
    pub fn url(&self) -> String {
        self.text(9)
    }
    pub fn children(&self) -> Vec<El> {
        self.get(10).map(elements_of).unwrap_or_default()
    }
}

/// One element of another app.
#[derive(Clone)]
pub struct El(pub(super) CFRetained<AXUIElement>);
// AXUIElement is only a handle to another app, and may be used from any thread.
unsafe impl Send for El {}

impl PartialEq for El {
    fn eq(&self, other: &Self) -> bool {
        *self.0 == *other.0
    }
}

impl El {
    pub(super) fn element(&self, name: &str) -> Option<El> {
        attr(&self.0, name)?.downcast::<AXUIElement>().ok().map(El)
    }
    pub(super) fn elements(&self, name: &str) -> Option<Vec<El>> {
        attr(&self.0, name).as_deref().map(elements_of)
    }
    pub(super) fn text(&self, name: &str) -> String {
        attr(&self.0, name)
            .as_deref()
            .map(text_of)
            .unwrap_or_default()
    }
    pub(super) fn flag(&self, name: &str) -> Option<bool> {
        let v = attr(&self.0, name)?.downcast::<CFBoolean>().ok()?;
        Some(v.as_bool())
    }
    pub(super) fn turn_on(&self, name: &'static str) {
        if let Some(yes) = unsafe { kCFBooleanTrue } {
            unsafe {
                self.0
                    .set_attribute_value(&CFString::from_static_str(name), yes)
            };
        }
    }
    pub(super) fn ask(&self, action: &'static str) -> AXError {
        unsafe { self.0.perform_action(&CFString::from_static_str(action)) }
    }

    pub fn role(&self) -> String {
        self.text("AXRole")
    }
    pub fn title(&self) -> String {
        self.text("AXTitle")
    }
    pub fn value(&self) -> String {
        self.text("AXValue")
    }
    pub fn url(&self) -> String {
        self.text("AXURL")
    }
    pub fn selected_text(&self) -> String {
        self.text("AXSelectedText")
    }
    /// The identifier that the maker of a web page gave it.
    pub fn page_id(&self) -> String {
        self.text("AXDOMIdentifier")
    }
    /// All the identifiers the maker gave it, most reliable first.
    pub fn ids(&self) -> impl Iterator<Item = String> + '_ {
        ["AXIdentifier", "AXDOMIdentifier"]
            .iter()
            .map(|n| self.text(n))
    }
    pub fn is_secret(&self) -> bool {
        self.text("AXSubrole") == "AXSecureTextField"
    }
    pub fn is_search(&self) -> bool {
        self.text("AXSubrole") == "AXSearchField" || self.role() == "AXSearchField"
    }

    pub fn label(&self) -> String {
        ["AXTitle", "AXDescription", "AXPlaceholderValue", "AXHelp"]
            .iter()
            .map(|a| clip(&self.text(a)))
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| self.beside())
    }
    /// The text next to it that names it, for elements without a name of their own.
    pub fn beside(&self) -> String {
        let text = self.element("AXTitleUIElement").map(|t| t.value());
        text.map(|t| clip(&t)).unwrap_or_default()
    }

    pub fn frame(&self) -> Option<Rect> {
        rect(&*attr(&self.0, "AXPosition")?, &*attr(&self.0, "AXSize")?)
    }
    pub fn children(&self) -> Vec<El> {
        self.elements("AXChildren").unwrap_or_default()
    }
    pub fn parent(&self) -> Option<El> {
        self.element("AXParent")
    }
    pub fn window(&self) -> Option<El> {
        self.element("AXWindow")
    }
    pub fn is_enabled(&self) -> Option<bool> {
        self.flag("AXEnabled")
    }
    /// An open menu, or a chosen row.
    pub fn is_selected(&self) -> Option<bool> {
        self.flag("AXSelected")
    }

    /// Presses it without the mouse. An app that opens a dialog right away often cannot answer in
    /// time. It was still pressed, so that counts as done.
    pub fn press(&self) -> Result<(), String> {
        match self.ask("AXPress") {
            AXError::Success | AXError::CannotComplete => Ok(()),
            e => Err(e.0.to_string()),
        }
    }
    /// Asks the app to scroll until it is visible.
    pub fn reveal(&self) -> bool {
        self.ask("AXScrollToVisible") == AXError::Success
    }
    pub fn take_focus(&self) {
        self.turn_on("AXFocused");
    }

    pub fn number(&self, which: Number) -> Option<f64> {
        let name = match which {
            Number::Value => "AXValue",
            Number::Least => "AXMinValue",
            Number::Most => "AXMaxValue",
        };
        // Web pages give the number as text.
        self.text(name).trim().parse().ok()
    }
    pub fn set_number(&self, to: f64) {
        let name = CFString::from_static_str("AXValue");
        unsafe { self.0.set_attribute_value(&name, &CFNumber::new_f64(to)) };
    }
    /// One step up or down, for sliders that cannot be set directly.
    pub fn step(&self, up: bool) {
        self.ask(if up { "AXIncrement" } else { "AXDecrement" });
    }
    pub(super) fn set_text(&self, text: &str) {
        let name = CFString::from_static_str("AXValue");
        unsafe { self.0.set_attribute_value(&name, &CFString::from_str(text)) };
    }

    pub fn selection(&self) -> Option<Selection> {
        let value = attr(&self.0, "AXSelectedTextRange")?;
        let value = value.downcast_ref::<AXValue>()?;
        let mut range = CFRange {
            location: 0,
            length: 0,
        };
        let ok = unsafe { value.value(AXValueType::CFRange, NonNull::from(&mut range).cast()) };
        ok.then_some(Selection {
            from: range.location,
            len: range.length,
        })
    }
    pub fn select(&self, s: Selection) -> bool {
        let mut range = CFRange {
            location: s.from,
            length: s.len,
        };
        let value = unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&mut range).cast()) };
        let name = CFString::from_static_str("AXSelectedTextRange");
        value.is_some_and(|v| unsafe { self.0.set_attribute_value(&name, &v) == AXError::Success })
    }

    /// Its own vertical scroll bar, if it is something that scrolls.
    pub fn scroll_bar(&self) -> Option<Bar> {
        self.element("AXVerticalScrollBar").map(Bar)
    }

    /// Used only by tests.
    pub fn move_to(&self, to: Point) -> bool {
        let mut to = CGPoint { x: to.x, y: to.y };
        let place = unsafe { AXValue::new(AXValueType::CGPoint, NonNull::from(&mut to).cast()) };
        let name = CFString::from_static_str("AXPosition");
        place.is_some_and(|p| unsafe { self.0.set_attribute_value(&name, &p) == AXError::Success })
    }
}

pub struct Bar(El);

impl Bar {
    /// How far down it is, from 0 to 1.
    pub fn place(&self) -> Option<f64> {
        let v = attr(&self.0 .0, "AXValue")?.downcast::<CFNumber>().ok()?;
        v.as_f64()
    }
}

/// A whole app. Joki itself is never queried through here: macOS performs the work directly on the
/// calling thread, and AppKit kills an app that is touched off the main thread.
pub struct Root(pub(super) El);

impl Root {
    pub fn of(pid: i32) -> Self {
        // A process number that cannot exist, so all the queries simply fail.
        const NOBODY: i32 = 999_999;
        let own = pid == std::process::id() as i32;
        Self(El(unsafe {
            AXUIElement::new_application(if own { NOBODY } else { pid })
        }))
    }

    /// The same, but it gives up on a slow app after that many seconds.
    pub fn hurried(pid: i32, seconds: f32) -> Self {
        let this = Self::of(pid);
        unsafe { this.0 .0.set_messaging_timeout(seconds) };
        this
    }

    /// Why nothing of this app can be read, for the user to change it. Only for one where that matters:
    /// without the address of a page, nobody knows whether Joki may look at it.
    pub fn hides(&self, _name: &str) -> Option<String> {
        None
    }

    /// Without this, Electron and Chromium apps do not expose the page content.
    pub fn open_up(&self, id: &str) {
        self.0.turn_on(match CHROMIUM.contains(&id) {
            true => "AXEnhancedUserInterface",
            false => "AXManualAccessibility",
        });
    }

    /// The window the user works in.
    pub fn window(&self) -> Option<El> {
        self.0.element("AXFocusedWindow")
    }
    pub fn main_window(&self) -> Option<El> {
        self.0.element("AXMainWindow")
    }
    /// Every window, in no particular order.
    pub fn windows(&self) -> Vec<El> {
        self.0.elements("AXWindows").unwrap_or_default()
    }
    /// The element that gets what is typed.
    pub fn focus(&self) -> Option<El> {
        self.0.element("AXFocusedUIElement")
    }
    pub fn menu_bar(&self) -> Option<El> {
        self.0.element("AXMenuBar")
    }
    /// The items below a menu, or below the menu bar.
    pub fn menu_items(menu: &El) -> Vec<El> {
        let items = menu.children();
        // The menu contents are wrapped in one more AXMenu.
        match items.as_slice() {
            [only] if only.role() == "AXMenu" => only.children(),
            _ => items,
        }
    }

    /// The element of that app at that place.
    pub fn at(&self, p: Point) -> Option<El> {
        let mut out: *const AXUIElement = std::ptr::null();
        let err = unsafe {
            self.0
                 .0
                .copy_element_at_position(p.x as f32, p.y as f32, NonNull::from(&mut out))
        };
        let el = NonNull::new(out.cast_mut()).filter(|_| err == AXError::Success)?;
        Some(El(unsafe { CFRetained::from_raw(el) }))
    }
}

/// That window, matched by its position.
pub fn window_of(p: &Pane) -> Option<El> {
    let near = |f: &Rect| f.starts_at(&p.spot, 5.0) && (f.w - p.spot.w).abs() < 5.0;
    let all = Root::hurried(p.pid, 0.2).windows();
    all.into_iter()
        .find(|w| w.frame().as_ref().is_some_and(near))
}

/// Brings that window in front of the others of its app.
pub fn raise(window: &El) {
    window.turn_on("AXMain");
    window.ask("AXRaise");
}

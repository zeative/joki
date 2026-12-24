//! The elements of other apps, through UI Automation.
//!
//! Every question to another app is a round trip that costs about a millisecond, so everything that
//! Joki may want to know about an element is asked for at once, and the children of an element come in
//! one trip with all of that already filled in.

// The names that Windows gives its constants.
#![allow(non_upper_case_globals)]

use super::apps::pid_of;
use super::menu::{self, Item};
use super::screen::{bounds, front_window, popups, title};
use crate::os::{clip, Number, Pane, Point, Rect, Selection};
use joki_core::t;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetWindowLongW, IsHungAppWindow, SendMessageTimeoutW,
    SetWindowPos, WindowFromPoint, GA_ROOT, GWL_STYLE, SMTO_ABORTIFHUNG, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, WM_GETOBJECT,
};

/// Everything that is known about an element after one trip.
const KNOWN: &[UIA_PROPERTY_ID] = &[
    UIA_ControlTypePropertyId,
    UIA_NamePropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsKeyboardFocusablePropertyId,
    UIA_AutomationIdPropertyId,
    UIA_HelpTextPropertyId,
    UIA_FrameworkIdPropertyId,
    UIA_AriaRolePropertyId,
    UIA_AriaPropertiesPropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_RuntimeIdPropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_IsTextPatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_IsRangeValuePatternAvailablePropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_IsGridItemPatternAvailablePropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
];

/// What was read a moment ago is still true for this long. Several questions about one element in a
/// row then cost one trip, and something that is moving is still followed.
const FRESH: Duration = Duration::from_millis(10);
/// While a whole window is read, what came along with the parent is not asked for again.
const ONE_READING: Duration = Duration::from_secs(2);

/// The longest text that is read from one document.
const LONG: i32 = 400_000;

struct Api {
    it: IUIAutomation,
    /// One element with everything in `KNOWN`.
    known: IUIAutomationCacheRequest,
    any: IUIAutomationCondition,
    walker: IUIAutomationTreeWalker,
    /// From any element up to the one that is a window for Win32.
    windows: IUIAutomationTreeWalker,
}
// These objects are made for use from any thread.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

impl Api {
    /// `patience`: how long an app may take to answer, in milliseconds.
    fn new(patience: u32) -> windows::core::Result<Self> {
        super::ready_for_com();
        unsafe {
            let it: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_ALL)?;
            let limits: IUIAutomation2 = it.cast()?;
            limits.SetConnectionTimeout(patience)?;
            limits.SetTransactionTimeout(patience)?;
            let known = it.CreateCacheRequest()?;
            for p in KNOWN {
                known.AddProperty(*p)?;
            }
            let none =
                it.CreatePropertyCondition(UIA_NativeWindowHandlePropertyId, &VARIANT::from(0i32))?;
            Ok(Self {
                any: it.CreateTrueCondition()?,
                walker: it.ControlViewWalker()?,
                windows: it.CreateTreeWalker(&it.CreateNotCondition(&none)?)?,
                known,
                it,
            })
        }
    }
}

/// `None` only if UI Automation itself is broken on this computer. There is only one, because Windows
/// keeps one patience for the whole program: that of the newest object.
static API: LazyLock<Option<Api>> = LazyLock::new(|| Api::new(450).ok());

fn api() -> Option<&'static Api> {
    API.as_ref()
}

/// Windows lets every app of the user do this.
pub fn ready() -> Result<(), String> {
    match api() {
        Some(_) => Ok(()),
        None => Err(t(
            "UI Automation di Windows ini nggak jalan, jadi layarnya nggak kebaca.",
            "UI Automation does not work on this Windows, so the screen can't be read.",
        )
        .into()),
    }
}

/// The limit is part of `Api`. This makes it early, because that takes a moment.
pub fn limit_patience() {
    super::apps::warm_up();
    std::thread::spawn(|| LazyLock::force(&API).is_some());
}

/// One kind of new line, whatever the app uses.
fn lines(text: String) -> String {
    match text.contains('\r') {
        true => text.replace("\r\n", "\n").replace('\r', "\n"),
        false => text,
    }
}

/// Reads elements one after the other. Whatever came along with the parent costs nothing, and what is
/// below an element is asked for by others before its turn comes: an app answers many questions in
/// almost the same time as one.
pub struct Reader(Arc<Ahead>);

impl Reader {
    pub fn new() -> Self {
        const HANDS: usize = 6;
        let ahead = Arc::new(Ahead::default());
        for _ in 0..HANDS {
            let ahead = ahead.clone();
            std::thread::spawn(move || ahead.work());
        }
        Self(ahead)
    }

    pub fn read(&self, el: &El) -> Node {
        Node(el.node(ONE_READING).0, Some(self.0.clone()))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// What still has to be asked, in the order in which it will be needed.
#[derive(Default)]
struct Ahead {
    todo: Mutex<Todo>,
    more: Condvar,
}

#[derive(Default)]
struct Todo {
    all: VecDeque<Arc<Below>>,
    over: bool,
}

/// The children of one element, once somebody has asked for them.
struct Below {
    of: IUIAutomationElement,
    since: Instant,
    /// `None`: nobody has started yet.
    state: Mutex<Option<Option<Vec<El>>>>,
    done: Condvar,
}
// An element of UI Automation may be used from any thread.
unsafe impl Send for Below {}
unsafe impl Sync for Below {}

impl Below {
    /// Asks, unless somebody else is doing that already.
    fn fetch(&self) {
        let lock = || self.state.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut state = lock();
            if state.is_some() {
                return;
            }
            *state = Some(None);
        }
        let all = below(&self.of);
        *lock() = Some(Some(all));
        self.done.notify_all();
    }

    fn get(&self) -> Vec<El> {
        self.fetch();
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let busy = |s: &mut Option<Option<Vec<El>>>| !matches!(s, Some(Some(_)));
        let state = self.done.wait_while(state, busy);
        let state = state.unwrap_or_else(|e| e.into_inner());
        state.clone().flatten().unwrap_or_default()
    }
}

impl Ahead {
    fn todo(&self) -> MutexGuard<'_, Todo> {
        self.todo.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn close(&self) {
        let mut todo = self.todo();
        (todo.over, todo.all) = (true, VecDeque::new());
        self.more.notify_all();
    }

    fn work(&self) {
        loop {
            let next = {
                let idle = |t: &mut Todo| t.all.is_empty() && !t.over;
                let todo = self.more.wait_while(self.todo(), idle);
                let mut todo = todo.unwrap_or_else(|e| e.into_inner());
                todo.all.pop_front()
            };
            let Some(next) = next else { return };
            next.fetch();
        }
    }

    /// Asks what is below each of these that can be seen.
    fn look_below(&self, all: &[El]) {
        let mut todo = self.todo();
        for el in all {
            let Handle::Ui(seen) = &el.0 else { continue };
            let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
            let node = Node(Known::Ui(seen.el.clone(), None, None), None);
            let shown = node.frame().is_none_or(|f| f.w > 1.0 && f.h > 1.0);
            if node.is_leaf() || !shown {
                continue;
            }
            let below = Arc::new(Below {
                of: seen.el.clone(),
                since: Instant::now(),
                state: Mutex::new(None),
                done: Condvar::new(),
            });
            seen.below = Some(below.clone());
            todo.all.push_back(below);
        }
        self.more.notify_all();
    }
}

/// What was read about one element. The handle inside holds the answers.
#[derive(Clone)]
pub struct Node(Known, Option<Arc<Ahead>>);

#[derive(Clone)]
enum Known {
    Nothing,
    Ui(IUIAutomationElement, Option<isize>, Option<Arc<Below>>),
    Item(Item),
}

fn rect(el: &IUIAutomationElement) -> Option<Rect> {
    // Around a window Windows adds an invisible border to resize by, which nothing else counts.
    let window = unsafe { el.CachedNativeWindowHandle() }.unwrap_or_default();
    if !window.is_invalid() && unsafe { GetAncestor(window, GA_ROOT) } == window {
        return bounds(window);
    }
    let r = unsafe { el.CachedBoundingRectangle() }.ok()?;
    let [x, y, right, bottom] = [r.left, r.top, r.right, r.bottom].map(f64::from);
    Some(Rect::new(x, y, right - x, bottom - y))
}

impl Node {
    fn ui(&self) -> Option<&IUIAutomationElement> {
        match &self.0 {
            Known::Ui(el, ..) => Some(el),
            _ => None,
        }
    }

    fn get(&self, what: UIA_PROPERTY_ID) -> Option<VARIANT> {
        unsafe { self.ui()?.GetCachedPropertyValue(what) }.ok()
    }
    fn text(&self, what: UIA_PROPERTY_ID) -> String {
        let text = self.get(what).and_then(|v| BSTR::try_from(&v).ok());
        text.map(|t| t.to_string()).unwrap_or_default()
    }
    fn is(&self, what: UIA_PROPERTY_ID) -> bool {
        self.get(what)
            .is_some_and(|v| bool::try_from(&v) == Ok(true))
    }
    fn count(&self, what: UIA_PROPERTY_ID) -> Option<i32> {
        i32::try_from(&self.get(what)?).ok()
    }
    fn number(&self, what: UIA_PROPERTY_ID) -> Option<f64> {
        f64::try_from(&self.get(what)?).ok()
    }

    fn kind(&self) -> UIA_CONTROLTYPE_ID {
        let kind = self
            .ui()
            .and_then(|e| unsafe { e.CachedControlType() }.ok());
        kind.unwrap_or_default()
    }
    fn name(&self) -> String {
        let name = self.ui().and_then(|e| unsafe { e.CachedName() }.ok());
        name.map(|n| n.to_string()).unwrap_or_default()
    }
    fn id(&self) -> String {
        self.text(UIA_AutomationIdPropertyId)
    }
    fn window(&self) -> Option<HWND> {
        let handle = unsafe { self.ui()?.CachedNativeWindowHandle() }.ok()?;
        (!handle.is_invalid()).then_some(handle)
    }

    /// Browsers and the apps that are built on them.
    fn is_web(&self) -> bool {
        let made = self.text(UIA_FrameworkIdPropertyId);
        ["Chrome", "Gecko", "MicrosoftEdge", "InternetExplorer"].contains(&made.as_str())
    }
    fn has_value(&self) -> bool {
        self.is(UIA_IsValuePatternAvailablePropertyId)
    }
    fn is_locked(&self) -> bool {
        self.has_value() && self.is(UIA_ValueIsReadOnlyPropertyId)
    }
    fn is_open(&self) -> Option<bool> {
        if !self.is(UIA_IsExpandCollapsePatternAvailablePropertyId) {
            return None;
        }
        let state = self.count(UIA_ExpandCollapseExpandCollapseStatePropertyId)?;
        match ExpandCollapseState(state) {
            ExpandCollapseState_LeafNode => None,
            s => Some(s == ExpandCollapseState_Expanded),
        }
    }
    fn is_chosen(&self) -> Option<bool> {
        self.is(UIA_IsSelectionItemPatternAvailablePropertyId)
            .then(|| self.is(UIA_SelectionItemIsSelectedPropertyId))
    }

    /// Text can be written over several lines. Only browsers and the oldest kind of field say so.
    fn is_tall(&self) -> bool {
        const ES_MULTILINE: i32 = 4;
        let aria = self.text(UIA_AriaPropertiesPropertyId);
        if aria.contains("multiline=") {
            return aria.contains("multiline=true");
        }
        if let Some(w) = self.window() {
            return unsafe { GetWindowLongW(w, GWL_STYLE) } & ES_MULTILINE != 0;
        }
        self.frame().is_some_and(|f| f.h > 64.0 && f.w > 64.0)
    }

    pub fn role(&self) -> String {
        if let Known::Item(i) = &self.0 {
            return i.role().into();
        }
        let role = match self.kind() {
            UIA_ButtonControlTypeId => match self.is(UIA_IsTogglePatternAvailablePropertyId) {
                true => "AXCheckBox",
                false if self.is_open().is_some() => "AXMenuButton",
                false => "AXButton",
            },
            UIA_SplitButtonControlTypeId => "AXMenuButton",
            UIA_CheckBoxControlTypeId => "AXCheckBox",
            // A row of tabs is a group of choices on the Mac too.
            UIA_RadioButtonControlTypeId | UIA_TabItemControlTypeId => "AXRadioButton",
            UIA_HyperlinkControlTypeId => "AXLink",
            UIA_ImageControlTypeId => "AXImage",
            UIA_TextControlTypeId => "AXStaticText",
            UIA_ComboBoxControlTypeId => match self.has_value() && !self.is_locked() {
                true => "AXComboBox",
                false => "AXPopUpButton",
            },
            UIA_EditControlTypeId => match () {
                // A place that shows a value and never takes the cursor is a text.
                () if self.is_locked() && !self.is(UIA_IsKeyboardFocusablePropertyId) => {
                    "AXStaticText"
                }
                () if self.text(UIA_AriaRolePropertyId) == "searchbox" => "AXSearchField",
                () if self.is_tall() => "AXTextArea",
                () => "AXTextField",
            },
            UIA_DocumentControlTypeId => match () {
                () if self.is_web() => "AXWebArea",
                () if self.has_value() || self.is(UIA_IsTextPatternAvailablePropertyId) => {
                    "AXTextArea"
                }
                () => "AXGroup",
            },
            UIA_ListItemControlTypeId => match self.is_chosen() {
                // On a page this is only a line in the text.
                Some(_) => "AXRow",
                None => "AXGroup",
            },
            UIA_DataItemControlTypeId => match self.is(UIA_IsGridItemPatternAvailablePropertyId) {
                true => "AXCell",
                false => "AXRow",
            },
            UIA_TreeItemControlTypeId => "AXRow",
            UIA_ListControlTypeId => "AXList",
            UIA_TreeControlTypeId => "AXOutline",
            UIA_DataGridControlTypeId | UIA_TableControlTypeId => "AXTable",
            UIA_HeaderItemControlTypeId => "AXButton",
            UIA_MenuBarControlTypeId => "AXMenuBar",
            UIA_MenuControlTypeId => "AXMenu",
            UIA_MenuItemControlTypeId => "AXMenuItem",
            UIA_TabControlTypeId => "AXTabGroup",
            UIA_SliderControlTypeId => "AXSlider",
            UIA_SpinnerControlTypeId => "AXIncrementor",
            UIA_ProgressBarControlTypeId => "AXProgressIndicator",
            UIA_ScrollBarControlTypeId => "AXScrollBar",
            UIA_ToolBarControlTypeId | UIA_AppBarControlTypeId => "AXToolbar",
            UIA_ToolTipControlTypeId => "AXHelpTag",
            UIA_SeparatorControlTypeId => "AXSplitter",
            UIA_WindowControlTypeId => "AXWindow",
            _ => match (&self.0, self.is_web()) {
                (Known::Nothing, _) => "",
                // The place to write in many web apps is a plain box.
                (_, true) if self.is_writable() => match self.is_tall() {
                    true => "AXTextArea",
                    false => "AXTextField",
                },
                _ => "AXGroup",
            },
        };
        role.into()
    }

    /// A box on a page that can be written in, whatever it calls itself.
    fn is_writable(&self) -> bool {
        self.has_value()
            && !self.is_locked()
            && self.is(UIA_IsKeyboardFocusablePropertyId)
            && self.is(UIA_IsTextPatternAvailablePropertyId)
    }

    /// Something that cannot be asked any more could have been one.
    pub fn is_secret(&self) -> bool {
        match &self.0 {
            Known::Item(_) => false,
            Known::Nothing => true,
            Known::Ui(..) => self
                .get(UIA_IsPasswordPropertyId)
                .is_none_or(|v| bool::try_from(&v) != Ok(false)),
        }
    }

    /// The buttons of a title bar and of a scroll bar have the same id in every app.
    pub fn usual(&self) -> &'static str {
        match self.id().as_str() {
            "Close" => "close window",
            "Minimize" | "Minimize-Restore" => "minimize window",
            "Maximize" | "Maximize-Restore" => "full screen",
            "UpButton" | "DecrementButton" => "decrease",
            "DownButton" | "IncrementButton" => "increase",
            _ => "",
        }
    }

    pub fn frame(&self) -> Option<Rect> {
        let el = match &self.0 {
            Known::Item(i) => return i.frame(),
            Known::Ui(el, ..) => el,
            Known::Nothing => return None,
        };
        let r = rect(el)?;
        let hidden = self.is(UIA_IsOffscreenPropertyId);
        // Groups without a place of their own can still hold something that is shown.
        if r.w < 1.0 && r.h < 1.0 && !hidden {
            return None;
        }
        let holds = [
            UIA_PaneControlTypeId,
            UIA_GroupControlTypeId,
            UIA_CustomControlTypeId,
            UIA_WindowControlTypeId,
            UIA_DocumentControlTypeId,
            UIA_ListControlTypeId,
            UIA_TreeControlTypeId,
        ];
        // What was scrolled away inside its list still has a place, but is not shown. Firefox keeps the
        // pages of all its tabs in the same place, and only says there which one is shown.
        match hidden && (!holds.contains(&self.kind()) || self.is_web()) {
            true => Some(Rect::new(r.x, r.y, 0.0, 0.0)),
            false => Some(r),
        }
    }

    pub fn label(&self) -> String {
        if let Known::Item(i) = &self.0 {
            return clip(&i.title());
        }
        let name = clip(&self.name());
        match name.is_empty() {
            true => clip(&self.text(UIA_HelpTextPropertyId)),
            false => name,
        }
    }

    /// The whole text or value.
    pub fn value(&self) -> String {
        let yes = |on: bool| if on { "1" } else { "0" }.to_string();
        match self.kind() {
            _ if self.is_secret() => String::new(),
            UIA_TextControlTypeId => lines(self.name()),
            _ if self.is(UIA_IsTogglePatternAvailablePropertyId) => {
                let state = self.count(UIA_ToggleToggleStatePropertyId);
                state.map(|s| s.to_string()).unwrap_or_default()
            }
            UIA_RadioButtonControlTypeId | UIA_TabItemControlTypeId => {
                self.is_chosen().map(yes).unwrap_or_default()
            }
            UIA_SliderControlTypeId
            | UIA_SpinnerControlTypeId
            | UIA_ProgressBarControlTypeId
            | UIA_ScrollBarControlTypeId
                if self.is(UIA_IsRangeValuePatternAvailablePropertyId) =>
            {
                let value = self.number(UIA_RangeValueValuePropertyId);
                value.map(|v| v.to_string()).unwrap_or_default()
            }
            UIA_DocumentControlTypeId if self.is_web() => String::new(),
            _ if self.has_value() => {
                let own = self.text(UIA_ValueValuePropertyId);
                match own.is_empty() && self.kind() != UIA_ComboBoxControlTypeId {
                    // Some fields offer the pattern and leave it empty. The text of an empty one can be
                    // its own name.
                    true => {
                        let text = self.written().unwrap_or_default();
                        match text.trim() == self.name().trim() {
                            true => String::new(),
                            false => text,
                        }
                    }
                    false => lines(own),
                }
            }
            UIA_EditControlTypeId | UIA_DocumentControlTypeId => self.written().unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// The whole text of a document that has no value.
    fn written(&self) -> Option<String> {
        if !self.is(UIA_IsTextPatternAvailablePropertyId) {
            return None;
        }
        let whole = pattern::<IUIAutomationTextPattern>(self.ui()?, UIA_TextPatternId)?;
        let text = unsafe { whole.DocumentRange().ok()?.GetText(LONG) }.ok()?;
        Some(lines(text.to_string()))
    }

    pub fn url(&self) -> String {
        match self.role() == "AXWebArea" {
            true => self.text(UIA_ValueValuePropertyId),
            false => String::new(),
        }
    }

    /// Nothing below these is worth a trip.
    fn is_leaf(&self) -> bool {
        const PLAIN: &[UIA_CONTROLTYPE_ID] = &[
            UIA_TextControlTypeId,
            UIA_SeparatorControlTypeId,
            UIA_ScrollBarControlTypeId,
            UIA_ThumbControlTypeId,
            UIA_ProgressBarControlTypeId,
            UIA_SliderControlTypeId,
        ];
        PLAIN.contains(&self.kind())
    }

    pub fn children(&self) -> Vec<El> {
        let (el, top, ahead) = match &self.0 {
            Known::Item(i) => return i.items().into_iter().map(El::item).collect(),
            Known::Ui(el, top, below) => (el, top, below),
            Known::Nothing => return vec![],
        };
        if self.is_leaf() {
            return vec![];
        }
        let mut own = match ahead {
            Some(b) => b.get(),
            None => below(el),
        };
        // The menu bar is asked for by itself, and the menu of the title bar never.
        if top.is_some() {
            own.retain(|c| c.role() != "AXMenuBar");
        }
        if let Some(ahead) = &self.1 {
            ahead.look_below(&own);
        }
        let Some(top) = top else { return own };
        // An open menu or list is a window of its own, which lies above the window it belongs to.
        let above = popups(HWND(*top as *mut _));
        let mut all: Vec<El> = above.iter().filter_map(|w| window(*w, false)).collect();
        all.retain(|p| !own.contains(p));
        all.extend(own);
        all
    }
}

/// Windows only gives the part of a page that is shown. The whole page is longer, and begins further up
/// the further it was scrolled.
fn whole_page(el: &IUIAutomationElement, shown: Rect) -> Rect {
    let read = || {
        let scroll = pattern::<IUIAutomationScrollPattern>(el, UIA_ScrollPatternId)?;
        let place = unsafe { scroll.CurrentVerticalScrollPercent() }.ok()? / 100.0;
        let part = unsafe { scroll.CurrentVerticalViewSize() }.ok()? / 100.0;
        (place >= 0.0 && part > 0.0).then_some((place, part))
    };
    let Some((place, part)) = read() else {
        return shown;
    };
    let long = shown.h / part;
    Rect::new(shown.x, shown.y - place * (long - shown.h), shown.w, long)
}

/// Asks once more if the app was only busy for a moment. Without that, a page that is still loading looks
/// as if there is nothing on it.
fn patiently<T>(ask: impl Fn() -> windows::core::Result<T>) -> Option<T> {
    match ask() {
        Err(e) if e.code().0 as u32 == UIA_E_TIMEOUT => ask().ok(),
        answer => answer.ok(),
    }
}

/// The children of an element, with everything known about each of them.
fn below(el: &IUIAutomationElement) -> Vec<El> {
    let Some(api) = api() else { return vec![] };
    let begun = Instant::now();
    let list =
        patiently(|| unsafe { el.FindAllBuildCache(TreeScope_Children, &api.any, &api.known) });
    let took = begun.elapsed().as_millis();
    if took > 250 {
        // Not its name, because that can be something private.
        let kind = Node(Known::Ui(el.clone(), None, None), None).role();
        let id = unsafe { el.CachedAutomationId() }.unwrap_or_default();
        crate::log::write(&format!("slow: what is in {kind} {id:?} {took} ms"));
    }
    let Some(list) = list else { return vec![] };
    let count = unsafe { list.Length() }.unwrap_or(0);
    let each = (0..count).filter_map(|i| unsafe { list.GetElement(i) }.ok());
    each.map(|e| El::ui(e, None)).collect()
}

fn pattern<T: Interface>(el: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    unsafe { el.GetCurrentPatternAs::<T>(id) }.ok()
}

/// One element of another app.
#[derive(Clone)]
pub struct El(Handle);

#[derive(Clone)]
enum Handle {
    Ui(Arc<Mutex<Seen>>),
    /// An entry of a menu that Win32 draws. It can be read and chosen without opening the menu.
    Item(Item),
}

/// The element with what was last known about it, and since when.
struct Seen {
    el: IUIAutomationElement,
    at: Option<Instant>,
    /// It is this window, and brings its popups along.
    top: Option<isize>,
    /// Its children are being asked for already.
    below: Option<Arc<Below>>,
}
// An element of UI Automation may be used from any thread.
unsafe impl Send for Seen {}

impl PartialEq for El {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Handle::Item(a), Handle::Item(b)) => a == b,
            (Handle::Ui(a), Handle::Ui(b)) => {
                if Arc::ptr_eq(a, b) {
                    return true;
                }
                let (Some(a), Some(b), Some(api)) = (self.raw(), other.raw(), api()) else {
                    return false;
                };
                unsafe { api.it.CompareElements(&a, &b) }.is_ok_and(|same| same.as_bool())
            }
            _ => false,
        }
    }
}

impl El {
    /// `el` came with everything in `KNOWN`.
    fn ui(el: IUIAutomationElement, top: Option<isize>) -> Self {
        let at = Some(Instant::now());
        Self(Handle::Ui(Arc::new(Mutex::new(Seen {
            el,
            at,
            top,
            below: None,
        }))))
    }
    fn item(item: Item) -> Self {
        Self(Handle::Item(item))
    }

    fn raw(&self) -> Option<IUIAutomationElement> {
        match &self.0 {
            Handle::Ui(s) => Some(s.lock().unwrap_or_else(|e| e.into_inner()).el.clone()),
            Handle::Item(_) => None,
        }
    }

    /// What is known about it, asked again if that is older than `age`.
    fn node(&self, age: Duration) -> Node {
        let seen = match &self.0 {
            Handle::Item(i) => return Node(Known::Item(i.clone()), None),
            Handle::Ui(s) => s,
        };
        let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.at.is_none_or(|t| t.elapsed() > age) {
            let new = api().and_then(|a| unsafe { seen.el.BuildUpdatedCache(&a.known) }.ok());
            let Some(new) = new else {
                return Node(Known::Nothing, None);
            };
            (seen.el, seen.at) = (new, Some(Instant::now()));
        }
        let below = seen.below.take();
        let below = below.filter(|b| b.since.elapsed() < ONE_READING);
        Node(Known::Ui(seen.el.clone(), seen.top, below), None)
    }
    fn now(&self) -> Node {
        self.node(FRESH)
    }

    pub fn role(&self) -> String {
        self.now().role()
    }
    pub fn title(&self) -> String {
        match &self.0 {
            Handle::Item(i) => i.title(),
            Handle::Ui(_) => self.now().name(),
        }
    }
    pub fn value(&self) -> String {
        self.now().value()
    }
    pub fn url(&self) -> String {
        self.now().url()
    }
    pub fn selected_text(&self) -> String {
        let text = || {
            let range = chosen(&self.text_pattern()?)?;
            Some(unsafe { range.GetText(LONG) }.ok()?.to_string())
        };
        lines(text().unwrap_or_default())
    }
    /// Browsers pass the `id` attribute on as the id of the element.
    pub fn page_id(&self) -> String {
        self.now().id()
    }
    pub fn ids(&self) -> impl Iterator<Item = String> + '_ {
        std::iter::once_with(|| self.now().id())
    }
    pub fn is_secret(&self) -> bool {
        self.now().is_secret()
    }
    pub fn is_search(&self) -> bool {
        self.now().role() == "AXSearchField"
    }

    pub fn label(&self) -> String {
        match self.now().label() {
            l if l.is_empty() => self.beside(),
            l => l,
        }
    }
    pub fn beside(&self) -> String {
        let name = || {
            let label = unsafe { self.raw()?.CurrentLabeledBy() }.ok()?;
            Some(unsafe { label.CurrentName() }.ok()?.to_string())
        };
        clip(&name().unwrap_or_default())
    }

    pub fn frame(&self) -> Option<Rect> {
        let node = self.now();
        match &node.0 {
            Known::Ui(el, ..) if node.role() == "AXWebArea" => rect(el).map(|r| whole_page(el, r)),
            // Where it is, also when it was scrolled out of sight.
            Known::Ui(el, ..) => rect(el).filter(|r| r.w > 0.0 || r.h > 0.0),
            _ => node.frame(),
        }
    }
    pub fn children(&self) -> Vec<El> {
        self.now().children()
    }
    pub fn parent(&self) -> Option<El> {
        let (el, api) = (self.raw()?, api()?);
        let up = unsafe { api.walker.GetParentElementBuildCache(&el, &api.known) }.ok()?;
        // Everything is below the desktop, and that belongs to nobody.
        let up = El::ui(up, None);
        let desktop = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        (up.now().window() != Some(desktop)).then_some(up)
    }
    pub fn window(&self) -> Option<El> {
        window(self.top_window()?, true)
    }
    fn top_window(&self) -> Option<HWND> {
        let (el, api) = (self.raw()?, api()?);
        unsafe {
            let near = api.windows.NormalizeElement(&el).ok()?;
            let top = GetAncestor(near.CurrentNativeWindowHandle().ok()?, GA_ROOT);
            (!top.is_invalid()).then_some(top)
        }
    }
    pub fn is_enabled(&self) -> Option<bool> {
        match &self.0 {
            Handle::Item(i) => Some(i.is_enabled()),
            Handle::Ui(_) => {
                let node = self.now();
                node.ui()?;
                Some(node.is(UIA_IsEnabledPropertyId))
            }
        }
    }
    pub fn is_selected(&self) -> Option<bool> {
        let node = self.now();
        node.is_chosen().or_else(|| match node.kind() {
            UIA_MenuItemControlTypeId => node.is_open(),
            _ => None,
        })
    }

    /// Only for what does one thing when it is pressed. In a list a click chooses something, and that is
    /// not the same as the action of a row, so that is left to the mouse.
    pub fn press(&self) -> Result<(), String> {
        let el = match &self.0 {
            Handle::Item(i) => return i.press(),
            Handle::Ui(_) => self.raw().ok_or("element is gone")?,
        };
        let node = self.now();
        let done = match node.kind() {
            UIA_ButtonControlTypeId
            | UIA_HyperlinkControlTypeId
            | UIA_MenuItemControlTypeId
            | UIA_SplitButtonControlTypeId
            | UIA_CheckBoxControlTypeId
            | UIA_RadioButtonControlTypeId
            | UIA_TabItemControlTypeId => trigger(&el, &node),
            _ => None,
        };
        match done {
            None => Err("it can only be clicked".into()),
            Some(Ok(())) => Ok(()),
            Some(Err(e)) if is_busy(&e) => Ok(()),
            Some(Err(e)) => Err(e.message()),
        }
    }

    pub fn reveal(&self) -> bool {
        let Some(el) = self.raw() else { return false };
        let item = pattern::<IUIAutomationScrollItemPattern>(&el, UIA_ScrollItemPatternId);
        item.is_some_and(|i| unsafe { i.ScrollIntoView() }.is_ok())
    }
    pub fn take_focus(&self) {
        if let Some(el) = self.raw() {
            let _ = unsafe { el.SetFocus() };
        }
    }

    pub fn number(&self, which: Number) -> Option<f64> {
        let el = self.raw()?;
        let range = pattern::<IUIAutomationRangeValuePattern>(&el, UIA_RangeValuePatternId);
        let Some(range) = range else {
            return match which {
                Number::Value => self.value().trim().parse().ok(),
                _ => None,
            };
        };
        unsafe {
            match which {
                Number::Value => range.CurrentValue(),
                Number::Least => range.CurrentMinimum(),
                Number::Most => range.CurrentMaximum(),
            }
        }
        .ok()
    }
    pub fn set_number(&self, to: f64) {
        let Some(el) = self.raw() else { return };
        if let Some(r) = pattern::<IUIAutomationRangeValuePattern>(&el, UIA_RangeValuePatternId) {
            if unsafe { r.SetValue(to) }.is_ok() {
                return;
            }
        }
        self.set_text(&to.to_string());
    }
    /// One step up or down, for sliders that only move in steps.
    pub fn step(&self, up: bool) {
        let Some(el) = self.raw() else { return };
        let Some(r) = pattern::<IUIAutomationRangeValuePattern>(&el, UIA_RangeValuePatternId)
        else {
            return;
        };
        unsafe {
            let step = r.CurrentSmallChange().ok().filter(|s| *s > 0.0);
            let step = step.unwrap_or(1.0) * if up { 1.0 } else { -1.0 };
            if let Ok(now) = r.CurrentValue() {
                let _ = r.SetValue(now + step);
            }
        }
    }
    pub(super) fn set_text(&self, text: &str) -> bool {
        let field = self
            .raw()
            .and_then(|el| pattern::<IUIAutomationValuePattern>(&el, UIA_ValuePatternId));
        field.is_some_and(|f| unsafe { f.SetValue(&BSTR::from(text)) }.is_ok())
    }

    fn text_pattern(&self) -> Option<IUIAutomationTextPattern> {
        pattern(&self.raw()?, UIA_TextPatternId)
    }
    pub fn selection(&self) -> Option<Selection> {
        let text = self.text_pattern()?;
        let range = chosen(&text)?;
        let from = before(&text, &range)?;
        let own = lines(unsafe { range.GetText(LONG) }.ok()?.to_string());
        Some(Selection {
            from: from as isize,
            len: own.encode_utf16().count() as isize,
        })
    }
    pub fn select(&self, s: Selection) -> bool {
        let there = || {
            let text = self.text_pattern()?;
            let (from, len) = (usize::try_from(s.from).ok()?, usize::try_from(s.len).ok()?);
            let start = place(&text, from)?;
            let end = place(&text, from + len)?;
            unsafe {
                start
                    .MoveEndpointByRange(
                        TextPatternRangeEndpoint_End,
                        &end,
                        TextPatternRangeEndpoint_Start,
                    )
                    .ok()?;
                start.Select().ok()
            }
        };
        there().is_some() && self.selection() == Some(s)
    }

    pub fn scroll_bar(&self) -> Option<Bar> {
        let el = self.raw()?;
        let scroll = pattern::<IUIAutomationScrollPattern>(&el, UIA_ScrollPatternId)?;
        let moves = unsafe { scroll.CurrentVerticallyScrollable() }.ok()?;
        moves.as_bool().then_some(Bar(scroll))
    }

    pub fn move_to(&self, to: Point) -> bool {
        let Some(top) = self.top_window() else {
            return false;
        };
        let still = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(top, None, to.x as i32, to.y as i32, 0, 0, still) }.is_ok()
    }

    /// The window itself, if that is what it is.
    pub(super) fn handle(&self) -> Option<HWND> {
        self.now().window()
    }
}

/// The app did not answer in time, but it did get the request. That happens whenever a button opens a
/// window that waits for the user.
fn is_busy(e: &windows::core::Error) -> bool {
    const TIMEOUT: i32 = 0x8013_1505_u32 as i32;
    const CALL_FAILED: i32 = 0x8001_0105_u32 as i32;
    [TIMEOUT, CALL_FAILED].contains(&e.code().0)
}

/// Does what the element is for. `None` if it has no action.
fn trigger(el: &IUIAutomationElement, node: &Node) -> Option<windows::core::Result<()>> {
    unsafe {
        if node.is(UIA_IsInvokePatternAvailablePropertyId) {
            return Some(pattern::<IUIAutomationInvokePattern>(el, UIA_InvokePatternId)?.Invoke());
        }
        if node.is(UIA_IsTogglePatternAvailablePropertyId) {
            return Some(pattern::<IUIAutomationTogglePattern>(el, UIA_TogglePatternId)?.Toggle());
        }
        if node.is(UIA_IsSelectionItemPatternAvailablePropertyId) {
            let item =
                pattern::<IUIAutomationSelectionItemPattern>(el, UIA_SelectionItemPatternId)?;
            return Some(item.Select());
        }
        let open = node.is_open()?;
        let item = pattern::<IUIAutomationExpandCollapsePattern>(el, UIA_ExpandCollapsePatternId)?;
        Some(if open { item.Collapse() } else { item.Expand() })
    }
}

/// What is selected in that text, or the place of the text cursor.
fn chosen(text: &IUIAutomationTextPattern) -> Option<IUIAutomationTextRange> {
    unsafe { text.GetSelection().ok()?.GetElement(0) }.ok()
}

/// How much text there is before that range, in UTF-16 units with one unit per new line.
fn before(text: &IUIAutomationTextPattern, range: &IUIAutomationTextRange) -> Option<usize> {
    unsafe {
        let lead = text.DocumentRange().ok()?;
        lead.MoveEndpointByRange(
            TextPatternRangeEndpoint_End,
            range,
            TextPatternRangeEndpoint_Start,
        )
        .ok()?;
        let lead = lines(lead.GetText(LONG).ok()?.to_string());
        Some(lead.encode_utf16().count())
    }
}

/// An empty range right after that much text. Apps count letters and new lines in their own way, so
/// the place is measured and corrected.
fn place(text: &IUIAutomationTextPattern, at: usize) -> Option<IUIAutomationTextRange> {
    unsafe {
        let range = text.DocumentRange().ok()?;
        range
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                &range,
                TextPatternRangeEndpoint_Start,
            )
            .ok()?;
        let mut left = at as i32;
        for _ in 0..4 {
            if left == 0 {
                break;
            }
            range.Move(TextUnit_Character, left).ok()?;
            left = at as i32 - before(text, &range)? as i32;
        }
        (left == 0).then_some(range)
    }
}

pub struct Bar(IUIAutomationScrollPattern);

impl Bar {
    pub fn place(&self) -> Option<f64> {
        let percent = unsafe { self.0.CurrentVerticalScrollPercent() }.ok()?;
        (percent >= 0.0).then_some(percent / 100.0)
    }
}

/// The element of that window. `whole`: with the popups that lie above it.
fn window(w: HWND, whole: bool) -> Option<El> {
    if unsafe { IsHungAppWindow(w) }.as_bool() {
        return None;
    }
    let api = api()?;
    let el = patiently(|| unsafe { api.it.ElementFromHandleBuildCache(w, &api.known) })?;
    Some(El::ui(el, whole.then_some(w.0 as isize)))
}

/// The texts in a small window, to know what it says.
pub(super) fn shown(w: HWND) -> Option<Vec<El>> {
    let mut queue = vec![window(w, false)?];
    let mut out = vec![];
    while let Some(el) = queue.pop() {
        if el.role() == "AXStaticText" {
            out.push(el);
        } else if out.len() < 20 {
            queue.extend(el.children().into_iter().rev());
        }
    }
    Some(out)
}

/// A whole app. Joki itself is never read through here, because its own windows would have to answer
/// on the thread that asks.
pub struct Root {
    pid: i32,
    /// Better no answer than one that takes long.
    hurried: bool,
}

impl Root {
    pub fn of(pid: i32) -> Self {
        let own = pid == std::process::id() as i32;
        Self {
            pid: if own { 0 } else { pid },
            hurried: false,
        }
    }

    pub fn hurried(pid: i32, seconds: f32) -> Self {
        Self {
            hurried: seconds <= 0.25,
            ..Self::of(pid)
        }
    }

    /// Why nothing of this app can be read, for the user to change it. Only for one where that matters:
    /// without the address of a page, nobody knows whether Joki may look at it.
    pub fn hides(&self, _name: &str) -> Option<String> {
        None
    }

    /// Chromium only builds its elements once a screen reader seems to be there. It finds out by asking
    /// for an object with this number.
    pub fn open_up(&self, _id: &str) {
        const HONEYPOT: isize = 1;
        static ASKED: Mutex<Vec<isize>> = Mutex::new(vec![]);
        let Some(w) = front_window(self.pid) else {
            return;
        };
        if !super::screen::class(w).starts_with("Chrome_WidgetWin") {
            return;
        }
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if asked.contains(&(w.0 as isize)) {
            return;
        }
        asked.push(w.0 as isize);
        let object = windows::Win32::Foundation::LPARAM(HONEYPOT);
        for w in std::iter::once(w).chain(super::screen::inner(w, "Chrome_RenderWidgetHostHWND")) {
            let none = windows::Win32::Foundation::WPARAM(0);
            unsafe {
                SendMessageTimeoutW(w, WM_GETOBJECT, none, object, SMTO_ABORTIFHUNG, 200, None)
            };
        }
    }

    pub fn window(&self) -> Option<El> {
        let w = front_window(self.pid)?;
        if unsafe { IsHungAppWindow(w) }.as_bool() {
            return None;
        }
        let api = api()?;
        let ask = || unsafe { api.it.ElementFromHandleBuildCache(w, &api.known) };
        let el = if self.hurried {
            ask().ok()
        } else {
            patiently(ask)
        };
        Some(El::ui(el?, Some(w.0 as isize)))
    }
    pub fn main_window(&self) -> Option<El> {
        self.window()
    }

    /// The keyboard always belongs to the window in front, so an app that is not there has no focus.
    pub fn focus(&self) -> Option<El> {
        let front = unsafe { GetForegroundWindow() };
        if front.is_invalid() || pid_of(front) != self.pid {
            return None;
        }
        let api = api()?;
        let ask = || unsafe { api.it.GetFocusedElementBuildCache(&api.known) };
        let el = if self.hurried {
            ask().ok()
        } else {
            patiently(ask)
        };
        let el = El::ui(el?, None);
        // Between two windows the focus is briefly on the desktop.
        let (_, seen) = (self.pid, el.now());
        let desktop = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        (seen.window() != Some(desktop)).then_some(el)
    }

    /// The menus of Win32 can be read without opening them. Others are looked for close to the window.
    pub fn menu_bar(&self) -> Option<El> {
        let w = front_window(self.pid)?;
        if let Some(bar) = menu::bar(w) {
            return Some(El::item(bar));
        }
        // A dialog has none.
        if super::screen::class(w) == "#32770" {
            return None;
        }
        let begun = Instant::now();
        let el = window(w, false)?.raw()?;
        let is_bar = |e: &El| e.role() == "AXMenuBar" && e.now().id() != "SystemMenuBar";
        let near = below(&el);
        if let Some(bar) = near.iter().find(|e| is_bar(e)) {
            return Some(bar.clone());
        }
        // Browsers have none, and their first levels are wide. An app that is slow now is not asked more.
        let deeper = near.iter().filter(|e| !e.now().is_web()).take(6);
        let deeper = deeper.take_while(|_| begun.elapsed() < Duration::from_millis(250));
        let mut deeper = deeper.filter_map(El::raw).flat_map(|e| below(&e));
        deeper.find(|e| is_bar(e))
    }

    /// The items below a menu, or below the menu bar. A menu that is not one of Win32 has to be opened
    /// first, because its items do not exist before.
    pub fn menu_items(menu: &El) -> Vec<El> {
        let items = || {
            let all = menu.children();
            match all.as_slice() {
                [only] if only.role() == "AXMenu" => only.children(),
                _ => all,
            }
        };
        let now = items();
        let closed = menu.role() == "AXMenuItem" && menu.now().is_open() == Some(false);
        if !now.is_empty() || !closed {
            return now;
        }
        let _ = menu.press();
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_millis(600) {
            std::thread::sleep(Duration::from_millis(20));
            let now = items();
            if !now.is_empty() {
                return now;
            }
            // Some open their items in a window of its own.
            let front = unsafe { GetForegroundWindow() };
            let open = popups(front).into_iter().filter_map(|w| window(w, false));
            let open =
                open.filter(|w| ["AXMenu", "AXWindow", "AXGroup"].contains(&w.role().as_str()));
            for w in open {
                let all = w.children();
                let inner = all
                    .iter()
                    .filter(|c| c.role() == "AXMenu")
                    .flat_map(El::children);
                let all: Vec<El> = inner.chain(all.clone()).collect();
                let all: Vec<El> = all
                    .into_iter()
                    .filter(|c| c.role() == "AXMenuItem")
                    .collect();
                if !all.is_empty() {
                    return all;
                }
            }
        }
        vec![]
    }

    /// What would get a click at that place, also when it belongs to another app that lies over it.
    pub fn at(&self, p: Point) -> Option<El> {
        let at = POINT {
            x: p.x as i32,
            y: p.y as i32,
        };
        let top = unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) };
        if self.pid == 0 || top.is_invalid() || pid_of(top) == std::process::id() as i32 {
            return None;
        }
        let api = api()?;
        let hit = || {
            let el = unsafe { api.it.ElementFromPointBuildCache(at, &api.known) }.ok()?;
            Some(El::ui(el, None))
        };
        let mut found = hit()?;
        if self.hurried || !found.now().is_web() {
            return Some(found);
        }
        // Browsers answer at once with a guess: Chromium with the smallest thing that has that point, which
        // is wrong when something lies on top, and Firefox with its whole window. What is really there they
        // only find out after they were asked.
        const SAME: u32 = 3;
        let whole = |e: &El| e.role() == "AXWindow";
        let (begun, mut same) = (Instant::now(), 0);
        while same < SAME && begun.elapsed() < Duration::from_millis(500) {
            std::thread::sleep(Duration::from_millis(30));
            let next = hit()?;
            same = if next == found && !whole(&next) {
                same + 1
            } else {
                0
            };
            found = next;
        }
        Some(found)
    }
}

/// The element of that window.
pub fn window_of(p: &Pane) -> Option<El> {
    window(HWND(p.id as *mut _), false)
}

/// Brings that window in front of the others.
pub fn raise(el: &El) {
    let window = el.handle().or_else(|| el.top_window());
    if let Some(w) = window.filter(|w| bounds(*w).is_some() || !title(*w).is_empty()) {
        super::apps::to_front(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_new_line_counts_as_one() {
        assert_eq!(lines("a\r\nb\rc\nd".into()), "a\nb\nc\nd");
        assert_eq!(lines("plain".into()), "plain");
    }

    /// Reads every window that is open now, and says how long that took. Only useful on a desktop with
    /// something on it: `cargo test -- --ignored --nocapture reading`.
    #[test]
    #[ignore]
    fn reading_is_fast() {
        for pane in crate::os::screen::panes() {
            let mut times = vec![];
            let mut count = 0;
            for _ in 0..7 {
                let begun = Instant::now();
                let Some(el) = window(HWND(pane.id as *mut _), true) else {
                    continue;
                };
                let reader = Reader::new();
                let mut queue = VecDeque::from([el]);
                count = 0;
                while let Some(el) = queue.pop_front() {
                    let node = reader.read(&el);
                    if node.frame().is_none_or(|f| f.overlaps(&pane.spot)) {
                        count += 1;
                        queue.extend(node.children());
                    }
                }
                times.push(begun.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            let median = times.get(times.len() / 2);
            println!("{}: {count} elements in {median:.1?} ms", pane.app);
        }
    }

    #[test]
    fn a_dead_element_answers_with_nothing() {
        let node = Node(Known::Nothing, None);
        assert_eq!(
            (node.role(), node.label(), node.value()),
            Default::default()
        );
        assert!(node.frame().is_none() && node.children().is_empty() && node.is_secret());
    }
}

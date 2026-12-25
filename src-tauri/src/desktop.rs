//! Joki's eyes and hands: it reads the screen, touches what is on it, and checks what became of that.
//! Everything here is the same on every system, and leans on the small primitives in `os`.

use crate::os::tree::{Bar, El, Node, Reader, Root};
use crate::os::{
    about, access, apps, board, clip, eyes, input, screen, tree, Front, Installed, Mods, Number,
    Point, Rect, Stroke, Unit, Whereabouts,
};
use crate::screens::Soon;
use crate::takeover::{mark_user, user_is_moving, LAST_TARGET};
use joki_core::words::{self, Kind};
use joki_core::{t, table, tr};
use joki_core::{Action, Cancel, Desktop, Effect, Element, Focus, Observation, Pace, Press, Sight};
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

mod clipboard;
mod files;
mod hands;
mod papers;
mod reflexes;

const MAX_ELEMENTS: usize = 250;
const MAX_NODES: usize = 4000;
const WALK_BUDGET: Duration = Duration::from_millis(1200);
/// A chart, map or canvas follows the pointer once per frame and puts things where it saw it last. A press
/// in the same frame as the move lands where the pointer was before.
const NOTICED: Duration = Duration::from_millis(36);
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

/// Moves the window of the frontmost app. Used only by tests.
pub fn move_front_window(to: Point) -> bool {
    let window = apps::frontmost().and_then(|f| Root::of(f.pid).window());
    window.is_some_and(|w| w.move_to(to))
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
pub fn active_display(app: &tauri::AppHandle) -> Rect {
    use tauri::Manager;
    let at = about::pool(|| {
        let pid = apps::frontmost()?.pid;
        if pid == std::process::id() as i32 {
            // Joki's own window is queried through Tauri. Going through the tree could deadlock.
            let w = app.get_webview_window("main")?;
            if !w.is_visible().unwrap_or(false) {
                return None;
            }
            return crate::os::surface::spot(&w).map(|s| s.centre());
        }
        let root = Root::hurried(pid, 0.2);
        let window = root.window().or_else(|| root.main_window())?;
        window.frame().map(|f| f.centre())
    });
    screen::display_at(at.unwrap_or_else(input::mouse_position)).spot
}

/// Links and rows often have a name only in the text of their children.
fn label_from_children(el: &El, depth: u8) -> String {
    let mut parts = Vec::new();
    for c in el.children().iter().take(6) {
        let own = match c.role().as_str() {
            "AXStaticText" => clip(&c.value()),
            _ => c.label(),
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
fn hidden_name(el: &El, node: &Node) -> String {
    let known = node.usual();
    if !known.is_empty() {
        return known.into();
    }
    let mut ids = el.ids();
    ids.find_map(|id| joki_core::readable(&id))
        .unwrap_or_default()
}

/// Something to type in.
pub(crate) fn is_field(role: &str) -> bool {
    matches!(
        role,
        "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox"
    )
}

/// `el` is inside `outer`, or is the same element.
fn within(el: &El, outer: &El) -> bool {
    let mut up = Some(el.clone());
    for _ in 0..20 {
        let Some(x) = up else { return false };
        if x == *outer {
            return true;
        }
        up = x.parent();
    }
    false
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
    el: El,
}

static MARKED: Mutex<Vec<Marked>> = Mutex::new(vec![]);
static KEY: AtomicU64 = AtomicU64::new(1);

pub fn next_key() -> u64 {
    KEY.fetch_add(1, Ordering::SeqCst)
}

pub fn unmark() {
    MARKED.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The position of everything that is currently circled. `None` if it is not visible right now.
pub fn marks() -> Vec<(u64, Option<Spot>)> {
    let all = MARKED.lock().unwrap_or_else(|e| e.into_inner());
    if all.is_empty() {
        return vec![];
    }
    let own = std::process::id() as i32;
    let front = apps::frontmost().map_or(0, |f| f.pid);
    all.iter()
        .map(|m| {
            let here = front == m.pid || front == own;
            let place = here.then(|| m.el.frame()).flatten().filter(|f| {
                let window = m.el.window().and_then(|w| w.frame());
                window.is_none_or(|w| f.meet(&w).is_some_and(|p| p.h > 6.0))
            });
            (m.key, place.map(|r| r.spot()))
        })
        .collect()
}

/// The computer as the agent sees it: what is on the screen, and hands to work with.
pub struct Machine {
    pace: Pace,
    on_show: Box<dyn Fn(Show)>,
    targets: RefCell<Vec<El>>,
    window: RefCell<Option<Rect>>,
    page: RefCell<Option<Page>>,
    /// The app that was read last. Only this app may be touched.
    front: Cell<i32>,
    /// Elements found from the image, so they have only a position.
    spots: RefCell<HashMap<usize, Rect>>,
    /// What was just pressed directly, not with the mouse.
    pressed: RefCell<Option<El>>,
    papers: RefCell<joki_core::paper::Desk>,
    /// The last shortcut pressed, to prevent the whole document from being deleted.
    last_key: RefCell<String>,
    /// A copy of the original document before it was changed, with all the forms that only its app
    /// understands.
    original: RefCell<crate::os::Items>,
    /// In this app `shift+alt+down` stops at the end of the paragraph, not at the start of the next
    /// one.
    stops_at_end: Cell<Option<bool>>,
    /// How many times the document has been changed since this writing began. Undoing must not go
    /// further than this, because the rest belongs to the user.
    touched: Cell<u32>,
    /// Whether the app being worked on is still alive or has died by itself.
    alive: RefCell<Alive>,
    /// The model looks at the pictures itself.
    eyes: Cell<bool>,
    kept: RefCell<Option<Kept>>,
    soon: RefCell<Option<Soon>>,
    /// The last small picture of the window, and when it was taken.
    glimpse: RefCell<Option<(joki_core::Picture, Instant)>>,
}

/// The last full read, which stays true for as long as the window looks the same.
struct Kept {
    pid: i32,
    seen: Observation,
    area: Rect,
    /// How it looked just before it was read.
    picture: joki_core::Picture,
    begun: Instant,
    took: Duration,
}

/// The app in front, its window, and the little that is quick to read of it.
type Outline = (i32, Root, Option<El>, Observation);

/// The last web page found, so its address can be read again without traversing everything.
struct Page {
    pid: i32,
    title: String,
    /// Empty if the window is not a web page at all.
    area: Option<El>,
}

impl Machine {
    pub fn new(pace: Pace, on_show: impl Fn(Show) + 'static) -> Result<Self, String> {
        // Without the elements there is still the picture, as for apps that draw everything themselves.
        tree::ready().or_else(|e| match input::ready().and_then(|()| eyes::ready(false)) {
            Ok(()) => Ok(()),
            Err(_) => Err(e),
        })?;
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
            eyes: Cell::new(false),
            kept: RefCell::default(),
            soon: RefCell::default(),
            glimpse: RefCell::default(),
        })
    }

    /// If Joki's panel is in front, returns focus to the app the user was using before.
    fn target_app(&self) -> Result<Front, String> {
        let _slow = Slow("find the app", Instant::now());
        let own = std::process::id() as i32;
        for tick in 0..30 {
            match apps::frontmost() {
                Some(app) if app.pid != own => return Ok(app),
                Some(_) if tick == 0 => *IN_JOKI.lock().unwrap() = Some(Instant::now()),
                _ => {}
            }
            let last = LAST_TARGET.load(Ordering::SeqCst);
            match tick {
                0 => apps::activate(last),
                // The system may ignore the request above.
                5 => apps::insist(last)?,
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

    fn walk(&self, root: El, menu: Option<El>, area: &Rect) -> (Vec<Element>, Option<El>, bool) {
        let _slow = Slow("walk the elements", Instant::now());
        let begun = Instant::now();
        let mut queue: VecDeque<_> = VecDeque::from([root]);
        let mut out: Vec<Element> = Vec::new();
        let mut targets = Vec::new();
        let mut page = None;
        let mut seen = 0;
        let mut cut = false;
        let mut nameless = 0;
        let place = |f: Rect| f.spot().map(|v| v as i32);
        if let Some(bar) = menu {
            for item in bar.children() {
                // A newly opened app can take a long time to answer.
                if begun.elapsed() > WALK_BUDGET / 2 {
                    break;
                }
                // The menu contents are read only if the menu is open.
                if item.is_selected() == Some(true) {
                    queue.push_front(item);
                } else {
                    out.push(Element {
                        id: out.len(),
                        role: "AXMenuBarItem".into(),
                        label: item.label(),
                        ..Default::default()
                    });
                    targets.push(item);
                }
            }
        }
        let reader = Reader::new();
        while let Some(el) = queue.pop_front() {
            seen += 1;
            if seen > MAX_NODES || out.len() >= MAX_ELEMENTS || begun.elapsed() > WALK_BUDGET {
                cut = true;
                break;
            }
            let node = reader.read(&el);
            let role = node.role();
            if role == "AXWebArea" && page.is_none() && !node.url().is_empty() {
                page = Some(el.clone());
            }
            let in_menu = role.starts_with("AXMenu");
            let frame = node.frame();
            let visible = in_menu || frame.is_none_or(|f| f.overlaps(area));
            if !visible {
                continue;
            }
            let text = role == "AXStaticText";
            if text || INTERACTIVE.contains(&role.as_str()) {
                let mut name = if text {
                    clip(&node.value())
                } else {
                    node.label()
                };
                if name.is_empty() && !text {
                    name = match el.beside() {
                        n if n.is_empty() => label_from_children(&el, 2),
                        n => n,
                    };
                    // Each query makes a round trip to the app, so it is limited.
                    if name.is_empty() && role.ends_with("Button") && nameless < 30 {
                        nameless += 1;
                        name = hidden_name(&el, &node);
                    }
                }
                let value = match role.as_str() {
                    _ if text || node.is_secret() => String::new(),
                    "AXButton" | "AXLink" | "AXImage" | "AXRow" | "AXCell" => String::new(),
                    _ => clip(&node.value()),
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
    fn glide(&self, to: Point, cancel: &Cancel) -> bool {
        let from = input::mouse_position();
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let far = dx.hypot(dy);
        if far < 2.0 {
            return true;
        }
        if self.pace == Pace::Fast {
            // Straight to the destination. Joki's cursor on the screen still glides, but the work
            // does not wait for it.
            input::glide(to);
            std::thread::sleep(Duration::from_millis(3));
            return true;
        }
        let ms = match self.pace {
            Pace::Slow => (450.0 + far * 0.7).min(1500.0),
            _ => (70.0 + far * 0.12).min(190.0),
        };
        let bend = (far * 0.12).min(70.0) * if dx < 0.0 { -1.0 } else { 1.0 };
        let mut expected = from;
        // By the clock and not by a number of steps, so a busy computer does not make it slower.
        let begun = Instant::now();
        let mut t = 0.0;
        while t < 1.0 {
            std::thread::sleep(Duration::from_millis(8));
            if cancel.is_cancelled() {
                return true;
            }
            if input::mouse_position().far_from(expected) > 160.0 {
                mark_user();
                return false;
            }
            t = (begun.elapsed().as_secs_f64() * 1000.0 / ms).min(1.0);
            let k = t * t * (3.0 - 2.0 * t);
            let arc = 4.0 * k * (1.0 - k) * bend / far.max(1.0);
            let at = Point::new(from.x + dx * k + dy * arc, from.y + dy * k - dx * arc);
            input::glide(at);
            expected = at;
        }
        true
    }

    pub(crate) fn show(&self, s: Show) {
        (self.on_show)(s);
    }

    /// Moves the cursor to the element. Fails if the element has no position or the task was
    /// stopped.
    pub(crate) fn point_at(&self, el: &El, cancel: &Cancel) -> Result<Point, String> {
        let p = self.middle(el, cancel)?;
        self.go(p, cancel)
    }

    /// Where the element is clicked.
    fn middle(&self, el: &El, cancel: &Cancel) -> Result<Point, String> {
        let mut f = el.frame().ok_or("element has no position")?;
        // An element cut off at the window edge is clicked on its visible part.
        if let Some(w) = *self.window.borrow() {
            if f.meet(&w).is_none() && self.reveal(el, cancel) {
                f = el.frame().unwrap_or(f);
            }
            f = f.meet(&w).unwrap_or(f);
        }
        Ok(f.centre())
    }

    /// Asks the app to scroll until the element is visible.
    fn reveal(&self, el: &El, cancel: &Cancel) -> bool {
        let ok = el.reveal();
        if ok {
            still(el, cancel);
        }
        ok
    }

    /// The name of another element covering `el` at that point. `None` if it is safe to click, or
    /// unclear.
    fn covered(&self, el: &El, p: Point) -> Option<String> {
        let top = Root::of(self.front()).at(p)?;
        // Some apps give only the wrapper, and that is not an obstacle.
        if within(&top, el) || within(el, &top) {
            return None;
        }
        let name = top.label();
        let real = INTERACTIVE.contains(&top.role().as_str());
        (real && !name.is_empty() && name != el.label()).then_some(name)
    }

    /// Clicks with the mouse, but only if what is at that point really is the element.
    fn click_on(&self, el: &El, how: Press, cancel: &Cancel) -> Result<(), String> {
        let mut p = self.point_at(el, cancel)?;
        for turn in 0..4 {
            if self.covered(el, p).is_some() && self.reveal(el, cancel) {
                p = self.point_at(el, cancel)?;
            }
            if let Some(name) = self.covered(el, p) {
                return Err(format!("it is covered by {name:?} right now"));
            }
            // A bar that opens above a page pushes everything down, and then something else is there.
            let now = self.middle(el, cancel)?;
            if now.far_from(p) < 3.0 || turn == 3 {
                break;
            }
            still(el, cancel);
            p = self.point_at(el, cancel)?;
        }
        self.click(p, how);
        Ok(())
    }

    /// The app that was read last.
    pub(crate) fn front(&self) -> i32 {
        self.front.get()
    }

    /// The field that gets what is typed.
    fn field(&self) -> Option<El> {
        Root::of(self.front()).focus()
    }

    fn sheet(&self) -> Option<Sheet> {
        let url = self
            .page
            .borrow()
            .as_ref()
            .and_then(|p| p.area.as_ref())
            .map(El::url);
        let url = url.unwrap_or_default();
        let front = apps::frontmost().unwrap_or_default();
        match front.id.to_lowercase().as_str() {
            _ if url.contains("docs.google.com/spreadsheets") => Some(Sheet::Google),
            "com.microsoft.excel" => Some(Sheet::Excel),
            "com.apple.iwork.numbers" | "com.apple.numbers" => Some(Sheet::Numbers),
            // All its programs have one id.
            "org.libreoffice" if front.name.contains("Calc") => Some(Sheet::Office),
            _ => None,
        }
    }

    /// Selects those cells. If the app reports its selection, it is verified that this is what got
    /// selected.
    fn go_to_cells(&self, range: &str, cancel: &Cancel) -> Result<(), String> {
        match self.jump_to_cells(range, 1, cancel) {
            // A slow page gets more time.
            Err(_) if !cancel.is_cancelled() => self.jump_to_cells(range, 3, cancel),
            done => done,
        }
    }

    fn jump_to_cells(&self, range: &str, patience: u64, cancel: &Cancel) -> Result<(), String> {
        let wait = |ms: u64, enough: &dyn Fn() -> bool| {
            let begun = Instant::now();
            while !enough() {
                if begun.elapsed() > Duration::from_millis(ms * patience) || cancel.is_cancelled() {
                    return false;
                }
                pause(40, cancel);
            }
            true
        };
        self.still_front()?;
        // First leave the cell that is being edited or the box that is open.
        press("escape")?;
        pause(60 * patience, cancel);
        let cells = self.field();
        press("ctrl+g")?;
        // Before the box is open, the address would be pasted over the cells.
        if cells.is_none() {
            pause(320 * patience, cancel);
        } else if !wait(500, &|| self.field().is_some_and(|f| Some(f) != cells)) {
            return Err(format!(
                "could not select {range}, the box for it did not open"
            ));
        }
        pause(80 * patience, cancel);
        clipboard::borrow(range)?;
        press("cmd+v")?;
        pause(80 * patience, cancel);
        wait(300, &|| {
            self.field()
                .is_none_or(|f| f.value().contains(range.trim()))
        });
        press("return")?;
        pause(260, cancel);
        let flat = |s: &str| {
            let s = s.rsplit('!').next().unwrap_or(s);
            s.replace('$', "").to_uppercase()
        };
        let head = |s: &str| s.split(':').next().unwrap_or_default().to_string();
        let want = flat(range);
        // A slow page still shows the selection from before.
        let right = || {
            let Some(now) = self.name_box() else {
                return true;
            };
            // A full column is written out in full by the app, for example C1:C1000.
            let got = flat(&now);
            got == want || head(&got).starts_with(&head(&want))
        };
        if wait(800, &right) {
            return Ok(());
        }
        press("escape")?;
        let now = self.name_box().unwrap_or_default();
        Err(format!("could not select {range}, the selection is {now}"))
    }

    /// The name box in Google Sheets, holding the current selection.
    fn name_box(&self) -> Option<String> {
        let window = Root::of(self.front()).window()?;
        let begun = Instant::now();
        let mut queue = VecDeque::from([window]);
        while let Some(el) = queue.pop_front() {
            if begun.elapsed() > Duration::from_millis(500) {
                return None;
            }
            if is_field(&el.role()) && el.page_id() == "t-name-box" {
                return Some(el.value());
            }
            queue.extend(el.children());
        }
        None
    }

    /// Copies what is currently selected, then restores the user's clipboard.
    fn copied(&self, most: Duration, cancel: &Cancel) -> Result<String, String> {
        self.still_front()?;
        clipboard::borrow("")?;
        let before = board::count();
        press("cmd+c")?;
        let begun = Instant::now();
        while board::count() == before {
            if begun.elapsed() > most || cancel.is_cancelled() {
                clipboard::give_back();
                return Err("nothing was copied, maybe nothing is selected".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(60));
        let text = board::text();
        clipboard::take_over();
        clipboard::give_back();
        Ok(text.unwrap_or_default())
    }

    fn read_cells(
        &self,
        range: &str,
        cancel: &Cancel,
    ) -> Result<(table::Rows, (usize, usize)), String> {
        const NONE: &str = "no spreadsheet is in front. Open it first, or use `read`";
        let kind = self.sheet().ok_or(NONE)?;
        if kind == Sheet::Office {
            return crate::scripts::read_office(range, cancel);
        }
        let first = range.split(':').next().unwrap_or_default();
        let mut start = table::cell(first).unwrap_or((1, 1));
        if !range.trim().is_empty() && kind == Sheet::Numbers {
            return Err("in Numbers read the whole table, or use `run` with AppleScript".into());
        }
        let copy = |most: u64| {
            if range.trim().is_empty() {
                // Select everything that has contents, starting from the top left corner.
                if kind != Sheet::Numbers {
                    self.go_to_cells("A1", cancel)?;
                }
                press("cmd+a")?;
                pause(200, cancel);
            } else {
                self.go_to_cells(range, cancel)?;
            }
            self.copied(Duration::from_millis(most), cancel)
        };
        // A page that has only just opened does not hear the first keys. Or it is still in the box for the
        // address, and then that address is what gets copied.
        let typed = match range.trim() {
            "" => "A1",
            r => r,
        };
        let tried = copy(1500);
        let early = tried.as_deref().map_or(true, |t| {
            t.trim().is_empty() || t.trim().eq_ignore_ascii_case(typed)
        });
        let text = match early && !cancel.is_cancelled() {
            true => {
                pause(500, cancel);
                copy(3000)?
            }
            false => tried?,
        };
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
        if kind == Sheet::Office {
            let got = crate::scripts::write_office(start, rows, cancel)?;
            return Ok(checked(&table::span(at, rows), rows, &got, at));
        }
        let sheet = start
            .rsplit_once('!')
            .map(|(s, _)| format!("{s}!"))
            .unwrap_or_default();
        self.go_to_cells(start, cancel)?;
        clipboard::borrow(&table::join(rows))?;
        press("cmd+v")?;
        // A large table needs time to be calculated.
        pause(500 + 2 * rows.len().min(500) as u64, cancel);
        let area = format!("{sheet}{}", table::span(at, rows));
        self.go_to_cells(&area, cancel)?;
        let got = table::parse(&self.copied(Duration::from_secs(3), cancel)?);
        press("escape")?;
        Ok(checked(&area, rows, &got, at))
    }

    /// If the app draws its own contents, the text and icons are found from the image and added to
    /// the element list, complete with numbers that can be clicked.
    fn read_picture(&self, pid: i32, area: &Rect, obs: &mut Observation, screenshot: bool) {
        const TEXTS: usize = 260;
        const ICONS: usize = 80;
        obs.area = Some(area.spot().map(|v| v as i32));
        if self.eyes.get() || obs.elements.len() >= 8 && !obs.is_drawn() {
            return;
        }
        let Some((id, _)) = crate::screens::window_at(pid, Some(area)) else {
            return;
        };
        let known: Vec<Rect> = obs
            .elements
            .iter()
            .filter_map(|e| e.at)
            // A wrapper as big as the window does not mean its contents are already known.
            .filter(|a| f64::from(a[2]) * f64::from(a[3]) < area.w * area.h / 4.0)
            .map(|a| {
                let [x, y, w, h] = a.map(f64::from);
                Rect::new(x, y, w, h)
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
        let mut add = |role: &str, label: String, r: Rect| {
            let id = obs.elements.len();
            obs.elements.push(Element {
                id,
                role: role.into(),
                label: clip(&label),
                value: String::new(),
                at: Some(r.spot().map(|v| v as i32)),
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
    fn seen(&self, id: usize) -> Option<Point> {
        self.spots.borrow().get(&id).map(Rect::centre)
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
        let near = el.and_then(El::frame).filter(|f| f.h > 1.0);
        if let (Some(el), Some(_)) = (el, near) {
            MARKED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Marked {
                    key,
                    pid: self.front(),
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
            near: near.map(|r| r.spot()),
            window: self.window.borrow().map(|r| r.spot()),
            blocks: blocks.collect(),
            ..Default::default()
        }
    }

    /// The app that was read earlier is still in front. A notification or a call can barge in at
    /// any time.
    pub(crate) fn still_front(&self) -> Result<(), String> {
        match apps::frontmost() {
            Some(f) if self.front() != 0 && f.pid != self.front() => Err(format!(
                "{} came to the front, so nothing was touched",
                f.name
            )),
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

    fn go(&self, p: Point, cancel: &Cancel) -> Result<Point, String> {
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

    fn click(&self, p: Point, how: Press) {
        let right = how == Press::Right;
        mouse(Stroke::Move, p, right, 0);
        std::thread::sleep(NOTICED);
        let count = match how {
            Press::Double => 2,
            Press::Triple => 3,
            _ => 1,
        };
        self.show(Show::Click { x: p.x, y: p.y });
        for n in 1..=count {
            mouse(Stroke::Down, p, right, n);
            mouse(Stroke::Up, p, right, n);
        }
    }

    fn drag(&self, from: Point, to: Point, cancel: &Cancel) {
        mouse(Stroke::Move, from, false, 0);
        std::thread::sleep(NOTICED);
        mouse(Stroke::Down, from, false, 1);
        // Many apps only treat this as a drag after it is held briefly and moved slightly.
        std::thread::sleep(Duration::from_millis(60));
        let far = to.far_from(from).max(1.0);
        let along = |t: f64| {
            let at = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            mouse(Stroke::Drag, at, false, 1);
        };
        for px in [3.0, 7.0, 12.0] {
            along((px / far).min(1.0));
        }
        // By the clock, but never in a few big leaps that an app would not take for a drag.
        const LEAST: f64 = 10.0;
        let ms = if self.pace == Pace::Fast { 100.0 } else { 190.0 };
        let begun = Instant::now();
        let mut n = 0.0;
        loop {
            // The button is still released even if it is stopped midway.
            if cancel.is_cancelled() {
                break;
            }
            n += 1.0;
            let t = (begun.elapsed().as_secs_f64() * 1000.0 / ms).min(n / LEAST).min(1.0);
            along(t);
            if t >= 1.0 {
                break;
            }
        }
        // The drop target needs time to realize something is coming.
        for nudge in [1.0, 0.0, -1.0, 0.0] {
            if !cancel.is_cancelled() {
                mouse(Stroke::Drag, Point::new(to.x + nudge, to.y), false, 1);
                std::thread::sleep(Duration::from_millis(28));
            }
        }
        mouse(Stroke::Up, input::mouse_position(), false, 1);
    }

    /// Stays still for a moment, so that a menu or tooltip has time to appear.
    fn linger(&self, p: Point, cancel: &Cancel) {
        for nudge in [1.0, 0.0] {
            mouse(Stroke::Move, Point::new(p.x + nudge, p.y), false, 0);
        }
        pause(300, cancel);
    }

    /// Scrolled a little at a time so it is smooth and can be stopped midway.
    fn wheel(&self, unit: Unit, dy: i32, dx: i32, step: i32, cancel: &Cancel) {
        let (mut dy, mut dx) = (dy, dx);
        while (dy, dx) != (0, 0) && !cancel.is_cancelled() {
            let (y, x) = (dy.clamp(-step, step), dx.clamp(-step, step));
            input::wheel(unit, y, x);
            (dy, dx) = (dy - y, dx - x);
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    /// Scrolls, then measures how far the contents actually moved.
    fn scroll(&self, lines: i32, across: i32, at: Point, cancel: &Cancel) -> String {
        let (dy, dx) = (lines.clamp(-200, 200), across.clamp(-200, 200));
        self.show(Show::Scroll { dx, dy });
        let ruler = self.ruler(at);
        // Far or near takes almost the same time.
        let step = (dy.abs().max(dx.abs()) / 24).max(3);
        self.wheel(Unit::Line, dy, dx, step, cancel);
        let window = self.window.borrow().map_or(0.0, |w| w.h);
        match ruler {
            Some(r) if dy != 0 => r.report(window, cancel),
            _ => String::new(),
        }
    }

    /// A web page is the most reliable reference. In other apps, whatever is under the cursor.
    fn ruler(&self, p: Point) -> Option<Ruler> {
        let page = self.page.borrow().as_ref().and_then(|p| p.area.clone());
        page.map(Ruler::on).or_else(|| Ruler::at(p))
    }

    /// The element with that text anywhere in the window, including ones that are not visible yet.
    fn find(&self, text: &str) -> Option<El> {
        let want = text.trim().to_lowercase();
        let window = Root::of(apps::frontmost()?.pid).window()?;
        let begun = Instant::now();
        let reader = Reader::new();
        let mut queue = VecDeque::from([window]);
        let mut close: Option<(usize, El)> = None;
        for _ in 0..MAX_NODES {
            let Some(el) = queue.pop_front().filter(|_| begun.elapsed() < WALK_BUDGET) else {
                break;
            };
            let node = reader.read(&el);
            let said = match node.role().as_str() {
                "AXStaticText" => node.value(),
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
        let top = area.y + (area.h * 0.16).min(140.0);
        let bottom = area.bottom() - 60.0;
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
                .and_then(|el| Some((el.frame()?, el)))
                .filter(|(f, _)| f.h > 0.0);
            if let Some((f, el)) = found {
                let y = f.y + f.h.min(80.0) / 2.0;
                if (top..=bottom).contains(&y) {
                    return Ok(format!("{text:?} is on screen now"));
                }
                if !asked_nicely {
                    // Many apps can jump straight to the element.
                    asked_nicely = true;
                    el.reveal();
                    pause(60, cancel);
                    continue;
                }
                let need = y - (top + bottom) / 2.0;
                let ask = (need / gain).clamp(-6000.0, 6000.0);
                self.show(Show::Scroll {
                    dx: 0,
                    dy: ask.signum() as i32,
                });
                let from = el.frame().map_or(f.y, |f| f.y);
                self.wheel(Unit::Pixel, ask as i32, 0, 240, cancel);
                starts(&el, from, cancel);
                still(&el, cancel);
                let moved = y - el.frame().map_or(y, |f| f.y + f.h.min(80.0) / 2.0);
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
            let page = area.h * 0.8 * if down { 1.0 } else { -1.0 };
            self.show(Show::Scroll {
                dx: 0,
                dy: page as i32,
            });
            self.wheel(Unit::Pixel, page as i32, 0, 240, cancel);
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
        let front = apps::frontmost().ok_or("no active app")?;
        let bar = Root::of(front.pid).menu_bar();
        let mut here = bar.ok_or("this app has no menu bar")?;
        let same = |s: &str| {
            let s = s.trim().trim_end_matches(['…', '.']).to_lowercase();
            s.trim().to_string()
        };
        let parts: Vec<&str> = path.split(['>', '→']).map(str::trim).collect();
        for part in &parts {
            let items = Root::menu_items(&here);
            let next = items.iter().find(|i| same(&i.title()) == same(part));
            let Some(next) = next else {
                let names: Vec<String> = items
                    .iter()
                    .map(|i| clip(&i.title()))
                    .filter(|n| !n.is_empty())
                    .take(40)
                    .collect();
                return Err(format!("no {part:?} here, there is: {}", names.join(", ")));
            };
            here = next.clone();
        }
        if here.is_enabled() == Some(false) {
            return Err("that menu item is greyed out right now".into());
        }
        match here.press() {
            Ok(()) => Ok(String::new()),
            Err(e) => Err(format!("the menu item did not respond ({e})")),
        }
    }

    fn set_value(&self, el: &El, value: f64) -> Result<String, String> {
        let reads = || el.number(Number::Value);
        let old = reads().ok_or("this element has no number to set")?;
        let least = el.number(Number::Least).unwrap_or(f64::MIN);
        let most = el.number(Number::Most).unwrap_or(f64::MAX);
        let goal = value.clamp(least, most);
        // A page answers when it gets to it, which on a busy computer takes a while.
        let after = |was: f64| {
            let begun = Instant::now();
            loop {
                let now = reads().unwrap_or(was);
                if (now - was).abs() > 1e-6 || begun.elapsed() > Duration::from_millis(500) {
                    return now;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        if (goal - old).abs() < 1e-6 {
            return Ok(format!("it was at {old} already"));
        }
        el.set_number(goal);
        let mut now = after(old);
        // Some sliders can only be moved one step at a time.
        for _ in 0..200 {
            let left = goal - now;
            if left.abs() < 1e-6 {
                break;
            }
            el.step(left > 0.0);
            let next = after(now);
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
    fn focus(&self, el: &El, cancel: &Cancel) -> Result<(), String> {
        self.point_at(el, cancel)?;
        if el.is_secret() {
            return Err("that is a password field".into());
        }
        // What is trusted is the app's answer about which field is active. The field itself often
        // already claims to be active when it is not, and the typing lands in the previous field.
        let state = || {
            let Some(f) = self.field() else {
                return Aim::Unsure;
            };
            let field = is_field(&f.role());
            let inside = |a: Rect, b: Rect| {
                let p = a.centre();
                (b.x..=b.right()).contains(&p.x) && (b.y..=b.bottom()).contains(&p.y)
            };
            let near = || {
                let both = f.frame().zip(el.frame());
                both.is_some_and(|(a, b)| inside(a, b) || inside(b, a))
            };
            match field {
                _ if f == *el => Aim::Here,
                true if near() => Aim::Here,
                true => Aim::Other(f.label()),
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
        el.take_focus();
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
        // A click on a word can put the cursor into the field next to it.
        if self.field().is_some_and(|f| f.is_secret()) {
            return Err("that is a password field".into());
        }
        if cancel.is_cancelled() {
            return Err("stopped by the user".into());
        }
        let body = text.trim_end_matches(['\n', '\r']);
        if wipe {
            let now = self.field().map(|f| f.value());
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
            effect = about::pool(|| self.paste(body, wipe))?;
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
    /// knows the document changed. Setting the text of an element does not do that, so the text
    /// could be lost.
    fn paste(&self, text: &str, wiped: bool) -> Result<Effect, String> {
        // The field is looked up again each time, because a new window can appear midway.
        let value = || {
            // Web editors tend to leave invisible characters in their empty fields.
            let text = self.field()?.value();
            let hollow = text
                .chars()
                .all(|c| c.is_whitespace() || "\u{200b}\u{feff}\u{2060}\u{200c}".contains(c));
            Some(if hollow { String::new() } else { text })
        };
        let plain = self.field().is_none_or(|f| is_field(&f.role()));
        let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let want = flat(text);
        let before = value();
        // A canvas has no field to read back. One that looks at every picture sees there what became of the
        // text, so it is enough to know that something did. To recognise the text takes seconds.
        let mute = before.as_ref().is_none_or(|b| !plain && b.is_empty());
        let calm = (mute && self.eyes.get()).then(|| self.scene()).flatten();
        let stirs = |most: u64| {
            let begun = Instant::now();
            let stirs = || match (&calm, self.scene()) {
                (Some(old), Some(now)) => !now.same(old),
                _ => false,
            };
            while !stirs() {
                if begun.elapsed() > Duration::from_millis(most) {
                    return Landed::Unknown;
                }
                std::thread::sleep(Duration::from_millis(12));
            }
            Landed::Moved
        };
        // A field that cannot be read back is checked visually, in the field's own area when its
        // position is known. Secret fields are never looked at.
        let look = {
            let field = self.field();
            let secret = field.as_ref().is_some_and(El::is_secret);
            let own = field.filter(|_| plain).and_then(|f| f.frame());
            let own = own.filter(|f| f.w > 24.0 && f.h > 8.0);
            let short = text.chars().count() <= 300 && !text.contains(['\t', '\n']);
            (short && !secret && calm.is_none())
                .then(|| own.or(*self.window.borrow()))
                .flatten()
        };
        let sightings = || {
            let words = crate::sight::words(self.front(), look.as_ref()?)?;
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
        clipboard::borrow(text)?;
        let slow = Slow("paste text", Instant::now());
        press("cmd+v")?;
        let mut landed = match calm.is_some() {
            true => stirs(400),
            false => verdict(2000),
        };
        drop(slow);
        if calm.is_some() && matches!(landed, Landed::Unknown) && text.len() <= 300 {
            // Some apps refuse pasting.
            clipboard::blank();
            self.still_front()?;
            input::write(text);
            landed = stirs(400);
        }
        if matches!(landed, Landed::Unknown) {
            match visible() {
                Some(true) => landed = Landed::Seen,
                // Some apps refuse pasting, for example because their Paste menu is custom-built.
                Some(false) => {
                    landed = verdict(900);
                    if matches!(landed, Landed::Unknown | Landed::No) && visible() == Some(false) {
                        clipboard::blank();
                        self.still_front()?;
                        input::write(text);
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
                input::write(text);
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
            Landed::Moved => Ok(Effect::unsure("")),
            Landed::Unknown if calm.is_some() => Ok(Effect::unsure(
                "but NOTHING changed on screen. Check what has the focus before typing again",
            )),
            Landed::Unknown if already.is_some() => Ok(Effect::unsure(
                "but the text is not visible on screen. Check what has the focus before typing again",
            )),
            Landed::Unknown => Ok(Effect::unsure("this field cannot be read back")),
            Landed::No => Err("the field did not take the text".into()),
        }
    }

    /// Maps 0..1000 in the active window to screen coordinates.
    fn at(&self, x: f64, y: f64) -> Option<Point> {
        let a = (*self.window.borrow())?;
        Some(Point {
            x: a.x + a.w * x.clamp(0.0, 1000.0) / 1000.0,
            y: a.y + a.h * y.clamp(0.0, 1000.0) / 1000.0,
        })
    }

    /// Waits until the app and its focus stop changing.
    fn settle(&self, least: u64, most: u64, cancel: &Cancel) {
        let _slow = Slow("wait for the app to settle", Instant::now());
        let begun = Instant::now();
        pause(least, cancel);
        let glance = || {
            let pid = apps::frontmost()?.pid;
            let root = Root::hurried(pid, 0.2);
            let window = root.window()?;
            let focus = root.focus();
            Some((
                pid,
                window.title(),
                window.children().len(),
                focus.map(|f| (f.role(), f.title())),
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

/// What became of cells that were filled.
fn checked(area: &str, want: &[Vec<String>], got: &table::Rows, at: (usize, usize)) -> Effect {
    let wrong = table::differences(want, got, at);
    if wrong.is_empty() {
        return Effect::sure(format!("{area} is filled and checked"));
    }
    let some: Vec<String> = wrong.iter().take(12).cloned().collect();
    let some = some.join("; ");
    Effect::unsure(format!("but {} cells are not right: {some}", wrong.len()))
}

/// A spreadsheet whose way of use is already known.
#[derive(Clone, Copy, PartialEq)]
enum Sheet {
    Google,
    Excel,
    Numbers,
    Office,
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
    /// Cannot be read back, but the picture changed.
    Moved,
    No,
    Unknown,
}

/// Scroll gauge: the element under the cursor and all its parents, plus their scroll bar if there
/// is one.
struct Ruler {
    marks: Vec<(El, f64)>,
    bar: Option<Bar>,
}

impl Ruler {
    fn at(p: Point) -> Option<Self> {
        Root::of(apps::frontmost()?.pid).at(p).map(Self::on)
    }

    fn on(first: El) -> Self {
        let mut up = Some(first);
        let mut marks = vec![];
        let mut bar = None;
        for step in 0..30 {
            let Some(el) = up else { break };
            bar = el.scroll_bar();
            // On the Mac a page lies in something that scrolls. Elsewhere it scrolls by itself, and says
            // where its top is.
            if bar.is_some() && (step > 0 || el.role() != "AXWebArea") {
                break;
            }
            up = el.parent();
            if let Some(f) = el.frame() {
                marks.push((el, f.y));
            }
            if bar.is_some() {
                break;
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
        if let Some((el, y)) = self.marks.last() {
            starts(el, *y, cancel);
            still(el, cancel);
        }
        let shift = |(el, y): &(El, f64)| Some(y - el.frame()?.y);
        let shifts = self.marks.iter().filter_map(shift);
        shifts.fold(0.0, |a, b| if b.abs() > a.abs() { b } else { a })
    }

    fn report(&self, window: f64, cancel: &Cancel) -> String {
        let moved = self.moved(cancel);
        let place = self.bar.as_ref().and_then(Bar::place);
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

/// Waits until the element starts to move. On the Mac the content moves along with the wheel, elsewhere
/// apps glide there and need a moment to begin.
fn starts(el: &El, from: f64, cancel: &Cancel) {
    const MOST: u64 = if cfg!(target_os = "macos") { 0 } else { 120 };
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_millis(MOST) && !cancel.is_cancelled() {
        if el.frame().is_some_and(|f| (f.y - from).abs() > 1.0) {
            break;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Waits until the element stops moving.
pub(crate) fn still(el: &El, cancel: &Cancel) {
    // An app that glides only says every other frame where it is.
    const CALM: u32 = if cfg!(target_os = "macos") { 2 } else { 5 };
    let y = || el.frame().map(|f| f.y);
    let begun = Instant::now();
    let mut last = y();
    let mut same = 0;
    while same < CALM && begun.elapsed() < Duration::from_millis(450) && !cancel.is_cancelled() {
        std::thread::sleep(Duration::from_millis(14));
        let now = y();
        same = if now == last { same + 1 } else { 0 };
        last = now;
    }
}

/// One event with no key held, and a moment for the app to notice it.
fn mouse(stroke: Stroke, p: Point, right: bool, clicks: i64) {
    input::mouse(stroke, p, right, clicks, Mods::NONE);
    std::thread::sleep(Duration::from_millis(6));
}

/// Where the cursor goes when typing: near the start of the active field.
fn focus_spot() -> Option<Point> {
    let f = Root::of(apps::frontmost()?.pid).focus()?.frame()?;
    (f.w > 1.0).then(|| Point {
        x: f.x + (f.w / 2.0).min(46.0),
        y: f.y + (f.h / 2.0).min(34.0),
    })
}

fn pretty_keys(keys: &str) -> String {
    let keys = joki_core::normalize_keys(keys);
    if joki_core::system() != joki_core::System::Mac {
        return spelled_keys(&keys);
    }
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

/// The way a keyboard for Windows or Linux writes them.
fn spelled_keys(keys: &str) -> String {
    let parts = keys.split('+').map(|k| match k {
        "cmd" => "Ctrl".into(),
        "win" => match joki_core::system() {
            joki_core::System::Windows => "Win".into(),
            _ => "Super".into(),
        },
        "shift" => "Shift".into(),
        "alt" => "Alt".into(),
        "return" => "Enter".into(),
        "delete" => "Backspace".into(),
        "forwarddelete" => "Del".into(),
        "escape" => "Esc".into(),
        "tab" => "Tab".into(),
        "space" => t("Spasi", "Space").into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        k => k.to_uppercase(),
    });
    parts.collect::<Vec<String>>().join(" + ")
}

/// Names of the apps that are currently open.
pub fn open_apps() -> Vec<String> {
    apps::running().into_iter().map(|a| a.name).collect()
}

/// Every name an app can be called by: the one that is displayed, and the one of its file. They can
/// differ, so both are matched.
fn called(all: &[Installed]) -> Vec<String> {
    let mut names: Vec<String> = all.iter().map(|a| a.name.clone()).collect();
    names.extend(all.iter().map(|a| {
        let stem = a.path.file_stem().unwrap_or_default();
        stem.to_string_lossy().into_owned()
    }));
    names
}

/// The app whose name matches best, and its location.
fn app_called(name: &str) -> Option<(String, PathBuf)> {
    let apps = apps::installed();
    let i = joki_core::find_app(name, &called(&apps))?;
    let a = apps.get(i % apps.len())?;
    Some((a.name.clone(), a.path.clone()))
}

/// Opens an app from the spoken name, then waits until it is actually in front.
fn open_app(name: &str, cancel: &Cancel) -> Result<String, String> {
    let apps = apps::installed();
    let mut names = called(&apps);
    let Some(i) = joki_core::find_app(name, &names) else {
        names.sort();
        names.dedup();
        return Err(format!(
            "no app called {name:?} on {}. Closest ones: {}",
            joki_core::system().words("this Mac"),
            joki_core::similar(name, &names, 8).join(", ")
        ));
    };
    let Installed { name: shown, path } = &apps[i % apps.len()];
    let bridged = joki_core::tongue(shown) == joki_core::Tongue::Python;
    match bridged && !crate::scripts::blender_is_open() {
        true => crate::scripts::start_blender(path)?,
        false => apps::open(path, None)?,
    }
    match in_front(path, cancel) {
        true => Ok(format!("{shown} is in front")),
        false => Err(format!("{shown} was opened but did not come to the front")),
    }
}

/// Opens an address, then waits until the app that handles it is in front.
fn open_url(url: &str, cancel: &Cancel) -> Result<String, String> {
    let Some(app) = apps::open_url(url)? else {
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
    let tracker = apps::Tracker::new(path);
    let begun = Instant::now();
    let mut ready: Option<Instant> = None;
    let mut pushed = 0;
    let mut tick = 0u32;
    while !cancel.is_cancelled() {
        tick += 1;
        // The frontmost app is checked continuously, the rest only occasionally.
        if let Some(pid) = tracker.front() {
            // If the Joki window happens to appear, the work still returns to this app.
            LAST_TARGET.store(pid, Ordering::SeqCst);
            return true;
        }
        let now = match tick.is_multiple_of(10) {
            true => tracker.whereabouts(),
            false => Whereabouts::Starting,
        };
        match now {
            Whereabouts::Behind(pid) => {
                let waited = ready.get_or_insert_with(Instant::now).elapsed();
                if waited > Duration::from_secs(7) {
                    return false;
                }
                if waited > Duration::from_millis(400 + 900 * pushed) {
                    pushed += 1;
                    // The system may ignore the first one. Opening it again is almost always obeyed.
                    match pushed % 2 {
                        1 => apps::raise(pid),
                        _ => drop(apps::open(path, None)),
                    }
                }
            }
            Whereabouts::Starting if begun.elapsed() > Duration::from_secs(75) => return false,
            Whereabouts::Away if begun.elapsed() > Duration::from_secs(12) => return false,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    false
}

/// Screenshot of a single window, so that other apps on the screen are not sent along.
fn window_shot(pid: i32, area: &Rect) -> Result<String, String> {
    eyes::ready(true)?;
    match crate::sight::plain(pid, area) {
        Some(shot) => Ok(shot),
        None => eyes::window_at(pid, area),
    }
}

/// Presses a shortcut, written with the names that Joki uses inside: `cmd` is the main modifier of
/// the system.
pub(crate) fn press(keys: &str) -> Result<(), String> {
    let mut parts: Vec<&str> = keys.split('+').collect();
    let key = parts.pop().unwrap_or_default();
    parts.sort_unstable();
    // The Windows key is the only modifier that does something on its own.
    let alone = key == "win";
    if !input::knows(key) || Mods::is_modifier(key) && !alone {
        return Err(format!("unknown key {key:?}"));
    }
    if let Some(m) = parts
        .iter()
        .find(|m| !Mods::is_modifier(m) || !input::knows(m))
    {
        return Err(format!("unknown modifier {m:?}"));
    }
    // Exactly like a real keyboard: shift and its siblings are pressed first, and released
    // afterwards. If they were only flagged on the letter, some apps would think the key is still
    // held down.
    let mut held = Mods::default();
    for m in &parts {
        held.set(m, true);
        input::key(m, true, held);
    }
    for down in [true, false] {
        let mut now = held;
        if alone {
            now.win = down;
        }
        input::key(key, down, now);
        std::thread::sleep(Duration::from_millis(5));
    }
    for m in parts.iter().rev() {
        held.set(m, false);
        input::key(m, false, held);
    }
    Ok(())
}

pub(crate) fn pause(ms: u64, cancel: &Cancel) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end && !cancel.is_cancelled() {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Finds one element inside `root`, shallowest first.
pub(crate) fn seek(root: &El, most: usize, is: impl Fn(&El) -> bool) -> Option<El> {
    let begun = Instant::now();
    let mut queue: VecDeque<_> = root.children().into();
    let mut seen = 0;
    while let Some(el) = queue.pop_front() {
        seen += 1;
        if seen > most || begun.elapsed() > Duration::from_millis(1500) {
            return None;
        }
        if is(&el) {
            return Some(el);
        }
        queue.extend(el.children());
    }
    None
}

/// Waits until there is an answer.
pub(crate) fn until<T>(ms: u64, cancel: &Cancel, f: impl Fn() -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if Instant::now() > end || cancel.is_cancelled() {
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

impl Machine {
    /// The active app, window and field. The element and the address are not filled in yet.
    fn outline(&self) -> Result<Outline, String> {
        let app = self.target_app()?;
        self.front.set(app.pid);
        let root = Root::hurried(app.pid, 0.3);
        root.open_up(&app.id);
        if let Some(why) = root.hides(&app.name) {
            return Err(why);
        }
        let window = root.window().or_else(|| root.main_window());
        let mut obs = Observation {
            app: app.name,
            bundle_id: app.id,
            ..Default::default()
        };

        if let Some(f) = root.focus() {
            let secure = f.is_secret();
            let role = match f.is_search() {
                true => "AXSearchField".to_string(),
                false => f.role(),
            };
            let value = if secure { String::new() } else { f.value() };
            if !secure {
                obs.selected = f.selected_text().trim().chars().take(2000).collect();
            }
            obs.focus = Some(Focus {
                role,
                label: f.label(),
                value,
                secure,
            });
        }

        *self.window.borrow_mut() = None;
        if let Some(w) = &window {
            obs.window = clip(&w.title());
            // A newly opened app sometimes cannot answer yet. Treat the window as not existing yet.
            *self.window.borrow_mut() = w.frame();
        }
        Ok((app.pid, root, window, obs))
    }
}

/// All the text inside that element, in reading order.
fn read_all(root: El, most: usize) -> String {
    let reader = Reader::new();
    let begun = Instant::now();
    let mut stack = vec![root];
    let mut out = String::new();
    // The order is the same as the reading order on screen.
    while let Some(el) = stack.pop() {
        if out.len() > most || begun.elapsed() > Duration::from_secs(2) {
            out.push_str("\n(cut off here)");
            break;
        }
        let node = reader.read(&el);
        let role = node.role();
        if node.is_secret() || role == "AXMenuBar" {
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
            let (name, value) = (node.label(), node.value());
            if !name.is_empty() || !value.trim().is_empty() {
                out.push_str(&format!("{name}: {}\n", value.trim()));
            }
            continue;
        }
        if matches!(role.as_str(), "AXStaticText" | "AXTextArea") {
            let text = node.value();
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

impl Machine {
    /// Remembers the app being worked on, so that a sudden death is noticed.
    fn watch_over(&self, action: &Action) {
        let mut a = self.alive.borrow_mut();
        let quits = |s: &str| {
            let s = s.to_lowercase();
            ["quit", "keluar", "tutup", "kill", "terminate"]
                .iter()
                .any(|w| s.contains(w))
                || words::said(&s).has(Kind::Quit)
        };
        a.meant = match action {
            Action::PressKey { keys, .. } => {
                ["cmd+q", "alt+f4"].contains(&joki_core::normalize_keys(keys).as_str())
            }
            Action::Menu { path } => quits(path),
            Action::Run { code, .. } => quits(code),
            Action::ClickText { label, .. } => quits(label),
            _ => a.meant && matches!(action, Action::Wait { .. }),
        };
        if let Some(f) = apps::frontmost().filter(|f| f.pid != std::process::id() as i32) {
            a.app = Some((f.pid, f.name));
        }
    }

    /// Apps that died suddenly. Repeating the same step would only kill them again, so the model
    /// must know.
    fn fallen(&self) -> Vec<String> {
        let mut a = self.alive.borrow_mut();
        let Some((pid, name)) = a.app.clone() else {
            return vec![];
        };
        if apps::is_alive(pid) {
            return vec![];
        }
        a.app = None;
        if a.meant || !apps::crashed(pid) {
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

/// Needs the mouse or the keyboard.
fn by_hand(action: &Action) -> bool {
    matches!(
        action,
        Action::Click { .. }
            | Action::ClickAt { .. }
            | Action::Hover { .. }
            | Action::HoverAt { .. }
            | Action::Drag { .. }
            | Action::TypeText { .. }
            | Action::PressKey { .. }
            | Action::Scroll { .. }
            | Action::ScrollTo { .. }
            | Action::SetValue { .. }
            | Action::GiveFiles { .. }
            | Action::Reflex { .. }
            | Action::Gesture { .. }
            | Action::Draw { .. }
            | Action::ReadDocument { .. }
            | Action::WriteDocument { .. }
            | Action::ReadCells { .. }
            | Action::WriteCells { .. }
    )
}

impl Machine {
    /// Reads every element. `picture`: how the window looks right now, if that is known already.
    fn read_all(
        &self,
        (pid, root, window, mut obs): Outline,
        screenshot: bool,
        picture: Option<joki_core::Picture>,
    ) -> Result<Observation, String> {
        *self.kept.borrow_mut() = None;
        let look = || self.eyes.get().then(|| self.scene()).flatten();
        let picture = picture.or_else(look);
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
        // Not checked on the Mac yet.
        let browses = !cfg!(target_os = "macos") && crate::screens::browses(&obs.app);
        let Some(window) = window else {
            if browses {
                obs.veil();
            } else {
                self.read_picture(pid, &area, &mut obs, screenshot);
            }
            return Ok(obs);
        };
        let begun = Instant::now();
        let mut page;
        loop {
            (obs.elements, page, obs.cut) = self.walk(window.clone(), root.menu_bar(), &area);
            // One that has just begun to load a page shows its tabs, or its own name in the title, before it
            // says which page that is. Its dialogs show neither.
            let has_tabs = obs.elements.iter().any(|e| e.role == "AXRadioButton");
            let named = obs.window.is_empty() || crate::screens::browses(&obs.window);
            if page.is_some() || !browses || !(has_tabs || named) {
                break;
            }
            if begun.elapsed() > Duration::from_millis(1200) {
                obs.veil();
                return Ok(obs);
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        obs.url = page.as_ref().map(El::url);
        obs.running = open_apps();
        *self.page.borrow_mut() = Some(Page {
            pid,
            title: obs.window.clone(),
            area: page,
        });
        self.read_picture(pid, &area, &mut obs, screenshot);
        *self.kept.borrow_mut() = picture.map(|picture| Kept {
            pid,
            seen: obs.clone(),
            area,
            picture,
            begun,
            took: begun.elapsed(),
        });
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

    /// Whether everything that was read before is still so. Leaves out what cannot be seen, such as the
    /// address and what is selected, unless that is asked for again here.
    fn holds(&self, k: &Kept, pid: i32, now: &Observation, picture: &joki_core::Picture) -> bool {
        let old = &k.seen;
        let page = self.page.borrow();
        let url = page.as_ref().and_then(|p| p.area.as_ref()).map(El::url);
        k.begun.elapsed() < Duration::from_secs(8)
            && k.pid == pid
            && *self.window.borrow() == Some(k.area)
            && (&old.bundle_id, &old.window, &old.selected) == (&now.bundle_id, &now.window, &now.selected)
            && old.focus == now.focus
            && old.url == url
            && picture.same(&k.picture)
    }
}

impl Desktop for Machine {
    fn observe(&self, screenshot: bool) -> Result<Observation, String> {
        let _slow = Slow("read screen", Instant::now());
        self.read_all(self.outline()?, screenshot, None)
    }

    fn observe_if_moved(&self) -> Result<Observation, String> {
        let _slow = Slow("read screen", Instant::now());
        let outline = self.outline()?;
        let picture = self.eyes.get().then(|| self.scene()).flatten();
        let kept = self.kept.borrow();
        if let (Some(k), Some(p)) = (&*kept, &picture) {
            if self.holds(k, outline.0, &outline.3, p) {
                return Ok(k.seen.clone());
            }
        }
        drop(kept);
        self.read_all(outline, false, picture)
    }

    fn read_ahead(&self) {
        // One that takes longer than the thinking would only be in the way.
        let slow = self.kept.borrow().as_ref().is_some_and(|k| k.took > Duration::from_millis(600));
        if self.eyes.get() && !slow {
            let _ = self.observe(false);
        }
    }

    fn pictured(&self) -> Option<(joki_core::Picture, Instant)> {
        let kept = self.kept.borrow();
        kept.as_ref().map(|k| (k.picture.clone(), k.begun))
    }

    fn give_eyes(&self, has: bool) {
        self.eyes.set(has);
    }

    fn photograph(&self, seen: &mut Observation) -> Result<(), String> {
        let _slow = Slow("photograph the window", Instant::now());
        let Some(area) = *self.window.borrow() else {
            return Ok(());
        };
        // What else is on the screen comes right after this.
        self.soon.replace(Some(Soon::begin(Some(area))));
        // A newly opened app often cannot be photographed yet. That is no reason to stop.
        for wait in [0, 250, 600] {
            std::thread::sleep(Duration::from_millis(wait));
            match window_shot(self.front(), &area) {
                Ok(s) => {
                    seen.screenshot = Some(s);
                    seen.blur = None;
                    break;
                }
                Err(e) => seen.blur = Some(e),
            }
        }
        // Whether a page may be seen depends on its address, so it must still be the same one.
        let page = self.page.borrow().as_ref().and_then(|p| p.area.as_ref()).map(El::url);
        if page.is_some_and(|now| seen.url.as_ref() != Some(&now)) {
            *seen = self.observe(false)?;
            seen.blur = Some("the page was just changing".into());
        }
        Ok(())
    }

    fn closer(&self, area: [f64; 4]) -> Result<String, String> {
        let [x1, y1, x2, y2] = area;
        let from = self.at(x1.min(x2), y1.min(y2)).ok_or("no active window")?;
        let to = self.at(x1.max(x2), y1.max(y2)).ok_or("no active window")?;
        let (w, h) = (to.x - from.x, to.y - from.y);
        if w < 12.0 || h < 12.0 {
            return Err("that part is too small".into());
        }
        crate::sight::closer(self.front(), &Rect::new(from.x, from.y, w, h))
    }

    fn reads(&self, text: &str) -> bool {
        let Some(area) = *self.window.borrow() else {
            return false;
        };
        let want = text.trim().to_lowercase();
        let all = crate::sight::words(self.front(), &area).unwrap_or_default();
        !want.is_empty() && all.join(" ").to_lowercase().contains(&want)
    }

    fn find_drawn(&self, text: &str) -> Option<(f64, f64)> {
        let _slow = Slow("find words in the picture", Instant::now());
        let area = (*self.window.borrow())?;
        let [x, y, w, h] = crate::sight::place_of(self.front(), &area, text)?;
        Some(((x + w / 2.0) * 1000.0, (y + h / 2.0) * 1000.0))
    }

    fn text_at(&self, x: f64, y: f64) -> Option<String> {
        let p = self.at(x, y)?;
        let near = Rect::new(p.x - 80.0, p.y - 16.0, 160.0, 32.0);
        let near = near.meet(&(*self.window.borrow())?)?;
        crate::sight::words(self.front(), &near).map(|w| w.join(" "))
    }

    fn glance(&self) -> Result<Observation, String> {
        let (pid, _, _, mut obs) = self.outline()?;
        // The page address decides whether it may be touched, so when in doubt everything is read
        // again.
        let known = match &*self.page.borrow() {
            Some(p) if p.pid == pid && p.title == obs.window => match &p.area {
                None => true,
                Some(area) => {
                    obs.url = Some(area.url()).filter(|u| !u.is_empty());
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
        self.glimpse.take();
        let _slow = Slow(action.kind(), Instant::now());
        if matches!(action, Action::TypeText { .. } | Action::PressKey { .. }) {
            self.yield_mouse(cancel);
        }
        self.pressed.borrow_mut().take();
        if by_hand(action) {
            input::ready()?;
        }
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
                let plain = *how == Press::Left && !is_field(&el.role());
                // A button off screen can still be pressed directly.
                let p = match self.point_at(el, cancel) {
                    Err(e) if cancel.is_cancelled() => return Err(e),
                    p => p,
                };
                self.still_front()?;
                let pressed = plain && el.press().is_ok();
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
                    wipe |= el.is_search() && !el.value().is_empty();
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
                    press(&now)?;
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
                    spot: r.spot(),
                });
                effect = Effect::sure("it is circled on screen");
            }
            Action::Mark { id, label } => {
                let targets = self.targets.borrow();
                let el = targets.get(*id).ok_or("element is gone")?;
                let area = *self.window.borrow();
                let hidden = |f: &Rect| area.is_some_and(|a| f.meet(&a).is_none());
                if el.frame().is_none_or(|f| hidden(&f)) {
                    self.reveal(el, cancel);
                }
                let f = el.frame().ok_or("element has no position")?;
                let key = next_key();
                MARKED
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(Marked {
                        key,
                        pid: self.front(),
                        el: el.clone(),
                    });
                self.show(Show::Mark {
                    key,
                    label: label.clone(),
                    spot: f.spot(),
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
                // The system may ask first the first time Joki commands that app, and only the user may
                // give the answer.
                let stuck = |t: Duration| {
                    scripted && t > Duration::from_secs(4) && access::permission_asked()
                };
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
                    crate::jobs::Now::Later if access::permission_asked() => {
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
                    self.seen(*id)
                        .or_else(|| Some(self.targets.borrow().get(*id)?.frame()?.centre()))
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
            Action::Volume { to } => about::volume(to)?,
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
            // What a press did is waited for when it is checked.
            Action::Click { .. } | Action::Menu { .. } if self.eyes.get() => {}
            // Before the next picture everything has to stand still anyway. Until the next step one frame
            // is enough, and one that needs a field waits for it.
            _ if self.eyes.get() => pause(20, cancel),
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
        about::pool(|| {
            let mut h = DefaultHasher::new();
            let Some(Front { pid, .. }) = apps::frontmost() else {
                return 0;
            };
            pid.hash(&mut h);
            let root = Root::hurried(pid, 0.1);
            if let Some(w) = root.window() {
                w.title().hash(&mut h);
                w.children().len().hash(&mut h);
            }
            if let Some(f) = root.focus() {
                (f.role(), f.title(), f.value()).hash(&mut h);
            }
            // A web page has its own title, and its height changes as its content grows.
            if let Some(page) = self.page.borrow().as_ref().and_then(|p| p.area.as_ref()) {
                page.url().hash(&mut h);
                let tall = page.frame().map(|f| (f.y as i64, f.h as i64));
                tall.hash(&mut h);
            }
            h.finish()
        })
    }

    fn face(&self) -> u64 {
        self.scene().map_or(0, |p| p.print())
    }

    fn scene(&self) -> Option<joki_core::Picture> {
        // Two that ask right after each other get the same one. Whoever waits for something to move asks
        // less often than this.
        const SAME: Duration = Duration::from_millis(9);
        let last = self.glimpse.borrow();
        if let Some((p, _)) = last.as_ref().filter(|(_, at)| at.elapsed() < SAME) {
            return Some(p.clone());
        }
        drop(last);
        let area = *self.window.borrow();
        let pid = self.front();
        let (id, r) = crate::screens::window_at(pid, area.as_ref())?;
        let now = about::pool(|| crate::sight::scene(id, pid, &r))?;
        self.glimpse.replace(Some((now.clone(), Instant::now())));
        Some(now)
    }

    fn around(&self) -> joki_core::Around {
        let _slow = Slow("look at another screen", Instant::now());
        let active = *self.window.borrow();
        let begun = self.soon.take().filter(|s| s.is_for(active));
        begun.unwrap_or_else(|| Soon::begin(active)).get()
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

    fn sights(&self, known: &[usize], private: &dyn Fn(&str, &str) -> bool) -> Vec<Sight> {
        let _slow = Slow("photograph the screens", Instant::now());
        let all = crate::screens::photos(*self.window.borrow(), known, private);
        let each = all.into_iter().filter_map(|(screen, photo)| {
            Some(Sight {
                screen,
                picture: photo.jpeg()?,
            })
        });
        each.collect()
    }

    fn read_page(&self, other: Option<usize>) -> Result<String, String> {
        const MOST: usize = 24_000;
        if let Some(id) = other {
            return match crate::screens::own_text(id) {
                Some(text) => Ok(text),
                None => Ok(read_all(crate::screens::root(id)?, MOST)),
            };
        }
        let (_, root, window, _) = self.outline()?;
        // A text document keeps all its content in a single field.
        let field = root.focus().filter(|f| !f.is_secret());
        let typed = field.map(|f| f.value()).unwrap_or_default();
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
                seen.or_else(|| self.targets.borrow().get(*id).and_then(El::frame))
            }
            Action::ClickAt { x, y, .. }
            | Action::HoverAt { x, y }
            | Action::Drag { x1: x, y1: y, .. } => self
                .at(*x, *y)
                .map(|p| Rect::new(p.x - 14.0, p.y - 14.0, 28.0, 28.0)),
            _ => None,
        };
        if let Some(r) = rect {
            self.show(Show::Target {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            });
        }
    }

    fn label_at(&self, x: f64, y: f64) -> Option<String> {
        let p = self.at(x, y)?;
        let el = Root::of(self.front()).at(p)?;
        // Anything larger is a part of the page and not a button, so its name says nothing about what
        // lies at this point.
        if el.frame().is_some_and(|f| f.w > 640.0 || f.h > 200.0) {
            return None;
        }
        let own = el.label();
        Some(if own.is_empty() {
            label_from_children(&el, 1)
        } else {
            own
        })
    }
}

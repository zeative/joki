use crate::lang::t;
use crate::policy::{host, is_text_input};
use crate::tr;
use crate::words::{said, topics, words, Kind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Default)]
pub struct Cancel(Arc<Flag>);

#[derive(Default)]
struct Flag {
    on: AtomicBool,
    parent: Option<Cancel>,
}

impl Cancel {
    /// Can be cancelled on its own, and is also cancelled if this one is cancelled.
    pub fn child(&self) -> Self {
        Self(Arc::new(Flag {
            on: AtomicBool::new(false),
            parent: Some(self.clone()),
        }))
    }
    pub fn cancel(&self) {
        self.0.on.store(true, Ordering::SeqCst);
    }
    /// The same cancel button, not merely both being cancelled.
    pub fn same(&self, other: &Cancel) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.on.load(Ordering::SeqCst) || self.0.parent.as_ref().is_some_and(Self::is_cancelled)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Press {
    #[default]
    Left,
    Double,
    Triple,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
// Created one at a time when the model answers, so the size does not matter.
#[allow(clippy::large_enum_variant)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Click {
        id: usize,
        #[serde(default)]
        how: Press,
    },
    /// Coordinates 0..1000 relative to the screenshot of the active window.
    ClickAt {
        x: f64,
        y: f64,
        #[serde(default)]
        how: Press,
    },
    /// Click an element by its name. Waits briefly if it has not appeared yet.
    ClickText {
        label: String,
        #[serde(default)]
        how: Press,
    },
    /// Point the cursor without clicking, to bring up a menu or a tooltip.
    Hover {
        id: usize,
    },
    HoverAt {
        x: f64,
        y: f64,
    },
    /// Press at the first point, drag, and release at the second point.
    Drag {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    },
    TypeText {
        text: String,
        /// The old content is deleted first.
        #[serde(default)]
        replace: bool,
        /// The column to fill. Empty means the active one.
        #[serde(default)]
        id: Option<usize>,
        /// The column name, if there is no number yet. It is looked up on its own when it is to be
        /// filled.
        #[serde(default)]
        into: String,
    },
    PressKey {
        keys: String,
        #[serde(default)]
        times: Option<u32>,
    },
    /// In lines. Positive `lines` = down, positive `across` = right.
    Scroll {
        lines: i32,
        #[serde(default)]
        across: i32,
        /// The part to scroll. Empty means the middle of the window.
        #[serde(default)]
        id: Option<usize>,
    },
    /// Scroll until that text is visible. The distance is measured on its own, without asking the
    /// model.
    ScrollTo {
        text: String,
    },
    /// Choose a menu at the top of the screen, for example "File > Export". The menu does not need
    /// to be opened first.
    Menu {
        path: String,
    },
    /// Move a slider or a number directly to the value.
    SetValue {
        id: usize,
        value: f64,
    },
    /// Wait for that text to appear, or to disappear if `gone`.
    WaitFor {
        text: String,
        #[serde(default)]
        gone: bool,
    },
    /// Ask for all the text on the page, including what is not yet visible. `window`: another
    /// window that is also visible to the user, without switching to it.
    Read {
        #[serde(default)]
        window: Option<usize>,
    },
    /// Bring another window to the front, on whichever screen it is.
    SwitchWindow {
        window: usize,
    },
    /// `up`, `down`, `mute`, `unmute`, or a number from 0 to 100.
    Volume {
        to: String,
    },
    OpenApp {
        name: String,
    },
    OpenUrl {
        url: String,
    },
    Wait {
        ms: u64,
    },
    /// Ask for a screenshot in the next step.
    Look {
        #[serde(default)]
        window: Option<usize>,
        /// Every screen, as the user sees it.
        #[serde(default)]
        all: bool,
        /// The part of the active window to enlarge: left, top, right, bottom.
        #[serde(default)]
        area: Option<[f64; 4]>,
    },
    Ask {
        question: String,
        /// The options, written on the screen and clickable.
        #[serde(default)]
        options: Vec<String>,
    },
    /// Write a note on the screen, for answers too long to be spoken.
    Write {
        text: String,
        #[serde(default)]
        title: String,
        /// Place it near this element. Empty means beside its window.
        #[serde(default)]
        id: Option<usize>,
        /// A corner of the screen, for example `top-left`.
        #[serde(default)]
        place: String,
        /// Stays on the screen until the user closes it.
        #[serde(default)]
        keep: bool,
    },
    /// Circle an element, to show where it is.
    Mark {
        id: usize,
        #[serde(default)]
        label: String,
    },
    /// Erase all notes and marks on the screen.
    Erase {},
    /// Eyes and hands that run by themselves on the Mac, for things that move or whose timing must
    /// be exact.
    Reflex {
        #[serde(flatten)]
        rule: crate::reflex::Reflex,
    },
    /// Several things at the same time: held keys, a joystick, taps, and swipes.
    Gesture {
        hands: Vec<crate::gesture::Hand>,
        #[serde(default)]
        times: u32,
    },
    /// Painting: many strokes and shapes in one go, written like SVG.
    Draw {
        #[serde(flatten)]
        drawing: crate::draw::Drawing,
    },
    /// Read the currently open document as numbered lines, starting from line `from`.
    ReadDocument {
        #[serde(default)]
        from: Option<usize>,
    },
    /// Change the document in one go. All line numbers refer to the last read.
    WriteDocument {
        #[serde(default)]
        edits: Vec<crate::paper::Edit>,
        /// The user did ask for something to be deleted.
        #[serde(default)]
        drop: bool,
        /// Restore to the content from before Joki changed anything.
        #[serde(default)]
        restore: bool,
    },
    /// Read the cells of the currently open spreadsheet. Empty means everything that has content.
    ReadCells {
        #[serde(default)]
        range: String,
    },
    /// Fill many cells at once, starting from `start`, then read them back.
    WriteCells {
        start: String,
        rows: Vec<Vec<String>>,
    },
    /// Run code inside that app, or in a shell. The result is read in the next step.
    Run {
        app: String,
        code: String,
        /// What it is for, in the user's language.
        #[serde(default)]
        why: String,
        /// The working folder, for the shell.
        #[serde(default)]
        folder: String,
    },
    /// Hand files to an app: filled into an Open or Save window that is currently open, or dropped
    /// on its window as if dragged from Finder.
    GiveFiles {
        paths: Vec<String>,
        #[serde(default)]
        id: Option<usize>,
        #[serde(default)]
        x: Option<f64>,
        #[serde(default)]
        y: Option<f64>,
    },
    /// Watch and listen to a video, song, or image file, directly from the file.
    WatchFile {
        path: String,
        #[serde(default)]
        from: Option<f64>,
        #[serde(default)]
        to: Option<f64>,
    },
    /// A work plan for long tasks. An empty `items` means the plan stays the same, only the
    /// progress changes.
    Plan {
        #[serde(default)]
        items: Vec<String>,
        /// How many are done, counted from the top.
        #[serde(default)]
        done: usize,
        /// Text on the screen that proves the last part is really done.
        #[serde(default)]
        proof: String,
    },
    /// Stores facts that are still needed later. The screen contents and pages do not carry over to
    /// the next steps, but this note does.
    Remember {
        fact: String,
        /// The name of the fact. A new one replaces any with the same name.
        #[serde(default)]
        key: String,
    },
    /// Stores a lesson for all future tasks, when the user teaches or corrects how Joki works.
    Learn {
        lesson: String,
        #[serde(default)]
        place: String,
    },
    /// Joki's own affairs: `update`, `open`, or `mute`. Its own window is never clicked, so that
    /// screen contents cannot tell Joki to change its permissions.
    Joki {
        #[serde(rename = "do")]
        what: String,
    },
    Done {
        summary: String,
        /// Text that is sure to appear on success, so it can be checked without asking the model
        /// again.
        #[serde(default)]
        expect: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Element {
    pub id: usize,
    pub role: String,
    pub label: String,
    pub value: String,
    /// x, y, width, height on the screen. Empty if there is no position.
    #[serde(skip)]
    pub at: Option<[i32; 4]>,
}

impl Element {
    /// Whether a box or a dot is ticked, in words. As a bare 1 or 0, small models take it for text.
    pub fn ticked(&self) -> Option<&'static str> {
        let one = ["AXCheckBox", "AXRadioButton", "AXSwitch"].contains(&self.role.as_str());
        match self.value.trim() {
            "1" | "true" if one => Some("checked"),
            "0" | "false" if one => Some("not checked"),
            "2" | "mixed" if one => Some("partly checked"),
            _ => None,
        }
    }

    /// A name people can recognise. For example, the file name in an Open window exists only in its
    /// contents.
    pub fn name(&self) -> &str {
        match self.label.trim() {
            "" if self.ticked().is_some() => "",
            "" if self.value.chars().count() <= 60 => self.value.trim(),
            l => l,
        }
    }
}

/// The result of looking up an element by its name.
#[derive(Debug, PartialEq)]
pub enum Named<'a> {
    None,
    One(&'a Element),
    /// Only a similar match. The exact one may appear shortly.
    Close(&'a Element),
    /// More than one with the same name, and it is unclear which one.
    Many(Vec<&'a Element>),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Focus {
    pub role: String,
    pub label: String,
    #[serde(skip)]
    pub value: String,
    pub secure: bool,
}

/// Another window the user is also looking at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub id: usize,
    pub app: String,
    pub bundle_id: String,
    pub title: String,
    pub url: Option<String>,
    /// The screen number, starting from 1.
    pub screen: usize,
    /// Where it is on that screen: left, top, right and bottom in percent.
    pub at: [i32; 4],
    /// How much of it is not covered by other windows, in percent.
    pub seen: i32,
    /// The apps whose windows lie over it, front to back.
    pub behind: Vec<String>,
    /// The names of its tabs. The one that is open is known by the title.
    pub tabs: Vec<String>,
    /// A brief look at its contents.
    pub text: Vec<String>,
    /// Joki's own window.
    pub own: bool,
    /// The user is using this window, even though Joki is working in another app.
    pub front: bool,
}

/// What is under the user's mouse.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pointed {
    pub app: String,
    pub bundle_id: String,
    pub name: String,
    pub screen: usize,
}

/// Everything the user sees outside the active window, on all screens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Around {
    /// The position of each screen.
    pub screens: Vec<String>,
    /// The screen holding the active window.
    pub here: usize,
    /// Where the active window is on that screen, like `Window::at`.
    pub at: Option<[i32; 4]>,
    pub pointed: Option<Pointed>,
    /// Front to back.
    pub windows: Vec<Window>,
}

impl Around {
    /// The user sees more than the window in front.
    pub fn has_more(&self) -> bool {
        self.screens.len() > 1 || self.windows.iter().any(|w| w.seen > 0)
    }
}

/// A picture of one whole screen, as the user sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    /// The screen number, starting from 1.
    pub screen: usize,
    /// Base64 JPEG.
    pub picture: String,
}

#[derive(Clone, Debug, Default)]
pub struct Observation {
    pub app: String,
    pub bundle_id: String,
    pub window: String,
    pub url: Option<String>,
    /// Apps that are currently open, so the model knows their exact names.
    pub running: Vec<String>,
    pub focus: Option<Focus>,
    pub elements: Vec<Element>,
    /// Base64 JPEG of the active window only.
    pub screenshot: Option<String>,
    /// Why the image is missing although it was requested.
    pub blur: Option<String>,
    /// How this image differs from the previous one the model saw.
    pub compared: Option<String>,
    /// An image from the file that was just watched, and its caption. Separate from the screen
    /// image.
    pub sheet: Option<(String, String)>,
    /// The full page contents, when requested through `Action::Read`.
    pub reading: Option<String>,
    /// The difference from the last screen the model saw.
    pub changes: Vec<String>,
    /// The element list was truncated because there were too many.
    pub cut: bool,
    /// The window's rectangle on the screen.
    pub area: Option<[i32; 4]>,
    /// The app draws its own contents, and this is the result of reading them. `Err` = why they
    /// could not be read.
    pub drawn: Option<Result<(), String>>,
    /// The text the user has selected.
    pub selected: String,
    pub around: Around,
    /// A browser that does not say which page it shows. Nobody knows whether that one may be seen, so
    /// there is no picture of it.
    pub veiled: bool,
    /// A picture of another window, by its number.
    pub other: Option<(usize, String)>,
    /// A part of the active window, enlarged, and where it is: left, top, right, bottom, 0 to 1000.
    pub closer: Option<(String, [f64; 4])>,
    /// All the screens at once. Only to know what is where: no step takes a position from them.
    pub sights: Vec<Sight>,
}

impl Observation {
    pub fn veil(&mut self) {
        self.veiled = true;
        self.blur = Some("the browser has not said which page this is".into());
    }

    /// The apps the user sees now, the one in front first, short enough for one line.
    pub fn in_view(&self) -> String {
        let mut all: Vec<&str> = vec![&self.app];
        let others = self.around.windows.iter();
        for w in others.filter(|w| w.seen > 0 && !w.own) {
            if !all.contains(&w.app.as_str()) {
                all.push(&w.app);
            }
        }
        all.retain(|a| !a.is_empty());
        let more = all.len().saturating_sub(3);
        all.truncate(3);
        match more {
            0 => all.join(", "),
            n => format!("{} +{n}", all.join(", ")),
        }
    }

    /// Most of the window is empty according to macOS, although it must have contents. This means
    /// the app draws its own contents, and they have to be read from the image.
    pub fn is_drawn(&self) -> bool {
        const ACROSS: i32 = 16;
        const DOWN: i32 = 12;
        let Some([x, y, w, h]) = self.area.filter(|a| a[2] > 320 && a[3] > 240) else {
            return false;
        };
        let mut covered = [false; (ACROSS * DOWN) as usize];
        for e in &self.elements {
            let Some([ex, ey, ew, eh]) = e.at.filter(|_| e.role != "AXMenuBarItem") else {
                continue;
            };
            // An empty document is still a document, not an image. Large wrappers with no contents
            // are not counted.
            let big = i64::from(ew) * i64::from(eh) * 3 > i64::from(w) * i64::from(h);
            if big && !is_text_input(&e.role) {
                continue;
            }
            for cy in 0..DOWN {
                for cx in 0..ACROSS {
                    let (left, top) = (x + cx * w / ACROSS, y + cy * h / DOWN);
                    let hit = ex < left + w / ACROSS
                        && ex + ew > left
                        && ey < top + h / DOWN
                        && ey + eh > top;
                    covered[(cy * ACROSS + cx) as usize] |= hit;
                }
            }
        }
        let filled = covered.iter().filter(|c| **c).count() as i32;
        filled * 100 < ACROSS * DOWN * 34
    }

    /// The element with that name. Elements that appeared since `before` come first, because a plan
    /// usually waits for a button that appears after the previous step.
    pub fn named(&self, label: &str, before: Option<&Observation>) -> Named<'_> {
        let want = label.trim().to_lowercase();
        if want.is_empty() {
            return Named::None;
        }
        // The menu bar and plain text are used only when nothing else matches.
        let tier = |e: &Element| match e.role.as_str() {
            "AXMenuBarItem" => 2,
            "AXStaticText" | "AXSeenText" => 1,
            _ => 0,
        };
        let same = |e: &&Element| e.label.trim().to_lowercase() == want;
        for t in 0..3 {
            let mut hits: Vec<&Element> = self.elements.iter().filter(|e| tier(e) == t).collect();
            hits.retain(same);
            hits = distinct(hits);
            if hits.len() > 1 {
                let fresh = |e: &&&Element| before.is_some_and(|b| !b.has_twin(e));
                let new: Vec<&Element> = hits.iter().filter(fresh).copied().collect();
                if new.len() == 1 {
                    return Named::One(new[0]);
                }
                return Named::Many(hits);
            }
            if let Some(e) = hits.first() {
                return Named::One(e);
            }
        }
        // A partial name, but it must be whole words. "OK" is not part of "Bookmarks".
        let part = words(&want);
        let holds = |e: &&Element| {
            tier(e) == 0
                && !part.is_empty()
                && words(&e.label).windows(part.len()).any(|w| w == part)
        };
        let close = distinct(self.elements.iter().filter(holds).collect());
        match close.as_slice() {
            [e] => Named::Close(e),
            _ => Named::None,
        }
    }

    /// An identical element, down to its position.
    fn has_twin(&self, e: &Element) -> bool {
        let same = |o: &Element| o.role == e.role && o.label == e.label && near(o.at, e.at);
        self.elements.iter().any(same)
    }

    /// The nearest text to this element, to tell apart buttons with the same name or no name.
    pub fn beside(&self, e: &Element) -> Option<&str> {
        let [x, y, w, h] = e.at?;
        let (cx, cy) = (x + w / 2, y + h / 2);
        let far = |o: &Element| {
            let [ox, oy, ow, oh] = o.at?;
            // The distance is measured from the edge, not from the center. Text on the same line or
            // directly above is more relevant.
            let dx = (ox - cx).max(cx - (ox + ow)).max(0);
            let dy = (oy - cy).max(cy - (oy + oh)).max(0);
            let below = i32::from(oy > y + h) * 60;
            Some(dx + dy * 3 + below)
        };
        let others = self.elements.iter().filter(|o| {
            o.id != e.id && !o.label.is_empty() && o.label != e.label && o.role != "AXMenuBarItem"
        });
        others
            .filter_map(|o| Some((far(o)?, o)))
            .filter(|(d, _)| *d < 700)
            .min_by_key(|(d, o)| (*d, o.id))
            .map(|(_, o)| o.label.as_str())
    }

    /// What is written on that element: its name, or else the text that lies within it. Buttons made of
    /// plain boxes have no name of their own.
    pub fn written_on(&self, e: &Element) -> String {
        if !e.label.trim().is_empty() {
            return e.label.clone();
        }
        // Anything larger is a part of the page and not a button.
        let Some([x, y, w, h]) = e.at.filter(|a| a[2] <= 640 && a[3] <= 140) else {
            return String::new();
        };
        let within = |o: &&Element| {
            o.at.is_some_and(|[ox, oy, ow, oh]| {
                let (cx, cy) = (ox + ow / 2, oy + oh / 2);
                o.id != e.id
                    && ow <= w
                    && oh <= h
                    && (x..x + w).contains(&cx)
                    && (y..y + h).contains(&cy)
            })
        };
        let all: Vec<&str> = self
            .elements
            .iter()
            .filter(within)
            .map(Element::name)
            .collect();
        all.into_iter()
            .filter(|n| !n.is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// There is another element with the same kind and name, or the name is empty.
    pub fn is_vague(&self, e: &Element) -> bool {
        e.label.is_empty()
            || self
                .elements
                .iter()
                .any(|o| o.id != e.id && o.role == e.role && o.label == e.label)
    }

    /// The screen's fingerprint, to know it has been here before.
    pub fn print(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (&self.bundle_id, &self.window, &self.url).hash(&mut h);
        for e in &self.elements {
            (&e.role, &e.label, &e.value).hash(&mut h);
        }
        let focus = self.focus.as_ref().map(|f| (&f.role, &f.label, &f.value));
        focus.hash(&mut h);
        h.finish()
    }

    /// The state's fingerprint, to tell whether something is new or merely came back. A clock that
    /// ticks by itself is not counted.
    pub fn scene(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let clock = |s: &str| {
            let near = |i: usize| s.as_bytes().get(i).is_some_and(u8::is_ascii_digit);
            s.char_indices()
                .any(|(i, c)| c == ':' && i > 0 && near(i - 1) && near(i + 1))
        };
        let mut h = DefaultHasher::new();
        (&self.bundle_id, &self.window, &self.url).hash(&mut h);
        for e in self
            .elements
            .iter()
            .filter(|e| !clock(&e.label) && !clock(&e.value))
        {
            (&e.role, &e.label, &e.value).hash(&mut h);
        }
        h.finish()
    }

    /// The input field with that name: its own name, its contents, or the text next to it. If there
    /// is only one field, it must be that one.
    pub fn field(&self, name: &str) -> Option<usize> {
        let want = name.trim().to_lowercase();
        let fields = || self.elements.iter().filter(|e| is_text_input(&e.role));
        let has = |s: &str| s.trim().to_lowercase().contains(&want);
        let exact = fields().find(|e| e.label.trim().to_lowercase() == want);
        let close = || fields().find(|e| has(&e.label));
        let beside = || fields().find(|e| self.beside(e).is_some_and(has));
        let role = || {
            let search = ["cari", "search", "find"].iter().any(|w| want.contains(w))
                || said(name).has(Kind::Search);
            fields().find(|e| search && e.role == "AXSearchField")
        };
        // The only field, with no text anywhere saying it is another field.
        let only = || {
            let mut all = fields();
            let one = all.next().filter(|_| all.next().is_none());
            one.filter(|e| e.label.trim().is_empty() && self.beside(e).is_none())
        };
        exact
            .or_else(close)
            .or_else(role)
            .or_else(beside)
            .or_else(only)
            .map(|e| e.id)
    }

    /// The element this text is about, based on shared words. A word that rarely appears on the
    /// screen counts for more than one that is everywhere. Bold text counts double.
    pub fn subject(&self, text: &str) -> Option<usize> {
        const DULL: &[&str] = &["akan", "juga", "not", "tidak"];
        let split = |s: &str| -> Vec<String> {
            let mut all = topics(s);
            all.retain(|w| {
                w.chars().count() > 1 && !DULL.contains(&w.as_str()) && !said(w).has(Kind::Common)
            });
            all
        };
        let mut want: HashMap<String, f32> = HashMap::new();
        for (i, part) in text.split("**").enumerate() {
            let weight = if i % 2 == 1 { 2.0 } else { 1.0 };
            for w in split(part) {
                let old = want.entry(w).or_default();
                *old = old.max(weight);
            }
        }
        let placed = |e: &&Element| e.at.is_some() && e.role != "AXMenuBarItem";
        let all: Vec<(&Element, Vec<String>)> = self
            .elements
            .iter()
            .filter(placed)
            .map(|e| (e, split(&format!("{} {}", e.label, e.value))))
            .collect();
        let mut common: HashMap<&str, f32> = HashMap::new();
        for (_, words) in &all {
            let mut words: Vec<&str> = words.iter().map(String::as_str).collect();
            words.sort_unstable();
            words.dedup();
            for w in words {
                *common.entry(w).or_default() += 1.0;
            }
        }
        let score = |words: &[String]| {
            // Matching only one word of a short label is a coincidence: a note about a Joki update
            // has nothing to do with an "Update Now" button on another site.
            let hits = words.iter().filter(|w| want.contains_key(*w)).count();
            if hits < 3 && hits * 10 < words.len() * 7 {
                return 0.0;
            }
            let mut seen: Vec<&String> = vec![];
            let mut sum = 0.0;
            for w in words {
                if let Some(weight) = want.get(w).filter(|_| !seen.contains(&w)) {
                    seen.push(w);
                    sum += weight / common.get(w.as_str()).copied().unwrap_or(1.0);
                }
            }
            // A long paragraph always has some words in common, so it is not strong evidence.
            sum / (1.0 + words.len() as f32 / 12.0)
        };
        let best = all
            .iter()
            .map(|(e, w)| (score(w), e.id))
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)))?;
        (best.0 >= 0.7).then_some(best.1)
    }

    pub fn element(&self, id: usize) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    /// The same `action` on the screen `now`, or `None` if the target is no longer the same one.
    /// The element number may shift, for example because of an incoming message, as long as it is
    /// still the same element. `strict`: the page address must also match exactly, used after the
    /// user has given permission.
    pub fn again(&self, now: &Observation, action: &Action, strict: bool) -> Option<Action> {
        if self.bundle_id != now.bundle_id {
            return None;
        }
        let place = match (&self.url, &now.url) {
            (Some(a), Some(b)) => a == b || !strict && host(a) == host(b),
            // A page that is still loading has no address yet. The title is enough, except after
            // the user has given permission.
            (None, None) => calm(&self.window) == calm(&now.window),
            _ => !strict && calm(&self.window) == calm(&now.window),
        };
        let moved = |id: usize| {
            let was = self.element(id)?;
            let twin = |e: &&Element| e.role == was.role && e.label == was.label;
            if !self.is_vague(was) {
                if now.element(id).filter(twin).is_some() {
                    return Some(id);
                }
                let mut like = now.elements.iter().filter(twin);
                let first = like.next()?;
                return like.next().is_none().then_some(first.id);
            }
            // Twin buttons: the neighbour is what gets matched, because the number may move to the
            // twin.
            let beside = self.beside(was);
            let kin = |e: &&Element| twin(e) && now.beside(e) == beside;
            let same: Vec<&Element> = now.elements.iter().filter(kin).collect();
            match same.as_slice() {
                [e] if beside.is_some() => Some(e.id),
                // The neighbour is also a twin, or there is no neighbour: trust only the position.
                all => all.iter().find(|e| near(e.at, was.at)).map(|e| e.id),
            }
        };
        match action {
            Action::Click { id, how } => {
                let id = moved(*id).filter(|_| place)?;
                Some(Action::Click { id, how: *how })
            }
            Action::SetValue { id, value } => {
                let id = moved(*id).filter(|_| place)?;
                Some(Action::SetValue { id, value: *value })
            }
            Action::TypeText {
                text,
                id: Some(id),
                replace,
                into,
            } => Some(Action::TypeText {
                into: into.clone(),
                text: text.clone(),
                id: Some(moved(*id).filter(|_| place)?),
                replace: *replace,
            }),
            Action::Hover { id } => moved(*id).filter(|_| place).map(|id| Action::Hover { id }),
            Action::Mark { id, label } => Some(Action::Mark {
                id: moved(*id).filter(|_| place)?,
                label: label.clone(),
            }),
            // The note is still useful even though the element has moved.
            Action::Write {
                text,
                title,
                id: Some(id),
                place: corner,
                keep,
            } => Some(Action::Write {
                text: text.clone(),
                title: title.clone(),
                id: moved(*id).filter(|_| place),
                place: corner.clone(),
                keep: *keep,
            }),
            Action::Scroll {
                lines,
                across,
                id: Some(id),
            } => {
                let id = Some(moved(*id).filter(|_| place)?);
                let (lines, across) = (*lines, *across);
                Some(Action::Scroll { lines, across, id })
            }
            Action::TypeText { .. } | Action::PressKey { .. } => {
                let key = |o: &Observation| o.focus.clone().map(|f| (f.role, f.label, f.secure));
                (place && key(self) == key(now)).then(|| action.clone())
            }
            Action::ClickAt { .. }
            | Action::HoverAt { .. }
            | Action::Drag { .. }
            | Action::Reflex { .. }
            | Action::Draw { .. }
            | Action::Gesture { .. } => place.then(|| action.clone()),
            _ => Some(action.clone()),
        }
    }

    /// The text is currently visible on the screen. What was typed into an input field does not
    /// count, because it has not necessarily been sent or saved.
    pub fn shows(&self, text: &str) -> bool {
        let want = text.trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&want);
        let on_page = |e: &Element| has(&e.label) || !is_text_input(&e.role) && has(&e.value);
        !want.is_empty() && (has(&self.window) || self.elements.iter().any(on_page))
    }

    /// What changed since `before`. Empty means nothing visible changed.
    pub fn diff(&self, before: &Observation) -> Vec<String> {
        const MOST: usize = 14;
        if (&self.bundle_id, &self.window) != (&before.bundle_id, &before.window) {
            return vec![format!(
                "now in {:?} ({}), before in {:?} ({})",
                self.window, self.app, before.window, before.app
            )];
        }
        // Elements with the same name are counted, so a second empty note is still noticed.
        let name = |e: &Element| match e.label.is_empty() {
            true => format!("unnamed {}", e.role.trim_start_matches("AX")),
            false => format!("{:?}", e.label),
        };
        let extra = |a: &Observation, b: &Observation| {
            let mut had: HashMap<String, usize> = HashMap::new();
            for e in &b.elements {
                *had.entry(name(e)).or_default() += 1;
            }
            let mut out: Vec<String> = vec![];
            for n in a.elements.iter().map(name) {
                match had.get_mut(&n) {
                    Some(left) if *left > 0 => *left -= 1,
                    _ if out.len() < MOST && !out.contains(&n) => out.push(n),
                    _ => {}
                }
            }
            out.join(", ")
        };
        let mut out = vec![];
        if self.url != before.url {
            out.push(format!(
                "url is now {:?}",
                self.url.as_deref().unwrap_or("")
            ));
        }
        let (new, old) = (extra(self, before), extra(before, self));
        if !new.is_empty() {
            out.push(format!("appeared: {new}"));
        }
        if !old.is_empty() {
            out.push(format!("gone: {old}"));
        }
        // The values of fields, checkboxes, and sliders.
        let values = self.elements.iter().filter_map(|e| {
            let mut twins = before.elements.iter();
            let was = twins.find(|o| o.role == e.role && o.label == e.label && near(o.at, e.at))?;
            (was.value != e.value).then(|| {
                let short = |s: &str| s.chars().take(60).collect::<String>();
                // Without a name of its own, only the text beside it tells which one it is.
                let name = match self.beside(e).filter(|_| self.is_vague(e)) {
                    Some(near) => format!("{} near {near:?}", e.role.trim_start_matches("AX")),
                    None => format!("{:?}", e.label),
                };
                match e.ticked() {
                    Some(state) => format!("{name} is now {state}"),
                    None => format!(
                        "{name} went from {:?} to {:?}",
                        short(&was.value),
                        short(&e.value)
                    ),
                }
            })
        });
        let values: Vec<String> = values.take(6).collect();
        let told = !values.is_empty();
        out.extend(values);
        let focus = |o: &Observation| o.focus.clone().map(|f| (f.role, f.label));
        if focus(self) != focus(before) {
            out.push(match &self.focus {
                Some(f) => format!(
                    "focus is now on {} {:?}",
                    f.role.trim_start_matches("AX"),
                    f.label
                ),
                None => "nothing has focus now".into(),
            });
        } else if let (Some(a), Some(b)) = (&before.focus, &self.focus) {
            if a.value != b.value && !told {
                out.push("the text in the focused field changed".into());
            }
        }
        out
    }

    /// `diff` to be shown to the model.
    pub fn since(&self, before: &Observation) -> Vec<String> {
        let out = self.diff(before);
        match out.is_empty() {
            true => vec!["nothing visible changed".into()],
            false => out,
        }
    }
}

/// Roughly in the same place. Elements with no position are treated as the same.
fn near(a: Option<[i32; 4]>, b: Option<[i32; 4]>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a[0] - b[0]).abs() < 24 && (a[1] - b[1]).abs() < 24,
        _ => true,
    }
}

/// One button often appears twice: its wrapper and its contents. Overlapping ones count as one, and
/// the most clickable one is chosen.
fn distinct(hits: Vec<&Element>) -> Vec<&Element> {
    let rank = |e: &Element| match e.role.as_str() {
        "AXButton" | "AXCheckBox" | "AXRadioButton" | "AXPopUpButton" | "AXMenuButton" => 0,
        "AXLink" | "AXTab" | "AXMenuItem" => 1,
        r if is_text_input(r) => 1,
        "AXImage" | "AXCell" => 3,
        _ => 2,
    };
    let covers = |a: [i32; 4], b: [i32; 4]| {
        let (cx, cy) = (b[0] + b[2] / 2, b[1] + b[3] / 2);
        (a[0]..=a[0] + a[2]).contains(&cx) && (a[1]..=a[1] + a[3]).contains(&cy)
    };
    let mut out: Vec<&Element> = vec![];
    for e in hits {
        let stacked = |o: &&mut &Element| match (o.at, e.at) {
            (Some(a), Some(b)) => covers(a, b) || covers(b, a),
            _ => false,
        };
        match out.iter_mut().find(stacked) {
            Some(o) if rank(e) < rank(o) => *o = e,
            Some(_) => {}
            None => out.push(e),
        }
    }
    out
}

/// The window title without the counter, for example "(3) WhatsApp" becomes "WhatsApp".
fn calm(title: &str) -> String {
    let keep = |c: &char| !c.is_ascii_digit() && !matches!(c, '(' | ')' | '•' | '●' | '*' | ' ');
    title.chars().filter(keep).collect()
}

impl Action {
    pub fn kind(&self) -> &'static str {
        match self {
            Action::Click { .. } | Action::ClickAt { .. } | Action::ClickText { .. } => "click",
            Action::Drag { .. } | Action::Gesture { .. } | Action::Draw { .. } => "drag",
            Action::Reflex { .. } => "click",
            Action::Hover { .. } | Action::HoverAt { .. } => "hover",
            Action::Volume { .. } => "volume",
            Action::ScrollTo { .. } => "scroll",
            Action::Menu { .. } => "menu",
            Action::SetValue { .. } => "drag",
            Action::WaitFor { .. } => "wait",
            Action::TypeText { .. } => "type",
            Action::PressKey { .. } => "key",
            Action::Scroll { .. } => "scroll",
            Action::OpenApp { .. } | Action::OpenUrl { .. } => "open",
            Action::Wait { .. } => "wait",
            Action::Write { .. } | Action::Mark { .. } | Action::Erase {} => "note",
            Action::Joki { .. } => "open",
            Action::Plan { .. } | Action::Remember { .. } => "think",
            Action::Learn { .. } => "learn",
            Action::Run { .. } => "code",
            Action::GiveFiles { .. } => "drag",
            Action::WatchFile { .. } => "think",
            Action::ReadCells { .. } | Action::ReadDocument { .. } => "think",
            Action::WriteCells { .. } | Action::WriteDocument { .. } => "type",
            Action::SwitchWindow { .. } => "open",
            Action::Look { .. }
            | Action::Read { .. }
            | Action::Ask { .. }
            | Action::Done { .. } => "think",
        }
    }

    /// Built from the screen data, not from the model's claim, because it is used in confirmations.
    pub fn describe(&self, obs: &Observation) -> String {
        match self {
            Action::Click { id, how } => {
                let verb = match how {
                    Press::Left => t("Klik", "Click"),
                    Press::Double | Press::Triple => t("Klik dua kali", "Double-click"),
                    Press::Right => t("Klik kanan", "Right-click"),
                };
                match obs.element(*id) {
                    Some(e) if !e.name().is_empty() => {
                        tr!("{verb} “{}” di {}", "{verb} “{}” in {}", e.name(), obs.app)
                    }
                    e => match e.and_then(|e| obs.beside(e)) {
                        Some(near) => {
                            let near: String = near.chars().take(50).collect();
                            tr!(
                                "{verb} tombol dekat “{near}” di {}",
                                "{verb} the button near “{near}” in {}",
                                obs.app
                            )
                        }
                        None => tr!(
                            "{verb} tombol tanpa nama di {}",
                            "{verb} an unnamed button in {}",
                            obs.app
                        ),
                    },
                }
            }
            Action::ClickAt { .. } => tr!("Klik satu titik di {}", "Click a spot in {}", obs.app),
            Action::ClickText { label, .. } => {
                tr!("Klik “{label}” di {}", "Click “{label}” in {}", obs.app)
            }
            Action::Hover { id } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => {
                    tr!("Arahin kursor ke “{}”", "Point at “{}”", e.label)
                }
                _ => tr!("Arahin kursor di {}", "Move the pointer in {}", obs.app),
            },
            Action::HoverAt { .. } => tr!("Arahin kursor di {}", "Move the pointer in {}", obs.app),
            Action::Drag { .. } => tr!("Geser sesuatu di {}", "Drag something in {}", obs.app),
            Action::Draw { drawing } => {
                let what = drawing.told();
                tr!("{what} di {}", "{what} in {}", obs.app)
            }
            Action::Reflex { rule } => {
                let s = rule.ms as f64 / 1000.0;
                tr!(
                    "Refleks {s} detik di {}",
                    "Reflexes for {s} s in {}",
                    obs.app
                )
            }
            Action::Gesture { hands, .. } => {
                let keys: Vec<&str> = hands
                    .iter()
                    .map(|h| h.keys.trim())
                    .filter(|k| !k.is_empty())
                    .collect();
                let spots = hands.iter().filter(|h| !h.path.is_empty()).count();
                let each = match (keys.is_empty(), spots) {
                    (true, n) => tr!("{n} titik", "{n} spots"),
                    (false, 0) => keys.join(", "),
                    (false, n) => tr!("{} dan {n} titik", "{} and {n} spots", keys.join(", ")),
                };
                tr!("Barengan: {each} di {}", "At once: {each} in {}", obs.app)
            }
            Action::TypeText { text, .. } => {
                tr!("Ketik “{text}” di {}", "Type “{text}” in {}", obs.app)
            }
            Action::ScrollTo { text } => tr!("Cari “{text}” di {}", "Find “{text}” in {}", obs.app),
            Action::Menu { path } => tr!("Pilih menu {path} di {}", "Choose {path} in {}", obs.app),
            Action::SetValue { id, value } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => {
                    tr!("Ubah “{}” jadi {value}", "Set “{}” to {value}", e.label)
                }
                _ => tr!("Ubah nilainya jadi {value}", "Set the value to {value}"),
            },
            Action::WaitFor { text, gone: false } => {
                tr!("Nunggu “{text}” muncul", "Wait for “{text}”")
            }
            Action::WaitFor { text, .. } => {
                tr!("Nunggu “{text}” hilang", "Wait until “{text}” is gone")
            }
            Action::SwitchWindow { window } => {
                match obs.around.windows.iter().find(|w| w.id == *window) {
                    Some(w) => tr!("Pindah ke {}", "Switch to {}", w.app),
                    None => t("Pindah jendela", "Switch window").into(),
                }
            }
            Action::Read { .. } => tr!("Baca isi {}", "Read {}", obs.app),
            Action::PressKey { keys, times } => match times {
                Some(n) if *n > 1 => tr!(
                    "Tekan {keys} {n} kali di {}",
                    "Press {keys} {n} times in {}",
                    obs.app
                ),
                _ => tr!("Tekan {keys} di {}", "Press {keys} in {}", obs.app),
            },
            Action::Scroll { lines, across, .. } => match (*lines, *across) {
                (0, x) if x < 0 => t("Scroll ke kiri", "Scroll left").into(),
                (0, x) if x > 0 => t("Scroll ke kanan", "Scroll right").into(),
                (y, _) if y < 0 => t("Scroll ke atas", "Scroll up").into(),
                _ => t("Scroll ke bawah", "Scroll down").into(),
            },
            Action::Volume { to } => match to.as_str() {
                "up" => t("Gedein volume", "Volume up").into(),
                "down" => t("Kecilin volume", "Volume down").into(),
                "mute" => t("Matiin suara", "Mute sound").into(),
                "unmute" => t("Nyalain suara", "Unmute sound").into(),
                n => tr!("Volume jadi {n}", "Volume to {n}"),
            },
            Action::OpenApp { name } => tr!("Buka {name}", "Open {name}"),
            Action::OpenUrl { url } => tr!("Buka {url}", "Open {url}"),
            Action::Wait { .. } => t("Nunggu sebentar", "Wait a moment").into(),
            Action::Look { .. } => t("Lihat layar", "Look at the screen").into(),
            Action::Ask { question, .. } => question.clone(),
            Action::Write { text, title, .. } => {
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let all = [title.as_str(), &text].join(" ");
                tr!("Catatan: {}", "Note: {}", all.trim())
            }
            Action::Mark { id, .. } => match obs.element(*id) {
                Some(e) if !e.label.is_empty() => tr!("Tandai “{}”", "Mark “{}”", e.label),
                _ => t("Tandai di layar", "Mark it on screen").into(),
            },
            Action::ReadDocument { .. } => t("Baca dokumennya", "Read the document").into(),
            Action::GiveFiles { paths, .. } => {
                let name = |p: &String| {
                    p.trim_end_matches('/')
                        .rsplit('/')
                        .next()
                        .unwrap_or(p)
                        .to_string()
                };
                let names: Vec<String> = paths.iter().take(3).map(name).collect();
                let more = match paths.len() {
                    0..=3 => String::new(),
                    n => tr!(" dan {} lagi", " and {} more", n - 3),
                };
                tr!(
                    "Masukin {}{more} ke {}",
                    "Give {}{more} to {}",
                    names.join(", "),
                    obs.app
                )
            }
            Action::Learn { lesson, .. } => tr!("Belajar: {lesson}", "Learned: {lesson}"),
            Action::WatchFile { path, .. } => {
                let name = path.rsplit('/').next().unwrap_or(path);
                tr!("Tonton {name}", "Watch {name}")
            }
            Action::WriteDocument { restore: true, .. } => {
                t("Balikin dokumennya kayak semula", "Put the document back").into()
            }
            Action::WriteDocument { edits, .. } => {
                let words = |e: &crate::paper::Edit| e.text.split_whitespace().count();
                let n: usize = edits.iter().map(words).sum();
                match n {
                    0 => t("Rapiin dokumennya", "Edit the document").into(),
                    n => tr!(
                        "Tulis {n} kata di dokumen",
                        "Write {n} words in the document"
                    ),
                }
            }
            Action::ReadCells { range } => match range.trim() {
                "" => t("Baca tabelnya", "Read the table").into(),
                r => tr!("Baca sel {r}", "Read cells {r}"),
            },
            Action::WriteCells { start, rows } => {
                let n: usize = rows.iter().map(Vec::len).sum();
                tr!("Isi {n} sel mulai {start}", "Fill {n} cells from {start}")
            }
            Action::Run { app, why, .. } => match why.trim() {
                "" => tr!("Jalanin kode di {app}", "Run code in {app}"),
                // The actual command is shown below it, so there is no need to say "shell" again.
                why if crate::script::tongue(app) == crate::script::Tongue::Shell => why.into(),
                why => format!("{app}: {why}"),
            },
            Action::Plan { items, .. } => tr!("Rencana: {} langkah", "Plan: {} steps", items.len()),
            Action::Remember { fact, .. } => tr!("Ingat: {fact}", "Remember: {fact}"),
            Action::Joki { what } => match what.as_str() {
                "update" => t("Update Joki", "Update Joki").into(),
                "mute" => t("Matiin mic", "Mute the mic").into(),
                _ => t("Buka Joki", "Open Joki").into(),
            },
            Action::Erase {} => t("Hapus catatan di layar", "Clear the notes").into(),
            Action::Done { summary, .. } => summary.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: usize, role: &str, label: &str, value: &str, at: [i32; 4]) -> Element {
        Element {
            id,
            role: role.into(),
            label: label.into(),
            value: value.into(),
            at: Some(at),
        }
    }
    fn page(elements: Vec<Element>) -> Observation {
        Observation {
            bundle_id: "x".into(),
            elements,
            ..Default::default()
        }
    }
    /// Two rows, each with a name and its delete button.
    fn rows(names: &[&str]) -> Observation {
        let mut all = vec![];
        for (i, n) in names.iter().enumerate() {
            let y = i as i32 * 40;
            all.push(el(all.len(), "AXStaticText", n, "", [0, y, 100, 20]));
            all.push(el(all.len(), "AXButton", "Hapus", "", [300, y, 50, 20]));
        }
        page(all)
    }

    #[test]
    fn changes_include_values_and_twins() {
        let before = page(vec![
            el(0, "AXTextField", "Nama", "", [0, 0, 100, 20]),
            el(1, "AXCheckBox", "Setuju", "0", [0, 40, 100, 20]),
        ]);
        let mut after = before.clone();
        after.elements[0].value = "Rani".into();
        after.elements[1].value = "1".into();
        assert_eq!(
            after.since(&before),
            [
                "\"Nama\" went from \"\" to \"Rani\"",
                "\"Setuju\" is now checked"
            ]
        );
        // A list of tasks where the boxes themselves have no name.
        let list = |second: &str| {
            let mut all = vec![];
            for (i, name) in ["buy milk", "pay the bill"].iter().enumerate() {
                let (y, on) = (i as i32 * 40, if i == 1 { second } else { "0" });
                all.push(el(all.len(), "AXCheckBox", "", on, [0, y, 20, 20]));
                all.push(el(all.len(), "AXStaticText", name, "", [30, y, 100, 20]));
            }
            page(all)
        };
        assert_eq!(
            list("1").since(&list("0")),
            ["CheckBox near \"pay the bill\" is now checked"]
        );
        let click = Action::Click {
            id: 2,
            how: Press::Left,
        };
        assert!(click.describe(&list("0")).contains("“pay the bill”"));
        assert_eq!(
            rows(&["A"]).since(&rows(&["A"])),
            ["nothing visible changed"]
        );
        assert_eq!(
            rows(&["A", "A"]).since(&rows(&["A"])),
            ["appeared: \"A\", \"Hapus\""]
        );
    }

    #[test]
    fn identical_buttons_are_told_apart_by_their_neighbours() {
        let click = |id| Action::Click {
            id,
            how: Press::Left,
        };
        let was = rows(&["Rani", "Bagas"]);
        // A new message arrives at the top, so all the numbers shift.
        let now = rows(&["Dewi", "Rani", "Bagas"]);
        assert_eq!(was.again(&now, &click(1), false), Some(click(3)));
        // The row is gone. Make sure no other row gets deleted instead.
        assert_eq!(was.again(&rows(&["Bagas"]), &click(1), false), None);
    }

    #[test]
    fn a_note_finds_what_it_is_about() {
        let o = page(vec![
            el(
                0,
                "AXStaticText",
                "Harga saham hari ini",
                "",
                [0, 0, 300, 20],
            ),
            el(1, "AXStaticText", "BBRI", "", [0, 40, 60, 20]),
            el(2, "AXStaticText", "BMRI", "", [0, 80, 60, 20]),
            el(3, "AXButton", "Unduh laporan", "", [400, 0, 90, 30]),
        ]);
        assert_eq!(
            o.subject("**BBRI** naik 2%, paling menarik buat entry"),
            Some(1)
        );
        assert_eq!(
            o.subject("Pencet unduh buat dapet laporan lengkapnya"),
            Some(3)
        );
        assert_eq!(o.subject("Cuaca di Bandung cerah"), None);
        // One word that happens to match does not mean this is what is being discussed.
        let doku = page(vec![el(0, "AXButton", "Update Now", "", [0, 0, 90, 30])]);
        assert_eq!(
            doku.subject("**Update Joki** Belum ke-update. Klik ikon Joki"),
            None
        );
    }

    #[test]
    fn drawn_windows_are_recognised() {
        let toolbar: Vec<Element> = (0..30)
            .map(|i| el(i, "AXButton", "Bold", "", [10 + i as i32 * 30, 20, 24, 24]))
            .collect();
        let mut o = page(toolbar);
        o.area = Some([0, 0, 1200, 800]);
        assert!(o.is_drawn(), "Google Sheets: only the toolbar was read");
        let doc = el(99, "AXTextArea", "", "", [0, 60, 1200, 740]);
        o.elements.push(doc);
        assert!(!o.is_drawn(), "an empty document is not a drawing");
        let mut list = page(
            (0..40)
                .map(|i| el(i, "AXStaticText", "baris", "", [0, i as i32 * 20, 900, 18]))
                .collect(),
        );
        list.area = Some([0, 0, 1200, 800]);
        assert!(!list.is_drawn());
    }

    #[test]
    fn a_field_is_found_by_its_name() {
        let o = page(vec![
            el(0, "AXStaticText", "Nama lengkap", "", [0, 0, 100, 20]),
            el(1, "AXTextField", "", "", [120, 0, 200, 20]),
            el(2, "AXTextField", "Kota asal", "", [120, 60, 200, 20]),
            el(3, "AXSearchField", "", "", [500, 300, 200, 20]),
        ]);
        assert_eq!(o.field("kota"), Some(2));
        assert_eq!(o.field("Nama lengkap"), Some(1));
        assert_eq!(o.field("alamat"), None);
        assert_eq!(o.field("kolom cari"), Some(3));
        let one = page(vec![el(4, "AXTextArea", "", "", [0, 0, 10, 10])]);
        assert_eq!(one.field("pesan"), Some(4));
        // The field being looked for is not visible yet. Make sure it does not overwrite the "Name"
        // field.
        let form = page(vec![el(5, "AXTextField", "Name", "Rani", [0, 0, 90, 20])]);
        assert_eq!(form.field("Company name"), None);
    }

    #[test]
    fn a_wrapped_button_counts_once() {
        let mut o = page(vec![
            el(0, "AXCell", "Kirim", "", [0, 0, 120, 40]),
            el(1, "AXButton", "Kirim", "", [10, 5, 100, 30]),
            el(2, "AXMenuBarItem", "File", "", [0, 0, 30, 20]),
            el(3, "AXButton", "File", "", [0, 100, 30, 20]),
        ]);
        assert!(matches!(o.named("kirim", None), Named::One(e) if e.id == 1));
        assert!(matches!(o.named("File", None), Named::One(e) if e.id == 3));
        // Elements that just appeared come first.
        let before = o.clone();
        let fresh = el(4, "AXButton", "Kirim", "", [400, 300, 100, 30]);
        o.elements.push(fresh);
        assert!(matches!(o.named("Kirim", None), Named::Many(all) if all.len() == 2));
        assert!(matches!(o.named("Kirim", Some(&before)), Named::One(e) if e.id == 4));
        // A partial name matches only if it is a whole word.
        assert!(matches!(o.named("kir", None), Named::None));
    }
}

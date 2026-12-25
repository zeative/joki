//! The types that cross the seam. Nothing here comes from a system library.

use serde::Serialize;
use std::path::PathBuf;

/// A place on the screens together. Zero is the top left corner of the main display, `y` grows
/// downwards, and a display to the left of the main one has a negative `x`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn far_from(&self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn centre(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn holds(&self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }

    /// `self` is really there, and part of it lies inside `other`.
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.w > 1.0
            && self.h > 1.0
            && self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// The part that lies inside `other`.
    pub fn meet(&self, other: &Rect) -> Option<Rect> {
        if !self.overlaps(other) {
            return None;
        }
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        Some(Rect::new(x, y, right - x, bottom - y))
    }

    /// The same top left corner, give or take `slack`.
    pub fn starts_at(&self, other: &Rect, slack: f64) -> bool {
        (self.x - other.x).abs() < slack && (self.y - other.y).abs() < slack
    }

    /// x, y, width, height.
    pub fn spot(&self) -> [f64; 4] {
        [self.x, self.y, self.w, self.h]
    }
}

/// A name or a value on one line, and never too long for a list.
pub fn clip(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

/// One monitor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub spot: Rect,
    /// How many units of the screen go into one CSS pixel of a window there. The Mac counts the screen
    /// in points, so it is 1 there. Systems that count in pixels give their display scale.
    pub scale: f64,
}

/// The app in front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Front {
    pub pid: i32,
    /// The id that the rules and the advice know the app by, see `joki_core::app_id`.
    pub id: String,
    /// The name as the user reads it.
    pub name: String,
}

/// An app that can be opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub name: String,
    /// What `apps::open` needs: the app itself, or the file that launches it.
    pub path: PathBuf,
}

/// Where an app that is not in front is.
pub enum Whereabouts {
    /// Running and ready, but not in front.
    Behind(i32),
    /// Busy starting.
    Starting,
    Away,
}

/// One window on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub id: i64,
    pub pid: i32,
    pub app: String,
    pub spot: Rect,
}

/// The modifier keys that are down after an event. `cmd` is the main modifier: Command on the Mac,
/// Ctrl elsewhere. `win` is the Windows or Super key.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
    pub win: bool,
}

impl Mods {
    pub const NONE: Mods = Mods {
        shift: false,
        ctrl: false,
        alt: false,
        cmd: false,
        win: false,
    };
    pub const CMD: Mods = Mods {
        cmd: true,
        ..Mods::NONE
    };

    /// `false` if that is not a modifier key.
    pub fn set(&mut self, key: &str, down: bool) -> bool {
        let one = match key {
            "shift" => &mut self.shift,
            "ctrl" | "control" => &mut self.ctrl,
            "alt" | "option" => &mut self.alt,
            "cmd" | "command" => &mut self.cmd,
            "win" => &mut self.win,
            _ => return false,
        };
        *one = down;
        true
    }

    pub fn is_modifier(key: &str) -> bool {
        Mods::default().set(key, true)
    }
}

/// What the mouse does at a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Move,
    Down,
    /// A move with the button held down.
    Drag,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Line,
    Pixel,
}

/// A number that a slider or a similar element has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Value,
    Least,
    Most,
}

/// A piece of the text in a field, counted in UTF-16 units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selection {
    pub from: isize,
    pub len: isize,
}

/// Everything on the clipboard: each item, with all the forms it has.
pub type Items = Vec<Vec<(String, Vec<u8>)>>;

/// How the pixels of a picture lie in memory.
pub struct Layout {
    pub w: usize,
    pub h: usize,
    /// Bytes per row, and per pixel.
    pub row: usize,
    pub step: usize,
    /// Where the colours start inside a pixel.
    pub first: usize,
}

/// One chunk of mono audio, and when it sounded, in seconds.
pub struct Chunk {
    pub at: f64,
    pub samples: Vec<f32>,
}

/// Permission to listen to what the computer plays.
#[derive(Clone, Copy, PartialEq)]
pub enum Grant {
    Yes,
    No,
    /// Never asked.
    Unasked,
}

/// What the built-in speech recogniser says.
pub enum Heard {
    Partial(String),
    /// Everything said so far, read again from the beginning. Right even when it comes late. Apple's does not
    /// work like this.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Whole(String),
    Final(String),
    Error(String),
}

/// `None`: this system has no such permission, so there is nothing to ask.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Access {
    pub accessibility: Option<bool>,
    pub screen: Option<bool>,
    pub microphone: Option<bool>,
    pub speech: Option<bool>,
    /// What the computer is playing, so it is not mistaken for the user's speech.
    pub audio: Option<bool>,
}

/// The top edge of one display, where the island lives. In units of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brim {
    pub screen: Rect,
    pub scale: f64,
    /// Width of the camera notch, 0 if there is none.
    pub notch: f64,
    /// Height of the bar along the top edge, 0 if there is none or it is hidden.
    pub bar: f64,
    /// Where something that floats below that bar may start.
    pub below: f64,
}

/// One step of dragging files into another app.
pub enum Carried {
    /// The small window is ready to be pressed.
    Ready,
    /// The drag has started.
    Lifted,
    /// Dropped, with the app's answer. Zero means rejected.
    Dropped(usize),
}

/// The moving picture inside a file.
pub struct Video {
    /// As displayed, so after turning.
    pub w: f64,
    pub h: f64,
    /// Frames per second.
    pub rate: f32,
    /// Recorded sideways or upside down, so frames that are read in order lie wrong.
    pub turned: bool,
}

/// A photo or document as one picture: three bytes per pixel, and its real size.
pub struct Still {
    pub rgb: Vec<u8>,
    pub w: usize,
    pub h: usize,
    pub real: (usize, usize),
    /// The file is a photo, and not the first page of a document.
    pub photo: bool,
}

/// Shortcuts that are not the same key on every system.
pub struct Keys {
    /// To the start and the end of a document.
    pub top: &'static str,
    pub bottom: &'static str,
    /// Selects up to the end of the paragraph, or the start of the next one.
    pub next_paragraph: &'static str,
}

/// What the self-test finds on this system.
pub struct Practice {
    /// The simplest text editor, as the user would name it.
    pub editor: &'static str,
    /// The browser, and its id.
    pub browser: &'static str,
    pub browser_id: &'static str,
    /// The button that closes a document without saving it.
    pub discard: &'static str,
    /// A harmless command in the menu bar of the browser, where it has one.
    pub menu: Option<&'static str>,
    pub shell: Sandbox,
    /// The practice programs are those in Objective-C, with a title bar and the Colors panel of the Mac.
    /// The others have neither.
    pub mac_practice: bool,
}

/// Shell commands that show what the fence lets through.
pub struct Sandbox {
    /// Writes a file in the working folder, and answers with `halo`.
    pub hello: &'static str,
    pub desktop: &'static str,
    pub internet: &'static str,
    /// Writes in two ordinary folders, and answers with two lines `yes`.
    pub ordinary: &'static str,
    /// Must all be stopped.
    pub forbidden: &'static [&'static str],
    /// Reaches the internet in disguise. Answers `through` if that worked.
    pub hidden: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_meet() {
        let a = Rect::new(0.0, 0.0, 100.0, 50.0);
        let b = Rect::new(80.0, 40.0, 100.0, 50.0);
        assert_eq!(a.meet(&b), Some(Rect::new(80.0, 40.0, 20.0, 10.0)));
        assert_eq!(a.meet(&Rect::new(100.0, 0.0, 5.0, 5.0)), None);
        // Something without any size is not on the screen.
        assert_eq!(Rect::new(5.0, 5.0, 0.0, 9.0).meet(&a), None);
        assert!(a.holds(Point::new(0.0, 0.0)) && !a.holds(Point::new(100.0, 0.0)));
    }

    #[test]
    fn modifiers_are_remembered() {
        let mut m = Mods::default();
        assert!(m.set("cmd", true) && m.set("shift", true) && !m.set("a", true));
        assert!(m.cmd && m.shift && !m.alt);
        m.set("cmd", false);
        assert!(!m.cmd);
    }
}

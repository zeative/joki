//! Linux, on X11. What still comes from `absent` is not there yet.
//!
//! Under Wayland an app may not look at or touch other apps without the portals RemoteDesktop and
//! ScreenCast. Joki's own windows go through XWayland there, so that they can be placed, and
//! `about::limits` tells the user what does not work. To support it, `input`, `eyes` and `screen` can
//! choose inside each function between X11 and the portals; nothing above the seam has to change.

pub mod about;
pub mod access;
pub mod apps;
pub mod board;
pub mod input;
pub mod practice;
pub mod screen;
pub mod surface;
pub mod vault;
mod x;

pub use super::absent::{code, dialog, drag, eyes, film, ocr, recognizer, sound, tree};
pub use super::plain::{colors, photo};

pub mod voice {
    pub use crate::os::absent::speaker::{render, voices};
    pub use crate::os::plain::player::{aloud, Player};
}

pub const KEYS: super::Keys = super::Keys {
    top: "cmd+home",
    bottom: "cmd+end",
    next_paragraph: "shift+cmd+down",
};

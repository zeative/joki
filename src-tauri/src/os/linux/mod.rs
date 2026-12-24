//! Linux, on X11. What still comes from `absent` is not there yet.
//!
//! Under Wayland an app may not look at or touch other apps without the portals RemoteDesktop and
//! ScreenCast. Joki's own windows go through XWayland there, so that they can be placed, and
//! `about::limits` tells the user what does not work. To support it, `input`, `eyes` and `screen` can
//! choose between X11 and the portals where they now ask `about::on_wayland`; nothing above the seam
//! has to change.

pub mod about;
pub mod access;
pub mod apps;
pub mod board;
mod bus;
pub mod code;
pub mod dialog;
pub mod drag;
pub mod eyes;
mod fence;
pub mod film;
mod focus;
pub mod input;
pub mod ocr;
pub mod practice;
mod roles;
pub mod screen;
mod seat;
pub mod surface;
pub mod tree;
pub mod vault;
mod x;

pub use super::absent::{recognizer, sound};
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

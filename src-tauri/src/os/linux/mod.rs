//! Linux, on X11 and under Wayland.
//!
//! X11 lets an app look at and touch all others, so there everything is asked of the server: the windows,
//! their pictures, the mouse and the keys. The elements come from AT-SPI2 on both.
//!
//! Under Wayland only the desktop itself knows the windows. The user allows Joki to use the mouse and the
//! keyboard once, in a window of the desktop portal (`portal`), which also gives the live picture
//! (`pipewire`). What the portal does not tell comes from the desktop (`desk`): on GNOME a small extension
//! that Joki installs, which is there after the next login, and on KDE a script that KWin runs while Joki
//! runs. Everything above asks `wins`, and does not know which of these answers. On a desktop without both,
//! `about::limits` tells the user what to do. Joki's own windows go through XWayland on GNOME, and are
//! layers of the desktop on KDE (`layer`).

pub mod about;
pub mod access;
pub mod apps;
pub mod board;
mod bus;
pub mod code;
mod desk;
pub mod dialog;
pub mod drag;
pub mod eyes;
mod fence;
pub mod film;
mod focus;
pub mod input;
mod layer;
pub mod ocr;
mod pipewire;
mod portal;
pub mod practice;
mod roles;
pub mod screen;
mod seat;
pub mod sound;
pub mod surface;
pub mod tree;
pub mod vault;
pub mod voice;
mod wins;
mod x;

pub use super::hearing as recognizer;
pub use super::plain::{colors, photo};

pub const KEYS: super::Keys = super::Keys {
    top: "cmd+home",
    bottom: "cmd+end",
    next_paragraph: "shift+cmd+down",
};

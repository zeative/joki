//! The seam between Joki and the system it runs on. (Documentation follows.)

use joki_core::System;

/// The system that this copy of Joki was built for.
pub const HERE: System = if cfg!(target_os = "macos") {
    System::Mac
} else if cfg!(target_os = "windows") {
    System::Windows
} else {
    System::Linux
};

mod shape;
pub use shape::*;

#[cfg(not(target_os = "macos"))]
mod absent;
#[cfg(not(target_os = "macos"))]
mod plain;
#[cfg(unix)]
mod unix;

#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod here;
#[cfg(target_os = "windows")]
#[path = "windows/mod.rs"]
mod here;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod here;

pub use here::{
    about, access, apps, board, code, colors, dialog, drag, eyes, film, input, photo, practice,
    recognizer, screen, sound, surface, tree, vault, voice, KEYS,
};
#[cfg(not(target_os = "macos"))]
pub use here::ocr;

//! Windows 10 and 11.
//!
//! Joki runs with "per monitor v2" DPI awareness, so every coordinate here is a real pixel, and
//! `Display::scale` turns them into the CSS pixels of a window.

pub mod about;
pub mod access;
pub mod apps;
pub mod board;
mod capture;
pub mod code;
mod cursor;
pub mod dialog;
pub mod drag;
pub mod eyes;
mod fence;
pub mod film;
pub mod input;
mod menu;
pub mod ocr;
mod picture;
pub mod practice;
pub mod screen;
pub mod sound;
pub mod surface;
pub mod tree;
pub mod vault;
pub mod voice;

// Windows has one, but it opens the microphone by itself. So Joki's own voice cannot be taken out of what
// it hears, and it knows only a dozen languages, without Indonesian.
pub use super::hearing as recognizer;
pub use super::plain::{colors, photo};

pub const KEYS: super::Keys = super::Keys {
    top: "cmd+home",
    bottom: "cmd+end",
    next_paragraph: "shift+cmd+down",
};

/// Text as the wide, zero-terminated kind that Windows wants.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Until the first zero.
fn narrow(text: &[u16]) -> String {
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

/// A program that works in the background, without a console window flashing up.
fn quiet(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(program);
    command.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
    command
}

/// Every thread may use what Windows offers through COM, without setting that up for itself.
fn ready_for_com() {
    use windows::Win32::System::Com::CoIncrementMTAUsage;
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| drop(unsafe { CoIncrementMTAUsage() }));
}

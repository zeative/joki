//! X11 lets every app of the user look and click, so there is nothing to ask for. Under Wayland the user
//! allows it once, in a window of the desktop.

use super::{about, desk, portal};
use crate::os::Access;

/// The user has allowed it, and the desktop helps.
fn is_open() -> bool {
    portal::portal().is_some() && desk::is_here()
}

pub fn status() -> Access {
    Access {
        accessibility: about::on_wayland().then(is_open),
        ..Access::default()
    }
}

/// The user has allowed what Joki cannot work without. If they once did, the desktop is asked again
/// first, which it answers by itself.
pub fn granted() -> bool {
    if !about::on_wayland() {
        return true;
    }
    if portal::remembered() {
        if let Err(e) = portal::ask() {
            crate::log::write(&format!("the screen control was not given back: {e}"));
        }
    }
    is_open()
}

pub fn microphone_denied() -> bool {
    false
}

/// The system is asking the user for permission.
pub fn permission_asked() -> bool {
    portal::is_asking()
}

pub fn request(_kind: &str) {
    std::thread::spawn(|| {
        for done in [desk::install(), portal::ask()] {
            if let Err(e) = done {
                crate::log::write(&format!("the screen control was not given: {e}"));
            }
        }
    });
}

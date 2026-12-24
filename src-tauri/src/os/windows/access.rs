//! Windows lets every app of the user look and click. Only the microphone has a switch.

use crate::os::Access;

pub fn status() -> Access {
    Access::default()
}

/// The user has allowed what Joki cannot work without.
pub fn granted() -> bool {
    true
}

pub fn microphone_denied() -> bool {
    false
}

/// The system is asking the user for permission.
pub fn permission_asked() -> bool {
    false
}

pub fn request(_kind: &str) {}

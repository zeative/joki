//! Windows lets every app of the user look and click. Only the microphone has a switch.

use crate::os::Access;

pub fn status() -> Access {
    Access::default()
}

/// The hands and the eyes may be used, so a task can start.
pub fn can_work() -> bool {
    crate::os::tree::ready().is_ok()
}

pub fn microphone_denied() -> bool {
    false
}

/// The system is asking the user for permission.
pub fn permission_asked() -> bool {
    false
}

pub fn request(_kind: &str) {}

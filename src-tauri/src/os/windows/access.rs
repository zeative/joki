//! Windows lets every app of the user look and click. Only the microphone has a switch.

use super::apps;
use crate::os::Access;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};

pub fn status() -> Access {
    Access {
        microphone: Some(!microphone_denied()),
        ..Access::default()
    }
}

/// The user has allowed what Joki cannot work without.
pub fn granted() -> bool {
    true
}

/// There are three switches in the settings: for the computer, for the user, and for all apps that
/// are not from the Store.
pub fn microphone_denied() -> bool {
    const STORE: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone");
    const DESKTOP: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone\\NonPackaged");
    let denied = |root: HKEY, path: PCWSTR| {
        let mut text = [0u16; 32];
        let mut size = size_of_val(&text) as u32;
        let to = Some(text.as_mut_ptr().cast());
        let read = unsafe {
            RegGetValueW(
                root,
                path,
                w!("Value"),
                RRF_RT_REG_SZ,
                None,
                to,
                Some(&mut size),
            )
        };
        read.is_ok() && super::narrow(&text) == "Deny"
    };
    denied(HKEY_LOCAL_MACHINE, STORE)
        || denied(HKEY_CURRENT_USER, STORE)
        || denied(HKEY_CURRENT_USER, DESKTOP)
}

/// The system is asking the user for permission.
pub fn permission_asked() -> bool {
    false
}

/// Only the user can turn that switch.
pub fn request(kind: &str) {
    if kind == "microphone" {
        apps::show_page("ms-settings:privacy-microphone");
    }
}

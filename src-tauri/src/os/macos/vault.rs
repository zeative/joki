//! Secrets in the macOS Keychain.

use joki_core::tr;
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

const SERVICE: &str = "id.zeative.joki";

/// macOS treats an updated app as a different app, so the new version has to ask for a password to
/// read items created by the old version. The keys are handed over in a file that exists for only a
/// few seconds, and then the new version creates its own item.
pub const HAND_OVER: bool = true;

/// Where the user finds it.
pub fn place() -> &'static str {
    "Keychain"
}

/// It can take a long time if macOS is asking for a password.
pub fn read(name: &str) -> Option<Vec<u8>> {
    get_generic_password(SERVICE, name).ok()
}

pub fn write(name: &str, secret: &[u8]) -> Result<(), String> {
    set_generic_password(SERVICE, name, secret)
        .map_err(|e| tr!("Keychain nolak: {e}", "Keychain refused: {e}"))
}

pub fn delete(name: &str) {
    let _ = delete_generic_password(SERVICE, name);
}

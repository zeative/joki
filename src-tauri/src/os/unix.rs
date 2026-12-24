//! What the Mac and Linux share.

use std::fs::{File, OpenOptions, Permissions};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// Only the user may open it.
pub fn make_private(path: &Path, folder: bool) {
    let mode = if folder { 0o700 } else { 0o600 };
    let _ = std::fs::set_permissions(path, Permissions::from_mode(mode));
}

/// A new empty file that only the user may open, right from the start.
pub fn private_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

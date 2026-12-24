//! The app in front, and opening addresses. Finding and opening apps is not there yet.

use super::x::x;
use crate::os::Front;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use crate::os::absent::apps::{
    activate, has_process, icon, insist, installed, open, raise, running, start_with, Tracker,
};

pub fn frontmost() -> Option<Front> {
    let x = x()?;
    let window = *x.numbers(x.root, "_NET_ACTIVE_WINDOW")?.first()?;
    let pid = *x.numbers(window, "_NET_WM_PID")?.first()? as i32;
    let (_, name) = x.class(window)?;
    Some(Front {
        pid,
        id: id_of(pid),
        name,
    })
}

pub fn id_of(pid: i32) -> String {
    let program = std::fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_default();
    joki_core::app_id(&program.to_string_lossy())
}

pub fn is_alive(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// Opens an address. Returns the app that handles it, which is not known here yet.
pub fn open_url(url: &str) -> Result<Option<PathBuf>, String> {
    let done = opener(url).status().map_err(|e| e.to_string())?;
    match done.success() {
        true => Ok(None),
        false => Err("the address could not be opened".into()),
    }
}

/// Opens an address without waiting for anything.
pub fn show_page(url: &str) {
    if let Ok(mut child) = opener(url).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

fn opener(what: &str) -> Command {
    let mut cmd = Command::new("xdg-open");
    cmd.arg(what)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // An AppImage brings its own libraries, and other programs must not load those.
    for name in [
        "LD_LIBRARY_PATH",
        "GTK_PATH",
        "GDK_PIXBUF_MODULE_FILE",
        "GIO_MODULE_DIR",
    ] {
        if std::env::var_os("APPIMAGE").is_some() {
            cmd.env_remove(name);
        }
    }
    cmd
}

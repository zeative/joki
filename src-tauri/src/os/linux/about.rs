//! Facts about this computer, and what belongs nowhere else.

use super::{desk, layer, portal};
use joki_core::t;
use std::path::{Path, PathBuf};

pub use crate::os::unix::{make_private, private_file};

/// Called before anything else, while there is only one thread.
pub fn prepare() {
    super::fence::enter();
    // Under Wayland a window cannot choose its own place, and the island, the notes and Joki's cursor
    // are nothing without one. XWayland still allows it, and on KDE a library does.
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("GDK_BACKEND").is_none() {
        let own = layer::needed() == Some(true);
        std::env::set_var("GDK_BACKEND", if own { "wayland" } else { "x11" });
        if own {
            // KWin finds the icon by this, and the desktop entry has the name of the app.
            gtk::glib::set_prgname(Some("Joki"));
        }
    }
}

pub(super) fn on_wayland() -> bool {
    static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KNOWN.get_or_init(|| {
        std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland")
    })
}

/// The name and version of the distribution.
pub fn version() -> String {
    let all = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = all.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="));
    name.unwrap_or_default().trim_matches('"').to_string()
}

/// What does not work in this session, for the user to read. Empty when everything can work.
pub fn limits() -> Vec<String> {
    if !on_wayland() {
        return vec![];
    }
    // Without these two there is no way at all.
    if !portal::exists() || !desk::is_known() {
        return vec![t(
            "Di desktop Wayland ini, Joki nggak bisa ngeliat dan ngeklik app lain. Pilih sesi X11 (Xorg) waktu login.",
            "On this Wayland desktop, Joki can't see or control other apps. Choose an X11 (Xorg) session when you log in.",
        )
        .into()];
    }
    if let Some(why) = portal::refused() {
        return vec![why];
    }
    if layer::needed() == Some(false) {
        return vec![t(
            "Pasang paket gtk-layer-shell, terus buka Joki lagi.",
            "Install the package gtk-layer-shell, then open Joki again.",
        )
        .into()];
    }
    if portal::remembered() && !desk::is_here() {
        return vec![t(
            "Log out terus login lagi sekali, biar Joki bisa ngeliat jendela app lain.",
            "Log out and back in once, so Joki can see the windows of other apps.",
        )
        .into()];
    }
    if layer::is_on() {
        return vec![t(
            "Di KDE, Esc nggak bisa nyetop Joki. Pakai shortcut-nya.",
            "On KDE, Esc can't stop Joki. Use the shortcut.",
        )
        .into()];
    }
    vec![]
}

/// The languages used on this computer with the main one first, and the name of its time zone.
pub fn languages() -> (Vec<String>, String) {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let mut all: Vec<String> = var("LANGUAGE").split(':').map(String::from).collect();
    all.extend(["LC_ALL", "LC_MESSAGES", "LANG"].map(var));
    let all = all.iter().map(|l| {
        let l = l.split('.').next().unwrap_or_default();
        l.replace('_', "-")
    });
    let all = all.filter(|l| !l.is_empty() && l != "C" && l != "POSIX");
    let zone = std::fs::read_link("/etc/localtime").ok().and_then(|p| {
        let p = p.to_string_lossy().into_owned();
        Some(p.split_once("zoneinfo/")?.1.to_string())
    });
    let zone = zone.or_else(|| std::fs::read_to_string("/etc/timezone").ok());
    (all.collect(), zone.unwrap_or_default().trim().to_string())
}

/// The user's own folder.
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

/// Joki's own files, the same folder that Tauri calls the app data folder.
pub fn data() -> PathBuf {
    let base = std::env::var("XDG_DATA_HOME").ok().map(PathBuf::from);
    base.filter(|b| b.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
        .join("id.zeative.joki")
}

/// `up`, `down`, `mute`, `unmute` or 0 to 100.
pub fn volume(to: &str) -> Result<(), String> {
    const SINK: &str = "@DEFAULT_SINK@";
    let args = match to {
        "up" => ["set-sink-volume", SINK, "+15%"].map(String::from),
        "down" => ["set-sink-volume", SINK, "-15%"].map(String::from),
        "mute" => ["set-sink-mute", SINK, "1"].map(String::from),
        "unmute" => ["set-sink-mute", SINK, "0"].map(String::from),
        n => {
            let n: u8 = n
                .parse()
                .map_err(|_| "volume must be up, down, mute, unmute or 0-100")?;
            [
                "set-sink-volume".into(),
                SINK.into(),
                format!("{}%", n.min(100)),
            ]
        }
    };
    // PipeWire answers to the same program.
    match super::apps::outside("pactl").args(args).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err("could not change the volume".into()),
        Err(e) => Err(format!("pactl is needed to change the volume: {e}")),
    }
}

/// While this is alive, the thread should not be woken up late. An ordinary user may not ask for that
/// on Linux, and the default scheduler wakes a sleeping thread quickly enough.
pub struct Alert;

impl Alert {
    pub fn new() -> Self {
        Self
    }
}

/// Work that makes short-lived system objects. Nothing has to be cleaned up here.
pub fn pool<T>(work: impl FnOnce() -> T) -> T {
    work()
}

/// The way this copy was installed cannot be replaced without asking for a password.
pub fn update_needs_password() -> bool {
    std::env::var_os("APPIMAGE").is_none() && Path::new("/usr/bin/joki").exists()
}

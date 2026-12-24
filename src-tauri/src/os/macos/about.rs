//! Facts about this Mac, and what belongs nowhere else.

use objc2_foundation::{NSLocale, NSTimeZone};
use std::path::PathBuf;
use std::process::Command;

pub use crate::os::unix::{make_private, private_file};

/// Called before anything else, while there is only one thread.
pub fn prepare() {}

/// The version of the system, without its name.
pub fn version() -> String {
    Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// What does not work in this session, for the user to read. Empty when everything can work.
pub fn limits() -> Vec<String> {
    vec![]
}

/// The languages used on this computer with the main one first, and the name of its time zone.
pub fn languages() -> (Vec<String>, String) {
    objc2::rc::autoreleasepool(|_| {
        let mut all: Vec<String> = NSLocale::preferredLanguages()
            .iter()
            .map(|l| l.to_string())
            .collect();
        all.push(NSLocale::currentLocale().localeIdentifier().to_string());
        (all, NSTimeZone::localTimeZone().name().to_string())
    })
}

/// The user's own folder.
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

/// Joki's own files, the same folder that Tauri calls the app data folder.
pub fn data() -> PathBuf {
    home().join("Library/Application Support/id.zeative.joki")
}

/// `up`, `down`, `mute`, `unmute` or 0 to 100.
pub fn volume(to: &str) -> Result<(), String> {
    let now = "(output volume of (get volume settings))";
    let script = match to {
        "up" => format!("set volume output volume ({now} + 15)"),
        "down" => format!("set volume output volume ({now} - 15)"),
        "mute" => "set volume with output muted".into(),
        "unmute" => "set volume without output muted".into(),
        n => {
            let n: u8 = n
                .parse()
                .map_err(|_| "volume must be up, down, mute, unmute or 0-100")?;
            format!("set volume output volume {}", n.min(100))
        }
    };
    let ok = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .status();
    match ok {
        Ok(s) if s.success() => Ok(()),
        _ => Err("could not change the volume".into()),
    }
}

/// While this is alive, macOS prioritises this thread and does not delay waking it to save battery.
pub struct Alert;

extern "C" {
    fn pthread_set_qos_class_self_np(class: u32, priority: i32) -> i32;
}

impl Alert {
    pub fn new() -> Self {
        // QOS_CLASS_USER_INTERACTIVE
        unsafe { pthread_set_qos_class_self_np(0x21, 0) };
        Self
    }
}

impl Drop for Alert {
    fn drop(&mut self) {
        // QOS_CLASS_DEFAULT
        unsafe { pthread_set_qos_class_self_np(0x15, 0) };
    }
}

/// The way this copy was installed cannot be replaced without asking for a password.
pub fn update_needs_password() -> bool {
    false
}

/// Work that makes short-lived system objects, on a thread that does not clean up by itself.
pub fn pool<T>(work: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| work())
}

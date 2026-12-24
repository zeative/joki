//! Facts about this computer, and what belongs nowhere else.

use super::narrow;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use windows::Win32::Globalization::{GetUserDefaultGeoName, GetUserDefaultLocaleName};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_NORMAL, THREAD_PRIORITY_TIME_CRITICAL,
};

/// Called before anything else, while there is only one thread.
pub fn prepare() {
    // A program without a console prints into nothing. When it was started from one, as the tests do,
    // its output belongs there.
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// The version of the system, without its name.
pub fn version() -> String {
    let mut v = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // Tells the truth because the manifest of the app names Windows 10.
    #[allow(deprecated)]
    let _ = unsafe { GetVersionExW(&mut v) };
    // Windows 11 still calls itself 10 inside.
    let name = if v.dwBuildNumber >= 22000 {
        11
    } else {
        v.dwMajorVersion
    };
    format!("{name} ({})", v.dwBuildNumber)
}

/// What does not work in this session, for the user to read. Empty when everything can work.
pub fn limits() -> Vec<String> {
    vec![]
}

/// The languages used on this computer with the main one first, and the name of its time zone.
pub fn languages() -> (Vec<String>, String) {
    let mut name = [0u16; 85];
    unsafe { GetUserDefaultLocaleName(&mut name) };
    let mut place = [0u16; 16];
    unsafe { GetUserDefaultGeoName(&mut place) };
    // Windows has one time zone for half of Southeast Asia, but it does know the country.
    let zone = match narrow(&place).as_str() {
        "ID" => "Asia/Jakarta",
        _ => "",
    };
    (vec![narrow(&name)], zone.into())
}

/// The user's own folder.
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default())
}

/// Joki's own files, the same folder that Tauri calls the app data folder.
pub fn data() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("id.zeative.joki")
}

/// Everything below the user's own folder is already closed to other users.
pub fn make_private(_: &Path, _folder: bool) {}

/// A new empty file that only the user may open, right from the start.
pub fn private_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// `up`, `down`, `mute`, `unmute` or 0 to 100.
pub fn volume(to: &str) -> Result<(), String> {
    let set = || -> windows::core::Result<Option<()>> {
        unsafe {
            // Already set up on this thread in another way is fine too.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let speaker = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let volume: IAudioEndpointVolume = speaker.Activate(CLSCTX_ALL, None)?;
            let now = volume.GetMasterVolumeLevelScalar()?;
            let next = match to {
                "up" => now + 0.15,
                "down" => now - 0.15,
                "mute" | "unmute" => {
                    return volume.SetMute(to == "mute", std::ptr::null()).map(Some)
                }
                n => match n.parse::<u8>() {
                    Ok(n) => f32::from(n) / 100.0,
                    Err(_) => return Ok(None),
                },
            };
            volume
                .SetMasterVolumeLevelScalar(next.clamp(0.0, 1.0), std::ptr::null())
                .map(Some)
        }
    };
    match set() {
        Ok(Some(())) => Ok(()),
        Ok(None) => Err("volume must be up, down, mute, unmute or 0-100".into()),
        Err(e) => Err(format!("could not change the volume: {}", e.message())),
    }
}

/// While this is alive, this thread comes first and sleeps are precise to a millisecond. Otherwise
/// Windows wakes a thread up to 16 ms late.
pub struct Alert;

impl Alert {
    pub fn new() -> Self {
        unsafe {
            timeBeginPeriod(1);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }
        Self
    }
}

impl Drop for Alert {
    fn drop(&mut self) {
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL);
            timeEndPeriod(1);
        }
    }
}

/// Work that makes short-lived system objects. Nothing has to be cleaned up here.
pub fn pool<T>(work: impl FnOnce() -> T) -> T {
    work()
}

/// The way this copy was installed cannot be replaced without asking for a password. The installer
/// puts Joki in the user's own folder, so it never needs one.
pub fn update_needs_password() -> bool {
    false
}

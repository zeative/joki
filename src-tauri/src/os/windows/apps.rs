//! The app in front, and opening addresses. Finding and opening apps is not there yet.

use super::{narrow, wide};
use crate::os::Front;
use std::path::{Path, PathBuf};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, STILL_ACTIVE};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SW_SHOWNORMAL,
};

pub use crate::os::absent::apps::{
    activate, has_process, icon, insist, installed, open, raise, running, start_with, Tracker,
};

pub(super) fn pid_of(window: HWND) -> i32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid as i32
}

/// Runs that with a handle to the process, as far as an ordinary app may look into it.
fn with_process<T>(
    pid: i32,
    work: impl FnOnce(windows::Win32::Foundation::HANDLE) -> Option<T>,
) -> Option<T> {
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid as u32) }.ok()?;
    let out = work(process);
    let _ = unsafe { CloseHandle(process) };
    out
}

fn program(pid: i32) -> Option<PathBuf> {
    with_process(pid, |p| {
        let mut path = [0u16; 1024];
        let mut size = path.len() as u32;
        let to = PWSTR(path.as_mut_ptr());
        unsafe { QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, to, &mut size) }.ok()?;
        Some(narrow(&path).into())
    })
}

/// The name that the maker wrote into the program, for example "Google Chrome".
fn described(program: &Path) -> Option<String> {
    let path = wide(&program.to_string_lossy());
    let path = PCWSTR(path.as_ptr());
    let size = unsafe { GetFileVersionInfoSizeW(path, None) };
    let mut all = vec![0u8; size as usize];
    unsafe { GetFileVersionInfoW(path, None, size, all.as_mut_ptr().cast()) }.ok()?;
    let ask = |what: PCWSTR| {
        let (mut at, mut long) = (std::ptr::null_mut(), 0);
        let found = unsafe { VerQueryValueW(all.as_ptr().cast(), what, &mut at, &mut long) };
        (found.as_bool() && long > 0).then_some((at, long as usize))
    };
    // The language that the texts were written in comes first.
    let (at, _) = ask(w!("\\VarFileInfo\\Translation"))?;
    let [language, page] = unsafe { *at.cast::<[u16; 2]>() };
    let name = wide(&format!(
        "\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"
    ));
    let (at, long) = ask(PCWSTR(name.as_ptr()))?;
    let text = narrow(unsafe { std::slice::from_raw_parts(at.cast::<u16>(), long) });
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

pub(super) fn name_of(pid: i32) -> String {
    let Some(program) = program(pid) else {
        return String::new();
    };
    let stem = || program.file_stem().unwrap_or_default().to_string_lossy();
    described(&program).unwrap_or_else(|| stem().into_owned())
}

pub fn frontmost() -> Option<Front> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let pid = pid_of(window);
    Some(Front {
        pid,
        id: id_of(pid),
        name: match name_of(pid) {
            // A program that runs as administrator does not tell its name.
            n if n.is_empty() => super::screen::title(window),
            n => n,
        },
    })
}

pub fn id_of(pid: i32) -> String {
    let program = program(pid).unwrap_or_default();
    joki_core::app_id(&program.to_string_lossy())
}

/// It is gone, and nobody told it to go. How it ended is not known here, so any end counts.
pub fn crashed(pid: i32) -> bool {
    !is_alive(pid)
}

pub fn is_alive(pid: i32) -> bool {
    let running = with_process(pid, |p| {
        let mut code = 0;
        unsafe { GetExitCodeProcess(p, &mut code) }.ok()?;
        Some(code == STILL_ACTIVE.0 as u32)
    });
    running.unwrap_or(false)
}

/// Opens an address. Returns the app that handles it, which is not known here yet.
pub fn open_url(url: &str) -> Result<Option<PathBuf>, String> {
    let what = wide(url);
    let what = PCWSTR(what.as_ptr());
    let done = unsafe { ShellExecuteW(None, w!("open"), what, None, None, SW_SHOWNORMAL) };
    // Anything up to 32 is an error number.
    match done.0 as usize > 32 {
        true => Ok(None),
        false => Err("the address could not be opened".into()),
    }
}

/// Opens an address without waiting for anything.
pub fn show_page(url: &str) {
    let _ = open_url(url);
}

/// Runs a command in a console window of its own, for something only the user can do there.
pub fn in_terminal(path: &Path, args: &[&str], _home: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // The first quoted text after `start` is the title of the window.
    let line = format!("/C start \"\" \"{}\" {}", path.display(), args.join(" "));
    let mut c = std::process::Command::new("cmd");
    let opened = c.raw_arg(line).creation_flags(CREATE_NO_WINDOW).spawn();
    opened.map(|_| ()).map_err(|e| e.to_string())
}

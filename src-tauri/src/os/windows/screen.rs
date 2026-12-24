//! The displays and the windows, through Win32.

use super::narrow;
use crate::os::{Brim, Display, Pane, Point, Rect};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible,
    GWL_EXSTYLE, MONITORINFOF_PRIMARY, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

fn rect(r: RECT) -> Rect {
    let [x, y, right, bottom] = [r.left, r.top, r.right, r.bottom].map(f64::from);
    Rect::new(x, y, right - x, bottom - y)
}

fn info(monitor: HMONITOR) -> MONITORINFO {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = unsafe { GetMonitorInfoW(monitor, &mut info) };
    info
}

fn display(monitor: HMONITOR) -> Display {
    let (mut x, mut y) = (96, 96);
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    Display {
        spot: rect(info(monitor).rcMonitor),
        scale: f64::from(x) / 96.0,
    }
}

/// All monitors. The first is the main screen.
pub fn displays() -> Vec<Display> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL {
        (*(to.0 as *mut Vec<HMONITOR>)).push(m);
        BOOL(1)
    }
    let mut all: Vec<HMONITOR> = vec![];
    let to = LPARAM(&raw mut all as isize);
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), to) };
    all.sort_by_key(|m| info(*m).dwFlags & MONITORINFOF_PRIMARY == 0);
    all.into_iter().map(display).collect()
}

fn monitor_at(p: Point) -> HMONITOR {
    let p = POINT {
        x: p.x as i32,
        y: p.y as i32,
    };
    unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY) }
}

/// The display that place is on, or the main one.
pub fn display_at(p: Point) -> Display {
    display(monitor_at(p))
}

/// The visible part of a window. Windows adds an invisible border to resize by, which is left out.
pub(super) fn bounds(window: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    let size = size_of::<RECT>() as u32;
    let to = (&raw mut r).cast();
    unsafe { DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, to, size) }.ok()?;
    Some(rect(r))
}

/// Shown on this desktop. Apps from the Store that sleep are "visible" too, but cloaked.
fn is_shown(window: HWND) -> bool {
    let mut cloaked = 0u32;
    let to = (&raw mut cloaked).cast();
    let _ = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, to, 4) };
    cloaked == 0 && unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() }
}

/// Regular windows currently shown, frontmost first, without the taskbar and Joki's own layers.
pub fn panes() -> Vec<Pane> {
    unsafe extern "system" fn add(w: HWND, to: LPARAM) -> BOOL {
        (*(to.0 as *mut Vec<HWND>)).push(w);
        BOOL(1)
    }
    let mut all: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut all as isize)) };
    let read = |w: HWND| {
        let style = unsafe { GetWindowLongW(w, GWL_EXSTYLE) } as u32;
        let layer = style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0;
        if !is_shown(w) || layer || unsafe { GetWindowTextLengthW(w) } == 0 {
            return None;
        }
        let spot = bounds(w)?;
        let pid = super::apps::pid_of(w);
        (spot.w > 120.0 && spot.h > 80.0).then(|| Pane {
            id: w.0 as i64,
            pid,
            app: super::apps::name_of(pid),
            spot,
        })
    };
    all.into_iter().filter_map(read).collect()
}

pub(super) fn title(window: HWND) -> String {
    let mut text = [0u16; 512];
    unsafe { GetWindowTextW(window, &mut text) };
    narrow(&text)
}

/// The top edge of the display with that bounds, or of the main one. A taskbar at the top belongs to
/// the desktop, so the island hangs from its lower edge.
pub fn brim(active: Option<Rect>) -> Option<Brim> {
    let middle = active.map_or(Point::default(), |a| a.centre());
    let monitor = monitor_at(middle);
    let d = display(monitor);
    let top = (rect(info(monitor).rcWork).y - d.spot.y).max(0.0);
    Some(Brim {
        screen: Rect::new(d.spot.x, d.spot.y + top, d.spot.w, d.spot.h - top),
        scale: d.scale,
        notch: 0.0,
        bar: 0.0,
        below: 0.0,
    })
}

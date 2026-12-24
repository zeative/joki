//! The displays, and the windows on them.

use crate::os::{Brim, Display, Pane, Point, Rect};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{
    CGDisplayBounds, CGGetActiveDisplayList, CGGetDisplaysWithPoint, CGMainDisplayID,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

type Info = NSDictionary<NSString, AnyObject>;

fn number(d: &Info, k: &str) -> Option<f64> {
    let v = d.objectForKey(&NSString::from_str(k))?;
    v.downcast::<NSNumber>().ok().map(|n| n.as_f64())
}

fn list(which: CGWindowListOption) -> Option<Retained<NSArray<Info>>> {
    let list = CGWindowListCopyWindowInfo(which, 0)?;
    // A CFArray of CFDictionary, toll-free bridged to Foundation.
    unsafe { Retained::retain(CFRetained::as_ptr(&list).as_ptr().cast()) }
}

/// Regular windows currently shown, frontmost first, without the menu bar, the Dock and Joki's own
/// layers.
pub fn panes() -> Vec<Pane> {
    let Some(list) =
        list(CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements)
    else {
        return vec![];
    };
    let read = |d: &Info| {
        if number(d, "kCGWindowLayer") != Some(0.0) || number(d, "kCGWindowAlpha") == Some(0.0) {
            return None;
        }
        let spot = bounds(d)?;
        let app = d
            .objectForKey(&NSString::from_str("kCGWindowOwnerName"))
            .and_then(|v| v.downcast::<NSString>().ok());
        (spot.w > 120.0 && spot.h > 80.0).then(|| Pane {
            id: number(d, "kCGWindowNumber").unwrap_or_default() as i64,
            pid: number(d, "kCGWindowOwnerPID").unwrap_or_default() as i32,
            app: app.map(|s| s.to_string()).unwrap_or_default(),
            spot,
        })
    };
    list.iter().filter_map(|d| read(&d)).collect()
}

fn bounds(d: &Info) -> Option<Rect> {
    let bounds = d.objectForKey(&NSString::from_str("kCGWindowBounds"))?;
    let bounds = bounds.downcast::<NSDictionary>().ok()?;
    let side = |k: &str| {
        let v = bounds.objectForKey(&NSString::from_str(k))?;
        v.downcast::<NSNumber>().ok().map(|n| n.as_f64())
    };
    Some(Rect::new(
        side("X")?,
        side("Y")?,
        side("Width")?,
        side("Height")?,
    ))
}

/// The number of the window at that place, not merely the frontmost one, whatever its size or layer.
/// Dialogs are often separate windows.
pub(super) fn any_window(pid: i32, area: &Rect) -> Option<i64> {
    let list = list(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
    )?;
    let fits = |d: &Info| {
        bounds(d).is_some_and(|b| {
            let mut sides = b.spot().into_iter().zip(area.spot());
            sides.all(|(a, b)| (a - b).abs() < 4.0)
        })
    };
    let own = |d: &Info| number(d, "kCGWindowOwnerPID") == Some(f64::from(pid));
    list.iter()
        .find(|d| own(d) && fits(d))
        .or_else(|| {
            list.iter()
                .find(|d| own(d) && number(d, "kCGWindowLayer") == Some(0.0))
        })
        .and_then(|d| number(&d, "kCGWindowNumber"))
        .map(|n| n as i64)
}

/// The owners of everything currently shown on screen, including macOS question boxes.
pub(super) fn owners() -> Vec<String> {
    let Some(list) = list(CGWindowListOption::OptionOnScreenOnly) else {
        return vec![];
    };
    let name = |d: Retained<Info>| {
        let v = d.objectForKey(&NSString::from_str("kCGWindowOwnerName"))?;
        Some(v.downcast::<NSString>().ok()?.to_string())
    };
    list.iter().filter_map(name).collect()
}

fn display(id: u32) -> Display {
    Display {
        spot: CGDisplayBounds(id).into(),
        scale: 1.0,
    }
}

/// All monitors. The first is the main screen.
pub fn displays() -> Vec<Display> {
    let mut ids = [0u32; 16];
    let mut count = 0;
    unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    let main = CGMainDisplayID();
    let mut ids = ids[..count as usize].to_vec();
    ids.sort_by_key(|id| *id != main);
    ids.into_iter().map(display).collect()
}

/// The display that place is on, or the main one.
pub fn display_at(p: Point) -> Display {
    let (mut id, mut count) = (CGMainDisplayID(), 0);
    unsafe { CGGetDisplaysWithPoint(p.into(), 1, &mut id, &mut count) };
    display(id)
}

/// The top edge of the display with that bounds, or of the main one. Main thread only.
pub fn brim(active: Option<Rect>) -> Option<Brim> {
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    // The first screen is the main screen. AppKit measures from the bottom, the rest from the top.
    let first = screens.firstObject()?;
    let tall = first.frame().size.height;
    let from_top = |s: &NSScreen| {
        let f = s.frame();
        let y = tall - f.origin.y - f.size.height;
        Rect::new(f.origin.x, y, f.size.width, f.size.height)
    };
    let same = |a: &Rect, b: &Rect| {
        let mut sides = a.spot().into_iter().zip(b.spot());
        sides.all(|(a, b)| (a - b).abs() < 2.0)
    };
    let screen = active
        .and_then(|a| screens.iter().find(|s| same(&from_top(s), &a)))
        .unwrap_or(first);
    let full = screen.frame().size;
    let inset = screen.safeAreaInsets().top;
    let visible = screen.visibleFrame();
    let menu_bar = screen.frame().origin.y + full.height - visible.origin.y - visible.size.height;
    let (notch, bar) = if inset > 0.0 {
        let ears =
            screen.auxiliaryTopLeftArea().size.width + screen.auxiliaryTopRightArea().size.width;
        (full.width - ears, inset)
    } else {
        (0.0, menu_bar)
    };
    Some(Brim {
        screen: from_top(&screen),
        scale: 1.0,
        notch,
        bar,
        below: menu_bar.max(inset),
    })
}

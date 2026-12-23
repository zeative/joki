//! All the screens and windows the user is looking at, not just the active window.

use crate::desktop::{
    app_ax, clip, element_attr, elements_of, frame, frontmost, hit, is_secure, label,
    mouse_position, overlaps, shoot, text_attr, Node, NODE,
};
use joki_core::{Around, Pointed, Window};
use objc2::rc::autoreleasepool;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSRunningApplication;
use objc2_application_services::AXUIElement;
use objc2_core_foundation::{
    kCFBooleanTrue, CFArray, CFRetained, CFString, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGDisplayBounds, CGGetActiveDisplayList, CGMainDisplayID, CGWindowListCopyWindowInfo,
    CGWindowListOption,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// One window on the screen, frontmost first.
#[derive(Clone)]
pub struct Pane {
    pub id: i64,
    pub pid: i32,
    app: String,
    spot: CGRect,
}

type Info = NSDictionary<NSString, AnyObject>;

fn number(d: &Info, k: &str) -> Option<f64> {
    let v = d.objectForKey(&NSString::from_str(k))?;
    v.downcast::<NSNumber>().ok().map(|n| n.as_f64())
}

/// Regular windows currently shown, without the menu bar, the Dock and Joki's own layers.
pub fn panes() -> Vec<Pane> {
    let Some(list) = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        0,
    ) else {
        return vec![];
    };
    // A CFArray of CFDictionary, toll-free bridged to Foundation.
    let list: &NSArray<Info> = unsafe { &*CFRetained::as_ptr(&list).as_ptr().cast() };
    let read = |d: &Info| {
        if number(d, "kCGWindowLayer") != Some(0.0) || number(d, "kCGWindowAlpha") == Some(0.0) {
            return None;
        }
        let bounds = d.objectForKey(&NSString::from_str("kCGWindowBounds"))?;
        let bounds = bounds.downcast::<NSDictionary>().ok()?;
        let side = |k: &str| {
            let v = bounds.objectForKey(&NSString::from_str(k))?;
            v.downcast::<NSNumber>().ok().map(|n| n.as_f64())
        };
        let spot = CGRect {
            origin: CGPoint {
                x: side("X")?,
                y: side("Y")?,
            },
            size: CGSize {
                width: side("Width")?,
                height: side("Height")?,
            },
        };
        let app = d
            .objectForKey(&NSString::from_str("kCGWindowOwnerName"))
            .and_then(|v| v.downcast::<NSString>().ok());
        (spot.size.width > 120.0 && spot.size.height > 80.0).then(|| Pane {
            id: number(d, "kCGWindowNumber").unwrap_or_default() as i64,
            pid: number(d, "kCGWindowOwnerPID").unwrap_or_default() as i32,
            app: app.map(|s| s.to_string()).unwrap_or_default(),
            spot,
        })
    };
    list.iter().filter_map(|d| read(&d)).collect()
}

/// The owners of everything currently shown on screen, including macOS question boxes.
pub fn owners() -> Vec<String> {
    let every = CGWindowListOption::OptionOnScreenOnly;
    let Some(list) = CGWindowListCopyWindowInfo(every, 0) else {
        return vec![];
    };
    // A CFArray of CFDictionary, toll-free bridged to Foundation.
    let list: &NSArray<Info> = unsafe { &*CFRetained::as_ptr(&list).as_ptr().cast() };
    let name = |d: Retained<Info>| {
        let v = d.objectForKey(&NSString::from_str("kCGWindowOwnerName"))?;
        Some(v.downcast::<NSString>().ok()?.to_string())
    };
    list.iter().filter_map(name).collect()
}

fn holds(r: &CGRect, p: CGPoint) -> bool {
    p.x >= r.origin.x
        && p.y >= r.origin.y
        && p.x < r.origin.x + r.size.width
        && p.y < r.origin.y + r.size.height
}

fn centre(r: &CGRect) -> CGPoint {
    CGPoint {
        x: r.origin.x + r.size.width / 2.0,
        y: r.origin.y + r.size.height / 2.0,
    }
}

/// Visible to the user, at least a third of it. Anything covered by other windows is not counted.
fn in_sight(all: &[Pane], i: usize) -> bool {
    let r = &all[i].spot;
    let spots = (0..9).map(|k| CGPoint {
        x: r.origin.x + r.size.width * (0.15 + 0.35 * f64::from(k % 3)),
        y: r.origin.y + r.size.height * (0.15 + 0.35 * f64::from(k / 3)),
    });
    let free = spots.filter(|p| !all[..i].iter().any(|front| holds(&front.spot, *p)));
    free.count() >= 3
}

/// All monitors. The first is the main screen.
pub fn displays() -> Vec<CGRect> {
    let mut ids = [0u32; 16];
    let mut count = 0;
    unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    let main = CGMainDisplayID();
    let mut ids = ids[..count as usize].to_vec();
    ids.sort_by_key(|id| *id != main);
    ids.into_iter().map(|id| CGDisplayBounds(id)).collect()
}

fn screen_of(displays: &[CGRect], p: CGPoint) -> usize {
    displays.iter().position(|d| holds(d, p)).unwrap_or(0) + 1
}

/// The position of each screen relative to the main screen, in words.
fn layout(displays: &[CGRect]) -> Vec<String> {
    let main = displays.first().map(centre);
    let side = |d: &CGRect| {
        let (c, m) = (centre(d), main.unwrap_or_default());
        let (dx, dy) = (c.x - m.x, c.y - m.y);
        match dx.abs() > dy.abs() {
            _ if dx == 0.0 && dy == 0.0 => "main",
            true if dx < 0.0 => "left of the main one",
            true => "right of the main one",
            false if dy < 0.0 => "above the main one",
            false => "below the main one",
        }
    };
    displays.iter().map(|d| side(d).to_string()).collect()
}

/// That window through Accessibility, matched by its position.
fn window_of(p: &Pane) -> Option<CFRetained<AXUIElement>> {
    let ax = app_ax(p.pid);
    unsafe { ax.set_messaging_timeout(0.2) };
    let list = crate::desktop::attr(&ax, "AXWindows")?;
    let near = |f: &CGRect| {
        (f.origin.x - p.spot.origin.x).abs() < 5.0
            && (f.origin.y - p.spot.origin.y).abs() < 5.0
            && (f.size.width - p.spot.size.width).abs() < 5.0
    };
    let all = elements_of(&list);
    all.into_iter()
        .find(|w| frame(w).as_ref().is_some_and(near))
}

/// A glimpse of the window's content, enough to know what it is about.
fn glimpse(window: &CFRetained<AXUIElement>, area: &CGRect) -> (Vec<String>, Option<String>) {
    const MOST: usize = 45;
    let begun = Instant::now();
    let names: Vec<_> = NODE.iter().map(|n| CFString::from_static_str(n)).collect();
    let names = CFArray::from_retained_objects(&names);
    let mut queue = VecDeque::from([window.clone()]);
    let mut out: Vec<String> = vec![];
    let mut url = None;
    for _ in 0..600 {
        let Some(el) = queue.pop_front() else { break };
        if out.len() >= MOST || begun.elapsed() > Duration::from_millis(140) {
            break;
        }
        let node = Node::read(&el, names.as_opaque());
        if node.frame().is_some_and(|f| !overlaps(&f, area)) || node.secure() {
            continue;
        }
        let role = node.role();
        if role == "AXWebArea" && url.is_none() {
            url = Some(node.text(9)).filter(|u| !u.is_empty());
        }
        let said = match role.as_str() {
            "AXStaticText" | "AXTextArea" => clip(&node.text(8)),
            "AXWindow" | "AXGroup" | "AXToolbar" | "AXScrollArea" => String::new(),
            _ => node.label(),
        };
        if said.chars().count() > 1 && !out.contains(&said) {
            out.push(said);
        }
        queue.extend(node.children());
    }
    (out, url)
}

/// What is currently shown in Joki's window. Sent from its own view.
static OWN: Mutex<String> = Mutex::new(String::new());

#[tauri::command]
pub fn own_view(text: String) {
    *OWN.lock().unwrap_or_else(|e| e.into_inner()) = text;
}

fn is_own(p: &Pane) -> bool {
    p.pid == std::process::id() as i32
}

/// The content of Joki's window, if that number really is its window.
pub fn own_text(id: usize) -> Option<String> {
    find(id).ok().filter(is_own)?;
    Some(OWN.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

type Glimpse = (Instant, String, Vec<String>, Option<String>);
/// The content of windows that were just read, so each step does not reread everything.
static KNOWN: Mutex<Option<HashMap<i64, Glimpse>>> = Mutex::new(None);
const KEEP: Duration = Duration::from_secs(4);

/// Rereads if stale. `None` if time ran out and it has never been read.
fn look_at(p: &Pane, spare: bool) -> Option<Glimpse> {
    if is_own(p) {
        let all = OWN.lock().ok()?.clone();
        let lines = all.lines().map(clip).filter(|l| !l.is_empty());
        return Some((
            Instant::now(),
            "Joki".into(),
            lines.take(60).collect(),
            None,
        ));
    }
    let known = |m: &HashMap<i64, Glimpse>| m.get(&p.id).cloned();
    let old = KNOWN.lock().ok()?.as_ref().and_then(known);
    if let Some(g) = old.as_ref().filter(|g| g.0.elapsed() < KEEP || !spare) {
        return Some(g.clone());
    }
    if !spare {
        return None;
    }
    let w = window_of(p)?;
    let title = clip(&text_attr(&w, "AXTitle"));
    let (text, url) = glimpse(&w, &p.spot);
    let new = (Instant::now(), title, text, url);
    let mut all = KNOWN.lock().ok()?;
    let all = all.get_or_insert_default();
    all.retain(|_, g| g.0.elapsed() < Duration::from_secs(60));
    all.insert(p.id, new.clone());
    Some(new)
}

fn bundle(pid: i32) -> String {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid);
    let id = app.and_then(|a| a.bundleIdentifier());
    id.map(|s| s.to_string()).unwrap_or_default()
}

/// What the user is looking at across all screens, other than the active window.
pub fn around(active: Option<CGRect>) -> Around {
    autoreleasepool(|_| {
        let begun = Instant::now();
        let displays = displays();
        let all: Vec<Pane> = panes();
        let front = frontmost().map_or(0, |f| f.0);
        let is_active = |p: &Pane| {
            let same = |a: &CGRect| {
                (a.origin.x - p.spot.origin.x).abs() < 5.0
                    && (a.origin.y - p.spot.origin.y).abs() < 5.0
            };
            p.pid == front && active.as_ref().is_none_or(same)
        };
        let mouse = mouse_position();
        let here = active.map_or(mouse, |a| centre(&a));
        let mut seen: Vec<&Pane> = (0..all.len())
            .filter(|i| !is_active(&all[*i]) && in_sight(&all, *i))
            .map(|i| &all[i])
            .collect();
        // Other screens first: windows there look fully visible, so they are the most likely to be
        // mentioned by the user.
        let home = screen_of(&displays, here);
        seen.sort_by_key(|p| screen_of(&displays, centre(&p.spot)) == home);
        let windows = seen.into_iter().take(8).filter_map(|p| {
            let (_, title, text, url) = look_at(p, begun.elapsed() < Duration::from_millis(350))
                .unwrap_or((begun, String::new(), vec![], None));
            Some(Window {
                id: usize::try_from(p.id).ok()?,
                app: p.app.clone(),
                bundle_id: bundle(p.pid),
                title,
                url,
                screen: screen_of(&displays, centre(&p.spot)),
                text,
                own: is_own(p),
                front: is_own(p) && crate::desktop::user_was_in_joki(),
            })
        });
        let windows = windows.collect();
        let under = all.iter().find(|p| holds(&p.spot, mouse));
        let pointed = under.filter(|p| !is_own(p)).and_then(|p| {
            let el = hit(p.pid, mouse).filter(|e| !is_secure(e))?;
            let name = match label(&el) {
                l if l.is_empty() => clip(&text_attr(&el, "AXValue")),
                l => l,
            };
            (!name.is_empty()).then(|| Pointed {
                app: p.app.clone(),
                bundle_id: bundle(p.pid),
                name,
                screen: screen_of(&displays, mouse),
            })
        });
        Around {
            screens: layout(&displays),
            here: home,
            pointed,
            windows,
        }
    })
}

/// Same, but never makes Joki wait. A stuck app can take long to answer, so past the limit the last
/// map is used.
pub fn around_soon(active: Option<CGRect>) -> Around {
    static LAST: Mutex<Option<(Instant, Around)>> = Mutex::new(None);
    let last = || LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let now = around(active);
        *last() = Some((Instant::now(), now.clone()));
        let _ = tx.send(now);
    });
    rx.recv_timeout(Duration::from_millis(260))
        .unwrap_or_else(|_| {
            let old = last();
            let fresh = old.as_ref().filter(|(t, _)| t.elapsed().as_secs() < 20);
            fresh.map(|(_, a)| a.clone()).unwrap_or_default()
        })
}

/// Keeps the window map fresh while the conversation is open, so when the user finishes speaking
/// the context is already ready.
pub fn keep_watching(stop: joki_core::Cancel) {
    std::thread::spawn(move || {
        while !stop.is_cancelled() {
            autoreleasepool(|_| {
                let all = panes();
                for i in 0..all.len().min(12) {
                    if in_sight(&all, i) && !stop.is_cancelled() {
                        look_at(&all[i], true);
                    }
                }
            });
            std::thread::sleep(Duration::from_millis(1500));
        }
    });
}

/// The number of that app's window located at `area`, and the position of its frontmost window if
/// `area` is not known.
pub fn window_at(pid: i32, area: Option<&CGRect>) -> Option<(i64, CGRect)> {
    let mut own = panes().into_iter().filter(|p| p.pid == pid);
    let near = |p: &Pane| {
        area.is_none_or(|a| {
            (a.origin.x - p.spot.origin.x).abs() < 6.0 && (a.origin.y - p.spot.origin.y).abs() < 6.0
        })
    };
    own.find(near).map(|p| (p.id, p.spot))
}

fn find(id: usize) -> Result<Pane, String> {
    let all = panes().into_iter();
    all.into_iter()
        .find(|p| usize::try_from(p.id) == Ok(id))
        .ok_or("that window is not on screen any more".into())
}

/// Brings that app to the front through Accessibility.
pub fn raise(pid: i32) {
    if let Some(yes) = unsafe { kCFBooleanTrue } {
        let front = CFString::from_static_str("AXFrontmost");
        unsafe { app_ax(pid).set_attribute_value(&front, yes) };
    }
}

/// Brings that window to the front, on whichever screen it is.
pub fn switch(id: usize) -> Result<String, String> {
    let p = find(id)?;
    let ax = app_ax(p.pid);
    let raise = || {
        if let Some(yes) = unsafe { kCFBooleanTrue } {
            let front = CFString::from_static_str("AXFrontmost");
            unsafe { ax.set_attribute_value(&front, yes) };
            if let Some(w) = window_of(&p) {
                unsafe { w.set_attribute_value(&CFString::from_static_str("AXMain"), yes) };
                unsafe { w.perform_action(&CFString::from_static_str("AXRaise")) };
            }
        }
    };
    let begun = Instant::now();
    raise();
    while begun.elapsed() < Duration::from_secs(2) {
        let there = element_attr(&ax, "AXFocusedWindow").and_then(|w| frame(&w));
        let right = there.is_none_or(|f| {
            (f.origin.x - p.spot.origin.x).abs() < 5.0 && (f.origin.y - p.spot.origin.y).abs() < 5.0
        });
        if frontmost().is_some_and(|f| f.0 == p.pid) && right {
            return Ok(format!("{} is in front", p.app));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(format!("{} did not come to the front", p.app))
}

/// The root of that window, for reading it without switching to it.
pub fn root(id: usize) -> Result<CFRetained<AXUIElement>, String> {
    window_of(&find(id)?).ok_or("that window cannot be read".into())
}

pub fn shot(id: usize) -> Result<String, String> {
    shoot(find(id)?.id)
}

/// Summary for the report: how many screens there are and which windows could be read. Without
/// their contents.
pub fn summary() -> String {
    let a = around_soon(None);
    let windows: Vec<String> = a
        .windows
        .iter()
        .map(|w| format!("{}@{} ({} teks)", w.app, w.screen, w.text.len()))
        .collect();
    format!("{} [{}]", a.screens.join(", "), windows.join(", "))
}

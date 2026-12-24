//! All the screens and windows the user is looking at, not just the active window.

use crate::os::tree::{self, El, Reader, Root};
use crate::os::{about, apps, clip, eyes, input, screen, Display, Pane, Point, Rect};
use joki_core::{Around, Pointed, Window};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Visible to the user, at least a third of it. Anything covered by other windows is not counted.
fn in_sight(all: &[Pane], i: usize) -> bool {
    let r = &all[i].spot;
    let spots = (0..9).map(|k| Point {
        x: r.x + r.w * (0.15 + 0.35 * f64::from(k % 3)),
        y: r.y + r.h * (0.15 + 0.35 * f64::from(k / 3)),
    });
    let free = spots.filter(|p| !all[..i].iter().any(|front| front.spot.holds(*p)));
    free.count() >= 3
}

fn screen_of(displays: &[Display], p: Point) -> usize {
    displays.iter().position(|d| d.spot.holds(p)).unwrap_or(0) + 1
}

/// The position of each screen relative to the main screen, in words.
fn layout(displays: &[Display]) -> Vec<String> {
    let main = displays.first().map(|d| d.spot.centre());
    let side = |d: &Display| {
        let (c, m) = (d.spot.centre(), main.unwrap_or_default());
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

/// A glimpse of the window's content, enough to know what it is about.
fn glimpse(window: &El, area: &Rect) -> (Vec<String>, Option<String>) {
    const MOST: usize = 45;
    let begun = Instant::now();
    let reader = Reader::new();
    let mut queue = VecDeque::from([window.clone()]);
    let mut out: Vec<String> = vec![];
    let mut url = None;
    for _ in 0..600 {
        let Some(el) = queue.pop_front() else { break };
        if out.len() >= MOST || begun.elapsed() > Duration::from_millis(140) {
            break;
        }
        let node = reader.read(&el);
        if node.frame().is_some_and(|f| !f.overlaps(area)) || node.is_secret() {
            continue;
        }
        let role = node.role();
        if role == "AXWebArea" && url.is_none() {
            url = Some(node.url()).filter(|u| !u.is_empty());
        }
        let said = match role.as_str() {
            "AXStaticText" | "AXTextArea" => clip(&node.value()),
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
    let w = tree::window_of(p)?;
    let title = clip(&w.title());
    let (text, url) = glimpse(&w, &p.spot);
    let new = (Instant::now(), title, text, url);
    let mut all = KNOWN.lock().ok()?;
    let all = all.get_or_insert_default();
    all.retain(|_, g| g.0.elapsed() < Duration::from_secs(60));
    all.insert(p.id, new.clone());
    Some(new)
}

/// What the user is looking at across all screens, other than the active window.
pub fn around(active: Option<Rect>) -> Around {
    about::pool(|| {
        let begun = Instant::now();
        let displays = screen::displays();
        let all: Vec<Pane> = screen::panes();
        let front = apps::frontmost().map_or(0, |f| f.pid);
        let is_active = |p: &Pane| {
            p.pid == front && active.is_none_or(|a| a.starts_at(&p.spot, 5.0))
        };
        let mouse = input::mouse_position();
        let here = active.map_or(mouse, |a| a.centre());
        let mut seen: Vec<&Pane> = (0..all.len())
            .filter(|i| !is_active(&all[*i]) && in_sight(&all, *i))
            .map(|i| &all[i])
            .collect();
        // Other screens first: windows there look fully visible, so they are the most likely to be
        // mentioned by the user.
        let home = screen_of(&displays, here);
        seen.sort_by_key(|p| screen_of(&displays, p.spot.centre()) == home);
        let windows = seen.into_iter().take(8).filter_map(|p| {
            let (_, title, text, url) = look_at(p, begun.elapsed() < Duration::from_millis(350))
                .unwrap_or((begun, String::new(), vec![], None));
            Some(Window {
                id: usize::try_from(p.id).ok()?,
                app: p.app.clone(),
                bundle_id: apps::id_of(p.pid),
                title,
                url,
                screen: screen_of(&displays, p.spot.centre()),
                text,
                own: is_own(p),
                front: is_own(p) && crate::desktop::user_was_in_joki(),
            })
        });
        let windows = windows.collect();
        let under = all.iter().find(|p| p.spot.holds(mouse));
        let pointed = under.filter(|p| !is_own(p)).and_then(|p| {
            let el = Root::of(p.pid).at(mouse).filter(|e| !e.is_secret())?;
            let name = match el.label() {
                l if l.is_empty() => clip(&el.value()),
                l => l,
            };
            (!name.is_empty()).then(|| Pointed {
                app: p.app.clone(),
                bundle_id: apps::id_of(p.pid),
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
pub fn around_soon(active: Option<Rect>) -> Around {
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
            about::pool(|| {
                let all = screen::panes();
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
pub fn window_at(pid: i32, area: Option<&Rect>) -> Option<(i64, Rect)> {
    let mut own = screen::panes().into_iter().filter(|p| p.pid == pid);
    let near = |p: &Pane| area.is_none_or(|a| a.starts_at(&p.spot, 6.0));
    own.find(near).map(|p| (p.id, p.spot))
}

fn find(id: usize) -> Result<Pane, String> {
    screen::panes()
        .into_iter()
        .find(|p| usize::try_from(p.id) == Ok(id))
        .ok_or("that window is not on screen any more".into())
}

/// Brings that window to the front, on whichever screen it is.
pub fn switch(id: usize) -> Result<String, String> {
    let p = find(id)?;
    let root = Root::of(p.pid);
    let raise = || {
        apps::raise(p.pid);
        if let Some(w) = tree::window_of(&p) {
            tree::raise(&w);
        }
    };
    let begun = Instant::now();
    raise();
    while begun.elapsed() < Duration::from_secs(2) {
        let there = root.window().and_then(|w| w.frame());
        let right = there.is_none_or(|f| f.starts_at(&p.spot, 5.0));
        if apps::frontmost().is_some_and(|f| f.pid == p.pid) && right {
            return Ok(format!("{} is in front", p.app));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(format!("{} did not come to the front", p.app))
}

/// The root of that window, for reading it without switching to it.
pub fn root(id: usize) -> Result<El, String> {
    tree::window_of(&find(id)?).ok_or("that window cannot be read".into())
}

pub fn shot(id: usize) -> Result<String, String> {
    eyes::window_jpeg(find(id)?.id)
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

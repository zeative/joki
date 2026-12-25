//! All the screens and windows the user is looking at, not just the active window.

use crate::os::photo::Photo;
use crate::os::tree::{self, El, Reader, Root};
use crate::os::{about, apps, clip, eyes, input, screen, Display, Pane, Point, Rect};
use joki_core::{Around, Pointed, Window};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How much of it the user can see, in percent, and the windows that cover the rest, front to back.
fn uncovered(all: &[Pane], i: usize, displays: &[Display]) -> (i32, Vec<usize>) {
    const ACROSS: usize = 16;
    const DOWN: usize = 12;
    let r = &all[i].spot;
    let (mut free, mut there) = (0, 0);
    let mut over = vec![];
    for k in 0..ACROSS * DOWN {
        let part = |n: usize, of: usize| (n as f64 + 0.5) / of as f64;
        let p = Point {
            x: r.x + r.w * part(k % ACROSS, ACROSS),
            y: r.y + r.h * part(k / ACROSS, DOWN),
        };
        if !displays.iter().any(|d| d.spot.holds(p)) {
            continue;
        }
        there += 1;
        match all[..i].iter().position(|front| front.spot.holds(p)) {
            None => free += 1,
            Some(n) if !over.contains(&n) => over.push(n),
            Some(_) => {}
        }
    }
    over.sort_unstable();
    // Less than this is only an edge that peeks out.
    let seen = 100 * free / there.max(1);
    (if seen < 3 { 0 } else { seen }, over)
}

/// The place on its display in percent: left, top, right and bottom.
fn percent(r: &Rect, on: &Rect) -> [i32; 4] {
    let part = |v: f64, from: f64, all: f64| ((v - from) * 100.0 / all.max(1.0)).round();
    [
        part(r.x, on.x, on.w),
        part(r.y, on.y, on.h),
        part(r.right(), on.x, on.w),
        part(r.bottom(), on.y, on.h),
    ]
    .map(|v| v.clamp(0.0, 100.0) as i32)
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

/// What is known about a window without going there.
#[derive(Clone, Default)]
struct Glimpse {
    title: String,
    text: Vec<String>,
    tabs: Vec<String>,
    url: Option<String>,
}

/// A glimpse of the window's content, enough to know what it is about.
fn glimpse(window: &El, area: &Rect, most: Duration) -> Glimpse {
    let begun = Instant::now();
    let reader = Reader::new();
    // The number says how far below a row of tabs it is, if it is below one.
    let mut queue = VecDeque::from([(window.clone(), None)]);
    let mut out = Glimpse {
        title: clip(&window.title()),
        ..Default::default()
    };
    let mut long = 0;
    for _ in 0..900 {
        let Some((el, under)) = queue.pop_front() else {
            break;
        };
        if long >= WORDS || begun.elapsed() > most {
            break;
        }
        let node = reader.read(&el);
        let role = node.role();
        let tab = role == "AXRadioButton" && under.is_some_and(|n: u8| n <= 3);
        if tab {
            // Tabs that do not fit into the row are still open.
            let name = node.label();
            if !name.is_empty() && out.tabs.len() < 30 {
                out.tabs.push(name.chars().take(60).collect());
            }
            continue;
        }
        if node.frame().is_some_and(|f| !f.overlaps(area)) || node.is_secret() {
            continue;
        }
        if role == "AXWebArea" && out.url.is_none() {
            out.url = Some(node.url()).filter(|u| !u.is_empty());
        }
        let said = match role.as_str() {
            "AXStaticText" | "AXTextArea" => clip(&node.value()),
            "AXWindow" | "AXGroup" | "AXToolbar" | "AXScrollArea" => String::new(),
            _ => node.label(),
        };
        if said.chars().count() > 1 && !out.text.contains(&said) {
            long += said.chars().count();
            out.text.push(said);
        }
        let under = match role.as_str() {
            "AXTabGroup" => Some(1),
            _ => under.map(|n| n + 1),
        };
        queue.extend(node.children().into_iter().map(|c| (c, under)));
    }
    out
}

/// At most this many characters are read from one window, and shown of one that is hardly visible.
const WORDS: usize = 2400;
const FEW: usize = 900;

/// As many lines as fit into that many characters.
fn within(text: Vec<String>, most: usize) -> Vec<String> {
    let mut long = 0;
    let fits = |l: &String| {
        long += l.chars().count();
        long <= most
    };
    text.into_iter().take_while(fits).collect()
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

/// The content of windows that were just read, so each step does not reread everything.
static KNOWN: Mutex<Option<HashMap<i64, (Instant, Glimpse)>>> = Mutex::new(None);
const KEEP: Duration = Duration::from_secs(4);
/// The same for a window behind others, which nobody watches and which hardly ever changes.
const KEEP_COVERED: Duration = Duration::from_secs(20);

/// Rereads if stale, for at most that long. `None` if time ran out and it has never been read.
fn look_at(p: &Pane, most: Option<Duration>, covered: bool) -> Option<Glimpse> {
    if is_own(p) {
        let all = OWN.lock().ok()?.clone();
        let lines = all.lines().map(clip).filter(|l| !l.is_empty());
        return Some(Glimpse {
            title: "Joki".into(),
            text: lines.take(60).collect(),
            ..Default::default()
        });
    }
    let old = KNOWN
        .lock()
        .ok()?
        .as_ref()
        .and_then(|m| m.get(&p.id).cloned());
    let keep = if covered { KEEP_COVERED } else { KEEP };
    let stale = old.as_ref().is_none_or(|(at, _)| at.elapsed() > keep);
    let Some(most) = most.filter(|_| stale) else {
        return old.map(|(_, g)| g);
    };
    // The name and the tabs can be read without this, and it is work for that app.
    let first = !covered && open_up(p.pid);
    let new = glimpse(&tree::window_of(p)?, &p.spot, most);
    let mut all = KNOWN.lock().ok()?;
    let all = all.get_or_insert_default();
    all.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(60));
    // The page is only being laid open now, so what is known so far is soon out of date.
    let early = KEEP - Duration::from_millis(500);
    let now = Instant::now();
    let at = now.checked_sub(early).filter(|_| first).unwrap_or(now);
    all.insert(p.id, (at, new.clone()));
    Some(new)
}

/// Browsers and many apps built like them only show their content to those who ask for it. `true` the
/// first time.
fn open_up(pid: i32) -> bool {
    static DONE: Mutex<Vec<i32>> = Mutex::new(vec![]);
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if done.contains(&pid) {
        return false;
    }
    done.push(pid);
    drop(done);
    Root::hurried(pid, 0.2).open_up(&apps::id_of(pid));
    true
}

/// The window Joki works in. Never one of its own: with that in front, it is still the one before it.
fn is_active(p: &Pane, front: Option<i32>, area: Option<&Rect>) -> bool {
    let there = |missing: bool| area.map_or(missing, |a| a.starts_at(&p.spot, 5.0));
    match front {
        _ if is_own(p) => false,
        Some(pid) => p.pid == pid && there(true),
        None => there(false),
    }
}

fn front() -> Option<i32> {
    let own = std::process::id() as i32;
    apps::frontmost().map(|f| f.pid).filter(|pid| *pid != own)
}

/// What the user is looking at across all screens, other than the active window. Without `fresh`, only
/// what is known already, which takes no time.
fn around(active: Option<Rect>, fresh: bool) -> Around {
    // Enough to tell every window apart. Nobody has more in sight.
    const MOST: usize = 24;
    about::pool(|| {
        let begun = Instant::now();
        let displays = screen::displays();
        let all: Vec<Pane> = screen::panes();
        let front = front();
        let mouse = input::mouse_position();
        let here = active.map_or(mouse, |a| a.centre());
        let home = screen_of(&displays, here);
        let on = |p: Point| displays.get(screen_of(&displays, p) - 1).map(|d| d.spot);
        let others = (0..all.len()).filter(|i| !is_active(&all[*i], front, active.as_ref()));
        let mut windows: Vec<(usize, i32, Vec<usize>)> = others
            .map(|i| {
                let (seen, over) = uncovered(&all, i, &displays);
                (i, seen, over)
            })
            .take(MOST)
            .collect();
        // The time to read them is short, so those that the user is most likely to mention go first:
        // the ones that are easy to see, and on the other screens that is most of them.
        windows.sort_by_key(|(i, seen, _)| {
            let away = screen_of(&displays, all[*i].spot.centre()) != home;
            (*seen == 0, !away, -seen)
        });
        let mut found: Vec<(usize, Window)> = vec![];
        for (i, seen, over) in windows {
            let p = &all[i];
            let spare = fresh && begun.elapsed() < Duration::from_millis(350);
            let known = look_at(p, spare.then_some(Duration::from_millis(140)), seen == 0);
            // Behind everything and without a name, there is nothing to say about it.
            if seen == 0 && known.as_ref().is_none_or(|g| g.title.is_empty()) {
                continue;
            }
            let g = known.unwrap_or_default();
            let mut behind: Vec<String> = vec![];
            for n in over {
                if !behind.contains(&all[n].app) {
                    behind.push(all[n].app.clone());
                }
            }
            let Ok(id) = usize::try_from(p.id) else {
                continue;
            };
            let window = Window {
                id,
                app: p.app.clone(),
                bundle_id: apps::id_of(p.pid),
                title: g.title,
                url: g.url,
                screen: screen_of(&displays, p.spot.centre()),
                at: on(p.spot.centre()).map_or([0; 4], |d| percent(&p.spot, &d)),
                seen,
                behind,
                tabs: g.tabs,
                text: match seen {
                    0 => vec![],
                    1..40 => within(g.text, FEW),
                    _ => within(g.text, WORDS),
                },
                own: is_own(p),
                front: is_own(p) && crate::desktop::user_was_in_joki(),
            };
            found.push((i, window));
        }
        // Front to back again.
        found.sort_by_key(|(i, _)| *i);
        let under = all.iter().find(|p| fresh && p.spot.holds(mouse));
        let pointed = under.filter(|p| !is_own(p)).and_then(|p| {
            let el = Root::hurried(p.pid, 0.2).at(mouse);
            let el = el.filter(|e| !e.is_secret())?;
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
            at: active.and_then(|a| Some(percent(&a, &on(a.centre())?))),
            pointed,
            windows: found.into_iter().map(|(_, w)| w).collect(),
        }
    })
}

/// A browser, by its name.
pub(crate) fn browses(app: &str) -> bool {
    const BROWSERS: &[&str] = &[
        "safari", "chrome", "chromium", "firefox", "edge", "brave", "opera", "vivaldi", "browser",
        "arc", "orion", "zen",
    ];
    let name = app.to_lowercase();
    name.split([' ', '-']).any(|w| BROWSERS.contains(&w))
}

/// The page in it may have changed since its address was read, and then nobody knows whether it may
/// be seen.
fn has_moved_on(p: &Pane) -> bool {
    if is_own(p) {
        return false;
    }
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, g)) = known.as_ref().and_then(|m| m.get(&p.id)).cloned() else {
        return true;
    };
    drop(known);
    (g.url.is_some() || browses(&p.app))
        && tree::window_of(p).is_none_or(|w| clip(&w.title()) != g.title)
}

/// Every screen as the user sees it, by its number. Of the ordinary windows only the active one and
/// those in `known` are in there.
pub fn photos(
    active: Option<Rect>,
    known: &[usize],
    private: &dyn Fn(&str, &str) -> bool,
) -> Vec<(usize, Photo)> {
    about::pool(|| {
        let displays = screen::displays();
        let all = screen::panes();
        let front = front();
        let hide: Vec<i64> = (0..all.len())
            .filter(|i| {
                let p = &all[*i];
                let listed = usize::try_from(p.id).is_ok_and(|id| known.contains(&id));
                let active = is_active(p, front, active.as_ref());
                !active && (!listed || uncovered(&all, *i, &displays).0 == 0 || has_moved_on(p))
            })
            .map(|i| all[i].id)
            .collect();
        // Wide enough to recognise everything. For reading there is the text, and `look`.
        let most = if displays.len() > 1 { 1092.0 } else { 1280.0 };
        match eyes::screens(&hide, private, most) {
            Ok(all) => all,
            Err(e) => {
                crate::log::write(&format!("no picture of the screens: {e}"));
                vec![]
            }
        }
    })
}

/// The other windows, being read while something else is done.
pub struct Soon {
    active: Option<Rect>,
    end: Instant,
    rx: Receiver<Around>,
}

impl Soon {
    pub fn begin(active: Option<Rect>) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(around(active, false));
            let _ = tx.send(around(active, true));
        });
        Self {
            active,
            end: Instant::now() + Duration::from_millis(280),
            rx,
        }
    }

    /// It was begun for this window.
    pub fn is_for(&self, active: Option<Rect>) -> bool {
        self.active == active
    }

    /// Never makes Joki wait. A stuck app can take long to answer, so past the limit every window is
    /// still there, with what was known about it before.
    pub fn get(self) -> Around {
        let left = || self.end.saturating_duration_since(Instant::now());
        // Without even that, there is nothing to say, so a little more patience pays off.
        let quick = self.rx.recv_timeout(Duration::from_millis(900));
        self.rx.recv_timeout(left()).or(quick).unwrap_or_default()
    }
}

/// Keeps what is known about the windows fresh while the conversation is open, so when the user
/// finishes speaking the context is already ready. `busy`: Joki is working. Then every app answers to
/// that alone, because a question from here would make it slower.
pub fn keep_watching(stop: joki_core::Cancel, busy: fn() -> bool) {
    std::thread::spawn(move || {
        // The very first picture can take the system more than a second. Nobody sees this one.
        about::pool(|| drop(eyes::screens(&[], &|_, _| false, 64.0)));
        while !stop.is_cancelled() {
            about::pool(|| {
                let (all, displays) = (screen::panes(), screen::displays());
                for (i, p) in all.iter().enumerate().take(16) {
                    if stop.is_cancelled() || busy() {
                        break;
                    }
                    let covered = uncovered(&all, i, &displays).0 == 0;
                    look_at(p, Some(Duration::from_millis(300)), covered);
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
    let a = Soon::begin(None).get();
    let windows: Vec<String> = a
        .windows
        .iter()
        .map(|w| format!("{}@{} ({} teks)", w.app, w.screen, w.text.len()))
        .collect();
    format!("{} [{}]", a.screens.join(", "), windows.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_behind_is_measured() {
        let pane = |id, x, y, w, h| Pane {
            id,
            pid: 1,
            app: format!("app {id}"),
            spot: Rect::new(x, y, w, h),
        };
        let displays =
            [Rect::new(0.0, 0.0, 1000.0, 800.0)].map(|spot| Display { spot, scale: 1.0 });
        let all = [
            pane(0, 500.0, 200.0, 400.0, 300.0),
            pane(1, 100.0, 100.0, 800.0, 600.0),
            pane(2, 120.0, 120.0, 300.0, 300.0),
            // Half of this one hangs off the screen, and that part is not hidden by anything.
            pane(3, 800.0, 710.0, 400.0, 80.0),
        ];
        assert_eq!(uncovered(&all, 0, &displays), (100, vec![]));
        assert_eq!(uncovered(&all, 1, &displays), (75, vec![0]));
        assert_eq!(uncovered(&all, 2, &displays), (0, vec![1]));
        assert_eq!(uncovered(&all, 3, &displays), (100, vec![]));
        assert_eq!(percent(&all[1].spot, &displays[0].spot), [10, 13, 90, 88]);
        assert_eq!(percent(&all[3].spot, &displays[0].spot), [80, 89, 100, 99]);
    }

    #[test]
    fn joki_never_works_in_its_own_window() {
        let pane = |pid, x| Pane {
            id: 1,
            pid,
            app: String::new(),
            spot: Rect::new(x, 50.0, 400.0, 300.0),
        };
        let area = Rect::new(10.0, 50.0, 400.0, 300.0);
        let own = pane(std::process::id() as i32, 10.0);
        assert!(!is_active(&own, None, Some(&area)) && !is_active(&own, Some(own.pid), None));
        assert!(is_active(&pane(-5, 10.0), Some(-5), Some(&area)));
        assert!(!is_active(&pane(-5, 90.0), Some(-5), Some(&area)));
        assert!(!is_active(&pane(-6, 10.0), Some(-5), Some(&area)));
        // Joki is in front, so only the place tells which one it was.
        assert!(is_active(&pane(-5, 10.0), None, Some(&area)));
        assert!(!is_active(&pane(-5, 10.0), None, None));
    }

    #[test]
    fn long_windows_are_shortened_by_whole_lines() {
        let text = ["abc", "defg", "hi"].map(String::from).to_vec();
        assert_eq!(within(text.clone(), 7), ["abc", "defg"]);
        assert_eq!(within(text, 100).len(), 3);
    }
}

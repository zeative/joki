//! What only the desktop itself knows under Wayland: which windows there are, where they are, and who is in
//! front. GNOME tells a small extension that Joki installs, and KDE a script that Joki gives it.

mod gnome;
mod kwin;

use super::{about, portal};
use crate::os::photo::Photo;
use crate::os::{Point, Rect};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// One window, as the desktop knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Win {
    pub id: i64,
    pub pid: i32,
    /// The two names of its program.
    pub class: (String, String),
    pub title: String,
    /// A normal window or a dialog, and not a panel.
    pub regular: bool,
    /// The window that it belongs to.
    pub over: Option<i64>,
    /// With its shadow, and without.
    pub outer: Rect,
    pub body: Rect,
    /// Its number on the X server, for an app that still uses that.
    pub in_x: Option<u32>,
}

/// Everything at one moment. The windows come frontmost first.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub front: Option<i64>,
    pub mouse: Option<Point>,
    pub windows: Vec<Win>,
}

/// One kind of desktop.
trait Host: Send + Sync {
    fn look(&self) -> Option<Look>;
    fn show(&self, id: i64);
    /// A part of a window, counted from its corner with the shadow, whatever lies over it.
    fn picture(&self, id: i64, part: Rect) -> Option<Photo>;
    /// Shortcuts that work everywhere. `false` if the desktop does not have them for others.
    fn keys(&self, _all: &[String], _pressed: fn(&str)) -> Result<bool, String> {
        Ok(false)
    }
    /// Esc is noticed while Joki works.
    fn escape(&self, _watched: bool) {}
    fn show_mouse(&self, _shown: bool) {}
    /// Clicks fall through that window of X11, or not any more.
    fn let_through(&self, _window: u32, _through: bool) {}
    /// Gets it ready. It may only be there after the next login.
    fn install(&self) -> Result<(), String>;
    fn has_pictures(&self) -> bool;
}

fn host() -> Option<&'static dyn Host> {
    static KNOWN: OnceLock<Option<Box<dyn Host>>> = OnceLock::new();
    let find = || -> Option<Box<dyn Host>> {
        if !about::on_wayland() {
            return None;
        }
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        match desktop.to_uppercase() {
            d if d.contains("GNOME") => Some(Box::new(gnome::Shell::new()?)),
            d if d.contains("KDE") => Some(Box::new(kwin::Kwin::new()?)),
            _ => None,
        }
    };
    KNOWN.get_or_init(find).as_deref()
}

/// There is a way to work with this desktop.
pub fn is_known() -> bool {
    host().is_some()
}

/// The desktop answers.
pub fn is_here() -> bool {
    look().is_some()
}

pub fn install() -> Result<(), String> {
    host().map_or(Ok(()), |h| h.install())
}

/// Several questions in a row are about the same moment.
const SAME: Duration = Duration::from_millis(12);
/// Until somebody has logged in again, it stays away.
const AWAY: Duration = Duration::from_secs(2);

type Known = (Instant, Option<Arc<Look>>);
static LAST: Mutex<Option<Known>> = Mutex::new(None);

/// `None` on X11, and where the desktop does not tell.
pub fn look() -> Option<Arc<Look>> {
    let host = host()?;
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, look)) = last.as_ref() {
        let keep = if look.is_some() { SAME } else { AWAY };
        if at.elapsed() < keep {
            return look.clone();
        }
    }
    let new = host.look().map(|mut l| {
        // Joki counts in the units of X11 everywhere, which its own windows use too.
        for w in &mut l.windows {
            (w.outer, w.body) = (portal::ours(w.outer), portal::ours(w.body));
        }
        l.mouse = l
            .mouse
            .map(|p| portal::ours(Rect::new(p.x, p.y, 0.0, 0.0)).centre());
        Arc::new(l)
    });
    *last = Some((Instant::now(), new.clone()));
    new
}

/// What was known is out of date, because Joki has just changed something.
pub fn forget() {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn find(id: i64) -> Option<Win> {
    look()?.windows.iter().find(|w| w.id == id).cloned()
}

pub fn show(id: i64) {
    if let Some(h) = host() {
        h.show(id);
        forget();
    }
}

/// A part of one window, in units of the whole screen.
pub fn picture(id: i64, part: Rect) -> Option<Photo> {
    let w = find(id)?;
    let part = part.meet(&w.body)?;
    // One unit of the screen can be several of the desktop.
    let k = portal::theirs(w.outer).w / w.outer.w.max(1.0);
    let inside = Rect::new(part.x - w.outer.x, part.y - w.outer.y, part.w, part.h);
    let [x, y, wide, tall] = inside.spot().map(|v| v * k);
    host()?.picture(id, Rect::new(x, y, wide, tall))
}

pub fn has_pictures() -> bool {
    host().is_some_and(|h| h.has_pictures()) && is_here()
}

pub fn keys(all: &[String], pressed: fn(&str)) -> Result<bool, String> {
    host().map_or(Ok(false), |h| h.keys(all, pressed))
}

/// When Joki last pressed Esc itself, which goes straight to the app.
static OWN_ESCAPE: Mutex<Option<Instant>> = Mutex::new(None);

pub fn own_escape() {
    *OWN_ESCAPE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    escape(false);
}

pub fn escape(watched: bool) {
    static NOW: Mutex<bool> = Mutex::new(false);
    let own = *OWN_ESCAPE.lock().unwrap_or_else(|e| e.into_inner());
    if watched && own.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
        return;
    }
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    if *now != watched {
        *now = watched;
        if let Some(h) = host() {
            h.escape(watched);
        }
    }
}

/// Esc was pressed since the last time this was asked.
static ESCAPED: AtomicBool = AtomicBool::new(false);

pub fn escaped() -> bool {
    ESCAPED.swap(false, Ordering::Relaxed)
}

pub fn show_mouse(shown: bool) {
    if let Some(h) = host() {
        h.show_mouse(shown);
    }
}

pub fn let_through(window: u32, through: bool) {
    if let Some(h) = host() {
        h.let_through(window, through);
    }
}

/// Something that only Joki and what it gave to the desktop know.
fn new_key() -> String {
    let mut all = [0u8; 16];
    // SAFETY: fills exactly this array. Without randomness from the system, nothing is safe anyway.
    let got = unsafe { libc::getrandom(all.as_mut_ptr().cast(), all.len(), 0) };
    assert_eq!(got, 16, "the system has no random numbers");
    all.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a Wayland session of GNOME or KDE with a few open windows. Run by hand.
    #[test]
    #[ignore]
    fn the_desktop_tells_its_windows() {
        let look = look().expect("the desktop does not answer");
        println!("front {:?}, mouse {:?}", look.front, look.mouse);
        look.windows.iter().for_each(|w| println!("  {w:?}"));
        let behind = look.windows.iter().filter(|w| w.regular);
        let behind = behind.last().unwrap().clone();
        show(behind.id);
        std::thread::sleep(Duration::from_millis(500));
        let now = super::look().unwrap();
        println!("showed {:?}, front {:?}", behind.title, now.front);
        assert_eq!(now.front, Some(behind.id));
        let photo = picture(behind.id, behind.body).map(|p| (p.w(), p.h()));
        println!("picture {photo:?} of {:?}", behind.body);
    }
}

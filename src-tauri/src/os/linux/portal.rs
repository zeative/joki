//! Under Wayland an app may not look at or touch others. The desktop portal can allow it: the user is
//! asked once, in a window of the desktop, and can take it back at any time. After that Joki sends the
//! mouse and the keyboard through it, and gets the picture of the displays.

use super::pipewire::{self, Screen};
use super::{about, desk};
use crate::os::{Point, Rect};
use joki_core::t;
use serde::Serialize;
use std::collections::HashMap;
use std::io::Write;
use std::os::fd::OwnedFd as Fd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use zbus::blocking::{connection::Builder, Connection, MessageIterator};
use zbus::zvariant::{DynamicType, ObjectPath, OwnedFd, OwnedObjectPath, OwnedValue, Value};
use zbus::MatchRule;

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
const CAST: &str = "org.freedesktop.portal.ScreenCast";

type Options<'a> = HashMap<&'a str, Value<'a>>;
type Answers = HashMap<String, OwnedValue>;

/// What the user has allowed, for as long as it lasts.
pub struct Portal {
    conn: Connection,
    session: OwnedObjectPath,
    pub screens: Vec<Screen>,
    over: Arc<AtomicBool>,
    /// When Joki last looked or did something.
    used: Mutex<Instant>,
}

/// The place of every display, as the desktop counts and as X11 does. They differ when the desktop makes
/// everything larger, and Joki's own windows live in the world of X11.
fn places() -> Vec<(Rect, Rect)> {
    let all = kept();
    let all = all.iter().flat_map(|p| &p.screens);
    all.map(|s| (s.there, s.spot)).collect()
}

pub(super) fn carried(r: Rect, places: impl Iterator<Item = (Rect, Rect)>) -> Rect {
    let c = r.centre();
    let far = |a: &Rect| {
        let (dx, dy) = (a.x.max(c.x.min(a.right())), a.y.max(c.y.min(a.bottom())));
        c.far_from(Point::new(dx, dy))
    };
    let near = places.min_by(|a, b| far(&a.0).total_cmp(&far(&b.0)));
    let Some((from, to)) = near.filter(|(a, b)| a != b) else {
        return r;
    };
    let k = to.w / from.w.max(1.0);
    let (x, y) = (to.x + (r.x - from.x) * k, to.y + (r.y - from.y) * k);
    Rect::new(x, y, r.w * k, r.h * k)
}

/// From the units of the desktop to those of X11.
pub fn ours(r: Rect) -> Rect {
    carried(r, places().into_iter())
}

pub fn theirs(r: Rect) -> Rect {
    carried(r, places().into_iter().map(|(a, b)| (b, a)))
}

fn kept() -> MutexGuard<'static, Option<Arc<Portal>>> {
    static KEPT: Mutex<Option<Arc<Portal>>> = Mutex::new(None);
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// `None` until the user has allowed it, and after they took it back.
pub fn portal() -> Option<Arc<Portal>> {
    let mut kept = kept();
    if kept
        .as_ref()
        .is_some_and(|p| p.over.load(Ordering::Relaxed))
    {
        *kept = None;
    }
    kept.clone()
}

/// The desktop has such a portal, and what else is needed.
pub fn exists() -> bool {
    // It may still be on its way right after the login, so only a yes is kept.
    static KNOWN: AtomicBool = AtomicBool::new(false);
    if KNOWN.load(Ordering::Relaxed) {
        return true;
    }
    let version = |face: &str| {
        let conn = Connection::session().ok()?;
        let ask = conn.call_method(
            Some(DESKTOP),
            PATH,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(face, "version"),
        );
        let said = ask.ok()?.body().deserialize::<OwnedValue>().ok()?;
        u32::try_from(said).ok()
    };
    let there = pipewire::exists() && version(REMOTE).is_some() && version(CAST).is_some();
    KNOWN.store(there, Ordering::Relaxed);
    there
}

/// What lets Joki in again without another question. The desktop gives a new one every time.
fn token() -> PathBuf {
    about::data().join("wayland.token")
}

/// The user has said yes before.
pub fn remembered() -> bool {
    token().exists()
}

/// Ready to work, if the user has ever allowed it.
pub fn ready() -> Result<(), String> {
    match portal() {
        Some(_) => Ok(()),
        None if remembered() => ask(),
        None => Err(no()),
    }
}

fn no() -> String {
    t(
        "Izin kendali layar belum dikasih. Nyalain \"Allow Remote Interaction\", terus Share.",
        "Screen control was not allowed. Turn on \"Allow Remote Interaction\", then Share.",
    )
    .into()
}

static ASKING: Mutex<()> = Mutex::new(());

fn refusal() -> MutexGuard<'static, Option<String>> {
    static LAST: Mutex<Option<String>> = Mutex::new(None);
    LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Why it did not work the last time, for the user to read.
pub fn refused() -> Option<String> {
    refusal().clone()
}

pub fn is_asking() -> bool {
    ASKING.try_lock().is_err()
}

/// Asks the user in a window of the desktop, unless they have said yes before. Waits for the answer.
pub fn ask() -> Result<(), String> {
    let _one = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    if portal().is_some() {
        return Ok(());
    }
    let had = remembered();
    let mut new = Portal::open();
    if had && new.is_err() && !remembered() {
        // What was allowed then does not fit any more, for example since there is another display.
        new = Portal::open();
    }
    *refusal() = new.as_ref().err().cloned();
    let new = Arc::new(new?);
    let weak = Arc::downgrade(&new);
    *kept() = Some(new);
    desk::escape(true);
    std::thread::spawn(move || {
        while let Some(p) = weak.upgrade() {
            p.rest();
            drop(p);
            std::thread::sleep(Duration::from_millis(500));
        }
    });
    Ok(())
}

/// One question to the portal. The answer comes later, as a signal.
fn request<B>(
    conn: &Connection,
    face: &str,
    what: &str,
    most: Duration,
    body: impl FnOnce(String) -> B,
) -> Result<Answers, String>
where
    B: Serialize + DynamicType,
{
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let fail = |e: zbus::Error| e.to_string();
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let name = format!("joki{}_{n}", std::process::id());
    let own = conn
        .unique_name()
        .map(|n| n.to_string())
        .unwrap_or_default();
    let own = own.trim_start_matches(':').replace('.', "_");
    let path = format!("/org/freedesktop/portal/desktop/request/{own}/{name}");
    // Listening starts before the question, so the answer cannot be missed.
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .and_then(|r| r.member("Response"))
        .and_then(|r| r.path(path.as_str()))
        .map_err(fail)?
        .build();
    let answers = MessageIterator::for_match_rule(rule, conn, Some(4)).map_err(fail)?;
    conn.call_method(Some(DESKTOP), PATH, Some(face), what, &body(name))
        .map_err(fail)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut answers = answers;
        let _ = tx.send(answers.next());
    });
    let said = rx.recv_timeout(most).map_err(|_| no())?;
    let said = said.ok_or_else(no)?.map_err(fail)?;
    let (code, answers) = said.body().deserialize::<(u32, Answers)>().map_err(fail)?;
    match code {
        0 => Ok(answers),
        _ => Err(no()),
    }
}

impl Portal {
    fn open() -> Result<Self, String> {
        const SOON: Duration = Duration::from_secs(10);
        /// Somebody has to read a window and press two buttons.
        const PATIENT: Duration = Duration::from_secs(180);
        let fail = |e: zbus::Error| e.to_string();
        let conn = Builder::session().map_err(fail)?;
        let conn = conn.method_timeout(SOON).build().map_err(fail)?;
        let made = request(&conn, REMOTE, "CreateSession", SOON, |name| {
            let mut o = Options::new();
            o.insert("session_handle_token", format!("{name}s").into());
            o.insert("handle_token", name.into());
            (o,)
        })?;
        let session = made.get("session_handle").and_then(|v| v.try_clone().ok());
        let session = session
            .and_then(|v| String::try_from(v).ok())
            .ok_or_else(no)?;
        let session = OwnedObjectPath::try_from(session).map_err(|e| e.to_string())?;
        let path = || ObjectPath::from(session.clone());
        let old = std::fs::read_to_string(token()).ok();
        let old = old.filter(|o| !o.is_empty());
        request(&conn, REMOTE, "SelectDevices", SOON, |name| {
            const KEYBOARD_AND_MOUSE: u32 = 1 | 2;
            const UNTIL_TAKEN_BACK: u32 = 2;
            let mut o = Options::new();
            o.insert("handle_token", name.into());
            o.insert("types", KEYBOARD_AND_MOUSE.into());
            o.insert("persist_mode", UNTIL_TAKEN_BACK.into());
            if let Some(old) = old {
                o.insert("restore_token", old.into());
            }
            (path(), o)
        })?;
        request(&conn, CAST, "SelectSources", SOON, |name| {
            const DISPLAYS: u32 = 1;
            const MOUSE_APART: u32 = 4;
            let mut o = Options::new();
            o.insert("handle_token", name.into());
            o.insert("types", DISPLAYS.into());
            o.insert("multiple", true.into());
            o.insert("cursor_mode", MOUSE_APART.into());
            (path(), o)
        })?;
        let mut given = request(&conn, REMOTE, "Start", PATIENT, |name| {
            let mut o = Options::new();
            o.insert("handle_token", name.into());
            (path(), "", o)
        })?;
        let mut take = |k: &str| given.remove(k);
        let devices = take("devices").and_then(|v| u32::try_from(v).ok());
        if devices.is_none_or(|d| d & 3 != 3) {
            let _ = std::fs::remove_file(token());
            return Err(no());
        }
        // Older desktops have none and ask every time, but the user has still said yes.
        let new = take("restore_token").and_then(|v| String::try_from(v).ok());
        let _ = std::fs::create_dir_all(about::data());
        let _ = std::fs::remove_file(token());
        if let Ok(mut f) = about::private_file(&token()) {
            let _ = f.write_all(new.unwrap_or_default().as_bytes());
        }
        type Streams = Vec<(u32, Answers)>;
        let streams = take("streams").and_then(|v| Streams::try_from(v).ok());
        let mut screens = vec![];
        for (node, about) in streams.unwrap_or_default() {
            let pair = |k: &str| {
                let v = about.get(k)?.try_clone().ok()?;
                <(i32, i32)>::try_from(v).ok()
            };
            let (x, y) = pair("position").unwrap_or((0, 0));
            let (w, h) = pair("size").unwrap_or((1920, 1080));
            let spot = Rect::new(x.into(), y.into(), w.into(), h.into());
            let door = conn
                .call_method(
                    Some(DESKTOP),
                    PATH,
                    Some(CAST),
                    "OpenPipeWireRemote",
                    &(path(), Options::new()),
                )
                .map_err(fail)?;
            let door: OwnedFd = door.body().deserialize().map_err(fail)?;
            screens.extend(Screen::open(Fd::from(door), node, spot));
        }
        if screens.is_empty() {
            return Err(t(
                "Gambar layarnya nggak masuk dari PipeWire.",
                "PipeWire did not give a picture of the screen.",
            )
            .into());
        }
        // Both lists have the same displays, so they are paired by where they are.
        let by_place = |a: &Rect, b: &Rect| (a.x, a.y).partial_cmp(&(b.x, b.y)).unwrap();
        let mut known: Vec<Rect> = super::screen::displays().iter().map(|d| d.spot).collect();
        known.sort_by(by_place);
        screens.sort_by(|a, b| by_place(&a.there, &b.there));
        // On a display that Joki cannot see, it would click in the wrong place.
        if screens.len() < known.len() {
            let _ = std::fs::remove_file(token());
            return Err(t(
                "Pilih semua layarnya di jendela itu, terus Share.",
                "Pick every screen in that window, then Share.",
            )
            .into());
        }
        if known.len() == screens.len() {
            for (s, spot) in screens.iter_mut().zip(known) {
                s.spot = spot;
            }
        }
        screens.sort_by(|a, b| {
            (a.spot.x != 0.0 || a.spot.y != 0.0).cmp(&(b.spot.x != 0.0 || b.spot.y != 0.0))
        });
        let over = Arc::new(AtomicBool::new(false));
        let this = Self {
            conn,
            session,
            screens,
            over,
            used: Mutex::new(Instant::now()),
        };
        this.watch();
        Ok(this)
    }

    /// The user can end it from the bar of the desktop.
    fn watch(&self) {
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.portal.Session")
            .and_then(|r| r.member("Closed"))
            .and_then(|r| r.path(self.session.as_str().to_owned()));
        let Ok(rule) = rule.map(|r| r.build().to_owned()) else {
            return;
        };
        let (conn, over) = (self.conn.clone(), self.over.clone());
        std::thread::spawn(move || {
            if let Ok(mut all) = MessageIterator::for_match_rule(rule, &conn, Some(2)) {
                let _ = all.next();
                over.store(true, Ordering::Relaxed);
                crate::log::write("the desktop has taken back the control of the screen");
            }
        });
    }

    /// Joki is about to look or to do something.
    fn stir(&self) {
        *self.used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        self.screens.iter().for_each(|s| s.wake(true));
    }

    /// Without anything to do, no pictures are made and Esc belongs to the user alone.
    fn rest(&self) {
        const LONG: Duration = Duration::from_secs(8);
        let idle = self
            .used
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .elapsed();
        if idle > LONG {
            self.screens.iter().for_each(|s| s.wake(false));
        }
        desk::escape(idle <= LONG);
    }

    /// One event. The portal works on several at once, so the next one has to wait until it has taken
    /// this one, or Ctrl is let go of before the key that it belongs to.
    fn send<B>(&self, what: &str, body: &B)
    where
        B: Serialize + DynamicType,
    {
        self.stir();
        let sent = self
            .conn
            .call_method(Some(DESKTOP), PATH, Some(REMOTE), what, body);
        if let Err(e) = sent {
            // It says no to everything once the user has ended it.
            crate::log::write(&format!("{what}: {e}"));
        }
    }

    fn session(&self) -> ObjectPath<'_> {
        self.session.as_ref()
    }

    pub fn move_mouse(&self, to: Point) {
        let on = self.screens.iter().find(|s| s.spot.holds(to));
        let Some(s) = on.or(self.screens.first()) else {
            return;
        };
        let k = s.there.w / s.spot.w.max(1.0);
        let at = |v: f64, from: f64, all: f64| ((v - from) * k).clamp(0.0, all - 1.0);
        let (x, y) = (at(to.x, s.spot.x, s.there.w), at(to.y, s.spot.y, s.there.h));
        let body = (self.session(), Options::new(), s.node, x, y);
        self.send("NotifyPointerMotionAbsolute", &body);
    }

    pub fn button(&self, right: bool, down: bool) {
        // As the kernel counts them.
        let button: i32 = if right { 0x111 } else { 0x110 };
        let body = (self.session(), Options::new(), button, u32::from(down));
        self.send("NotifyPointerButton", &body);
    }

    /// Whole notches, down or to the right.
    pub fn wheel(&self, sideways: bool, notches: i32) {
        let body = (self.session(), Options::new(), u32::from(sideways), notches);
        self.send("NotifyPointerAxisDiscrete", &body);
    }

    /// One key, by the number that X11 has for what is on it.
    pub fn key(&self, symbol: u32, down: bool) {
        let body = (
            self.session(),
            Options::new(),
            symbol as i32,
            u32::from(down),
        );
        self.send("NotifyKeyboardKeysym", &body);
    }

    pub fn mouse(&self) -> Option<Point> {
        self.screens.iter().find_map(Screen::mouse)
    }

    /// The display with that place, with its pictures on their way.
    pub fn screen_at(&self, p: Point) -> Option<&Screen> {
        self.stir();
        let on = self.screens.iter().find(|s| s.spot.holds(p));
        on.or(self.screens.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Needs a Wayland session where somebody says yes, as `scripts/linux-wayland.sh` gives.
    #[test]
    #[ignore]
    fn the_portal_lets_joki_in() {
        assert!(exists());
        let begun = Instant::now();
        ask().unwrap();
        println!("allowed after {} ms", begun.elapsed().as_millis());
        let p = portal().unwrap();
        let s = &p.screens[0];
        println!("display {:?}", s.spot);
        p.move_mouse(Point::new(300.0, 200.0));
        std::thread::sleep(Duration::from_millis(300));
        println!("mouse {:?}", p.mouse());
        let begun = Instant::now();
        for i in 0..500 {
            p.move_mouse(Point::new(300.0 + f64::from(i % 200), 200.0));
        }
        println!("500 moves in {} ms", begun.elapsed().as_millis());
        p.move_mouse(Point::new(300.0, 200.0));
        std::thread::sleep(Duration::from_millis(300));
        p.move_mouse(Point::new(705.0, 420.0));
        for down in [true, false] {
            p.button(false, down);
            std::thread::sleep(Duration::from_millis(20));
        }
        p.wheel(false, 1);
        std::thread::sleep(Duration::from_millis(300));
        // For trying out how the desktop takes keys.
        for wait in [0, 20] {
            for (key, down) in [(0xffe3, true), (0x77, true), (0x77, false), (0xffe3, false)] {
                p.key(key, down);
                std::thread::sleep(Duration::from_millis(wait));
            }
            p.key(0x41, true);
            p.key(0x41, false);
            std::thread::sleep(Duration::from_millis(300));
        }
        let begun = Instant::now();
        let photo = s.take(s.spot).unwrap();
        println!(
            "picture {} x {} in {} ms",
            photo.w(),
            photo.h(),
            begun.elapsed().as_millis()
        );
        let begun = Instant::now();
        let words = photo.words().unwrap();
        println!(
            "{} words in {} ms",
            words.len(),
            begun.elapsed().as_millis()
        );
        words.iter().take(12).for_each(|w| println!("  {w:?}"));
        assert!(p
            .mouse()
            .is_some_and(|m| m.far_from(Point::new(300.0, 200.0)) < 3.0));
        assert!(photo.w() > 1000 && remembered());
    }
}

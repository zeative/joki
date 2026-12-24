//! The elements of other apps, through AT-SPI2.
//!
//! An app answers one small question at a time, so a window is read in layers: all children of an
//! element are asked for their kind, state and place at once, and then those that can be seen for their
//! name, text and children. That way a window takes about as long as on the Mac.

use super::bus::{self, bus, Answer, Bus, Patience, Ref, Reply};
use super::bus::{ACCESSIBLE, ACTION, COMPONENT, DOCUMENT, SELECTION, TABLE, TEXT, VALUE};
use super::roles::{self, role, state};
use super::seat::{self, Seat};
use super::x::x;
use super::{apps, focus, input, wins};
use crate::os::{clip, Mods, Number, Pane, Point, Rect, Selection};
use joki_core::{t, tr};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt as _};

const PATIENCE: Duration = Duration::from_millis(400);
/// More children than this are only read as far as they can be seen.
const LONG: i32 = 400;

/// Tells apps to show their elements, and checks that there is a way to read them.
pub fn ready() -> Result<(), String> {
    static ON: OnceLock<()> = OnceLock::new();
    if ON.get().is_none() {
        let on = bus::switch_on();
        if let Err(e) = &on {
            crate::log::write(&format!("accessibility: {e}"));
        }
        if on.is_ok() && bus().is_some() {
            let _ = ON.set(());
        }
    }
    match ON.get() {
        Some(()) => Ok(()),
        None => Err(t(
            "Aksesibilitas di sistem ini belum jalan. Pasang at-spi2-core, terus login ulang.",
            "Accessibility is not running on this system. Install at-spi2-core, then log in again.",
        )
        .into()),
    }
}

/// Called at the start. The limit itself belongs to every question.
pub fn limit_patience() {
    std::thread::spawn(|| drop(ready()));
}

/// An app on the accessibility bus.
#[derive(Clone)]
pub struct App {
    /// Its name on the bus.
    pub name: String,
    /// Its own name, and the library that its windows are made with.
    title: String,
    pub toolkit: String,
    pid: i32,
    pub patience: Patience,
    /// Whether it says of every element that it is shown, or only of its windows. `None` if all versions
    /// of its toolkit do.
    vague: Option<Arc<OnceLock<bool>>>,
}

/// GTK 4 did not say of every element that it is shown at first.
fn may_be_vague(toolkit: &str, version: &str) -> bool {
    let mut parts = version.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
    toolkit == "GTK" && parts.next() == Some(4) && parts.next().is_some_and(|n| n < 14)
}

impl App {
    fn read(bus: &Bus, name: &str) -> Self {
        const APPLICATION: &str = "org.a11y.atspi.Application";
        let patience = Patience::new(PATIENCE);
        let pid = bus.process(name);
        let title = bus.property(name, bus::ROOT, ACCESSIBLE, "Name");
        let toolkit = bus.property(name, bus::ROOT, APPLICATION, "ToolkitName");
        let version = bus.property(name, bus::ROOT, APPLICATION, "Version");
        let toolkit = toolkit.text(&patience);
        let vague = may_be_vague(&toolkit, &version.text(&patience));
        Self {
            name: name.into(),
            title: title.text(&patience),
            vague: vague.then(Arc::default),
            toolkit,
            pid: pid.read::<u32>(&patience).unwrap_or(0) as i32,
            patience,
        }
    }

    #[cfg(test)]
    pub fn named(title: &str, toolkit: &str) -> Self {
        Self {
            name: ":1.1".into(),
            title: title.into(),
            toolkit: toolkit.into(),
            pid: 1,
            patience: Patience::new(PATIENCE),
            vague: None,
        }
    }

    /// The states of something, as if it had always said which are shown.
    fn states(&self, said: Option<Vec<u32>>) -> u64 {
        self.shown(state::read(said))
    }

    pub fn shown(&self, now: u64) -> u64 {
        let vague = self.vague.as_ref().and_then(|v| v.get().copied());
        match vague == Some(true) && now & state::VISIBLE != 0 {
            true => now | state::SHOWING,
            false => now,
        }
    }

    /// What fills a window that is shown must be shown too.
    pub fn learn(&self, bus: &Bus, window: &Ref) {
        let Some(vague) = self.vague.as_ref().filter(|v| v.get().is_none()) else {
            return;
        };
        let p = &self.patience;
        let first = bus.ask(
            &window.0,
            window.1.as_str(),
            ACCESSIBLE,
            "GetChildAtIndex",
            &0i32,
        );
        let Some(first) = first.read::<Ref>(p) else {
            return;
        };
        let now = bus.ask(&first.0, first.1.as_str(), ACCESSIBLE, "GetState", &());
        let now = state::read(now.read(p));
        if now & state::VISIBLE != 0 {
            let _ = vague.set(now & state::SHOWING == 0);
        }
    }

    /// LibreOffice draws most of its window itself, inside a window of GTK.
    pub fn embeds(&self) -> bool {
        self.title == "soffice"
    }

    /// It shows pages, or draws its window like one.
    fn is_web(&self) -> bool {
        self.toolkit == "Chromium" || self.has_holes()
    }

    /// Under Wayland, Chromium counts its own buttons in the units of the desktop, and what is on a page in
    /// the pixels of the screen.
    fn is_uneven(&self, seat: &Option<Arc<Seat>>) -> bool {
        self.toolkit == "Chromium" && seat.as_ref().is_some_and(|s| s.is_scaled())
    }

    /// A place on the screen, the way the app wants to be asked what lies there. Browsers want the pixels of
    /// the screen, also where they count in larger units themselves.
    fn point(&self, seat: &Seat, p: Point) -> (i32, i32) {
        match self.is_web() && seat.is_scaled() {
            true => seat.in_pixels().back(p),
            false => seat.back(p),
        }
    }

    /// Text lies in the elements around it, with a hole for every child. Chromium has an element for
    /// each piece of text, as the Mac.
    fn has_holes(&self) -> bool {
        self.toolkit == "Gecko" || self.toolkit.starts_with("WebKit")
    }

    fn called(name: &str) -> Option<Arc<App>> {
        static ALL: Mutex<Option<HashMap<String, Arc<App>>>> = Mutex::new(None);
        let all = || ALL.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = all().as_ref().and_then(|m| m.get(name).cloned()) {
            return Some(a);
        }
        let new = Arc::new(App::read(&*bus()?, name));
        // An app that has only just started may not know this yet, so then it is asked again.
        if new.pid != 0 && !new.toolkit.is_empty() {
            let mut all = all();
            let all = all.get_or_insert_default();
            all.retain(|_, a| apps::is_alive(a.pid));
            all.insert(name.into(), new.clone());
        }
        Some(new)
    }

    fn of(pid: i32) -> Option<Arc<App>> {
        let all: Vec<Arc<App>> = bus()?
            .apps()
            .into_iter()
            .filter_map(|(name, _)| App::called(&name))
            .collect();
        if let Some(a) = all.iter().rev().find(|a| a.pid == pid) {
            return Some(a.clone());
        }
        // An app in a sandbox talks through another process, so it is known by its window.
        let front = seat::front(pid).filter(|f| !f.title.is_empty())?;
        let owners: Vec<i32> = wins::all().into_iter().filter_map(wins::pid).collect();
        let own = std::process::id() as i32;
        let free = all
            .into_iter()
            .filter(|a| a.pid != own && !owners.contains(&a.pid));
        let same = |a: &Arc<App>| seat::tops(a).iter().any(|t| t.name == front.title);
        free.into_iter().find(same)
    }
}

/// A piece of text between the children of an element.
#[derive(Clone)]
struct Run {
    from: i32,
    to: i32,
    text: Arc<str>,
}

pub type Place = Arc<OnceLock<Option<Arc<Seat>>>>;

/// One element of another app.
#[derive(Clone)]
pub struct El {
    pub(super) app: Arc<App>,
    path: Arc<str>,
    run: Option<Run>,
    seat: Place,
}

impl PartialEq for El {
    fn eq(&self, other: &Self) -> bool {
        let run = |e: &Self| e.run.as_ref().map(|r| r.from);
        self.path == other.path && self.app.name == other.app.name && run(self) == run(other)
    }
}

impl Eq for El {}

impl Hash for El {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.path.hash(h);
        self.run.as_ref().map(|r| r.from).hash(h);
    }
}

fn known(seat: Seat) -> Place {
    Arc::new(OnceLock::from(Some(Arc::new(seat))))
}

/// Hidden text: whatever the app calls the field, only dots are shown.
fn is_dots(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| "•●∙⬤*\u{2022}".contains(c))
}

/// Where a page is. Each browser has its own word for it.
fn address(notes: Option<HashMap<String, String>>) -> String {
    let mut notes = notes.unwrap_or_default();
    let found = ["DocURL", "URI"].iter().find_map(|k| notes.remove(*k));
    found.unwrap_or_default()
}

/// The character that stands in the text of an element where a child is.
const HOLE: char = '\u{fffc}';

fn whole(text: &str) -> String {
    text.replace(HOLE, "")
}

/// Positions in AT-SPI count characters, and those above this file count UTF-16 units.
fn units(text: &str, chars: i32) -> isize {
    let n = usize::try_from(chars).unwrap_or(0);
    text.chars().take(n).map(char::len_utf16).sum::<usize>() as isize
}

fn chars(text: &str, units: isize) -> i32 {
    let mut left = units;
    let mut n = 0;
    for c in text.chars() {
        if left <= 0 {
            break;
        }
        left -= c.len_utf16() as isize;
        n += 1;
    }
    n
}

impl El {
    fn new(app: &Arc<App>, path: &str, seat: Place) -> Self {
        Self {
            app: app.clone(),
            path: path.into(),
            run: None,
            seat,
        }
    }

    /// Another element, in the same window as this one.
    fn beyond(&self, to: &Ref, seat: &Place) -> Option<El> {
        if to.1.as_str() == "/org/a11y/atspi/null" || to.0.is_empty() {
            return None;
        }
        // A page can live in a process of its own.
        let app = match to.0 == self.app.name {
            true => self.app.clone(),
            false => {
                let mut app = (*App::called(&to.0)?).clone();
                app.patience = app.patience.of(self.app.patience.most);
                Arc::new(app)
            }
        };
        Some(El::new(&app, to.1.as_str(), seat.clone()))
    }

    pub(super) fn ask<B>(&self, bus: &Bus, face: &str, what: &str, with: &B) -> Answer
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        bus.ask(&self.app.name, &self.path, face, what, with)
    }

    pub(super) fn property(&self, bus: &Bus, face: &str, name: &str) -> Answer {
        bus.property(&self.app.name, &self.path, face, name)
    }

    pub(super) fn read<T, B>(&self, face: &str, what: &str, with: &B) -> Option<T>
    where
        T: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        self.ask(&*bus()?, face, what, with)
            .read(&self.app.patience)
    }

    /// It can answer questions of that kind. GTK complains loudly about any other.
    fn has(&self, face: &str) -> bool {
        let all: Option<Vec<String>> = self.read(ACCESSIBLE, "GetInterfaces", &());
        all.is_some_and(|all| all.iter().any(|f| f == face))
    }

    fn name(&self) -> String {
        let name = |b: Arc<Bus>| {
            self.property(&b, ACCESSIBLE, "Name")
                .text(&self.app.patience)
        };
        bus().map(name).unwrap_or_default()
    }

    pub(super) fn kind(&self) -> Option<(u32, u64)> {
        let bus = bus()?;
        let kind = self.ask(&bus, ACCESSIBLE, "GetRole", &());
        let now = self.ask(&bus, ACCESSIBLE, "GetState", &());
        let p = &self.app.patience;
        Some((kind.read(p)?, self.app.states(now.read(p))))
    }

    fn seat(&self) -> Option<Arc<Seat>> {
        self.seat.get_or_init(|| self.climb()).clone()
    }

    /// Finds the window that it is in, for an element that was not reached from there.
    fn climb(&self) -> Option<Arc<Seat>> {
        let nowhere = Place::default();
        let mut here = self.clone();
        let mut drawn = false;
        let mut page = None;
        for _ in 0..60 {
            let bus = bus()?;
            let up = here.property(&bus, ACCESSIBLE, "Parent");
            let kind = here.ask(&bus, ACCESSIBLE, "GetRole", &());
            let kind = kind.read(&here.app.patience);
            drawn |= kind == Some(role::ROOT_PANE);
            if kind == Some(role::DOCUMENT_WEB) {
                page = Some(here.clone());
            }
            let up = up.property::<zbus::zvariant::OwnedValue>(&here.app.patience);
            let up = up.and_then(|v| Ref::try_from(v).ok());
            match up.and_then(|u| here.beyond(&u, &nowhere)) {
                Some(p) if &*p.path != bus::ROOT => here = p,
                _ => break,
            }
        }
        let tops = seat::tops(&here.app);
        let own = tops.iter().find(|t| t.at.1.as_str() == &*here.path);
        // The same window can have two elements, one from each library that draws in it.
        let frame = match own.filter(|t| !t.name.is_empty()) {
            Some(top) => {
                let all = wins::all().into_iter();
                let mut own = all.filter(|w| wins::pid(*w) == Some(here.app.pid));
                let same = |w: &wins::Id| wins::title(*w).starts_with(top.name.trim());
                own.find(same).and_then(seat::frame)
            }
            None => None,
        };
        let frame = frame.or_else(|| seat::front(here.app.pid))?;
        let seat = seat::find(&frame, &here.app)?;
        match drawn && here.app.embeds() {
            true => {
                let top = El::new(&here.app, seat.top.1.as_str(), known(seat.clone()));
                let pane = top.seek(12, |kind, _| kind == role::ROOT_PANE);
                pane.and_then(|p| p.seat()).or(Some(Arc::new(seat)))
            }
            false => {
                let seat = Arc::new(seat);
                let own = known((*seat).clone());
                let uneven = here.app.is_uneven(&Some(seat.clone()));
                let page = page
                    .filter(|_| uneven)
                    .map(|p| El::new(&p.app, &p.path, own));
                let around = page.as_ref().and_then(El::parent);
                match page.zip(around) {
                    Some((p, a)) if p.is_sharper_than(&a) => Some(Arc::new(seat.in_pixels())),
                    _ => Some(seat),
                }
            }
        }
    }

    /// The first element inside it of that kind, not deeper than so many levels.
    fn seek(&self, deep: usize, is: impl Fn(u32, u64) -> bool) -> Option<El> {
        const MOST: usize = 250;
        let mut layer = self.children();
        let mut seen = 0;
        for _ in 0..deep {
            let kinds = kinds(&layer);
            let mut next = vec![];
            for (el, kind) in layer.iter().zip(&kinds) {
                let Some((kind, now)) = *kind else { continue };
                if is(kind, now) {
                    return Some(el.clone());
                }
                seen += 1;
                let shown = now & state::SHOWING != 0;
                if seen < MOST && shown && !roles::is_long(kind, now) && !roles::is_whole(kind) {
                    next.push(el.clone());
                }
            }
            layer = children_of(&next);
            if layer.is_empty() {
                return None;
            }
        }
        None
    }

    /// Everything inside it of that kind that can be seen, among the first so many elements.
    pub(super) fn gather(&self, most: usize, is: impl Fn(u32, u64) -> bool) -> Vec<El> {
        let mut layer = self.children();
        let mut out = vec![];
        let mut seen = 0;
        while !layer.is_empty() && seen < most {
            seen += layer.len();
            let mut next = vec![];
            for (el, kind) in layer.iter().zip(kinds(&layer)) {
                let Some((kind, now)) = kind.filter(|k| k.1 & state::SHOWING != 0) else {
                    continue;
                };
                if is(kind, now) {
                    out.push(el.clone());
                }
                if !roles::is_whole(kind) {
                    next.push(el.clone());
                }
            }
            layer = children_of(&next);
        }
        out
    }

    /// The element that an answer leads to.
    pub(super) fn reached(&self, answer: &Answer) -> Option<El> {
        let to: Ref = answer.read(&self.app.patience)?;
        self.beyond(&to, &self.seat)
    }

    /// For a question whose answer does not matter.
    pub(super) fn call(&self, face: &str, what: &str) {
        if let Some(bus) = bus() {
            let _ = self.ask(&bus, face, what, &()).wait(&self.app.patience);
        }
    }

    pub(super) fn is_qt(&self) -> bool {
        self.app.toolkit == "Qt"
    }

    /// The desktop opens windows for apps in a sandbox, through a program of its own.
    pub(super) fn is_portal(&self) -> bool {
        self.app.title.contains("portal")
    }

    /// What an empty field says about itself.
    pub(super) fn hint(&self) -> String {
        self.notes().remove("placeholder-text").unwrap_or_default()
    }

    pub(super) fn set_text(&self, text: &str) {
        const EDITABLE: &str = "org.a11y.atspi.EditableText";
        let _: Option<bool> = self.read(EDITABLE, "SetTextContents", &text);
    }

    fn place(&self) -> Option<Rect> {
        let seat = self.seat()?;
        if self.run.is_none() && seat.top.1.as_str() == &*self.path {
            // The window may have been moved since.
            return wins::body(seat.window);
        }
        let bus = bus()?;
        self.nudge(&bus, &seat);
        let said = self.ask_place(&bus, seat.count);
        // What counts from the corner of its window moves along with that.
        let seat = seat.now();
        Some(seat.place(said.read(&self.app.patience)?))
    }

    /// Chromium only passes on every half second what has moved on a page. The question what lies at
    /// some place makes it do that at once.
    fn nudge(&self, bus: &Bus, seat: &Seat) {
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        if self.app.toolkit != "Chromium" {
            return;
        }
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|t| t.elapsed() < Duration::from_millis(10)) {
            return;
        }
        *last = Some(Instant::now());
        let (x, y) = self.app.point(seat, seat.body.centre());
        let (who, path) = (&seat.top.0, seat.top.1.as_str());
        let at = (x, y, seat.count);
        drop(bus.ask(who, path, COMPONENT, "GetAccessibleAtPoint", &at));
    }

    fn ask_place(&self, bus: &Bus, count: u32) -> Answer {
        match &self.run {
            Some(r) => self.ask(bus, TEXT, "GetRangeExtents", &(r.from, r.to, count)),
            None => self.ask(bus, COMPONENT, "GetExtents", &count),
        }
    }

    fn words(&self) -> String {
        match &self.run {
            Some(r) => r.text.to_string(),
            None => self
                .read(TEXT, "GetText", &(0i32, -1i32))
                .unwrap_or_default(),
        }
    }

    fn notes(&self) -> HashMap<String, String> {
        self.read(ACCESSIBLE, "GetAttributes", &())
            .unwrap_or_default()
    }

    /// The names of what can be done with it, in their order. They are asked for one by one, because Chrome
    /// on Ubuntu 22.04 crashes when it is asked for all at once.
    fn actions(&self) -> Vec<String> {
        const MOST: i32 = 12;
        let Some(bus) = bus() else { return vec![] };
        let p = &self.app.patience;
        let count = self.property(&bus, ACTION, "NActions").property::<i32>(p);
        let all = 0..count.unwrap_or(0).min(MOST);
        let asked: Vec<Answer> = all.map(|i| self.ask(&bus, ACTION, "GetName", &i)).collect();
        let names = asked.iter().map(|a| a.read(p).unwrap_or_default());
        names.collect()
    }

    /// `true` if it was taken, or if the app is too busy with it to answer.
    fn act(&self, wanted: &[&str]) -> bool {
        let all = self.actions();
        let is = |w: &&str| {
            all.iter()
                .position(|name| name.trim().eq_ignore_ascii_case(w))
        };
        let Some(i) = wanted.iter().find_map(is) else {
            return false;
        };
        let Some(bus) = bus() else { return false };
        match self
            .ask(&bus, ACTION, "DoAction", &(i as i32))
            .wait(&self.app.patience)
        {
            Reply::Got(m) => m.body().deserialize::<bool>().unwrap_or(false),
            Reply::Late => true,
            Reply::Refused => false,
        }
    }
}

fn kinds(all: &[El]) -> Vec<Option<(u32, u64)>> {
    let Some(bus) = bus() else {
        return vec![None; all.len()];
    };
    let ask = |e: &El| {
        let kind = e.ask(&bus, ACCESSIBLE, "GetRole", &());
        (kind, e.ask(&bus, ACCESSIBLE, "GetState", &()))
    };
    let asked: Vec<_> = all.iter().map(ask).collect();
    let read = asked.iter().zip(all).map(|((kind, now), e)| {
        let p = &e.app.patience;
        Some((kind.read(p)?, e.app.states(now.read(p))))
    });
    read.collect()
}

/// The children of all of them together.
fn children_of(all: &[El]) -> Vec<El> {
    let Some(bus) = bus() else { return vec![] };
    let ask = |e: &El| e.ask(&bus, ACCESSIBLE, "GetChildren", &());
    let asked: Vec<_> = all.iter().map(ask).collect();
    let mut out = vec![];
    for (el, a) in all.iter().zip(&asked) {
        let refs: Vec<Ref> = a.read(&el.app.patience).unwrap_or_default();
        out.extend(el.adopt(&refs));
    }
    out
}

impl El {
    /// Its children as elements. A part that another library draws may count from another corner.
    fn adopt(&self, refs: &[Ref]) -> Vec<El> {
        let all = refs.iter().filter_map(|r| self.beyond(r, &self.seat));
        let mut all: Vec<El> = all.collect();
        if self.seat().is_some_and(|s| s.has_popups()) {
            self.lift(&mut all);
        }
        if self.app.is_uneven(&self.seat()) {
            let kinds = kinds(&all);
            for (el, kind) in all.iter_mut().zip(kinds) {
                if kind.is_some_and(|k| k.0 == role::DOCUMENT_WEB) && el.is_sharper_than(self) {
                    el.seat = self
                        .seat()
                        .map(|s| known(s.in_pixels()))
                        .unwrap_or_default();
                }
            }
        }
        if !self.app.embeds() {
            return all;
        }
        let kinds = kinds(&all);
        for (el, kind) in all.iter_mut().zip(kinds) {
            if kind.is_none_or(|k| k.0 != role::ROOT_PANE) {
                continue;
            }
            // It fills its parent, so both must start at the same place.
            let both = self.place().zip(el.place());
            let same = |a: &Rect, b: &Rect| (a.w - b.w).abs() < 3.0 && (a.h - b.h).abs() < 3.0;
            if let (Some((a, b)), Some(seat)) = (both, self.seat()) {
                if same(&a, &b) && seat.count == seat::SCREEN {
                    el.seat = known(seat.shifted(Point::new(a.x - b.x, a.y - b.y)));
                }
            }
        }
        all
    }

    /// A page fills the element around it. If it seems to be larger, it counts in smaller units.
    fn is_sharper_than(&self, around: &El) -> bool {
        let both = self.place().zip(around.place());
        both.is_some_and(|(own, around)| own.w > around.w * 1.15)
    }

    /// Those children that are shown in a popup count from there, and not from the window.
    fn lift(&self, all: &mut [El]) {
        let (Some(bus), Some(seat)) = (bus(), self.seat()) else {
            return;
        };
        match self.app.toolkit.as_str() {
            "GTK" => {
                let ask = |e: &El| e.ask_place(&bus, seat::WINDOW);
                let asked: Vec<_> = all.iter().map(ask).collect();
                for (el, a) in all.iter_mut().zip(asked) {
                    let said = a.read::<(i32, i32, i32, i32)>(&el.app.patience);
                    let said = said.map(|(x, y, w, h)| [x, y, w, h].map(f64::from));
                    let said = said.map(|[x, y, w, h]| Rect::new(x, y, w, h));
                    if let Some(s) = said.and_then(|r| seat.popped(&r)) {
                        let place = known(s);
                        el.seat = place;
                        let mut known = popovers();
                        known.retain(|(e, _)| e != el);
                        known.push((el.clone(), Instant::now()));
                    }
                }
            }
            "gtk" if !wins::knows_its_place(seat.window) => {
                let opens = |k: (u32, u64)| matches!(k.0, role::MENU | role::COMBO_BOX);
                if self.kind().is_some_and(opens) {
                    if let Some(s) = seat.hanging() {
                        let place = known(s);
                        all.iter_mut().for_each(|e| e.seat = place.clone());
                    }
                }
            }
            _ => {}
        }
    }

    /// The deepest one below it at that place, going by where they say they are.
    fn deepest(&self, p: Point) -> El {
        let mut here = self.clone();
        for _ in 0..40 {
            let holds = |e: &El| e.frame().is_some_and(|f| f.holds(p));
            match here.children().into_iter().rev().find(holds) {
                Some(e) => here = e,
                None => break,
            }
        }
        here
    }

    /// The cell or the row that the user is on, if this is the list around them.
    fn chosen(self) -> El {
        let long = |k: (u32, u64)| k.1 & state::MANAGES_DESCENDANTS != 0;
        if !self.kind().is_some_and(long) || !self.has(SELECTION) {
            return self;
        }
        let one: Option<Ref> = self.read(SELECTION, "GetSelectedChild", &0i32);
        let one = one.and_then(|r| self.beyond(&r, &self.seat));
        one.unwrap_or(self)
    }

    /// The children that can be seen, of a list or a table that may have a million of them.
    fn in_sight(&self) -> Vec<El> {
        const MOST_ROWS: i32 = 90;
        const MOST_COLUMNS: i32 = 40;
        let (Some(bus), Some(seat)) = (bus(), self.seat()) else {
            return vec![];
        };
        let p = &self.app.patience;
        let area = self.place().and_then(|r| r.meet(&seat.body));
        let hit = |x: f64, y: f64| {
            let (x, y) = self.app.point(&seat, Point::new(x, y));
            let r: Ref = self.read(COMPONENT, "GetAccessibleAtPoint", &(x, y, seat.count))?;
            let el = self.beyond(&r, &self.seat).filter(|e| e != self)?;
            el.read::<i32, _>(ACCESSIBLE, "GetIndexInParent", &())
                .filter(|i| *i >= 0)
        };
        let ends = area.and_then(|a| {
            // Below a row of headings, if the first try lands on it.
            let first = [4.0, 34.0, 64.0]
                .iter()
                .find_map(|d| hit(a.x + 4.0, a.y + d));
            let last = [4.0, 24.0, 64.0, 140.0].iter().find_map(|d| {
                hit(a.right() - d, a.bottom() - 4.0).or_else(|| hit(a.x + 4.0, a.bottom() - d))
            });
            Some((first?, last?))
        });
        let (first, last) = ends.unwrap_or((0, 200));
        let cell = |i: i32| {
            let row = self.ask(&bus, TABLE, "GetRowAtIndex", &i);
            let column = self.ask(&bus, TABLE, "GetColumnAtIndex", &i);
            Some((row.read::<i32>(p)?, column.read::<i32>(p)?))
        };
        let asked: Vec<Answer> = match ends.and(cell(first).zip(cell(last))) {
            Some(((r0, c0), (r1, c1))) => {
                let rows = r0.min(r1)..=r1.max(r0).min(r0.min(r1) + MOST_ROWS);
                let columns = c0.min(c1)..=c1.max(c0).min(c0.min(c1) + MOST_COLUMNS);
                let all = rows.flat_map(|r| columns.clone().map(move |c| (r, c)));
                all.map(|at| self.ask(&bus, TABLE, "GetAccessibleAt", &at))
                    .collect()
            }
            None => (first.min(last)..=last.max(first).min(first.min(last) + 600))
                .map(|i| self.ask(&bus, ACCESSIBLE, "GetChildAtIndex", &i))
                .collect(),
        };
        let all = asked.iter().filter_map(|a| a.read::<Ref>(p));
        let all: Vec<El> = all.filter_map(|r| self.beyond(&r, &self.seat)).collect();
        if !self.app.embeds() {
            return all;
        }
        // Most cells of a sheet are empty, and say nothing.
        let texts: Vec<_> = all
            .iter()
            .map(|e| e.ask(&bus, TEXT, "GetText", &(0i32, -1i32)))
            .collect();
        let full = |a: &Answer| a.read::<String>(p).is_some_and(|t| !t.trim().is_empty());
        let kept = all.into_iter().zip(&texts).filter(|(_, t)| full(t));
        kept.map(|(e, _)| e).collect()
    }

    pub fn role(&self) -> String {
        if self.run.is_some() {
            return "AXStaticText".into();
        }
        let Some((kind, now)) = self.kind() else {
            return String::new();
        };
        let (mut named, mut inside) = (false, 0);
        if kind == role::MENU {
            named = !self.name().is_empty();
            inside = self.parent().and_then(|p| p.kind()).map_or(0, |k| k.0);
        }
        roles::ax(kind, now, named, inside).into()
    }

    pub fn title(&self) -> String {
        self.name()
    }

    pub fn value(&self) -> String {
        Reader::new().read(self).value()
    }

    pub fn url(&self) -> String {
        address(self.read(DOCUMENT, "GetAttributes", &()))
    }

    pub fn selected_text(&self) -> String {
        if !self.has(TEXT) || self.is_secret() {
            return String::new();
        }
        let part = self.read::<(i32, i32), _>(TEXT, "GetSelection", &0i32);
        let part = part.filter(|(from, to)| to > from);
        let text = part.and_then(|p| self.read::<String, _>(TEXT, "GetText", &p));
        text.map(|t| whole(&t)).unwrap_or_default()
    }

    /// The `id` attribute of an element on a page.
    pub fn page_id(&self) -> String {
        self.notes().remove("id").unwrap_or_default()
    }

    pub fn ids(&self) -> impl Iterator<Item = String> + '_ {
        let own = bus().map(|b| self.property(&b, ACCESSIBLE, "AccessibleId"));
        let own = own.map(|a| a.text(&self.app.patience));
        own.into_iter()
            .chain(std::iter::once_with(|| self.page_id()))
    }

    /// When in doubt, yes. A slow app gets some more time before that.
    pub fn is_secret(&self) -> bool {
        for _ in 0..4 {
            match self.kind() {
                Some((role::PASSWORD_TEXT, _)) => return true,
                Some((role::TEXT | role::ENTRY, _)) => {
                    let faces: Option<Vec<String>> = self.read(ACCESSIBLE, "GetInterfaces", &());
                    let holds = faces.map(|all| all.iter().any(|f| f == TEXT));
                    if holds == Some(false) {
                        return false;
                    }
                    let ask = || self.read::<String, _>(TEXT, "GetText", &(0i32, -1i32));
                    if let Some(text) = holds.and_then(|_| ask()) {
                        return is_dots(&text);
                    }
                }
                Some(_) => return false,
                None => {}
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        true
    }

    pub fn is_search(&self) -> bool {
        let notes = self.notes();
        let is = |key: &str, what: &str| notes.get(key).is_some_and(|v| v.contains(what));
        is("text-input-type", "search") || is("xml-roles", "searchbox")
    }

    pub fn label(&self) -> String {
        // Most have a plain name. Only the cells of a sheet need more than that.
        if self.run.is_none() && !self.app.embeds() {
            let name = clip(&self.name());
            if !name.is_empty() {
                return name;
            }
        }
        match Reader::new().read(self).label() {
            l if l.is_empty() => self.beside(),
            l => l,
        }
    }

    /// The text of the label next to it.
    pub fn beside(&self) -> String {
        const LABELLED_BY: u32 = 2;
        if self.run.is_some() {
            return String::new();
        }
        let all: Vec<(u32, Vec<Ref>)> = self
            .read(ACCESSIBLE, "GetRelationSet", &())
            .unwrap_or_default();
        let labels = all.into_iter().filter(|(kind, _)| *kind == LABELLED_BY);
        let labels = labels.flat_map(|(_, to)| to);
        let texts = labels.filter_map(|r| Some(clip(&self.beyond(&r, &self.seat)?.name())));
        texts
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or_default()
    }

    /// Where it is, also when it was scrolled out of sight.
    pub fn frame(&self) -> Option<Rect> {
        self.place().filter(|r| r.x > -1e6 && r.w >= 0.0)
    }

    pub fn children(&self) -> Vec<El> {
        if self.run.is_some() {
            return vec![];
        }
        let Some(bus) = bus() else { return vec![] };
        let p = &self.app.patience;
        let count = self.property(&bus, ACCESSIBLE, "ChildCount");
        if count.property::<i32>(p).is_some_and(|n| n > LONG) {
            return self.in_sight();
        }
        let refs = self.ask(&bus, ACCESSIBLE, "GetChildren", &());
        let refs: Vec<Ref> = refs.read(p).unwrap_or_default();
        self.adopt(&refs)
    }

    pub fn parent(&self) -> Option<El> {
        if self.run.is_some() {
            let run = None;
            return Some(El {
                run,
                ..self.clone()
            });
        }
        let up = self.property(&*bus()?, ACCESSIBLE, "Parent");
        let up: zbus::zvariant::OwnedValue = up.read(&self.app.patience)?;
        let up = Ref::try_from(up).ok()?;
        self.beyond(&up, &self.seat)
            .filter(|p| &*p.path != bus::ROOT)
    }

    pub fn window(&self) -> Option<El> {
        let seat = self.seat()?;
        self.beyond(&seat.top, &self.seat)
    }

    pub fn is_enabled(&self) -> Option<bool> {
        let (_, now) = self.kind()?;
        Some(now & (state::SENSITIVE | state::ENABLED) != 0)
    }

    /// An open menu, or a chosen row or tab.
    pub fn is_selected(&self) -> Option<bool> {
        let bus = bus()?;
        let p = &self.app.patience;
        // The first item says whether a menu is open. Some have one more menu around their items.
        let first = |e: &El| e.ask(&bus, ACCESSIBLE, "GetChildAtIndex", &0i32);
        let mut inner = first(self);
        let (kind, now) = self.kind()?;
        if !roles::in_menu(kind) {
            return Some(now & (state::SELECTED | state::ACTIVE) != 0);
        }
        for _ in 0..2 {
            let item = inner
                .read::<Ref>(p)
                .and_then(|r| self.beyond(&r, &self.seat));
            let Some(item) = item else { break };
            inner = first(&item);
            if item.kind().is_some_and(|k| k.1 & state::SHOWING != 0) {
                return Some(true);
            }
        }
        Some(false)
    }

    /// Presses it without the mouse. What opens or runs with a press in one place only gets chosen by
    /// a click in another, so rows and pictures are left to the mouse.
    pub fn press(&self) -> Result<(), String> {
        const WANTED: &[&str] = &[
            "click",
            "press",
            "activate",
            "jump",
            "toggle",
            "check",
            "uncheck",
            "select",
            "switch",
            "push",
            "invoke",
            "do default",
            "dodefault",
            "open",
        ];
        let none = Err("it can only be clicked with the mouse".to_string());
        let Some((kind, _)) = self.kind().filter(|_| self.run.is_none()) else {
            return none;
        };
        let by_mouse = matches!(
            kind,
            role::TABLE_CELL
                | role::TABLE_ROW
                | role::LIST_ITEM
                | role::TREE_ITEM
                | role::ICON
                | role::DESKTOP_ICON
                | role::IMAGE
                | role::TEXT
                | role::ENTRY
        );
        // GTK 3 only answers once the click has done its work, and stops answering anything at all when
        // that opens a dialog. So there the mouse does it.
        if self.app.toolkit == "gtk" {
            return match roles::in_menu(kind) {
                true => self.unfold(),
                false => none,
            };
        }
        match !by_mouse && self.act(WANTED) {
            true => Ok(()),
            false => none,
        }
    }

    /// Clicks an item of a menu, after opening everything that leads to it.
    fn unfold(&self) -> Result<(), String> {
        let shown = |e: &El| {
            let now = e.kind().is_some_and(|k| k.1 & state::SHOWING != 0);
            now.then(|| e.frame()).flatten().filter(|f| f.w > 1.0)
        };
        let mut way = vec![self.clone()];
        while let Some(up) = way.last().and_then(El::parent) {
            match up.kind() {
                Some((role::MENU | role::MENU_ITEM, _)) if way.len() < 8 => way.push(up),
                _ => break,
            }
        }
        for step in way.iter().rev() {
            let begun = Instant::now();
            let spot = loop {
                let spot = shown(step);
                if spot.is_some() || begun.elapsed() > Duration::from_millis(900) {
                    break spot;
                }
                std::thread::sleep(Duration::from_millis(15));
            };
            let spot = spot.ok_or("its menu did not open")?;
            input::tap(spot.centre());
        }
        Ok(())
    }

    pub fn reveal(&self) -> bool {
        const ANYWHERE: u32 = 6;
        let what = match &self.run {
            Some(r) => self.read(TEXT, "ScrollSubstringTo", &(r.from, r.to, ANYWHERE)),
            None => self.read(COMPONENT, "ScrollTo", &ANYWHERE),
        };
        what.unwrap_or(false)
    }

    pub fn take_focus(&self) {
        let _: Option<bool> = self.read(COMPONENT, "GrabFocus", &());
    }

    pub fn number(&self, which: Number) -> Option<f64> {
        let name = match which {
            Number::Value => "CurrentValue",
            Number::Least => "MinimumValue",
            Number::Most => "MaximumValue",
        };
        let bus = bus().filter(|_| self.has(VALUE))?;
        self.property(&bus, VALUE, name).number(&self.app.patience)
    }

    pub fn set_number(&self, to: f64) {
        if let Some(bus) = bus() {
            let done = bus.set(&self.app.name, &self.path, VALUE, "CurrentValue", to);
            let _ = done.wait(&self.app.patience);
        }
    }

    pub fn step(&self, up: bool) {
        let wanted: &[&str] = match up {
            true => &["increment", "increase", "step up"],
            false => &["decrement", "decrease", "step down"],
        };
        if self.act(wanted) {
            return;
        }
        let by = bus().map(|b| self.property(&b, VALUE, "MinimumIncrement"));
        let by = by.and_then(|a| a.number(&self.app.patience));
        let by = by.filter(|b| *b > 0.0).unwrap_or(1.0);
        if let Some(now) = self.number(Number::Value) {
            self.set_number(now + if up { by } else { -by });
        }
    }

    pub fn selection(&self) -> Option<Selection> {
        let bus = bus().filter(|_| self.has(TEXT))?;
        let p = &self.app.patience;
        let part = self.ask(&bus, TEXT, "GetSelection", &0i32);
        let caret = self.property(&bus, TEXT, "CaretOffset");
        let caret = caret.property::<i32>(p).filter(|c| *c >= 0);
        let text = self.words();
        let part = part.read::<(i32, i32)>(p).filter(|(from, to)| to > from);
        let (from, to) = part.or(caret.map(|c| (c, c)))?;
        let (from, to) = (units(&text, from), units(&text, to));
        Some(Selection {
            from,
            len: to - from,
        })
    }

    pub fn select(&self, s: Selection) -> bool {
        if !self.has(TEXT) {
            return false;
        }
        let text = self.words();
        let (from, to) = (chars(&text, s.from), chars(&text, s.from + s.len));
        if s.len == 0 {
            let _: Option<bool> = self.read(TEXT, "RemoveSelection", &0i32);
            let _: Option<bool> = self.read(TEXT, "SetCaretOffset", &from);
        } else if self.read(TEXT, "SetSelection", &(0i32, from, to)) != Some(true) {
            let _: Option<bool> = self.read(TEXT, "AddSelection", &(from, to));
        }
        // Many say yes to everything, so what counts is what is selected now.
        self.selection() == Some(s)
    }

    pub fn scroll_bar(&self) -> Option<Bar> {
        let (kind, _) = self.kind()?;
        if !matches!(
            kind,
            role::SCROLL_PANE
                | role::PANEL
                | role::TREE_TABLE
                | role::TREE
                | role::TABLE
                | role::LIST
        ) {
            return None;
        }
        let bus = bus()?;
        let count = self.property(&bus, ACCESSIBLE, "ChildCount");
        if count
            .property::<i32>(&self.app.patience)
            .is_none_or(|n| n > 12)
        {
            return None;
        }
        let all = self.children();
        let upright = |k: &Option<(u32, u64)>| {
            k.is_some_and(|(kind, now)| kind == role::SCROLL_BAR && now & state::VERTICAL != 0)
        };
        let i = kinds(&all).iter().position(upright)?;
        Some(Bar(all[i].clone()))
    }

    /// Moves its window. Used only by tests.
    pub fn move_to(&self, to: Point) -> bool {
        let Some((x, seat)) = x().zip(self.seat()) else {
            return false;
        };
        if !wins::knows_its_place(seat.window) {
            // Only the desktop can move it, with the shortcut that brings it to the next display.
            if input::ready().is_err() {
                return false;
            }
            let held = Mods {
                win: true,
                shift: true,
                ..Mods::NONE
            };
            let press = |key: &str, down: bool| {
                input::key(key, down, if down { held } else { Mods::NONE });
                std::thread::sleep(Duration::from_millis(15));
            };
            ["win", "shift", "right"]
                .iter()
                .for_each(|k| press(k, true));
            ["right", "shift", "win"]
                .iter()
                .for_each(|k| press(k, false));
            std::thread::sleep(Duration::from_millis(500));
            return wins::body(seat.window).is_some_and(|b| b.x + b.w > to.x);
        }
        let Ok(window) = u32::try_from(seat.window) else {
            return false;
        };
        let [left, _, top, _] = x.shadow(window);
        let to = ConfigureWindowAux::new()
            .x((to.x - left) as i32)
            .y((to.y - top) as i32);
        let moved = x.conn.configure_window(window, &to).is_ok();
        moved && x.conn.flush().is_ok()
    }
}

/// What is asked about every element.
struct Base {
    kind: u32,
    now: u64,
    place: Option<Rect>,
}

/// What is asked about those that can be seen.
struct More {
    name: Answer,
    /// Either all its children, or how many there are.
    kids: Answer,
    long: bool,
    text: Option<Answer>,
    number: Option<Answer>,
    url: Option<Answer>,
}

/// The answers, once they were needed.
#[derive(Default)]
struct Slot {
    more: RefCell<Option<More>>,
    // Every answer comes only once, so what it said is kept.
    name: OnceCell<String>,
    text: OnceCell<Option<String>>,
    number: OnceCell<Option<f64>>,
    url: OnceCell<String>,
    kids: OnceCell<Vec<El>>,
}

/// The children of one element, read together.
struct Batch {
    all: Vec<El>,
    /// The kind of the element they are in.
    inside: u32,
    asked: RefCell<Vec<Option<(Answer, Answer, Answer)>>>,
    base: OnceCell<Vec<Option<Base>>>,
    slots: Vec<Slot>,
}

impl Batch {
    /// Asks the first questions right away, so the answers come while others are read.
    fn new(all: Vec<El>, inside: u32) -> Self {
        let bus = bus();
        let ask = |e: &El| {
            let bus = bus.as_ref()?;
            let count = e.seat().map_or(seat::SCREEN, |s| s.count);
            Some((
                e.ask(bus, ACCESSIBLE, "GetRole", &()),
                e.ask(bus, ACCESSIBLE, "GetState", &()),
                e.ask_place(bus, count),
            ))
        };
        Self {
            asked: RefCell::new(all.iter().map(ask).collect()),
            slots: all.iter().map(|_| Slot::default()).collect(),
            all,
            inside,
            base: OnceCell::new(),
        }
    }

    fn base(&self, i: usize) -> Option<&Base> {
        let all = self.base.get_or_init(|| {
            let asked = self.asked.take();
            let read = asked.into_iter().zip(&self.all).map(|(a, e)| {
                let (kind, now, place) = a?;
                let p = &e.app.patience;
                let kind = match e.run {
                    Some(_) => role::STATIC,
                    None => kind.read(p)?,
                };
                let now = e.app.states(now.read(p));
                let seat = e.seat();
                let top = seat.as_ref().filter(|s| s.top.1.as_str() == &*e.path);
                let place = match top {
                    Some(s) => Some(s.body),
                    None => place.read(p).zip(seat).map(|(r, s)| s.place(r)),
                };
                Some(Base { kind, now, place })
            });
            read.collect()
        });
        all[i].as_ref()
    }

    fn is_shown(&self, i: usize) -> bool {
        self.base(i).is_some_and(|b| {
            let body = self.all[i].seat().map(|s| s.body);
            let outside = b.place.zip(body).is_some_and(|(p, body)| {
                p.w > 1.0 && p.h > 1.0 && !p.overlaps(&body) && !roles::in_menu(b.kind)
            });
            b.now & state::SHOWING != 0 && !outside
        })
    }

    /// Asks the second questions about this one, and about all others that will be needed next.
    fn ask_more(&self, i: usize) {
        if self.slots[i].more.borrow().is_some() || self.all[i].run.is_some() {
            return;
        }
        let Some(bus) = bus() else { return };
        let shown = self.is_shown(i);
        // What is out of sight is only read by a search, which goes on from here.
        let range = match shown {
            true => 0..self.all.len(),
            false => i..self.all.len().min(i + 60),
        };
        for k in range {
            let (el, slot) = (&self.all[k], &self.slots[k]);
            if el.run.is_some() || slot.more.borrow().is_some() || self.is_shown(k) != shown {
                continue;
            }
            let Some(b) = self.base(k) else { continue };
            let long = roles::is_long(b.kind, b.now);
            let whole = || el.ask(&bus, TEXT, "GetText", &(0i32, -1i32));
            let texts = roles::holds_text(b.kind, b.now)
                || el.app.has_holes()
                || el.app.embeds() && b.kind == role::TABLE_CELL;
            let counts = matches!(
                b.kind,
                role::SLIDER
                    | role::DIAL
                    | role::SPIN_BUTTON
                    | role::PROGRESS_BAR
                    | role::LEVEL_BAR
                    | role::SCROLL_BAR
            );
            *slot.more.borrow_mut() = Some(More {
                name: el.property(&bus, ACCESSIBLE, "Name"),
                kids: match long {
                    true => el.property(&bus, ACCESSIBLE, "ChildCount"),
                    false => el.ask(&bus, ACCESSIBLE, "GetChildren", &()),
                },
                long,
                text: texts.then(whole),
                number: counts.then(|| el.property(&bus, VALUE, "CurrentValue")),
                url: (b.kind == role::DOCUMENT_WEB)
                    .then(|| el.ask(&bus, DOCUMENT, "GetAttributes", &())),
            });
        }
    }

    fn name(&self, i: usize) -> &str {
        self.slots[i].name.get_or_init(|| {
            self.ask_more(i);
            let more = self.slots[i].more.borrow();
            let name = more
                .as_ref()
                .map(|m| m.name.text(&self.all[i].app.patience));
            name.unwrap_or_default()
        })
    }

    /// The text it holds, with a hole for every child.
    fn text(&self, i: usize) -> Option<&str> {
        let own = self.slots[i].text.get_or_init(|| {
            if let Some(r) = &self.all[i].run {
                return Some(r.text.to_string());
            }
            self.ask_more(i);
            let more = self.slots[i].more.borrow();
            more.as_ref()?
                .text
                .as_ref()?
                .read(&self.all[i].app.patience)
        });
        own.as_deref()
    }
}

type Shelf = Rc<RefCell<HashMap<El, (Rc<Batch>, usize)>>>;

/// Reads elements one after the other. The children of each one are already on their way when it is
/// read, so going through a window hardly has to wait.
pub struct Reader {
    shelf: Shelf,
}

impl Reader {
    pub fn new() -> Self {
        Self {
            shelf: Rc::default(),
        }
    }

    pub fn read(&self, el: &El) -> Node {
        let known = self.shelf.borrow().get(el).cloned();
        let (batch, i) = known.unwrap_or_else(|| (Rc::new(Batch::new(vec![el.clone()], 0)), 0));
        Node {
            batch,
            i,
            shelf: self.shelf.clone(),
        }
    }
}

/// What was read about one element.
pub struct Node {
    batch: Rc<Batch>,
    i: usize,
    shelf: Shelf,
}

impl Node {
    fn el(&self) -> &El {
        &self.batch.all[self.i]
    }

    fn base(&self) -> Option<&Base> {
        self.batch.base(self.i)
    }

    pub fn role(&self) -> String {
        let Some(b) = self.base() else {
            return String::new();
        };
        if self.el().run.is_some() {
            return "AXStaticText".into();
        }
        // On a page a label is only the wrapper around its text and its field.
        if b.kind == role::LABEL && self.el().app.is_web() && !self.children().is_empty() {
            return "AXGroup".into();
        }
        let named = b.kind == role::MENU && !self.batch.name(self.i).is_empty();
        let own = roles::ax(b.kind, b.now, named, self.batch.inside);
        // What belongs to a menu counts as seen, but a menu that is closed is not there.
        match own.starts_with("AXMenu") && b.now & state::SHOWING == 0 {
            true => "AXGroup".into(),
            false => own.into(),
        }
    }

    pub fn is_secret(&self) -> bool {
        match self.base().map(|b| b.kind) {
            None | Some(role::PASSWORD_TEXT) => true,
            Some(role::TEXT | role::ENTRY) => self.batch.text(self.i).is_some_and(is_dots),
            Some(_) => false,
        }
    }

    /// Those buttons have a name here.
    pub fn usual(&self) -> &'static str {
        ""
    }

    pub fn frame(&self) -> Option<Rect> {
        let b = self.base()?;
        if self.el().run.is_none() && b.now & state::SHOWING == 0 {
            return Some(Rect::default());
        }
        // A wrapper without a size of its own can still have children that are shown.
        let wraps = || roles::ax(b.kind, b.now, false, 0) == "AXGroup";
        match b.place {
            Some(p) if p.w <= 0.0 || p.h <= 0.0 => (!wraps()).then(Rect::default),
            p => p,
        }
    }

    pub fn label(&self) -> String {
        let Some(b) = self.base() else {
            return String::new();
        };
        let el = self.el();
        if el.run.is_some() {
            return clip(self.batch.text(self.i).unwrap_or_default());
        }
        let name = clip(self.batch.name(self.i));
        // The name of a cell in a sheet is only its place.
        if b.kind == role::TABLE_CELL && el.app.embeds() {
            let text = clip(self.batch.text(self.i).unwrap_or_default());
            return match text.is_empty() || text == name {
                true => name,
                false => clip(&format!("{name}: {text}")),
            };
        }
        if !name.is_empty() || roles::ax(b.kind, b.now, false, 0) == "AXGroup" {
            return name;
        }
        let Some(bus) = bus() else { return name };
        const LABELLED_BY: u32 = 2;
        let by = el.ask(&bus, ACCESSIBLE, "GetRelationSet", &());
        let about = el.property(&bus, ACCESSIBLE, "Description");
        let notes = el.ask(&bus, ACCESSIBLE, "GetAttributes", &());
        let p = &el.app.patience;
        // The text beside it, which not every app also gives it as a name.
        let by: Vec<(u32, Vec<Ref>)> = by.read(p).unwrap_or_default();
        let by = by.iter().find(|(kind, _)| *kind == LABELLED_BY);
        let by = by.and_then(|(_, all)| el.beyond(all.first()?, &el.seat));
        let by = by.filter(|e| e != el).map(|e| match e.name() {
            n if n.is_empty() => clip(&e.words()),
            n => clip(&n),
        });
        if let Some(name) = by.filter(|n| !n.is_empty()) {
            return name;
        }
        let about = clip(&about.text(p));
        if !about.is_empty() {
            return about;
        }
        let notes: HashMap<String, String> = notes.read(p).unwrap_or_default();
        let hint = notes.get("placeholder-text").map(|h| clip(h));
        hint.unwrap_or_default()
    }

    pub fn value(&self) -> String {
        let Some(b) = self.base() else {
            return String::new();
        };
        if self.is_secret() {
            return String::new();
        }
        if let Some(on) = roles::is_on(b.kind, b.now) {
            return if on { "1" } else { "0" }.into();
        }
        let text = whole(self.batch.text(self.i).unwrap_or_default());
        if matches!(b.kind, role::LABEL | role::STATIC | role::CAPTION) {
            let text = match text.trim().is_empty() {
                true => self.batch.name(self.i).into(),
                false => text,
            };
            // The dot before a point in a list says nothing on its own.
            let dot = text.trim().chars().all(|c| "•◦▪‣".contains(c));
            return if dot { String::new() } else { text };
        }
        let number = self.batch.slots[self.i].number.get_or_init(|| {
            let more = self.batch.slots[self.i].more.borrow();
            let asked = more.as_ref()?.number.as_ref()?;
            asked.number(&self.el().app.patience)
        });
        if let Some(n) = number {
            // Rounding in the app leaves things like 0.30000000000000004.
            return ((n * 1e6).round() / 1e6).to_string();
        }
        if b.kind == role::COMBO_BOX && text.is_empty() && self.el().has(SELECTION) {
            let el = self.el();
            let chosen: Option<Ref> = el.read(SELECTION, "GetSelectedChild", &0i32);
            let chosen = chosen.and_then(|r| el.beyond(&r, &el.seat));
            return chosen.map(|c| c.name()).unwrap_or_default();
        }
        text
    }

    pub fn url(&self) -> String {
        let is_page = self.base().is_some_and(|b| b.kind == role::DOCUMENT_WEB);
        if !is_page {
            return String::new();
        }
        self.batch.ask_more(self.i);
        let read = || {
            let more = self.batch.slots[self.i].more.borrow();
            let url = more.as_ref().and_then(|m| m.url.as_ref());
            address(url.and_then(|u| u.read(&self.el().app.patience)))
        };
        self.batch.slots[self.i].url.get_or_init(read).clone()
    }

    /// In reading order. What can only be seen when it is opened is left out.
    pub fn children(&self) -> Vec<El> {
        let kept = &self.batch.slots[self.i].kids;
        kept.get_or_init(|| self.unfold()).clone()
    }

    fn unfold(&self) -> Vec<El> {
        let el = self.el();
        let Some(b) = self.base().filter(|_| el.run.is_none()) else {
            return vec![];
        };
        // The menu bar is read on its own, because it belongs to the app. A page can have one of its own,
        // and Chromium calls every menu that is open like this.
        let of_app = !el.app.is_web() || self.batch.inside == role::TOOL_BAR;
        if b.kind == role::MENU_BAR && of_app {
            return vec![];
        }
        let whole = roles::is_whole(b.kind) && !self.batch.name(self.i).is_empty();
        // GTK 4 puts what a button opens inside of that button.
        let opens = || el.app.toolkit == "GTK" && el.seat().is_some_and(|s| s.has_popups());
        if whole && !opens() {
            return vec![];
        }
        self.batch.ask_more(self.i);
        let more = self.batch.slots[self.i].more.borrow();
        let Some(m) = more.as_ref() else {
            return vec![];
        };
        let p = &el.app.patience;
        let mut all = match m.long {
            true => match m.kids.property::<i32>(p) {
                Some(n) if n > LONG => el.in_sight(),
                Some(0) => vec![],
                _ => el.adopt(
                    &el.read::<Vec<Ref>, _>(ACCESSIBLE, "GetChildren", &())
                        .unwrap_or_default(),
                ),
            },
            false => el.adopt(&m.kids.read::<Vec<Ref>>(p).unwrap_or_default()),
        };
        drop(more);
        if whole {
            // Those are the ones that were lifted out of its window.
            let own = el.seat().map(|s| s.window);
            all.retain(|e| e.seat().map(|s| s.window) != own);
        }
        if !el.app.is_web() {
            all = match b.kind {
                role::PAGE_TAB_LIST => beside_tabs(all),
                role::PAGE_TAB if self.batch.inside == role::PAGE_TAB_LIST => {
                    parted(all, |k| !roles::is_page(k))
                }
                _ => all,
            };
        }
        if el.app.has_holes() && !matches!(b.kind, role::TEXT | role::ENTRY | role::PASSWORD_TEXT) {
            all = weave(el, self.batch.text(self.i).unwrap_or_default(), all);
        }
        if el.seat().is_some_and(|s| s.top.1.as_str() == &*el.path) {
            let over = popups(el);
            all.splice(0..0, over);
        }
        if all.is_empty() {
            return all;
        }
        let batch = Rc::new(Batch::new(all.clone(), b.kind));
        let mut shelf = self.shelf.borrow_mut();
        for (i, e) in all.iter().enumerate() {
            shelf.insert(e.clone(), (batch.clone(), i));
        }
        all
    }
}

/// Those of that kind.
fn parted(all: Vec<El>, is: impl Fn(u32) -> bool) -> Vec<El> {
    let kinds = kinds(&all);
    let both = all.into_iter().zip(kinds);
    both.filter(|(_, k)| k.is_some_and(|k| is(k.0)))
        .map(|(e, _)| e)
        .collect()
}

/// GTK puts a page into its tab. Everywhere else it lies beside the tabs, and is looked for there.
fn beside_tabs(mut all: Vec<El>) -> Vec<El> {
    let tabs = parted(all.clone(), |k| k == role::PAGE_TAB);
    all.extend(parted(children_of(&tabs), roles::is_page));
    all
}

/// Puts the pieces of text between the children where they belong.
fn weave(el: &El, text: &str, kids: Vec<El>) -> Vec<El> {
    if text.chars().all(|c| c == HOLE || c.is_whitespace()) {
        return kids;
    }
    let mut out = vec![];
    let mut kids = kids.into_iter();
    let mut from = 0;
    let mut piece = String::new();
    let mut close = |out: &mut Vec<El>, piece: &mut String, from: i32, to: i32| {
        if !piece.trim().is_empty() {
            let text = piece.as_str().into();
            let run = Some(Run { from, to, text });
            out.push(El { run, ..el.clone() });
        }
        piece.clear();
    };
    let mut n = 0;
    for c in text.chars() {
        if c == HOLE {
            close(&mut out, &mut piece, from, n);
            out.extend(kids.next());
            from = n + 1;
        } else {
            piece.push(c);
        }
        n += 1;
    }
    close(&mut out, &mut piece, from, n);
    out.extend(kids);
    out
}

/// The parts of a window of GTK 4 that were last seen in a popup.
fn popovers() -> MutexGuard<'static, Vec<(El, Instant)>> {
    static KNOWN: Mutex<Vec<(El, Instant)>> = Mutex::new(vec![]);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known.retain(|(_, at)| at.elapsed() < Duration::from_secs(20));
    known
}

/// Menus and lists that lie over that window, in windows of their own.
fn popups(window: &El) -> Vec<El> {
    let Some(seat) = window.seat() else {
        return vec![];
    };
    let all = seat::tops(&window.app).into_iter();
    let over = all.filter(|t| t.pops_up() && t.at.1 != seat.top.1);
    let place = |t: &seat::Top| known(seat.floating(t, &window.app));
    let over = over.filter_map(|t| window.beyond(&t.at, &place(&t)));
    let mut out: Vec<El> = over.collect();
    if window.app.has_holes() {
        // Firefox keeps the open list of a choice on a page in a field of the window without a place.
        let mut all = window.children();
        let kinds = kinds(&all);
        let mut kinds = kinds.iter();
        let open = |k: &(u32, u64)| k.0 == role::COMBO_BOX && k.1 & state::EXPANDED != 0;
        all.retain(|_| kinds.next().is_some_and(|k| k.is_some_and(|k| open(&k))));
        let lists = children_of(&all).into_iter();
        out.extend(lists.filter(|e| e.kind().is_some_and(|k| k.1 & state::SHOWING != 0)));
    }
    out
}

pub struct Bar(El);

impl Bar {
    /// How far down it is, from 0 to 1.
    pub fn place(&self) -> Option<f64> {
        let one = |n| self.0.number(n);
        let (now, least, most) = (one(Number::Value)?, one(Number::Least)?, one(Number::Most)?);
        // GTK counts up to the end of the content, and stops one page before it.
        let bus = bus()?;
        let page = self.0.property(&bus, VALUE, "PageSize");
        let page = page.number(&self.0.app.patience).unwrap_or(0.0);
        let room = most - page - least;
        (room > 0.0).then(|| ((now - least) / room).clamp(0.0, 1.0))
    }
}

/// A whole app, by its process.
pub struct Root {
    app: Option<Arc<App>>,
    pid: i32,
}

impl Root {
    pub fn of(pid: i32) -> Self {
        let own = pid == std::process::id() as i32;
        let app = (!own).then(|| App::of(pid)).flatten();
        Self { app, pid }
    }

    pub fn hurried(pid: i32, seconds: f32) -> Self {
        let mut this = Self::of(pid);
        this.app = this.app.map(|a| {
            let patience = a.patience.of(Duration::from_secs_f32(seconds));
            Arc::new(App {
                patience,
                ..(*a).clone()
            })
        });
        this
    }

    /// A browser with the engine of Chrome only shows itself if somebody wanted that when it started, and
    /// `ready` has only just switched that on. It stays on, so this happens once.
    pub fn hides(&self, name: &str) -> Option<String> {
        static KNOWN: Mutex<Vec<(i32, bool)>> = Mutex::new(vec![]);
        if self.app.is_some() || !apps::browses(self.pid) {
            return None;
        }
        let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let old = known().iter().find(|(p, _)| *p == self.pid).map(|k| k.1);
        let hides = old.unwrap_or_else(|| {
            // One that is still starting is not on the bus yet either.
            let begun = Instant::now();
            let there = loop {
                let there = App::of(self.pid).is_some();
                if there || begun.elapsed() > Duration::from_secs(3) {
                    break there;
                }
                std::thread::sleep(Duration::from_millis(100));
            };
            known().push((self.pid, !there));
            !there
        });
        hides.then(|| {
            tr!(
                "{name} udah kebuka duluan sebelum Joki, jadi halamannya nggak bisa dibaca. Tutup terus buka lagi.",
                "{name} was already open before Joki, so its pages can't be read. Close it and open it again."
            )
        })
    }

    /// Chromium and Electron only build their page once somebody has asked for the attributes of an
    /// element, and Firefox once somebody has looked at its window. They are given a moment for that. All
    /// others are told by `ready`.
    pub fn open_up(&self, _id: &str) {
        static OPEN: Mutex<Vec<i32>> = Mutex::new(vec![]);
        let open = || OPEN.lock().unwrap_or_else(|e| e.into_inner());
        let Some(app) = self.app.as_ref().filter(|a| a.is_web()) else {
            return;
        };
        if open().contains(&app.pid) {
            return;
        }
        let begun = Instant::now();
        // Firefox has the page for the next new tab ready, where nobody sees it.
        let page = |kind: u32, now: u64| kind == role::DOCUMENT_WEB && now & state::SHOWING != 0;
        // A dialog without a page, as on its first start, is not there at all before this.
        let whole = El::new(app, bus::ROOT, Place::default());
        let mut last = vec![];
        while begun.elapsed() < Duration::from_millis(1500) {
            let _ = whole.notes();
            let window = self.window();
            let _ = window.as_ref().map(El::notes);
            let found = window.and_then(|w| w.seek(20, page));
            // It comes in pieces, so it is there once nothing has been added for a moment.
            let parts = |p: El| p.gather(120, |_, _| true).iter().map(El::frame).collect();
            let now: Vec<Option<Rect>> = found.map_or(vec![], parts);
            let placed = now.iter().flatten().any(|f| f.w > 1.0);
            if placed && now == last {
                break;
            }
            last = now;
            std::thread::sleep(Duration::from_millis(60));
        }
        open().push(app.pid);
    }

    pub(super) fn element(&self, frame: Option<seat::Frame>) -> Option<El> {
        let app = self.app.as_ref()?;
        let seat = seat::find(&frame?, app)?;
        let path = seat.top.1.to_string();
        Some(El::new(app, &path, known(seat)))
    }

    pub fn window(&self) -> Option<El> {
        self.element(seat::front(self.pid))
    }

    pub fn main_window(&self) -> Option<El> {
        self.element(seat::first(self.pid).and_then(seat::frame))
    }

    pub fn focus(&self) -> Option<El> {
        let app = self.app.as_ref()?;
        let has = |e: &El| e.kind().is_some_and(|k| k.1 & state::FOCUSED != 0);
        let told = focus::last(&app.name).map(|(path, place)| El::new(app, &path, place));
        if let Some(e) = told.filter(has) {
            return Some(e.chosen());
        }
        // It had the focus before Joki was there, or its app does not tell.
        static NONE: Mutex<Option<(i32, Instant)>> = Mutex::new(None);
        let none = || NONE.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = |t: &Instant| t.elapsed() < Duration::from_millis(500);
        if none()
            .as_ref()
            .is_some_and(|(pid, t)| *pid == self.pid && fresh(t))
        {
            return None;
        }
        let found = self.window().and_then(|w| focused(&w));
        match &found {
            Some(e) => focus::remember(&e.app.name, &e.path, e.seat.clone()),
            None => *none() = Some((self.pid, Instant::now())),
        }
        found.map(El::chosen)
    }

    pub fn menu_bar(&self) -> Option<El> {
        type Known = (El, Option<El>, Instant);
        // Finding it takes as long as reading a small window, and it hardly ever changes.
        static LAST: Mutex<Option<Known>> = Mutex::new(None);
        let last = || LAST.lock().unwrap_or_else(|e| e.into_inner());
        let here = |kind: u32, now: u64| kind == role::MENU_BAR && now & state::SHOWING != 0;
        let window = self.window()?;
        if let Some((w, bar, at)) = last().clone().filter(|(w, _, _)| *w == window) {
            match bar {
                Some(b) if b.kind().is_some_and(|(k, now)| here(k, now)) => {
                    // The same bar, but in the window as it is now.
                    let seat = window.seat.clone();
                    return Some(El { seat, ..b });
                }
                None if w == window && at.elapsed() < Duration::from_secs(3) => return None,
                _ => {}
            }
        }
        let found = window.seek(6, here);
        *last() = Some((window, found.clone(), Instant::now()));
        found
    }

    pub fn menu_items(menu: &El) -> Vec<El> {
        let items = menu.children();
        match items.as_slice() {
            [only]
                if only
                    .kind()
                    .is_some_and(|k| k.0 == role::POPUP_MENU || k.0 == role::MENU) =>
            {
                match only.children() {
                    inner if inner.is_empty() => items,
                    inner => inner,
                }
            }
            _ => items,
        }
    }

    pub fn at(&self, p: Point) -> Option<El> {
        let first = self.hit(p)?;
        if first.app.toolkit != "Chromium" {
            return Some(first);
        }
        // Chromium says at once what it guesses, and only then asks the page. That is what it says the
        // next time.
        std::thread::sleep(Duration::from_millis(40));
        self.hit(p)
    }

    fn hit(&self, p: Point) -> Option<El> {
        let window = self.window()?;
        // What lies over the window comes first.
        let over = popups(&window).into_iter();
        let over = over.filter(|e| e.frame().is_some_and(|f| f.holds(p)));
        let mut here = over.last().unwrap_or(window);
        let seen = popovers()
            .iter()
            .map(|(e, _)| e.clone())
            .collect::<Vec<_>>();
        let mut seen = seen.into_iter().filter(|e| e.app.pid == here.app.pid);
        let shown = |e: &El| e.kind().is_some_and(|k| k.1 & state::SHOWING != 0);
        let up = seen.find(|e| shown(e) && e.frame().is_some_and(|f| f.holds(p)));
        if let Some(e) = up {
            return Some(e.deepest(p));
        }
        for _ in 0..60 {
            let seat = here.seat()?;
            let (x, y) = here.app.point(&seat, p);
            let next: Option<Ref> =
                here.read(COMPONENT, "GetAccessibleAtPoint", &(x, y, seat.count));
            let next = next.and_then(|r| here.beyond(&r, &here.seat));
            let next = next.filter(|e| *e != here);
            // It belongs to another library when it is deeper than the last one knew.
            let other = here.app.embeds() || here.app.is_uneven(&here.seat());
            let next = next.map(|e| match other {
                true => El::new(&e.app, &e.path, Place::default()),
                false => e,
            });
            match next {
                Some(e) => here = e,
                None => break,
            }
        }
        Some(here)
    }
}

/// The element that has the focus. Some also say so of the tab or the list around it, so a field wins,
/// and then the deepest one.
fn focused(window: &El) -> Option<El> {
    const MOST: usize = 3000;
    let begun = Instant::now();
    let mut layer = window.children();
    let mut found: Option<(bool, El)> = None;
    let mut seen = 0;
    while !layer.is_empty() && seen < MOST && begun.elapsed() < Duration::from_millis(400) {
        seen += layer.len();
        let kinds = kinds(&layer);
        let mut next = vec![];
        for (el, kind) in layer.into_iter().zip(kinds) {
            let Some((kind, now)) = kind.filter(|k| k.1 & state::SHOWING != 0) else {
                continue;
            };
            if now & state::FOCUSED != 0 {
                let field = roles::holds_text(kind, now);
                if field || found.as_ref().is_none_or(|(f, _)| !f) {
                    found = Some((field, el.clone()));
                }
            }
            if now & state::MANAGES_DESCENDANTS == 0 && !roles::is_whole(kind) {
                next.push(el);
            }
        }
        layer = children_of(&next);
    }
    found.map(|(_, e)| e)
}

/// The element of that window.
pub fn window_of(pane: &Pane) -> Option<El> {
    let root = Root::hurried(pane.pid, 0.2);
    root.element(seat::frame(pane.id))
}

/// Brings that window in front of the others of its app.
pub fn raise(window: &El) {
    if let Some(seat) = window.seat() {
        wins::show(seat.window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_characters_and_units() {
        let text = "a😀b";
        assert_eq!(units(text, 2), 3);
        assert_eq!(chars(text, 3), 2);
        assert_eq!((units(text, 9), chars(text, 9)), (4, 3));
    }

    #[test]
    fn hidden_text_is_noticed() {
        assert!(is_dots("••••") && is_dots("***"));
        assert!(!is_dots("") && !is_dots("a•"));
    }

    #[test]
    fn an_early_gtk_does_not_say_what_is_shown() {
        assert!(may_be_vague("GTK", "4.6.9") && !may_be_vague("GTK", "4.14.5"));
        assert!(!may_be_vague("gtk", "3.24.41") && !may_be_vague("Qt", "4.8.7"));
        let mut app = App::named("Calculator", "GTK");
        app.vague = Some(Arc::default());
        assert_eq!(app.shown(state::VISIBLE), state::VISIBLE);
        app.vague.as_ref().unwrap().set(true).unwrap();
        assert_eq!(app.shown(state::VISIBLE), state::VISIBLE | state::SHOWING);
        assert_eq!(app.shown(0), 0);
    }

    /// Needs a desktop, as `scripts/linux-desktop.sh` gives.
    #[test]
    fn what_was_read_stays_the_same_when_it_is_read_again() {
        if std::env::var_os("JOKI_DESKTOP").is_none() {
            return;
        }
        ready().unwrap();
        let reader = Reader::new();
        // The window manager is an app that is always there.
        let app = bus().and_then(|b| b.apps().into_iter().next()).unwrap();
        let app = App::called(&app.0).unwrap();
        let root = El::new(&app, bus::ROOT, Place::default());
        let node = reader.read(&root);
        let once = (node.role(), node.label(), node.children().len());
        assert_eq!(once, (node.role(), node.label(), node.children().len()));
        assert!(once.2 > 0, "{once:?}");
    }

    #[test]
    fn every_browser_tells_the_address() {
        let notes = |k: &str| HashMap::from([(k.to_string(), "https://x.id/".to_string())]);
        assert_eq!(address(Some(notes("DocURL"))), "https://x.id/");
        assert_eq!(address(Some(notes("URI"))), "https://x.id/");
        assert_eq!(address(None), "");
    }

    #[test]
    fn text_goes_between_the_children() {
        let app = Arc::new(App::named("Firefox", "Gecko"));
        let el = |p: &str| El::new(&app, p, Place::default());
        let all = weave(
            &el("/p"),
            "See \u{fffc} and\u{fffc}",
            vec![el("/a"), el("/b")],
        );
        let said: Vec<String> = all
            .iter()
            .map(|e| match &e.run {
                Some(r) => format!("{}..{} {}", r.from, r.to, r.text),
                None => e.path.to_string(),
            })
            .collect();
        assert_eq!(said, ["0..4 See ", "/a", "5..9  and", "/b"]);
        assert_eq!(
            weave(&el("/p"), "\u{fffc} \u{fffc}", vec![el("/a")]).len(),
            1
        );
    }

    /// Clicks through the window in front. `CLICKS`: names, with `|` between. Run by hand, on a desktop.
    #[test]
    #[ignore]
    fn what_opens_can_be_clicked() {
        use joki_core::{Action, Cancel, Desktop, Pace, Press};
        ready().unwrap();
        let mac = crate::desktop::Machine::new(Pace::Fast, |_| {}).unwrap();
        for name in std::env::var("CLICKS").unwrap().split('|') {
            let seen = mac.observe(false).unwrap();
            let own = |e: &&joki_core::Element| e.label == name;
            let found = seen.elements.iter().find(own);
            let e = found.unwrap_or_else(|| panic!("no {name:?} in {:?}", seen.elements));
            let (id, how) = (e.id, Press::Left);
            let done = mac.perform(&Action::Click { id, how }, &Cancel::default());
            println!("  {name:?} at {:?}: {done:?}", e.at);
            assert!(done.is_ok());
            std::thread::sleep(Duration::from_millis(700));
        }
        let after = mac.observe(false).unwrap();
        println!("  then: {:?}, {:?}", after.app, after.window);
    }

    /// Prints what is found at the middle of everything in the window in front. Run by hand.
    #[test]
    #[ignore]
    fn what_lies_in_the_middle() {
        ready().unwrap();
        let mac = crate::desktop::Machine::new(joki_core::Pace::Fast, |_| {}).unwrap();
        let seen = joki_core::Desktop::observe(&mac, false).unwrap();
        let front = apps::frontmost().unwrap();
        // More than once, because no app may suffer from being asked.
        let often = std::env::var("OFTEN").map_or(1, |n| n.parse().unwrap());
        for turn in 0..often {
            for e in seen.elements.iter().filter(|e| e.at.is_some()) {
                let [x, y, w, h] = e.at.unwrap().map(f64::from);
                let p = Point::new(x + w / 2.0, y + h / 2.0);
                let there = Root::of(front.pid).at(p);
                let there = there.map(|t| (t.role(), t.label(), t.frame()));
                if turn == 0 {
                    println!("  {} {:?} {:?} -> {there:?}", e.role, e.label, e.at);
                }
                assert!(
                    apps::is_alive(front.pid),
                    "{} is gone after {turn}",
                    front.name
                );
            }
        }
        println!("  {} is still there after {often}", front.name);
    }

    /// Prints how long each part of reading the window in front takes. Run by hand, on a desktop.
    #[test]
    #[ignore]
    fn how_long_a_window_takes() {
        ready().unwrap();
        let time = |what: &str, work: &mut dyn FnMut() -> String| {
            let _ = work();
            let begun = Instant::now();
            let said = work();
            let took = begun.elapsed().as_micros() as f64 / 1000.0;
            println!("{took:>8.2} ms  {what}: {said}");
        };
        let pid = apps::frontmost().unwrap().pid;
        if std::env::var_os("TOPS").is_some() {
            println!("windows: {:#?}", seat::frames(pid));
            let app = App::of(pid).unwrap();
            println!("{} says: {:#?}", app.toolkit, seat::tops(&app));
        }
        time("front app", &mut || format!("{:?}", apps::frontmost()));
        time("panes", &mut || {
            super::super::screen::panes().len().to_string()
        });
        time("running", &mut || apps::running().len().to_string());
        time("root", &mut || Root::of(pid).app.is_some().to_string());
        let root = Root::of(pid);
        root.open_up("");
        time("window", &mut || root.window().is_some().to_string());
        time("focus", &mut || {
            root.focus()
                .map(|f| f.role() + &f.label())
                .unwrap_or_default()
        });
        time("menu bar", &mut || root.menu_bar().is_some().to_string());
        time("text in the picture", &mut || {
            let pane = super::super::screen::panes().remove(0);
            let photo = super::super::eyes::window(pane.id).unwrap();
            let words = photo.words().unwrap();
            if std::env::var_os("WORDS").is_some() {
                words.iter().for_each(|w| println!("  {w:?}"));
            }
            format!("{} lines", words.len())
        });
        time("file dialog", &mut || {
            let found = super::super::dialog::find(pid);
            format!("{:?}", found.map(|d| d.save))
        });
        time("walk", &mut || {
            let reader = Reader::new();
            let mut queue = std::collections::VecDeque::from([root.window().unwrap()]);
            let mut n = 0;
            while let Some(el) = queue.pop_front() {
                n += 1;
                let node = reader.read(&el);
                let shown = node.frame().is_none_or(|f| f.w > 1.0);
                if shown {
                    let _ = (node.role(), node.label(), node.value());
                    queue.extend(node.children());
                }
            }
            n.to_string()
        });
        time("whole list", &mut || {
            let machine = crate::desktop::Machine::new(joki_core::Pace::Fast, |_| {}).unwrap();
            let seen = joki_core::Desktop::observe(&machine, false).unwrap();
            for e in seen
                .elements
                .iter()
                .take(std::env::var("LIST").map_or(0, |n| n.parse().unwrap_or(0)))
            {
                println!(
                    "  [{}] {} {:?} = {:?} {:?}",
                    e.id, e.role, e.label, e.value, e.at
                );
            }
            format!(
                "{} elements, focus {:?}, url {:?}, drawn {:?}",
                seen.elements.len(),
                seen.focus,
                seen.url,
                seen.drawn
            )
        });
    }
}

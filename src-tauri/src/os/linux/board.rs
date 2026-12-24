//! The clipboard, with every form its content has.
//!
//! On X11 the clipboard is only a promise: the app that copied something hands it over to every app
//! that asks, in the form that is asked for. So Joki has a small window that owns what it puts there,
//! and a thread that hands it out for as long as Joki runs.

mod control;

use crate::os::absent::missing;
use crate::os::Items;
use control::control;
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask,
    PropMode, Property, SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

/// More than this goes over in pieces, because one request to the server has a limit.
const PIECE: usize = 128 * 1024;
/// More than this is left alone, for example a huge picture. It is not worth a long wait.
const MOST: usize = 64 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_millis(1500);
/// Clipboard history leaves out what carries this mark.
const SECRET: &str = "x-kde-passwordManagerHint";
const PLAIN: &[&str] = &[
    "UTF8_STRING",
    "text/plain;charset=utf-8",
    "text/plain",
    "STRING",
    "TEXT",
];

/// The forms of what Joki has put there.
type Forms = Vec<(String, Vec<u8>)>;

struct Desk {
    conn: RustConnection,
    window: Window,
    names: Names,
    held: Mutex<Forms>,
    count: AtomicIsize,
}

/// The numbers that the server has for names, both ways.
#[derive(Default)]
struct Names(Mutex<HashMap<String, Atom>>);

impl Names {
    fn atom(&self, conn: &RustConnection, name: &str) -> Option<Atom> {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(a) = all.get(name) {
            return Some(*a);
        }
        let new = conn.intern_atom(false, name.as_bytes()).ok()?;
        let new = new.reply().ok()?.atom;
        all.insert(name.into(), new);
        Some(new)
    }
}

fn name(conn: &RustConnection, atom: Atom) -> Option<String> {
    let said = conn.get_atom_name(atom).ok()?.reply().ok()?.name;
    String::from_utf8(said).ok()
}

/// A connection and a window of its own, so nobody waits for the events of another.
fn open() -> Option<(RustConnection, Window, Window)> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen].root;
    let window = conn.generate_id().ok()?;
    let look = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    let kind = WindowClass::INPUT_ONLY;
    conn.create_window(0, window, root, -9, -9, 1, 1, 0, kind, 0, &look)
        .ok()?;
    conn.flush().ok()?;
    Some((conn, window, root))
}

fn desk() -> Option<&'static Arc<Desk>> {
    static DESK: OnceLock<Option<Arc<Desk>>> = OnceLock::new();
    DESK.get_or_init(|| {
        let (conn, window, root) = open()?;
        let desk = Arc::new(Desk {
            conn,
            window,
            names: Names::default(),
            held: Mutex::default(),
            count: AtomicIsize::new(1),
        });
        let c = &desk.conn;
        c.xfixes_query_version(5, 0).ok()?.reply().ok()?;
        let news = SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE;
        c.xfixes_select_selection_input(root, desk.clipboard()?, news)
            .ok()?;
        c.flush().ok()?;
        let own = desk.clone();
        std::thread::spawn(move || own.serve());
        extern "C" {
            fn atexit(last: extern "C" fn()) -> i32;
        }
        // SAFETY: only registers a function that is always there.
        unsafe { atexit(hand_over) };
        Some(desk)
    })
    .as_ref()
}

impl Desk {
    fn atom(&self, name: &str) -> Option<Atom> {
        self.names.atom(&self.conn, name)
    }

    fn clipboard(&self) -> Option<Atom> {
        self.atom("CLIPBOARD")
    }

    fn held(&self) -> MutexGuard<'_, Forms> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn owns(&self) -> bool {
        let owner = || {
            let ask = self.conn.get_selection_owner(self.clipboard()?).ok()?;
            Some(ask.reply().ok()?.owner)
        };
        owner() == Some(self.window)
    }

    /// Becomes the owner of the clipboard, with this in it. Returns when the count has gone up.
    fn hold(&self, forms: Forms) -> Option<()> {
        *self.held() = forms;
        let before = self.count.load(Ordering::SeqCst);
        let clipboard = self.clipboard()?;
        self.conn
            .set_selection_owner(self.window, clipboard, CURRENT_TIME)
            .ok()?;
        self.conn.flush().ok()?;
        let begun = Instant::now();
        while self.count.load(Ordering::SeqCst) == before && begun.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_micros(300));
        }
        self.owns().then_some(())
    }

    /// Answers other apps, for as long as Joki runs.
    fn serve(&self) {
        // What is on its way in pieces: to which window and property, the data, and how far it is.
        let mut going: HashMap<(Window, Atom), (Atom, Vec<u8>, usize)> = HashMap::new();
        while let Ok(event) = self.conn.wait_for_event() {
            match event {
                Event::XfixesSelectionNotify(_) => {
                    self.count.fetch_add(1, Ordering::SeqCst);
                }
                Event::SelectionRequest(r) => {
                    self.answer(&r, &mut going);
                    let _ = self.conn.flush();
                }
                Event::PropertyNotify(p) if p.state == Property::DELETE => {
                    let key = (p.window, p.atom);
                    let Some((kind, data, at)) = going.get_mut(&key) else {
                        continue;
                    };
                    let piece = &data[*at..data.len().min(*at + PIECE)];
                    // An empty piece at the end says that it is over.
                    let sent =
                        self.conn
                            .change_property8(PropMode::REPLACE, key.0, key.1, *kind, piece);
                    let _ = self.conn.flush();
                    *at += piece.len();
                    if piece.is_empty() || sent.is_err() {
                        going.remove(&key);
                    }
                }
                _ => {}
            }
        }
    }

    fn answer(
        &self,
        r: &SelectionRequestEvent,
        going: &mut HashMap<(Window, Atom), (Atom, Vec<u8>, usize)>,
    ) {
        let property = if r.property == NONE {
            r.target
        } else {
            r.property
        };
        let several = self.atom("MULTIPLE") == Some(r.target);
        let done = match several {
            true => self.answer_all(r.requestor, property, going),
            false => self.put(r.requestor, property, r.target, going),
        };
        let told = SelectionNotifyEvent {
            response_type: 31,
            sequence: 0,
            time: r.time,
            requestor: r.requestor,
            selection: r.selection,
            target: r.target,
            property: if done.is_some() { property } else { NONE },
        };
        let _ = self
            .conn
            .send_event(false, r.requestor, EventMask::NO_EVENT, told);
    }

    /// Several forms at once: a list of pairs of a form and the place where it should go.
    fn answer_all(
        &self,
        to: Window,
        list: Atom,
        going: &mut HashMap<(Window, Atom), (Atom, Vec<u8>, usize)>,
    ) -> Option<()> {
        let ask = self
            .conn
            .get_property(false, to, list, AtomEnum::ANY, 0, 1024);
        let pairs: Vec<u32> = ask.ok()?.reply().ok()?.value32()?.collect();
        for pair in pairs.chunks_exact(2) {
            self.put(to, pair[1], pair[0], going);
        }
        Some(())
    }

    /// Puts one form where the other app wants it.
    fn put(
        &self,
        to: Window,
        property: Atom,
        target: Atom,
        going: &mut HashMap<(Window, Atom), (Atom, Vec<u8>, usize)>,
    ) -> Option<()> {
        let wanted = name(&self.conn, target)?;
        let c = &self.conn;
        if wanted == "TARGETS" {
            let own = ["TARGETS", "MULTIPLE", "SAVE_TARGETS"].map(String::from);
            let held = self.held();
            let all = own.iter().chain(held.iter().map(|(n, _)| n));
            let all: Vec<Atom> = all.filter_map(|n| self.atom(form(n).0)).collect();
            let kind = AtomEnum::ATOM;
            c.change_property32(PropMode::REPLACE, to, property, kind, &all)
                .ok()?;
            return Some(());
        }
        let held = self.held();
        let (label, data) = held.iter().find(|(n, _)| form(n).0 == wanted)?;
        let (_, kind, size) = form(label);
        let kind = self.atom(kind)?;
        if data.len() > PIECE && size == 8 {
            let news = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
            c.change_window_attributes(to, &news).ok()?;
            let long = [data.len() as u32];
            let incr = self.atom("INCR")?;
            c.change_property32(PropMode::REPLACE, to, property, incr, &long)
                .ok()?;
            going.insert((to, property), (kind, data.clone(), 0));
            return Some(());
        }
        let n = data.len() / (usize::from(size) / 8);
        c.change_property(
            PropMode::REPLACE,
            to,
            property,
            kind,
            size,
            u32::try_from(n).ok()?,
            data,
        )
        .ok()?;
        Some(())
    }
}

/// Usually a form is text or bytes of a type with the same name. If not, that is added to its name:
/// the form, its type, and how many bits its pieces have.
fn form(label: &str) -> (&str, &str, u8) {
    let mut parts = label.split('\t');
    let name = parts.next().unwrap_or_default();
    let kind = parts.next().unwrap_or(name);
    let size = parts.next().and_then(|s| s.parse().ok()).unwrap_or(8);
    (name, kind, size)
}

/// Asks the owner of the clipboard for what it has.
struct Guest {
    conn: RustConnection,
    window: Window,
    names: Names,
    end: Instant,
}

impl Guest {
    fn new() -> Option<Self> {
        let (conn, window, _) = open()?;
        Some(Self {
            conn,
            window,
            names: Names::default(),
            end: Instant::now() + PATIENCE,
        })
    }

    fn next(&self) -> Option<Event> {
        loop {
            match self.conn.poll_for_event() {
                Ok(Some(e)) => return Some(e),
                Ok(None) if Instant::now() < self.end => {
                    std::thread::sleep(Duration::from_micros(300));
                }
                _ => return None,
            }
        }
    }

    fn property(&self, at: Atom) -> Option<(Atom, u8, Vec<u8>)> {
        let ask = self
            .conn
            .get_property(true, self.window, at, AtomEnum::ANY, 0, u32::MAX / 4);
        let got = ask.ok()?.reply().ok()?;
        self.conn.flush().ok()?;
        Some((got.type_, got.format, got.value))
    }

    /// One form of the content, with its type and the size of its pieces.
    fn get(&self, target: &str) -> Option<(Atom, u8, Vec<u8>)> {
        let atom = |n: &str| self.names.atom(&self.conn, n);
        let (clipboard, wanted, place) = (atom("CLIPBOARD")?, atom(target)?, atom("JOKI")?);
        self.conn
            .convert_selection(self.window, clipboard, wanted, place, CURRENT_TIME)
            .ok()?;
        self.conn.flush().ok()?;
        loop {
            if let Event::SelectionNotify(n) = self.next()? {
                if n.property == NONE {
                    return None;
                }
                break;
            }
        }
        let (kind, size, data) = self.property(place)?;
        if kind != atom("INCR")? {
            return Some((kind, size, data));
        }
        // It comes in pieces, each after the one before it was taken away.
        let mut all = vec![];
        let mut last = (kind, size);
        loop {
            let Event::PropertyNotify(p) = self.next()? else {
                continue;
            };
            if p.atom != place || p.state != Property::NEW_VALUE {
                continue;
            }
            let (kind, size, piece) = self.property(place)?;
            if piece.is_empty() {
                return Some((last.0, last.1, all));
            }
            last = (kind, size);
            all.extend(piece);
            if all.len() > MOST {
                return None;
            }
        }
    }

    fn forms(&self) -> Vec<String> {
        let all = self.get("TARGETS").map(|(_, _, data)| data);
        let all = all.unwrap_or_default();
        let atoms = all
            .chunks_exact(4)
            .map(|a| u32::from_ne_bytes([a[0], a[1], a[2], a[3]]));
        let asked: Vec<_> = atoms.map(|a| self.conn.get_atom_name(a)).collect();
        let names = asked
            .into_iter()
            .filter_map(|a| String::from_utf8(a.ok()?.reply().ok()?.name).ok());
        names.collect()
    }
}

/// Changes every time anyone puts something on the clipboard.
pub fn count() -> isize {
    if let Some(c) = control() {
        return c.count();
    }
    desk().map_or(0, |d| d.count.load(Ordering::SeqCst))
}

/// Puts this on the clipboard.
fn hold(forms: Forms) -> Option<()> {
    match control() {
        Some(c) => c.hold(forms),
        None => desk()?.hold(forms),
    }
}

pub fn clear() {
    hold(vec![]);
}

fn first(forms: &[&str]) -> Option<Vec<u8>> {
    if let Some(c) = control() {
        return c.first(forms);
    }
    if let Some(d) = desk().filter(|d| d.owns()) {
        let held = d.held();
        let own = |f: &&str| held.iter().find(|(n, _)| form(n).0 == *f);
        return forms.iter().find_map(own).map(|(_, data)| data.clone());
    }
    let guest = Guest::new()?;
    let some = |f: &&str| guest.get(f).map(|(_, _, data)| data);
    forms.iter().filter_map(some).find(|d| !d.is_empty())
}

pub fn text() -> Option<String> {
    let data = first(&PLAIN[..3])?;
    Some(String::from_utf8_lossy(&data).trim_end_matches('\0').into())
}

fn plain(text: &str) -> Forms {
    let all = PLAIN.iter();
    all.map(|n| (n.to_string(), text.as_bytes().to_vec()))
        .collect()
}

/// Puts text on the user's clipboard.
pub fn copy(text: &str) -> Result<(), String> {
    let none = || missing("minjem clipboard", "use the clipboard");
    hold(plain(text)).ok_or_else(none)
}

/// The same, for a moment. `html` is the same content with its formatting.
pub fn lend(text: &str, html: Option<&str>, _app: bool) -> Result<(), String> {
    let mut all = plain(text);
    if let Some(html) = html {
        all.push(("text/html".into(), html.as_bytes().to_vec()));
    }
    all.push((SECRET.into(), b"secret".to_vec()));
    let none = || missing("minjem clipboard", "use the clipboard");
    hold(all).ok_or_else(none)
}

/// The content with its formatting, if the app gave any.
pub fn html() -> Option<Vec<u8>> {
    let data = first(&["text/html"])?;
    // Some give it in units of two bytes, with a mark at the start.
    let wide = |of: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = data[2..]
            .chunks_exact(2)
            .map(|p| of([p[0], p[1]]))
            .collect();
        String::from_utf16_lossy(&units).into_bytes()
    };
    Some(match data.get(..2) {
        Some([0xff, 0xfe]) => wide(u16::from_le_bytes),
        Some([0xfe, 0xff]) => wide(u16::from_be_bytes),
        _ => data,
    })
}

/// Everything, in all its original forms.
pub fn read() -> Items {
    // These are questions about the clipboard, or old names for the same text.
    const NOT: &[&str] = &[
        "TARGETS",
        "MULTIPLE",
        "TIMESTAMP",
        "SAVE_TARGETS",
        "DELETE",
        "INSERT_SELECTION",
        "INSERT_PROPERTY",
        "COMPOUND_TEXT",
    ];
    if let Some(c) = control() {
        return Some(c.read())
            .filter(|f| !f.is_empty())
            .into_iter()
            .collect();
    }
    if let Some(d) = desk().filter(|d| d.owns()) {
        return vec![d.held().clone()];
    }
    let Some(guest) = Guest::new() else {
        return vec![];
    };
    let mut all: Forms = vec![];
    let mut pictures = 0;
    for target in guest.forms() {
        if NOT.contains(&target.as_str()) || all.iter().any(|(n, _)| form(n).0 == target) {
            continue;
        }
        // An app offers a picture in ten formats and has to make each of them. The first is its best.
        let picture = target.starts_with("image/");
        if picture && pictures >= 2 {
            continue;
        }
        let Some((kind, size, data)) = guest.get(&target) else {
            continue;
        };
        pictures += usize::from(picture);
        let kind = name(&guest.conn, kind).unwrap_or_else(|| target.clone());
        let label = match kind == target && size == 8 {
            true => target,
            false => format!("{target}\t{kind}\t{}", size.max(8)),
        };
        all.push((label, data));
    }
    match all.is_empty() {
        true => vec![],
        false => vec![all],
    }
}

/// Puts back what `read` returned.
pub fn write(items: &Items) {
    hold(items.iter().flatten().cloned().collect());
}

/// When Joki ends, what it holds would be gone. A clipboard manager can take it over.
extern "C" fn hand_over() {
    let work = || {
        if control().is_some() {
            return None;
        }
        let desk = desk()?;
        if !desk.owns() || desk.held().is_empty() {
            return None;
        }
        let guest = Guest::new()?;
        let atom = |n: &str| guest.names.atom(&guest.conn, n);
        let manager = atom("CLIPBOARD_MANAGER")?;
        let owner = guest.conn.get_selection_owner(manager).ok()?.reply().ok()?;
        if owner.owner == NONE {
            return None;
        }
        // It asks the owner, so the request has to come from the window that owns the clipboard.
        let save = atom("SAVE_TARGETS")?;
        desk.conn
            .convert_selection(desk.window, manager, save, save, CURRENT_TIME)
            .ok()?;
        desk.conn.flush().ok()?;
        let begun = Instant::now();
        while desk.owns() && begun.elapsed() < Duration::from_millis(400) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Some(())
    };
    let _ = std::panic::catch_unwind(work);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn forms_keep_their_type() {
        assert_eq!(form("text/html"), ("text/html", "text/html", 8));
        assert_eq!(form("LENGTH\tINTEGER\t32"), ("LENGTH", "INTEGER", 32));
    }

    /// Needs a desktop, as `scripts/linux-desktop.sh` gives.
    #[test]
    fn the_clipboard_is_given_back_with_all_its_forms() {
        if std::env::var_os("JOKI_DESKTOP").is_none() {
            return;
        }
        // Another program puts formatted text there, more than fits in one piece.
        let long = format!("<b>{}</b>", "Halo ".repeat(80_000));
        let file = std::env::temp_dir().join("joki-board.html");
        std::fs::write(&file, &long).unwrap();
        // KWin has programs of its own for this.
        let kwin = control().is_some();
        let copy = match kwin {
            true => Command::new("wl-copy")
                .args(["-t", "text/html"])
                .stdin(std::fs::File::open(&file).unwrap())
                .status(),
            false => Command::new("xclip")
                .args(["-selection", "clipboard", "-t", "text/html", "-i"])
                .arg(&file)
                .status(),
        };
        assert!(copy.unwrap().success());
        std::thread::sleep(Duration::from_millis(200));
        let before = count();
        let kept = read();
        assert_eq!(html().unwrap(), long.as_bytes());

        lend("pinjam é 😀", Some("<i>pinjam</i>"), true).unwrap();
        assert_ne!(count(), before);
        let paste = |kind: &str| {
            let out = match kwin {
                true => Command::new("wl-paste").args(["-n", "-t", kind]).output(),
                false => Command::new("xclip")
                    .args(["-selection", "clipboard", "-o", "-t", kind])
                    .output(),
            };
            String::from_utf8(out.unwrap().stdout).unwrap()
        };
        assert_eq!(paste("UTF8_STRING"), "pinjam é 😀");
        assert_eq!(paste("text/html"), "<i>pinjam</i>");
        assert_eq!(text().as_deref(), Some("pinjam é 😀"));

        let lent = count();
        write(&kept);
        assert_ne!(count(), lent);
        assert_eq!(paste("text/html"), long);
        clear();
        assert_eq!(text(), None);
    }
}

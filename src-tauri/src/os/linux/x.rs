//! The connection to the X server, shared by all threads.

use crate::os::Rect;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use x11rb::connection::Connection;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

pub struct X {
    pub conn: RustConnection,
    pub root: Window,
}

/// `None` without an X server, for example on Wayland without XWayland.
pub fn x() -> Option<&'static X> {
    static X: OnceLock<Option<X>> = OnceLock::new();
    X.get_or_init(|| {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots[screen].root;
        Some(self::X { conn, root })
    })
    .as_ref()
}

impl X {
    pub fn atom(&self, name: &str) -> Option<Atom> {
        let reply = self.conn.intern_atom(false, name.as_bytes()).ok()?;
        Some(reply.reply().ok()?.atom)
    }

    /// A property that is a list of numbers.
    pub fn numbers(&self, window: Window, name: &str) -> Option<Vec<u32>> {
        let ask = self
            .conn
            .get_property(false, window, self.atom(name)?, AtomEnum::ANY, 0, 4096)
            .ok()?;
        Some(ask.reply().ok()?.value32()?.collect())
    }

    /// The two names of the program that a window belongs to.
    pub fn class(&self, window: Window) -> Option<(String, String)> {
        let kinds = (AtomEnum::WM_CLASS, AtomEnum::STRING);
        let ask = self
            .conn
            .get_property(false, window, kinds.0, kinds.1, 0, 1024)
            .ok()?;
        let value = ask.reply().ok()?.value;
        let text = String::from_utf8_lossy(&value).into_owned();
        let mut names = text.split('\0');
        Some((names.next()?.into(), names.next()?.into()))
    }

    /// A property that is text.
    pub fn text(&self, window: Window, name: &str) -> Option<String> {
        let ask = self
            .conn
            .get_property(false, window, self.atom(name)?, AtomEnum::ANY, 0, 4096)
            .ok()?;
        let value = ask.reply().ok()?.value;
        Some(String::from_utf8_lossy(&value).into_owned())
    }

    pub fn title(&self, window: Window) -> String {
        let new = self.text(window, "_NET_WM_NAME");
        new.filter(|t| !t.is_empty())
            .or_else(|| self.text(window, "WM_NAME"))
            .unwrap_or_default()
    }

    /// The process that made it. The server knows this itself. What a window says about it is only
    /// right for an app that is not in a sandbox.
    pub fn pid(&self, window: Window) -> Option<i32> {
        static KNOWN: Mutex<Option<HashMap<Window, i32>>> = Mutex::new(None);
        let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pid) = known().as_ref().and_then(|k| k.get(&window).copied()) {
            if super::apps::is_alive(pid) {
                return Some(pid);
            }
        }
        let server = || {
            let which = ClientIdSpec {
                client: window,
                mask: ClientIdMask::LOCAL_CLIENT_PID,
            };
            let ask = self.conn.res_query_client_ids(&[which]).ok()?;
            let ids = ask.reply().ok()?.ids;
            let pid = *ids.first()?.value.first()? as i32;
            Some(pid).filter(|p| *p > 0)
        };
        let own = || Some(*self.numbers(window, "_NET_WM_PID")?.first()? as i32);
        let pid = server().or_else(own)?;
        let mut known = known();
        let known = known.get_or_insert_default();
        if known.len() > 500 {
            known.clear();
        }
        known.insert(window, pid);
        Some(pid)
    }

    /// Where its content is on the screen.
    pub fn spot(&self, window: Window) -> Option<Rect> {
        let size = self.conn.get_geometry(window).ok()?;
        let at = self
            .conn
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?;
        let (size, at) = (size.reply().ok()?, at.reply().ok()?);
        Some(Rect::new(
            at.dst_x.into(),
            at.dst_y.into(),
            size.width.into(),
            size.height.into(),
        ))
    }

    /// How much of it is only its shadow: left, right, top and bottom. Apps that draw their own title
    /// bar also draw the shadow.
    pub fn shadow(&self, window: Window) -> [f64; 4] {
        let all = self
            .numbers(window, "_GTK_FRAME_EXTENTS")
            .unwrap_or_default();
        match all[..] {
            [l, r, t, b] => [l, r, t, b].map(f64::from),
            _ => [0.0; 4],
        }
    }

    /// The part that the user sees as the window.
    pub fn body(&self, window: Window) -> Option<Rect> {
        let (all, [l, r, t, b]) = (self.spot(window)?, self.shadow(window));
        Some(Rect::new(
            all.x + l,
            all.y + t,
            all.w - l - r,
            all.h - t - b,
        ))
    }

    /// The windows of apps, frontmost first.
    pub fn windows(&self) -> Vec<Window> {
        let list = |name| self.numbers(self.root, name).filter(|l| !l.is_empty());
        // Some window managers only write down the order once there are two.
        let all = list("_NET_CLIENT_LIST_STACKING").or_else(|| list("_NET_CLIENT_LIST"));
        let mut all = all.unwrap_or_default();
        all.reverse();
        all
    }

    /// The window that gets the keys.
    pub fn active(&self) -> Option<Window> {
        let all = self.numbers(self.root, "_NET_ACTIVE_WINDOW")?;
        all.first().copied().filter(|w| *w != 0)
    }
}

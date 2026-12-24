//! The connection to the X server, shared by all threads.

use std::sync::OnceLock;
use x11rb::connection::Connection;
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
}

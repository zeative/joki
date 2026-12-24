//! Where the mouse is, and whether Esc is down. The hands themselves are not there yet.

use super::x::x;
use crate::os::Point;
use x11rb::protocol::xproto::ConnectionExt;

pub use crate::os::absent::input::{glide, hide_cursor, key, knows, mouse, ready, wheel, write};

pub fn mouse_position() -> Point {
    let at = || {
        let x = x()?;
        x.conn.query_pointer(x.root).ok()?.reply().ok()
    };
    at().map_or(Point::default(), |p| {
        Point::new(p.root_x.into(), p.root_y.into())
    })
}

pub fn escape_is_down() -> bool {
    // The number of the key is the same on every keyboard that uses evdev, which is all of them.
    const ESC: usize = 9;
    let keys = || x()?.conn.query_keymap().ok()?.reply().ok();
    keys().is_some_and(|k| k.keys[ESC / 8] & (1 << (ESC % 8)) != 0)
}

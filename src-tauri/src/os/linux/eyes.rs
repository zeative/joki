//! Pictures of windows, through the Composite extension. The server keeps the whole content of every
//! window, so one can be seen on its own, whatever lies over it.

use super::screen;
use super::x::{x, X};
use crate::os::photo::Photo;
use crate::os::plain::eyes::blind;
use crate::os::{Pane, Point, Rect};
use x11rb::connection::Connection;
use x11rb::protocol::composite::{ConnectionExt as _, Redirect};
use x11rb::protocol::xproto::{ConnectionExt as _, Drawable, ImageFormat, Window};

pub use crate::os::plain::eyes::{screens, snap, window, window_at, window_jpeg, Stream};

pub fn ready(_prompt: bool) -> Result<(), String> {
    let works = || {
        let x = x()?;
        x.conn.composite_query_version(0, 4).ok()?.reply().ok()
    };
    match super::about::on_wayland() || works().is_none() {
        true => Err(blind()),
        false => Ok(()),
    }
}

/// The pixels of a part of a window or of the whole screen.
fn grab(x: &X, from: Drawable, part: Rect) -> Option<Photo> {
    let [left, top, w, h] = part.spot().map(|v| v.round());
    let (w, h) = (w as u16, h as u16);
    let ask = x.conn.get_image(
        ImageFormat::Z_PIXMAP,
        from,
        left as i16,
        top as i16,
        w,
        h,
        !0,
    );
    let got = ask.ok()?.reply().ok()?;
    // Four bytes per pixel, blue first, as every server of the last decades does.
    let row = got.data.len() / usize::from(h.max(1));
    (got.depth >= 24)
        .then(|| Photo::new(w.into(), h.into(), row, &got.data))
        .flatten()
}

/// A part of one window, in units of the whole screen.
pub(in crate::os) fn part_of(pane: &Pane, part: Rect) -> Option<Photo> {
    let x = x()?;
    let window = pane.id as Window;
    let part = part.meet(&pane.spot)?;
    // The picture has the whole window, with the shadow around it.
    let [left, _, top, _] = x.shadow(window);
    let (x0, y0) = (pane.spot.x - left, pane.spot.y - top);
    let inside = Rect::new(part.x - x0, part.y - y0, part.w, part.h);
    // With a compositor this is already so, and then the server says no, which is fine.
    let asked = x
        .conn
        .composite_redirect_window(window, Redirect::AUTOMATIC);
    let _ = asked.ok()?.check();
    let pixmap = x.conn.generate_id().ok()?;
    let named = x.conn.composite_name_window_pixmap(window, pixmap).ok()?;
    named.check().ok()?;
    let photo = grab(x, pixmap, inside);
    let _ = x.conn.free_pixmap(pixmap);
    photo
}

/// Everything the user sees around the mouse.
pub fn around(at: Point) -> Result<Photo, String> {
    ready(false)?;
    let all = screen::display_at(at).spot;
    let part = Rect::new(at.x - 160.0, at.y - 60.0, 460.0, 190.0);
    let part = part.meet(&all).ok_or_else(blind)?;
    x().and_then(|x| grab(x, x.root, part)).ok_or_else(blind)
}

//! Hands files to an app exactly as if they were dragged from the file manager: a small window appears
//! under the mouse, and the drag starts as soon as it is pressed.

use super::layer;
use crate::os::{Carried, Point, Rect};
use gtk::gdk::{DragAction, EventMask, ModifierType, WindowTypeHint};
use gtk::prelude::*;
use gtk::{gio, glib, TargetEntry, TargetFlags};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;

thread_local! {
    // Only touched from the main thread.
    static CARRIER: RefCell<Option<gtk::Window>> = const { RefCell::new(None) };
}

/// Puts the files under the mouse at that place. `tell` hears when it is ready, when the mouse has
/// picked them up, and what the app did with them.
pub fn carry(paths: Vec<String>, at: Point, tell: Sender<Carried>) {
    glib::MainContext::default().invoke(move || lay_out(&paths, at, &tell));
}

fn icon(path: &str) -> Option<gio::Icon> {
    let file = gio::File::for_path(path);
    let what = file.query_info(
        "standard::icon",
        gio::FileQueryInfoFlags::NONE,
        gio::Cancellable::NONE,
    );
    what.ok()?.icon()
}

fn lay_out(paths: &[String], at: Point, tell: &Sender<Carried>) {
    const SIDE: f64 = 48.0;
    let layer = layer::is_on();
    let w = gtk::Window::new(match layer {
        true => gtk::WindowType::Toplevel,
        false => gtk::WindowType::Popup,
    });
    w.set_type_hint(WindowTypeHint::Dnd);
    w.set_accept_focus(false);
    w.set_keep_above(true);
    w.set_app_paintable(true);
    // Slightly tinted, so the user sees where the files are.
    if let Some(seen) = gtk::prelude::WidgetExt::screen(&w).and_then(|s| s.rgba_visual()) {
        w.set_visual(Some(&seen));
    }
    w.connect_draw(|_, g| {
        g.set_operator(gtk::cairo::Operator::Source);
        g.set_source_rgba(1.0, 1.0, 1.0, 0.15);
        let _ = g.paint();
        glib::Propagation::Proceed
    });
    let own = paths.first().and_then(|p| icon(p));
    if let Some(icon) = &own {
        let picture = gtk::Image::from_gicon(icon, gtk::IconSize::Dialog);
        w.add(&picture);
    }
    let uris: Vec<String> = paths
        .iter()
        .map(|p| gio::File::for_path(PathBuf::from(p)).uri().to_string())
        .collect();
    let kinds = [
        TargetEntry::new("text/uri-list", TargetFlags::OTHER_APP, 0),
        TargetEntry::new("text/plain;charset=utf-8", TargetFlags::OTHER_APP, 1),
        TargetEntry::new("text/plain", TargetFlags::OTHER_APP, 1),
    ];
    // Only copied or linked. The original file is never moved.
    let ways = DragAction::COPY | DragAction::LINK;
    w.drag_source_set(ModifierType::BUTTON1_MASK, &kinds, ways);
    let plain = paths.join("\n");
    w.connect_drag_data_get(move |_, _, data, info, _| match info {
        0 => {
            let uris: Vec<&str> = uris.iter().map(String::as_str).collect();
            data.set_uris(&uris);
        }
        _ => drop(data.set_text(&plain)),
    });
    // The app says whether it took them after it has been given the data, and the drag ends after that.
    let failed = Rc::new(RefCell::new(false));
    let no = failed.clone();
    w.connect_drag_failed(move |_, _, _| {
        *no.borrow_mut() = true;
        glib::Propagation::Proceed
    });
    let end = tell.clone();
    w.connect_drag_end(move |_, context| {
        let took = !*failed.borrow() && !context.selected_action().is_empty();
        let _ = end.send(Carried::Dropped(usize::from(took)));
    });
    let begin = tell.clone();
    w.connect_drag_begin(move |_, context| {
        if let Some(icon) = &own {
            context.drag_set_icon_gicon(icon, 4, 4);
        }
        let _ = begin.send(Carried::Lifted);
    });
    // GTK would wait until the mouse has moved a little. The files are lifted by the press alone.
    w.add_events(EventMask::BUTTON_PRESS_MASK);
    let all = gtk::TargetList::new(&kinds);
    w.connect_button_press_event(move |w, press| {
        let (x, y) = press.position();
        w.drag_begin_with_coordinates(&all, ways, 1, Some(press), x as i32, y as i32);
        glib::Propagation::Stop
    });
    w.connect_map_event({
        let tell = tell.clone();
        move |_, _| {
            let _ = tell.send(Carried::Ready);
            glib::Propagation::Proceed
        }
    });
    let spot = Rect::new(at.x - SIDE / 2.0, at.y - SIDE / 2.0, SIDE, SIDE);
    let k = super::screen::scale();
    let [x, y, wide, tall] = spot.spot().map(|v| (v / k).round() as i32);
    if layer {
        layer::lift(&w);
        layer::place(&w, spot);
    }
    w.set_default_size(wide, tall);
    w.move_(x, y);
    w.show_all();
    CARRIER.with(|c| *c.borrow_mut() = Some(w));
}

/// The files are let go, so the window can disappear.
pub fn put_down() {
    glib::MainContext::default().invoke(|| {
        if let Some(w) = CARRIER.with(|c| c.borrow_mut().take()) {
            // SAFETY: nobody else has it.
            unsafe { w.destroy() };
        }
    });
}

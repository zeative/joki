//! Which window of the screen an element is in, and where its app counts from.
//!
//! Every toolkit gives places in its own way. Most count from the corner of the screen, GTK 4 only from
//! the corner of the window. On a sharp display some count in larger units than the pixels of the
//! screen. The window itself is known exactly, so everything is measured from there.

use super::bus::{Ref, ACCESSIBLE, COMPONENT};
use super::roles::{role, state};
use super::tree::App;
use super::x::x;
use crate::os::{Point, Rect};
use x11rb::protocol::xproto::Window;

/// The number that AT-SPI has for the two ways to count.
pub const SCREEN: u32 = 0;
pub const WINDOW: u32 = 1;

/// A window of an app, as the server knows it.
#[derive(Debug)]
pub struct Frame {
    pub window: Window,
    pub title: String,
    /// With its shadow, and without.
    pub outer: Rect,
    pub body: Rect,
}

/// The same window, as the app describes it.
#[derive(Debug)]
pub struct Top {
    pub at: Ref,
    pub role: u32,
    pub state: u64,
    pub name: String,
    pub screen: Option<Rect>,
    pub window: Option<Rect>,
}

#[derive(Clone, Debug)]
pub struct Seat {
    pub window: Window,
    pub body: Rect,
    /// The element of the window.
    pub top: Ref,
    pub count: u32,
    /// The place `from` of the app is the place `at` on the screen.
    from: Point,
    at: Point,
    scale: f64,
}

pub fn frame(window: Window) -> Option<Frame> {
    let x = x()?;
    Some(Frame {
        window,
        title: x.title(window),
        outer: x.spot(window)?,
        body: x.body(window)?,
    })
}

/// The window of that app that gets the keys, or else its frontmost one.
pub fn front(pid: i32) -> Option<Frame> {
    let x = x()?;
    let own = |w: &Window| x.pid(*w) == Some(pid);
    let window = x.active().filter(own).or_else(|| first(pid))?;
    frame(window)
}

/// Every window of that app, frontmost first.
pub fn frames(pid: i32) -> Vec<Frame> {
    let Some(x) = x() else { return vec![] };
    let own = x.windows().into_iter().filter(|w| x.pid(*w) == Some(pid));
    own.filter_map(frame).collect()
}

pub fn first(pid: i32) -> Option<Window> {
    let x = x()?;
    x.windows().into_iter().find(|w| x.pid(*w) == Some(pid))
}

/// Everything that lies directly below the app: its windows, and what it lets pop up.
pub fn tops(app: &App) -> Vec<Top> {
    let Some(bus) = super::bus::bus() else {
        return vec![];
    };
    let all = bus.ask(&app.name, super::bus::ROOT, ACCESSIBLE, "GetChildren", &());
    let all: Vec<Ref> = all.read(&app.patience).unwrap_or_default();
    let asked: Vec<_> = all
        .into_iter()
        .take(200)
        .map(|at| {
            let (n, p) = (at.0.clone(), at.1.to_string());
            let ask = |face, what| bus.ask(&n, &p, face, what, &());
            let place = |count: u32| bus.ask(&n, &p, COMPONENT, "GetExtents", &count);
            let all = (
                ask(ACCESSIBLE, "GetRole"),
                ask(ACCESSIBLE, "GetState"),
                bus.property(&n, &p, ACCESSIBLE, "Name"),
                place(SCREEN),
                place(WINDOW),
            );
            (at, all)
        })
        .collect();
    let read = asked
        .into_iter()
        .filter_map(|(at, (role, now, name, s, w))| {
            let p = &app.patience;
            let rect = |a: super::bus::Answer| {
                let (x, y, w, h) = a.read::<(i32, i32, i32, i32)>(p)?;
                Some(Rect::new(x.into(), y.into(), w.into(), h.into()))
            };
            Some(Top {
                at,
                role: role.read(p)?,
                state: state::read(now.read::<Vec<u32>>(p)),
                name: name.text(p),
                screen: rect(s),
                window: rect(w),
            })
        });
    read.collect()
}

/// The usual scales of a display, for a size that was measured in two units.
fn scale(real: f64, said: f64) -> f64 {
    const ALL: &[f64] = &[1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0, 4.0];
    let k = real / said.max(1.0);
    let near = ALL.iter().copied().find(|s| (k / s - 1.0).abs() < 0.06);
    near.unwrap_or(1.0)
}

impl Top {
    fn is_window(&self) -> bool {
        matches!(
            self.role,
            role::FRAME
                | role::WINDOW
                | role::DIALOG
                | role::ALERT
                | role::FILE_CHOOSER
                | role::COLOR_CHOOSER
                | role::FONT_CHOOSER
                | role::OPTION_PANE
                | role::APPLICATION
                | role::PANEL
                | role::DOCUMENT_FRAME
        )
    }

    /// Something that lies over a window for a moment: a menu, or the list of a choice.
    pub fn pops_up(&self) -> bool {
        let kind = matches!(self.role, role::WINDOW | role::MENU | role::POPUP_MENU);
        kind && self.state & state::SHOWING != 0
    }

    /// The place its app counts from, on the screen, and its size there.
    fn seat(&self, f: &Frame, app: &App) -> Seat {
        let (s, w) = (
            self.screen.unwrap_or_default(),
            self.window.unwrap_or_default(),
        );
        let corner = |r: &Rect| Point::new(r.x, r.y);
        let (count, from, at, scale) = match app.toolkit.as_str() {
            "GTK" => (
                WINDOW,
                Point::default(),
                corner(&f.body),
                scale(f.body.w, w.w),
            ),
            "Qt" => (SCREEN, corner(&s), corner(&f.outer), scale(f.outer.w, s.w)),
            // LibreOffice draws its own tables in dialogs, and only knows where they are in the window.
            _ if app.embeds() && self.role != role::FRAME => (
                WINDOW,
                Point::default(),
                corner(&f.outer),
                scale(f.outer.w, s.w),
            ),
            _ => (
                SCREEN,
                Point::new(s.x - w.x, s.y - w.y),
                corner(&f.outer),
                scale(f.outer.w, s.w),
            ),
        };
        Seat {
            window: f.window,
            body: f.body,
            top: self.at.clone(),
            count,
            from,
            at,
            scale,
        }
    }

    /// How much speaks for being that window.
    fn fit(&self, f: &Frame, app: &App) -> i32 {
        if !self.is_window() {
            return -1;
        }
        let seat = self.seat(f, app);
        let near = |a: f64, b: f64, slack: f64| (a - b).abs() < slack;
        let k = seat.scale;
        let there = near(seat.from.x * k, seat.at.x, 4.0) && near(seat.from.y * k, seat.at.y, 4.0);
        let size = self.screen.or(self.window).unwrap_or_default();
        let sized = near(size.w * k, f.outer.w, 40.0) && near(size.h * k, f.outer.h, 60.0)
            || near(size.w * k, f.body.w, 4.0) && near(size.h * k, f.body.h, 4.0);
        let (own, shown) = (self.name.trim(), f.title.trim());
        let named = !own.is_empty() && (shown == own || shown.starts_with(own));
        let mut sum = 0;
        for (is, worth) in [
            (named, 4),
            (named && own == shown, 1),
            (there && seat.count == SCREEN, 3),
            (sized, 2),
            (self.state & state::SHOWING != 0, 1),
            (self.state & state::ACTIVE != 0, 1),
        ] {
            sum += if is { worth } else { 0 };
        }
        sum
    }
}

/// The element that is that window.
pub fn find(f: &Frame, app: &App) -> Option<Seat> {
    let all = tops(app);
    let windows = all.iter().filter(|t| t.is_window()).count();
    let best = all.iter().map(|t| (t.fit(f, app), t));
    let (fit, top) = best.max_by_key(|(fit, _)| *fit)?;
    // One window of the server and one of the app belong together, whatever they are called.
    (fit >= 3 || fit >= 0 && windows == 1).then(|| top.seat(f, app))
}

impl Seat {
    /// The same, for the place where the window is now.
    pub fn now(&self) -> Self {
        let moved = |s: Rect| Point::new(s.x - self.body.x, s.y - self.body.y);
        let by = match self.count {
            WINDOW => x().and_then(|x| x.body(self.window)).map(moved),
            _ => None,
        };
        let by = by.unwrap_or_default();
        let at = Point::new(self.at.x + by.x, self.at.y + by.y);
        Self { at, ..self.clone() }
    }

    pub fn place(&self, said: (i32, i32, i32, i32)) -> Rect {
        let [x, y, w, h] = [said.0, said.1, said.2, said.3].map(f64::from);
        Rect::new(
            self.at.x + (x - self.from.x) * self.scale,
            self.at.y + (y - self.from.y) * self.scale,
            w * self.scale,
            h * self.scale,
        )
    }

    /// A place on the screen, the way the app counts.
    pub fn back(&self, p: Point) -> (i32, i32) {
        let one = |p: f64, at: f64, from: f64| ((p - at) / self.scale + from).round() as i32;
        (
            one(p.x, self.at.x, self.from.x),
            one(p.y, self.at.y, self.from.y),
        )
    }

    /// For a part that counts from another corner, so its own places are this much too small.
    pub fn shifted(&self, by: Point) -> Self {
        let from = Point::new(self.from.x - by.x, self.from.y - by.y);
        Self {
            from,
            ..self.clone()
        }
    }

    /// For what lies over the window, in a window of its own.
    pub fn floating(&self) -> Self {
        match self.count {
            SCREEN => self.clone(),
            _ => Self {
                count: SCREEN,
                from: Point::default(),
                at: Point::default(),
                ..self.clone()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(name: &str, screen: Rect, window: Rect) -> Top {
        Top {
            at: (":1.1".into(), Default::default()),
            role: role::FRAME,
            state: state::SHOWING,
            name: name.into(),
            screen: Some(screen),
            window: Some(window),
        }
    }

    fn framed(title: &str, outer: Rect, shadow: f64) -> Frame {
        let body = Rect::new(
            outer.x + shadow,
            outer.y + shadow,
            outer.w - 2.0 * shadow,
            outer.h - 2.0 * shadow,
        );
        Frame {
            window: 7,
            title: title.into(),
            outer,
            body,
        }
    }

    #[test]
    fn every_toolkit_counts_in_its_own_way() {
        // GTK 3 with the frame of the window manager around it.
        let gtk3 = App::named("mousepad", "gtk");
        let t = top(
            "a - Mousepad",
            Rect::new(710.0, 0.0, 650.0, 514.0),
            Rect::new(-5.0, -29.0, 650.0, 514.0),
        );
        let f = framed("a - Mousepad", Rect::new(715.0, 29.0, 640.0, 480.0), 0.0);
        let seat = t.seat(&f, &gtk3);
        assert_eq!(
            seat.place((752, 29, 39, 27)).spot(),
            [752.0, 29.0, 39.0, 27.0]
        );
        assert_eq!(seat.back(Point::new(760.0, 40.0)), (760, 40));
        assert!(t.fit(&f, &gtk3) >= 8);

        // GTK 4 only knows its own window, which has a shadow.
        let gtk4 = App::named("nautilus", "GTK");
        let own = Rect::new(0.0, 0.0, 890.0, 550.0);
        let t = top("share", own, own);
        let f = framed("share", Rect::new(86.0, 88.0, 918.0, 578.0), 14.0);
        let seat = t.seat(&f, &gtk4);
        assert_eq!(seat.count, WINDOW);
        assert_eq!(
            seat.place((10, 20, 30, 40)).spot(),
            [110.0, 122.0, 30.0, 40.0]
        );

        // Qt on a display with twice the pixels.
        let qt = App::named("kwrite", "Qt");
        let own = Rect::new(100.0, 50.0, 400.0, 300.0);
        let f = framed(
            "a.txt  — KWrite",
            Rect::new(200.0, 100.0, 800.0, 600.0),
            0.0,
        );
        let t = top("a.txt ", own, own);
        let seat = t.seat(&f, &qt);
        assert_eq!(
            seat.place((110, 60, 20, 10)).spot(),
            [220.0, 120.0, 40.0, 20.0]
        );
        assert_eq!(seat.back(Point::new(220.0, 120.0)), (110, 60));
        assert!(t.fit(&f, &qt) > 0);
        let other = framed("Other", Rect::new(0.0, 0.0, 300.0, 200.0), 0.0);
        assert!(t.fit(&other, &qt) < 3);
    }
}

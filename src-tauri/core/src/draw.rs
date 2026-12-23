//! A hand that can paint. The model writes shapes like SVG, and here they become smooth mouse
//! movements: curves are computed, corners are not cut, and the inside is swept until full without
//! going outside the line. What actually presses is in the app.

use crate::gesture::{Beat, LONGEST};
use crate::reflex::Frame;
use crate::tr;
use serde::{Deserialize, Serialize};

type Point = [f64; 2];
type Line = Vec<Point>;

/// One stroke, one shape, or one tap on a color or tool.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stroke {
    /// An SVG path in its own image coordinates.
    pub d: String,
    /// Dragged from corner to corner, for the rectangle or ellipse tool.
    #[serde(rename = "box")]
    pub corners: Option<[f64; 4]>,
    /// The brush width on the screen. If filled, the inside of `d` is swept until full.
    pub fill: f64,
    /// A point in the screen image, 0 to 1000, that is tapped first.
    pub tap: Option<Point>,
    /// Image points that are clicked one by one, for example where the paint bucket goes.
    pub clicks: Vec<Point>,
    /// Use the polygon tool: `d` becomes clicked corners, and closes by itself.
    pub polygon: bool,
    /// A color to set first in the macOS Colors panel, for apps that use it.
    pub color: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drawing {
    /// The paper in the screen image, 0 to 1000: left, top, right, bottom.
    pub canvas: [f64; 4],
    /// The width and height of the image coordinates, like a viewBox. Empty means 1000 x 1000
    /// stretched over the full paper.
    pub size: Option<Point>,
    pub strokes: Vec<Stroke>,
}

/// The schedule. The middle number is the stroke number, so it is known how far it got if it stops
/// midway.
pub type Schedule = Vec<(u64, usize, Beat)>;

/// The distance between two mouse points on a curve, and how far it may run in one frame, in
/// pixels.
const BEND: f64 = 9.0;
const RUSH: f64 = 150.0;
/// The distance between the two closest movements, and the duration of one frame on the screen, in
/// milliseconds.
const TICK: f64 = 5.0;
const FRAME: f64 = 17.0;
/// Pause at each corner. The app reads the mouse once per frame, so a corner that is passed through
/// directly is lost.
const REST: u64 = 22;
/// How close to the edge of the paper still counts as reaching it, in pixels.
const SNAP: f64 = 4.0;
/// The pause after picking a color or tool.
const PICKED: u64 = 140;

/// How fast the app really draws. The schedule assumes 60 pictures a second. A slower app reads the
/// mouse less often, so it would miss the ends of quick strokes and leave ragged edges.
#[derive(Default)]
pub struct Tempo {
    last: Option<f64>,
    gaps: std::collections::VecDeque<f64>,
}

impl Tempo {
    /// A new picture of the window appeared, at this time in milliseconds.
    pub fn frame(&mut self, at: f64) {
        if let Some(last) = self.last.replace(at) {
            self.gaps.push_back((at - last).max(0.0));
            if self.gaps.len() > 48 {
                self.gaps.pop_front();
            }
        }
    }

    /// How many times longer everything has to take. Nothing changes on the screen while the pen
    /// rests in a corner, so the long gaps say nothing about the app and are left out.
    pub fn stretch(&self) -> f64 {
        if self.gaps.len() < 8 {
            return 1.5;
        }
        let mut all: Vec<f64> = self.gaps.iter().copied().collect();
        all.sort_by(f64::total_cmp);
        (all[all.len() * 2 / 5] * 1.1 / FRAME).clamp(1.0, 6.0)
    }
}

/// The place of the drawing on the screen.
struct Paper {
    /// Pixels per image unit, horizontally and vertically.
    scale: Point,
    from: Point,
    /// Left, top, right, bottom of the paper in pixels.
    edge: [f64; 4],
}

impl Paper {
    fn place(&self, q: Point) -> Point {
        [
            self.from[0] + q[0] * self.scale[0],
            self.from[1] + q[1] * self.scale[1],
        ]
    }

    /// A shape that ends a hair before the edge of the paper is meant to reach it. Without this a
    /// thin white frame stays around every background.
    fn snap(&self, q: Point) -> Point {
        let one = |v: f64, low: f64, high: f64| match v {
            v if v - low < SNAP => v.min(low - 2.0),
            v if high - v < SNAP => v.max(high + 2.0),
            v => v,
        };
        [
            one(q[0], self.edge[0], self.edge[2]),
            one(q[1], self.edge[1], self.edge[3]),
        ]
    }

    fn hold(&self, q: Point) -> Point {
        [
            q[0].clamp(self.edge[0], self.edge[2]),
            q[1].clamp(self.edge[1], self.edge[3]),
        ]
    }
}

impl Drawing {
    /// Its place in a window of `window` pixels.
    fn paper(&self, window: Point) -> Result<Paper, String> {
        let [x1, y1, x2, y2] = self.canvas;
        let (w, h) = (window[0] / 1000.0, window[1] / 1000.0);
        // One pixel from the edge, so it does not hit the paper's resize handle.
        let edge = [
            x1.min(x2) * w + 1.0,
            y1.min(y2) * h + 1.0,
            x1.max(x2) * w - 1.0,
            y1.max(y2) * h - 1.0,
        ];
        let (cw, ch) = (edge[2] - edge[0], edge[3] - edge[1]);
        if cw < 20.0 || ch < 20.0 {
            return Err("the canvas is too small: give the box of the paper in the picture as x1, y1, x2, y2 from 0 to 1000".into());
        }
        let Some([sw, sh]) = self.size.filter(|s| s[0] > 0.0 && s[1] > 0.0) else {
            return Ok(Paper {
                scale: [cw / 1000.0, ch / 1000.0],
                from: [edge[0], edge[1]],
                edge,
            });
        };
        let k = (cw / sw).min(ch / sh);
        Ok(Paper {
            scale: [k, k],
            from: [edge[0] + (cw - sw * k) / 2.0, edge[1] + (ch - sh * k) / 2.0],
            edge,
        })
    }

    /// All the movements, in time order, in 0 to 1000 of the window.
    pub fn schedule(&self, window: Point) -> Result<Schedule, String> {
        let paper = self.paper(window)?;
        let mut pen = Pen {
            t: 0,
            out: vec![],
            stroke: 0,
            unit: [1000.0 / window[0], 1000.0 / window[1]],
        };
        for (i, s) in self.strokes.iter().enumerate() {
            pen.stroke = i;
            if !s.color.trim().is_empty() {
                let rgb = crate::reflex::color(&s.color).ok_or(format!(
                    "stroke {}: {:?} is not a color, write it as #RRGGBB",
                    i + 1,
                    s.color
                ))?;
                let hex: String = rgb.iter().map(|c| format!("{c:02X}")).collect();
                pen.put(Beat::Color(hex));
                pen.t += PICKED;
            }
            if let Some(p) = s.tap {
                pen.tap(p);
                if s.is_filler(self.size) {
                    continue;
                }
            }
            for p in &s.clicks {
                let q = paper.hold(paper.place(*p));
                pen.tap(pen.at(q));
            }
            let why = |e: String| format!("stroke {}: {e}", i + 1);
            if s.polygon && s.corners.is_none() {
                for ring in outline(&s.d, paper.scale).map_err(why)? {
                    let reach = |p: &Point| paper.hold(paper.snap(paper.place(*p)));
                    let ring: Line = ring.iter().map(reach).collect();
                    pen.polygon(&corners(&ring));
                }
                continue;
            }
            let lines = s.lines(&paper).map_err(why)?;
            for l in &lines {
                pen.follow(l, s.corners.is_some());
            }
            if pen.t > LONGEST {
                return Err(format!(
                    "this takes longer than ten minutes. Stroke {} is already past it: use a wider brush or the fill bucket for large areas, or send fewer strokes",
                    i + 1
                ));
            }
        }
        match pen.out.is_empty() {
            true => Err("there is nothing to draw inside the canvas".into()),
            false => Ok(pen.out),
        }
    }

    /// The size of the image on the screen, to be told to the model.
    pub fn about(&self, window: Point) -> String {
        let Ok(p) = self.paper(window) else {
            return String::new();
        };
        let mut s = format!(
            "the canvas is {:.0}x{:.0} pixels on the screen",
            p.edge[2] - p.edge[0] + 4.0,
            p.edge[3] - p.edge[1] + 4.0
        );
        if self.size.is_some() {
            s += &format!(", and 1 unit of your drawing is {:.2} pixels", p.scale[0]);
        }
        s
    }

    /// What actually draws, not just picks a color: freehand strokes and dragged shapes.
    pub fn marks(&self) -> (usize, usize) {
        let shape = |s: &&Stroke| s.corners.is_some() || s.polygon;
        let shapes = self.strokes.iter().filter(shape).count();
        let free = |s: &&Stroke| !s.polygon && s.corners.is_none() && !s.d.trim().is_empty();
        (self.strokes.iter().filter(free).count(), shapes)
    }

    /// To be written on the screen.
    pub fn told(&self) -> String {
        match self.marks() {
            (0, n) => tr!("Gambar {n} bentuk", "Draw {n} shapes"),
            (n, 0) => tr!("Gambar {n} goresan", "Draw {n} strokes"),
            (n, m) => tr!(
                "Gambar {n} goresan dan {m} bentuk",
                "Draw {n} strokes and {m} shapes"
            ),
        }
    }
}

impl Stroke {
    /// Models like to fill in `d` even when they only want the tap, with something like "M0 0".
    /// That must not leave a dot in the corner of the picture.
    fn is_filler(&self, size: Option<Point>) -> bool {
        let [w, h] = size.unwrap_or([1000.0, 1000.0]);
        let alone = self.corners.is_none() && !self.polygon && self.fill == 0.0;
        let lines = outline(&self.d, [1.0, 1.0]).unwrap_or_default();
        alone
            && match lines.as_slice() {
                [l] => l.len() == 1 && l[0][0] <= w * 0.03 && l[0][1] <= h * 0.03,
                _ => false,
            }
    }

    fn lines(&self, p: &Paper) -> Result<Vec<Line>, String> {
        let place = |q: Point| p.place(q);
        if let Some([x1, y1, x2, y2]) = self.corners {
            // The corners are held inside the paper. The shape gets clipped, but the mouse does not
            // land in the wrong place.
            let (a, b) = (p.hold(place([x1, y1])), p.hold(place([x2, y2])));
            return Ok(match gap(a, b) < 2.0 {
                true => vec![],
                false => vec![vec![a, b]],
            });
        }
        if self.d.trim().is_empty() {
            return Ok(vec![]);
        }
        let shape: Vec<Line> = outline(&self.d, p.scale)?
            .into_iter()
            .map(|l| l.into_iter().map(place).collect())
            .collect();
        if self.fill > 0.0 {
            let snap = |l: &Line| l.iter().map(|q| p.snap(*q)).collect();
            let shape: Vec<Line> = shape.iter().map(snap).collect();
            return Ok(cover(&shape, self.fill.max(2.0), p.edge));
        }
        Ok(shape.iter().flat_map(|l| inside(l, p.edge)).collect())
    }
}

fn gap(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How long to wait for the ink at most, in milliseconds. A busy app can be gone for half a second,
/// for example right after its first stroke.
const PATIENCE: f64 = 900.0;
/// How far a straight shortcut may be from the path, in pixels.
const SHORTCUT: f64 = 1.2;

/// What the hand does next.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Nothing for this many milliseconds.
    Rest(f64),
    /// This, as part of this stroke.
    Do(usize, Beat),
    Done,
}

/// The newest picture of the window.
pub struct Look<'a> {
    pub id: u64,
    /// When it appeared, on the same clock as `now`.
    pub at: f64,
    pub frame: Frame<'a>,
}

/// Three by three pixels around a point.
type Patch = [[i32; 3]; 9];

/// Runs a schedule the way a painter does, with an eye on the paper. An app that is stuck for a
/// moment only learns where the mouse is once it is back, so everything in between becomes one
/// straight line. Therefore the hand never goes around a bend before the ink has shown up on the
/// way there. On straight lines nothing can go wrong, so there it runs ahead.
pub struct Hand {
    plan: Schedule,
    window: Point,
    next: usize,
    due: f64,
    /// The time in the schedule that `due` belongs to.
    at: u64,
    tempo: Tempo,
    /// The last picture that was looked at.
    id: u64,
    /// The paper under this stroke before it began, by movement.
    bare: std::collections::HashMap<usize, Patch>,
    /// Movements whose ink has not shown up yet.
    trail: std::collections::VecDeque<usize>,
    /// The last spot the app has surely seen, in pixels.
    sure: Point,
    /// Since when the hand holds still.
    since: Option<f64>,
    ink: Option<[i32; 3]>,
    /// Waiting did not help the last time, so this color cannot be seen here.
    blind: bool,
    pub told: Waits,
}

/// How often the hand had to wait for the app.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Waits {
    pub waits: u32,
    /// In milliseconds.
    pub longest: f64,
    /// How often it gave up and went on without looking.
    pub blind: u32,
}

fn differ(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).sum()
}

fn patch(f: &Frame, p: Point) -> Patch {
    let at = |v: f64, most: usize, d: i64| {
        ((v / 1000.0 * most as f64) as i64 + d).clamp(0, most as i64 - 1) as usize
    };
    std::array::from_fn(|i| {
        let (dx, dy) = (i as i64 % 3 - 1, i as i64 / 3 - 1);
        f.at(at(p[0], f.w, dx), at(p[1], f.h, dy))
    })
}

impl Hand {
    /// `window` in pixels, and `now` is when it starts.
    pub fn new(plan: Schedule, window: Point, now: f64) -> Self {
        Self {
            plan,
            window,
            next: 0,
            due: now,
            at: 0,
            tempo: Tempo::default(),
            id: 0,
            bare: Default::default(),
            trail: Default::default(),
            sure: [0.0, 0.0],
            since: None,
            ink: None,
            blind: false,
            told: Waits::default(),
        }
    }

    fn px(&self, p: Point) -> Point {
        [
            p[0] / 1000.0 * self.window[0],
            p[1] / 1000.0 * self.window[1],
        ]
    }

    /// Where this movement goes.
    fn spot(&self, i: usize) -> Point {
        match self.plan[i].2 {
            Beat::Down(p, _) | Beat::Move(p) | Beat::Up(p, _) => p,
            _ => [0.0, 0.0],
        }
    }

    fn go_on(&mut self, now: f64) {
        if let Some(since) = self.since.take() {
            self.told.waits += 1;
            self.told.longest = self.told.longest.max(now - since);
        }
    }

    /// Finds out how far the ink has come.
    fn watch(&mut self, look: &Look, now_ms: f64) {
        if look.id == self.id {
            return;
        }
        self.id = look.id;
        self.tempo.frame(look.at);
        for k in (0..self.trail.len()).rev() {
            let i = self.trail[k];
            let Some(bare) = self.bare.get(&i) else {
                continue;
            };
            let now = patch(&look.frame, self.spot(i));
            let best = (0..9).max_by_key(|n| differ(now[*n], bare[*n]));
            let Some(n) = best.filter(|n| differ(now[*n], bare[*n]) > 24) else {
                continue;
            };
            self.ink = Some(now[n]);
            self.sure = self.px(self.spot(i));
            self.trail.drain(..=k);
            self.blind = false;
            self.go_on(now_ms);
            return;
        }
    }

    /// Going straight from the last sure spot to `to` would leave the path.
    fn cuts(&self, to: Point) -> bool {
        let (a, b) = (self.sure, self.px(to));
        let long = gap(a, b);
        self.trail.iter().any(|i| {
            let p = self.px(self.spot(*i));
            let along = ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1]))
                / (long * long).max(1e-9);
            let k = along.clamp(0.0, 1.0);
            gap(p, [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]) > SHORTCUT
        })
    }

    pub fn step(&mut self, now: f64, look: Option<&Look>) -> Step {
        if let Some(l) = look {
            self.watch(l, now);
        }
        let Some((at, stroke, beat)) = self.plan.get(self.next).cloned() else {
            return Step::Done;
        };
        let stretch = self.tempo.stretch();
        if let Beat::Move(p) = &beat {
            if !self.blind && self.cuts(*p) {
                let since = *self.since.get_or_insert(now);
                if now - since <= PATIENCE {
                    return Step::Rest(1.5);
                }
                self.blind = true;
                self.told.blind += 1;
            }
            self.go_on(now);
        }
        let due = self.due + (at - self.at) as f64 * stretch;
        if now < due {
            return Step::Rest((due - now).min(12.0));
        }
        // Whatever took longer than planned is not caught up on.
        (self.due, self.at) = (due.max(now - 4.0), at);
        match &beat {
            Beat::Down(p, _) => {
                self.trail.clear();
                self.bare.clear();
                self.sure = self.px(*p);
                let moves = self.plan[self.next + 1..].iter();
                let moves = moves.take_while(|b| matches!(b.2, Beat::Move(_))).count();
                if moves == 0 {
                    // A tap may have picked another color.
                    (self.ink, self.blind) = (None, false);
                }
                if let Some(l) = look {
                    for i in self.next + 1..=self.next + moves {
                        self.bare.insert(i, patch(&l.frame, self.spot(i)));
                    }
                }
            }
            Beat::Move(p) => {
                let same = |b: &Patch| {
                    let ink = self.ink?;
                    Some(b.iter().all(|c| differ(*c, ink) <= 24))
                };
                match self.bare.get(&self.next) {
                    // The same color over itself cannot be seen, and a shortcut there neither.
                    Some(b) if same(b) != Some(true) => self.trail.push_back(self.next),
                    _ if self.trail.is_empty() => self.sure = self.px(*p),
                    _ => {}
                }
            }
            Beat::Color(_) => (self.ink, self.blind) = (None, false),
            _ => {}
        }
        self.next += 1;
        Step::Do(stroke, beat)
    }
}

struct Pen {
    t: u64,
    out: Schedule,
    stroke: usize,
    /// From pixels to 0 to 1000.
    unit: Point,
}

impl Pen {
    fn put(&mut self, b: Beat) {
        self.out.push((self.t, self.stroke, b));
    }

    fn at(&self, p: Point) -> Point {
        [p[0] * self.unit[0], p[1] * self.unit[1]]
    }

    fn tap(&mut self, p: Point) {
        self.t += 30;
        self.put(Beat::Down(p, false));
        self.t += 45;
        self.put(Beat::Up(p, false));
        self.t += PICKED;
    }

    /// In Paint, the first side is dragged, the other corners are clicked, and a click on the first
    /// corner closes it.
    fn polygon(&mut self, c: &[Point]) {
        let [a, b, rest @ ..] = c else { return };
        if rest.is_empty() {
            return;
        }
        self.follow(&[*a, *b], true);
        for p in rest.iter().chain([a]) {
            self.t += 40;
            self.put(Beat::Down(self.at(*p), false));
            self.t += 35;
            self.put(Beat::Up(self.at(*p), false));
        }
        self.t += 60;
    }

    /// Follow one line from end to end. The app reads the mouse once per frame, so the sharper the
    /// turn, the slower it goes, so the curve does not turn into segments.
    fn follow(&mut self, l: &[Point], shape: bool) {
        let Some(first) = l.first() else { return };
        self.t += REST;
        self.put(Beat::Down(self.at(*first), false));
        self.t += REST;
        let last = l.len() - 1;
        let mut here = *first;
        let mut t = self.t as f64;
        for i in 1..=last {
            let to = l[i];
            let far = gap(here, to);
            let end = i == last;
            let curve = if end { 0.0 } else { turn(here, to, l[i + 1]) };
            let bend = curve > 0.5 && far.min(gap(to, l[i + 1])) > 1.0;
            // The distance of one frame whose deviation is under a third of a pixel.
            let round = far.max(1.0) / curve.max(1e-6);
            // A corner is not a curve: the straight line toward it may go fast.
            let reach = match bend || end {
                true => RUSH,
                false => (2.4 * round).sqrt().clamp(4.0, RUSH),
            };
            // Tight points are skipped, except corners and ends.
            if far < (reach / 2.0).min(BEND) && !end && !bend {
                continue;
            }
            // A dragged shape needs a few movements first before the app is sure it is a drag.
            let most = if shape { far / 6.0 } else { RUSH / 3.0 };
            let n = (far / most.max(1.0)).ceil().max(1.0) as usize;
            let each = (far / n as f64 / reach * FRAME).max(TICK);
            for k in 1..=n {
                let k = k as f64 / n as f64;
                t += each;
                self.t = t as u64;
                self.put(Beat::Move(self.at([
                    here[0] + (to[0] - here[0]) * k,
                    here[1] + (to[1] - here[1]) * k,
                ])));
            }
            here = to;
            if bend || end {
                t += REST as f64;
            }
        }
        self.t = t as u64;
        self.put(Beat::Up(self.at(here), false));
    }
}

/// Enough corners to replace the curve, with a deviation of at most one pixel.
fn corners(l: &[Point]) -> Line {
    fn split(l: &[Point], out: &mut Line) {
        let (a, b) = (l[0], l[l.len() - 1]);
        let long = gap(a, b);
        let off = |p: &Point| match long < 1e-6 {
            true => gap(*p, a),
            false => ((b[0] - a[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (b[1] - a[1])).abs() / long,
        };
        let far = (1..l.len() - 1).max_by(|i, j| off(&l[*i]).total_cmp(&off(&l[*j])));
        match far.filter(|i| off(&l[*i]) > 1.0) {
            Some(i) => {
                split(&l[..=i], out);
                split(&l[i..], out);
            }
            None => out.push(b),
        }
    }
    let mut l = l.to_vec();
    l.dedup_by(|a, b| gap(*a, *b) < 0.5);
    while l.len() > 2 && gap(l[0], l[l.len() - 1]) < 1.0 {
        l.pop();
    }
    if l.len() < 3 {
        return l;
    }
    l.push(l[0]);
    // Two clicks that are too close are taken as a double click, and the polygon closes early.
    let mut out: Line = vec![l[0]];
    split(&l, &mut out);
    out.pop();
    let mut far: Line = vec![];
    for p in out {
        if far
            .iter()
            .take(1)
            .chain(far.last())
            .all(|q| gap(*q, p) > 6.0)
        {
            far.push(p);
        }
    }
    far
}

/// How much it turns at `b`, in radians.
fn turn(a: Point, b: Point, c: Point) -> f64 {
    let one = (b[1] - a[1]).atan2(b[0] - a[0]);
    let two = (c[1] - b[1]).atan2(c[0] - b[0]);
    let d = (two - one).abs();
    d.min(std::f64::consts::TAU - d)
}

/// The part of the line that is inside the paper.
fn inside(l: &[Point], edge: [f64; 4]) -> Vec<Line> {
    if let [p] = l {
        let ok = p[0] >= edge[0] && p[0] <= edge[2] && p[1] >= edge[1] && p[1] <= edge[3];
        return if ok { vec![vec![*p]] } else { vec![] };
    }
    let mut out: Vec<Line> = vec![];
    let mut open = false;
    for w in l.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for (p, q) in [
            (-d[0], a[0] - edge[0]),
            (d[0], edge[2] - a[0]),
            (-d[1], a[1] - edge[1]),
            (d[1], edge[3] - a[1]),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    to = -1.0;
                }
            } else if p < 0.0 {
                from = from.max(q / p);
            } else {
                to = to.min(q / p);
            }
        }
        if from > to {
            open = false;
            continue;
        }
        let at = |k: f64| [a[0] + d[0] * k, a[1] + d[1] * k];
        if !open || from > 0.0 {
            out.push(vec![at(from)]);
        }
        if let Some(l) = out.last_mut() {
            l.push(at(to));
        }
        open = to >= 1.0;
    }
    out
}

/// The shape as one-pixel cells: which ones are inside.
struct Mask {
    from: Point,
    w: usize,
    h: usize,
    on: Vec<bool>,
    /// The sides that are cut by the edge of the paper: left, top, right, bottom.
    cut: [bool; 4],
}

impl Mask {
    fn new(shape: &[Line], edge: [f64; 4]) -> Option<Self> {
        let all = || shape.iter().filter(|l| l.len() > 2).flatten();
        let low = |i: usize| all().map(|p| p[i]).fold(f64::MAX, f64::min);
        let high = |i: usize| all().map(|p| p[i]).fold(f64::MIN, f64::max);
        let from = [low(0).max(edge[0]).floor(), low(1).max(edge[1]).floor()];
        let to = [high(0).min(edge[2]), high(1).min(edge[3])];
        let cut = [
            low(0) <= edge[0],
            low(1) <= edge[1],
            high(0) >= edge[2],
            high(1) >= edge[3],
        ];
        if to[0] - from[0] < 1.0 || to[1] - from[1] < 1.0 {
            return None;
        }
        let w = (to[0] - from[0]).ceil() as usize;
        let h = (to[1] - from[1]).ceil() as usize;
        let mut on = vec![false; w * h];
        let mut cuts: Vec<f64> = vec![];
        for y in 0..h {
            let at = from[1] + y as f64 + 0.5;
            cuts.clear();
            for l in shape.iter().filter(|l| l.len() > 2) {
                for i in 0..l.len() {
                    // Always treated as closed.
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    if (a[1] <= at) != (b[1] <= at) {
                        cuts.push(a[0] + (at - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            for c in cuts.chunks_exact(2) {
                let a = (c[0] - from[0] - 0.5).ceil().max(0.0) as usize;
                let b = (c[1] - from[0] - 0.5).floor().min(w as f64 - 1.0);
                if b >= 0.0 {
                    (a..=b as usize).for_each(|x| on[y * w + x] = true);
                }
            }
        }
        Some(Self {
            from,
            w,
            h,
            on,
            cut,
        })
    }

    fn has(&self, x: f64, y: f64) -> bool {
        let ok = x >= 0.0 && y >= 0.0 && x < self.w as f64 && y < self.h as f64;
        ok && self.on[y as usize * self.w + x as usize]
    }

    /// A brush of width `r` in every direction is still inside the shape.
    fn fits(&self, x: f64, y: f64, r: f64) -> bool {
        // The edge of the paper is not the edge of the shape, so the brush may touch it.
        let (right, bottom) = (self.w as f64 - 0.01, self.h as f64 - 0.01);
        let hold = |v: f64, most: f64, low: bool, high: bool| match v {
            v if v < 0.0 && low => 0.0,
            v if v > most && high => most,
            v => v,
        };
        let ok = |x: f64, y: f64| {
            self.has(
                hold(x, right, self.cut[0], self.cut[2]),
                hold(y, bottom, self.cut[1], self.cut[3]),
            )
        };
        self.has(x, y)
            && (0..16).all(|i| {
                let a = f64::from(i) * std::f64::consts::TAU / 16.0;
                ok(x + r * a.cos(), y + r * a.sin())
            })
    }

    /// The straight line from `a` to `b` never leaves the shape.
    fn clear(&self, a: Point, b: Point) -> bool {
        let n = (gap(a, b) / 2.0).ceil().max(1.0);
        (0..=n as usize).all(|i| {
            let k = i as f64 / n;
            self.has(a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k)
        })
    }

    /// Continue the line to `p`. If the shortcut leaves the shape, the brush is lifted first.
    fn go(&self, l: &mut Line, out: &mut Vec<Line>, p: Point) {
        match l.last() {
            Some(q) if gap(*q, p) < 0.5 => return,
            Some(q) if !self.clear(*q, p) => out.push(std::mem::take(l)),
            _ => {}
        }
        l.push(p);
    }

    /// The thickness above and below this point.
    fn thick(&self, x: f64, y: f64) -> f64 {
        let go = |s: f64| (0..self.h).take_while(move |i| self.has(x, y + s * *i as f64));
        (go(-1.0).count() + go(1.0).count()) as f64 - 1.0
    }
}

/// Sweep the inside back and forth with a brush of width `brush`, then tidy up the edge.
fn cover(shape: &[Line], brush: f64, edge: [f64; 4]) -> Vec<Line> {
    // Swept along the long side, so there are fewer turns.
    let all = || shape.iter().flatten();
    let wide = |i: usize| {
        let (a, b) = all().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[i]), b.max(p[i])));
        b - a
    };
    if wide(1) > wide(0) * 1.2 {
        let flip = |l: &Line| l.iter().map(|p| [p[1], p[0]]).collect::<Line>();
        let shape: Vec<Line> = shape.iter().map(flip).collect();
        let out = sweep(&shape, brush, [edge[1], edge[0], edge[3], edge[2]]);
        return out.iter().map(flip).collect();
    }
    sweep(shape, brush, edge)
}

/// The part of one row that the center of the brush may pass through.
fn runs(m: &Mask, y: f64, r: f64) -> Vec<[f64; 2]> {
    let mut out = vec![];
    let mut x = 0;
    while x < m.w {
        if !m.has(x as f64, y) {
            x += 1;
            continue;
        }
        let a = x;
        while x < m.w && m.has(x as f64, y) {
            x += 1;
        }
        let b = x - 1;
        let mut got = false;
        let mut i = a;
        while i <= b {
            if !m.fits(i as f64, y, r) {
                i += 1;
                continue;
            }
            let s = i;
            while i <= b && m.fits(i as f64, y, r) {
                i += 1;
            }
            out.push([s as f64, (i - 1) as f64]);
            got = true;
        }
        if got {
            continue;
        }
        // Narrower than the brush: pass through the middle only.
        let (from, to) = (a as f64, b as f64);
        let mid = (from + to) / 2.0;
        if to - from <= r * 2.6 {
            out.push([mid, mid]);
        } else if m.thick(mid, y) < r * 2.0 {
            out.push([from + r, (to - r).max(from + r)]);
        }
    }
    out
}

/// The outline of the shape, shifted inward by `r`. Parts that do not fit are skipped.
fn rim(m: &Mask, ring: &[Point], r: f64) -> Vec<Line> {
    // The long side is split first, so a narrow end does not discard the whole side.
    let mut l: Line = vec![];
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let n = (gap(a, b) / 10.0).ceil() as usize;
        l.extend((0..n).map(|k| {
            let k = k as f64 / n as f64;
            [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
        }));
    }
    let n = l.len();
    if n < 3 {
        return vec![];
    }
    let unit = |a: Point, b: Point| {
        let d = gap(a, b).max(1e-9);
        [(b[0] - a[0]) / d, (b[1] - a[1]) / d]
    };
    // The sideways direction at each point, and how far to go so both sides are `r` wide.
    let side: Vec<(Point, f64)> = (0..n)
        .map(|i| {
            let (d, e) = (unit(l[(i + n - 1) % n], l[i]), unit(l[i], l[(i + 1) % n]));
            let sum = [-d[1] - e[1], d[0] + e[0]];
            let long = sum[0].hypot(sum[1]);
            if long < 0.2 {
                return ([-d[1], d[0]], 1.0);
            }
            let way = [sum[0] / long, sum[1] / long];
            (way, 1.0 / (long / 2.0).max(0.3))
        })
        .collect();
    let step = |i: usize, far: f64| {
        let (way, k) = side[i];
        [l[i][0] + way[0] * far * k, l[i][1] + way[1] * far * k]
    };
    let votes = |far: f64| {
        let spots = (0..n).map(|i| step(i, far));
        spots.filter(|p| m.has(p[0], p[1])).count()
    };
    let way = if votes(1.5) >= votes(-1.5) { 1.0 } else { -1.0 };
    let spots: Vec<Option<Point>> = (0..n)
        .map(|i| Some(step(i, way * r)).filter(|p| m.fits(p[0], p[1], r - 1.2)))
        .collect();
    // Start at a gap, so that a segment is not split in two.
    let first = spots.iter().position(Option::is_none);
    let from = first.unwrap_or(0);
    let mut out: Vec<Line> = vec![];
    let mut now: Line = vec![];
    for i in 0..n + usize::from(first.is_none()) {
        match spots[(from + i) % n] {
            Some(p) => {
                // Segments that are still straight are merged.
                if let [.., a, b] = now[..] {
                    if turn(a, b, p) < 0.004 {
                        now.pop();
                    }
                }
                m.go(&mut now, &mut out, p);
            }
            None => out.push(std::mem::take(&mut now)),
        }
    }
    out.push(now);
    out.retain(|l| l.len() > 1);
    out
}

fn sweep(shape: &[Line], brush: f64, edge: [f64; 4]) -> Vec<Line> {
    let Some(m) = Mask::new(shape, edge) else {
        // Too thin to sweep, so it is only outlined.
        return shape.iter().flat_map(|l| inside(l, edge)).collect();
    };
    // Slightly tighter, because rounding always goes inward.
    let r = (brush / 2.0 - 0.8).max(0.6);
    let tall = m.h as f64;
    // Where the shape runs off the paper, the brush goes right up to the edge.
    let first = if m.cut[1] { 0.0 } else { r };
    let last = tall - 1.0 - if m.cut[3] { 0.0 } else { r };
    let ys: Vec<f64> = match last <= first {
        true => vec![tall / 2.0],
        false => {
            let n = ((last - first) / (brush * 0.72)).ceil().max(1.0);
            (0..=n as usize)
                .map(|i| first + (last - first) * i as f64 / n)
                .collect()
        }
    };
    // Rows that connect downward are collected into one lane, so the brush is rarely lifted.
    let mut lanes: Vec<Vec<(f64, [f64; 2])>> = vec![];
    let mut live: Vec<usize> = vec![];
    for y in ys {
        let mut next = vec![];
        for run in runs(&m, y, r) {
            let fits = |i: &usize| {
                let (was, [a, b]) = *lanes[*i].last().unwrap_or(&(y, run));
                let near = a <= run[1] + r && run[0] <= b + r;
                near && m.clear([(a + b) / 2.0, was], [(run[0] + run[1]) / 2.0, y])
            };
            match live.iter().position(fits) {
                Some(k) => {
                    let i = live.remove(k);
                    lanes[i].push((y, run));
                    next.push(i);
                }
                None => {
                    lanes.push(vec![(y, run)]);
                    next.push(lanes.len() - 1);
                }
            }
        }
        live = next;
    }
    let mut out: Vec<Line> = vec![];
    for lane in &lanes {
        let mut l: Line = vec![];
        let mut right = false;
        for (y, [a, b]) in lane {
            let (one, two) = if right { (b, a) } else { (a, b) };
            m.go(&mut l, &mut out, [*one, *y]);
            m.go(&mut l, &mut out, [*two, *y]);
            right = !right;
        }
        out.push(l);
    }
    // The edge is traced once more so it is not jagged.
    let local = |l: &Line| {
        l.iter()
            .map(|p| [p[0] - m.from[0] - 0.5, p[1] - m.from[1] - 0.5])
            .collect::<Line>()
    };
    for l in shape.iter().filter(|l| l.len() > 2) {
        out.extend(rim(&m, &local(l), r));
    }
    let back = |p: Point| [p[0] + m.from[0] + 0.5, p[1] + m.from[1] + 0.5];
    out.iter()
        .filter(|l| !l.is_empty())
        .map(|l| l.iter().copied().map(back).collect())
        .collect()
}

/// An SVG path becomes dense polylines. `scale` only decides how dense.
pub fn outline(d: &str, scale: Point) -> Result<Vec<Line>, String> {
    let px = scale[0].max(scale[1]).max(0.001);
    let mut r = Reader {
        c: d.chars().collect(),
        i: 0,
    };
    let mut out: Vec<Line> = vec![];
    let (mut here, mut start) = ([0.0, 0.0], [0.0, 0.0]);
    // The last control point, for S and T.
    let mut knob: Option<(char, Point)> = None;
    let mut cmd = 'M';
    let mut first = true;
    loop {
        r.skip();
        let Some(c) = r.peek() else { break };
        if c.is_ascii_alphabetic() {
            cmd = c;
            r.i += 1;
        } else if !first && cmd == 'M' {
            cmd = 'L';
        } else if !first && cmd == 'm' {
            cmd = 'l';
        } else if matches!(cmd, 'z' | 'Z') {
            return Err(format!("the path is wrong near {:?}", r.near()));
        }
        first = false;
        let base = if cmd.is_ascii_lowercase() {
            here
        } else {
            [0.0, 0.0]
        };
        let kind = cmd.to_ascii_uppercase();
        let p = |r: &mut Reader| -> Result<Point, String> {
            Ok([base[0] + r.number()?, base[1] + r.number()?])
        };
        let mut old = knob.take();
        if kind != 'M' && kind != 'Z' && out.is_empty() {
            out.push(vec![here]);
        }
        // After Z, the next line starts again from its starting point.
        if !matches!(kind, 'M' | 'Z') && out.last().is_some_and(|l| l.is_empty()) {
            if let Some(l) = out.last_mut() {
                l.push(here);
            }
        }
        let mut add = |q: Point| {
            if let Some(l) = out.last_mut() {
                l.push(q);
            }
        };
        match kind {
            'M' => {
                here = p(&mut r)?;
                start = here;
                out.push(vec![here]);
            }
            'L' => {
                here = p(&mut r)?;
                add(here);
            }
            'H' => {
                here = [base[0] + r.number()?, here[1]];
                add(here);
            }
            'V' => {
                here = [here[0], base[1] + r.number()?];
                add(here);
            }
            'C' | 'S' => {
                let a = match kind {
                    'C' => p(&mut r)?,
                    _ => match old.take() {
                        Some(('C', k)) => [2.0 * here[0] - k[0], 2.0 * here[1] - k[1]],
                        _ => here,
                    },
                };
                let (b, to) = (p(&mut r)?, p(&mut r)?);
                bezier([here, a, b, to], px, &mut add);
                knob = Some(('C', b));
                here = to;
            }
            'Q' | 'T' => {
                let q = match kind {
                    'Q' => p(&mut r)?,
                    _ => match old.take() {
                        Some(('Q', k)) => [2.0 * here[0] - k[0], 2.0 * here[1] - k[1]],
                        _ => here,
                    },
                };
                let to = p(&mut r)?;
                let mix = |a: Point| {
                    [
                        a[0] + (q[0] - a[0]) * 2.0 / 3.0,
                        a[1] + (q[1] - a[1]) * 2.0 / 3.0,
                    ]
                };
                bezier([here, mix(here), mix(to), to], px, &mut add);
                knob = Some(('Q', q));
                here = to;
            }
            'A' => {
                let radii = [r.number()?.abs(), r.number()?.abs()];
                let tilt = r.number()?.to_radians();
                let (large, clockwise) = (r.flag()?, r.flag()?);
                let to = p(&mut r)?;
                arc(here, to, radii, tilt, large, clockwise, px, &mut add);
                here = to;
            }
            'Z' => {
                if gap(here, start) > 1e-9 {
                    add(start);
                }
                here = start;
                out.push(vec![]);
            }
            _ => return Err(format!("the path has an unknown command {cmd:?}")),
        }
    }
    out.retain(|l| !l.is_empty());
    match out.is_empty() {
        true => Err("the path is empty".into()),
        false => Ok(out),
    }
}

fn bezier([a, b, c, d]: [Point; 4], px: f64, add: &mut impl FnMut(Point)) {
    let long = (gap(a, b) + gap(b, c) + gap(c, d)) * px;
    let n = (long / 5.0).ceil().clamp(4.0, 300.0) as usize;
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let s = 1.0 - t;
        let one = |i: usize| {
            s * s * s * a[i] + 3.0 * s * s * t * b[i] + 3.0 * s * t * t * c[i] + t * t * t * d[i]
        };
        add([one(0), one(1)]);
    }
}

/// An elliptical arc, computed from endpoint to endpoint as in the SVG standard.
#[allow(clippy::too_many_arguments)]
fn arc(
    a: Point,
    b: Point,
    radii: Point,
    tilt: f64,
    large: bool,
    clockwise: bool,
    px: f64,
    add: &mut impl FnMut(Point),
) {
    let [mut rx, mut ry] = radii;
    if rx < 1e-9 || ry < 1e-9 || gap(a, b) < 1e-9 {
        add(b);
        return;
    }
    let (sin, cos) = tilt.sin_cos();
    let half = [(a[0] - b[0]) / 2.0, (a[1] - b[1]) / 2.0];
    let x = cos * half[0] + sin * half[1];
    let y = -sin * half[0] + cos * half[1];
    let need = (x / rx).powi(2) + (y / ry).powi(2);
    if need > 1.0 {
        rx *= need.sqrt();
        ry *= need.sqrt();
    }
    let under = (rx * y).powi(2) + (ry * x).powi(2);
    let mut k = (((rx * ry).powi(2) - under).max(0.0) / under).sqrt();
    if large == clockwise {
        k = -k;
    }
    let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
    let middle = [
        cos * cx - sin * cy + (a[0] + b[0]) / 2.0,
        sin * cx + cos * cy + (a[1] + b[1]) / 2.0,
    ];
    let from = ((y - cy) / ry).atan2((x - cx) / rx);
    let to = ((-y - cy) / ry).atan2((-x - cx) / rx);
    let mut sweep = to - from;
    let whole = std::f64::consts::TAU;
    if clockwise && sweep < 0.0 {
        sweep += whole;
    }
    if !clockwise && sweep > 0.0 {
        sweep -= whole;
    }
    let n = (sweep.abs() * rx.max(ry) * px / 5.0)
        .ceil()
        .clamp(6.0, 300.0) as usize;
    for i in 1..n {
        let t = from + sweep * i as f64 / n as f64;
        let (x, y) = (rx * t.cos(), ry * t.sin());
        add([middle[0] + cos * x - sin * y, middle[1] + sin * x + cos * y]);
    }
    add(b);
}

struct Reader {
    c: Vec<char>,
    i: usize,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn skip(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace() || c == ',') {
            self.i += 1;
        }
    }

    fn near(&self) -> String {
        self.c.iter().skip(self.i).take(12).collect()
    }

    fn number(&mut self) -> Result<f64, String> {
        self.skip();
        let from = self.i;
        let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        if matches!(self.peek(), Some('-' | '+')) {
            self.i += 1;
        }
        while digit(self.peek()) {
            self.i += 1;
        }
        if self.peek() == Some('.') {
            self.i += 1;
            while digit(self.peek()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            let sign = matches!(self.c.get(self.i + 1), Some('-' | '+'));
            let at = self.i + 1 + usize::from(sign);
            if digit(self.c.get(at).copied()) {
                self.i = at;
                while digit(self.peek()) {
                    self.i += 1;
                }
            }
        }
        let s: String = self.c[from..self.i].iter().collect();
        let n: Option<f64> = s.parse().ok().filter(|n: &f64| n.is_finite());
        n.ok_or_else(|| {
            self.i = from;
            format!("the path needs a number near {:?}", self.near())
        })
    }

    /// Zero or one, which may be attached to the next number.
    fn flag(&mut self) -> Result<bool, String> {
        self.skip();
        let c = self.peek();
        self.i += 1;
        match c {
            Some('0') => Ok(false),
            Some('1') => Ok(true),
            _ => Err("the arc needs a 0 or 1 flag".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Point = [1000.0, 1000.0];

    fn draw(size: Option<Point>, strokes: Vec<Stroke>) -> Drawing {
        Drawing {
            canvas: [100.0, 100.0, 900.0, 700.0],
            size,
            strokes,
        }
    }

    fn path(d: &str) -> Stroke {
        Stroke {
            d: d.into(),
            ..Stroke::default()
        }
    }

    /// A fake drawing app: the mouse is read every `every` milliseconds, the points are joined by
    /// straight lines, and the brush is round.
    fn paint(s: &Schedule, brush: f64, every: u64) -> Vec<bool> {
        let mut px = vec![false; 1_000_000];
        let mut dot = |p: Point| {
            let r = brush / 2.0;
            for y in (p[1] - r).floor() as i64..=(p[1] + r).ceil() as i64 {
                for x in (p[0] - r).floor() as i64..=(p[0] + r).ceil() as i64 {
                    let far = (x as f64 + 0.5 - p[0]).hypot(y as f64 + 0.5 - p[1]);
                    if far <= r && (0..1000).contains(&x) && (0..1000).contains(&y) {
                        px[(y * 1000 + x) as usize] = true;
                    }
                }
            }
        };
        let mut last: Option<Point> = None;
        let mut wait: Option<(u64, Point)> = None;
        let mut line = |a: Point, b: Point| {
            let n = gap(a, b).ceil().max(1.0);
            (0..=n as usize).for_each(|i| {
                let k = i as f64 / n;
                dot([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
            });
        };
        for (t, _, b) in s {
            // A movement that has not been read yet is overwritten by a newer one.
            if let Some((at, p)) = wait {
                if t / every != at / every || !matches!(b, Beat::Move(_)) {
                    if let Some(l) = last {
                        line(l, p);
                        last = Some(p);
                    }
                    wait = None;
                }
            }
            match b {
                Beat::Down(p, _) => {
                    assert!(last.is_none());
                    line(*p, *p);
                    last = Some(*p);
                }
                Beat::Move(p) => wait = Some((*t, *p)),
                Beat::Up(p, _) => {
                    line(last.unwrap(), *p);
                    last = None;
                }
                _ => panic!(),
            }
        }
        assert!(last.is_none());
        px
    }

    #[test]
    fn paths_are_read_like_an_svg() {
        let one = |d: &str| outline(d, [1.0, 1.0]).unwrap();
        assert_eq!(
            one("M10 20 L 30,40 l10-5H5v.5.5"),
            one("M 10 20 30 40 40 35 5 35 5 35.5 5 36")
        );
        assert_eq!(one("m1 1 2 2z")[0], [[1.0, 1.0], [3.0, 3.0], [1.0, 1.0]]);
        // Two parts, and the second starts from the starting point of the first.
        let two = one("M10 10h20v20zl5 5M50 50h9");
        assert_eq!((two.len(), two[1][0]), (3, [10.0, 10.0]));
        let end = |d: &str| *one(d)[0].last().unwrap();
        assert_eq!(end("M0 0C0 50 100 50 100 0S200-50 200 0"), [200.0, 0.0]);
        assert_eq!(end("M0 0Q50 80 100 0T200 0"), [200.0, 0.0]);
        // A circle from two arcs: all of its points are a radius away.
        for d in [
            "M50 100A50 50 0 1 1 150 100A50 50 0 1 1 50 100",
            "M50 100a50 50 0 01100 0a50 50 0 01-100 0z",
        ] {
            let l = &one(d)[0];
            assert!(l.len() > 40);
            assert!(l
                .iter()
                .all(|p| (gap(*p, [100.0, 100.0]) - 50.0).abs() < 0.01));
        }
        // Arc 0 1 goes over the top when the path goes to the right.
        assert!(one("M0 0A50 50 0 0 1 100 0")[0]
            .iter()
            .all(|p| p[1] <= 0.01));
        for bad in ["", "M10", "M1 1 X3", "M0 0 L a", "M0 0z5"] {
            assert!(outline(bad, [1.0, 1.0]).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_circle_stays_round_and_corners_stay_sharp_even_when_the_app_is_slow() {
        // The paper is landscape and the drawing is square: it is placed in the center, not
        // stretched.
        let d = draw(
            Some([200.0, 200.0]),
            vec![path("M20 100a80 80 0 11160 0a80 80 0 11-160 0z")],
        );
        let px = paint(&d.schedule(WINDOW).unwrap(), 6.0, 17);
        let k = 596.0 / 200.0;
        for (i, _) in px.iter().enumerate().filter(|p| *p.1) {
            let p = [(i % 1000) as f64, (i / 1000) as f64];
            let off = gap(p, [500.0, 400.0]) - 80.0 * k;
            assert!(off.abs() < 6.0, "{p:?} missed by {off}");
        }
        let d = draw(None, vec![path("M100 100H900V900H100Z")]);
        let px = paint(&d.schedule(WINDOW).unwrap(), 4.0, 33);
        for [x, y] in [[181, 161], [818, 161], [818, 638], [181, 638]] {
            let near = (-2..=2).any(|a| (-2..=2).any(|b| px[((y + a) * 1000 + x + b) as usize]));
            assert!(near, "sudut {x},{y} kepotong");
        }
    }

    #[test]
    fn filling_covers_the_shape_and_stays_inside() {
        let shapes = [
            // A square, an ellipse, a ring with a hole, a U shape, and a star.
            ("box", "M100 100H700V500H100Z"),
            ("ellipse", "M100 300a300 180 0 11600 0a300 180 0 11-600 0z"),
            (
                "ring",
                "M200 300a200 200 0 11400 0a200 200 0 11-400 0zM300 300a100 100 0 11200 0a100 100 0 11-200 0z",
            ),
            ("U", "M100 100H250V400H550V100H700V560H100Z"),
            ("star", "M400 20L480 230L700 240L525 375L590 590L400 465L210 590L275 375L100 240L320 230Z"),
        ];
        for (name, d) in shapes {
            for brush in [8.0, 24.0] {
                let one = Stroke {
                    fill: brush,
                    ..path(d)
                };
                let plan = draw(Some([796.0, 596.0]), vec![one]);
                let s = plan.schedule(WINDOW).unwrap();
                let px = paint(&s, brush, 17);
                let shape = outline(d, [1.0, 1.0]).unwrap();
                let at = |l: &Line| l.iter().map(|p| [p[0] + 102.0, p[1] + 102.0]).collect();
                let shape: Vec<Line> = shape.iter().map(at).collect();
                let m = Mask::new(&shape, [0.0, 0.0, 1000.0, 1000.0]).unwrap();
                let (mut want, mut miss, mut out) = (0.0, 0.0, 0.0);
                for (i, on) in px.iter().enumerate() {
                    let q = [(i % 1000) as f64 - m.from[0], (i / 1000) as f64 - m.from[1]];
                    match (m.has(q[0], q[1]), on) {
                        (true, true) => want += 1.0,
                        (true, false) => (want, miss) = (want + 1.0, miss + 1.0),
                        (false, true) => {
                            // One pixel is rounding.
                            let near = |a: f64, b: f64| m.has(q[0] + a, q[1] + b);
                            if ![(-1.5, 0.0), (1.5, 0.0), (0.0, 1.5), (0.0, -1.5)]
                                .iter()
                                .any(|n| near(n.0, n.1))
                            {
                                out += 1.0;
                            }
                        }
                        _ => {}
                    }
                }
                let secs = s.last().unwrap().0 as f64 / 1000.0;
                println!(
                    "{name} brush {brush}: gaps {:.1}%, outside {:.1}%, {secs:.1} s",
                    miss / want * 100.0,
                    out / want * 100.0
                );
                assert!(
                    miss / want < if brush > 20.0 { 0.04 } else { 0.015 },
                    "{name} {brush} has gaps"
                );
                assert!(out / want < 0.01, "{name} {brush} outside the line");
                assert!(
                    secs < if brush > 20.0 { 8.0 } else { 20.0 },
                    "{name} {brush} {secs} s"
                );
            }
        }
    }

    #[test]
    fn thin_and_tiny_shapes_are_not_lost() {
        // A strand of hair thinner than the brush, and a speck.
        for d in [
            "M100 100C200 120 300 200 320 400C290 210 190 130 100 100Z",
            "M100 100L400 103L400 106L100 103Z",
            "M200 200h3v3h-3z",
        ] {
            let one = Stroke {
                fill: 10.0,
                ..path(d)
            };
            let s = draw(Some([796.0, 596.0]), vec![one])
                .schedule(WINDOW)
                .unwrap();
            assert!(paint(&s, 10.0, 17).iter().any(|p| *p), "{d}");
        }
    }

    #[test]
    fn nothing_ever_leaves_the_paper() {
        let far = "M-300 -200L1400 1300M500 -500V2000M-50 500H-10";
        let fill = Stroke {
            fill: 20.0,
            ..path("M-500 -500H1500V1500H-500Z")
        };
        let shape = Stroke {
            corners: Some([-100.0, -100.0, 1200.0, 1200.0]),
            ..Stroke::default()
        };
        let d = draw(None, vec![path(far), fill, shape]);
        let s = d.schedule(WINDOW).unwrap();
        for (_, i, b) in &s {
            let (Beat::Down(p, _) | Beat::Move(p) | Beat::Up(p, _)) = b else {
                panic!()
            };
            let ok = p[0] > 100.0 && p[0] < 900.0 && p[1] > 100.0 && p[1] < 700.0;
            assert!(ok, "stroke {i} outside at {p:?}");
        }
        // The paper is filled all the way to the edge.
        let px = paint(&s, 20.0, 17);
        for (x, y) in [(104, 104), (895, 104), (104, 695), (895, 695), (500, 400)] {
            assert!(px[y * 1000 + x], "{x},{y} empty");
        }
        assert!(draw(None, vec![path("M-50 500H-10")])
            .schedule(WINDOW)
            .is_err());
        let tiny = Drawing {
            canvas: [0.0, 0.0, 1.0, 1.0],
            ..draw(None, vec![path(far)])
        };
        assert!(tiny.schedule(WINDOW).unwrap_err().contains("canvas"));
    }

    #[test]
    fn a_curved_shape_becomes_the_corners_of_a_polygon() {
        let one = Stroke {
            polygon: true,
            ..path("M100 300a300 180 0 11600 0a300 180 0 11-600 0z")
        };
        let plan = draw(Some([796.0, 596.0]), vec![one]);
        let s = plan.schedule(WINDOW).unwrap();
        // The first side is dragged, the rest are clicked in place, and the last one at the
        // starting point.
        let mut at = vec![];
        for (_, _, b) in &s {
            match b {
                Beat::Down(p, _) => at.push((*p, *p)),
                Beat::Up(p, _) => at.last_mut().unwrap().1 = *p,
                _ => {}
            }
        }
        assert!(gap(at[0].0, at[0].1) > 6.0);
        assert!(at[1..].iter().all(|c| c.0 == c.1));
        assert_eq!(at.last().unwrap().0, at[0].0);
        assert!((12..60).contains(&at.len()), "{} sudut", at.len());
        for (p, _) in &at {
            let e = ((p[0] - 502.0) / 300.0).hypot((p[1] - 402.0) / 180.0);
            assert!((e - 1.0).abs() < 0.01, "{p:?} outside the ellipse");
        }
        assert_eq!(plan.marks(), (0, 1));
        // The square still has four corners, even though the end point is written again.
        assert_eq!(
            corners(&outline("M0 0H90V50H0V0Z", [1.0, 1.0]).unwrap()[0]).len(),
            4
        );
    }

    #[test]
    fn a_slow_app_gets_a_slower_hand() {
        let hill = Stroke {
            fill: 7.0,
            ..path("M50 300C150 200 250 260 350 220S600 180 740 300V560H50Z")
        };
        let s = draw(Some([796.0, 596.0]), vec![hill])
            .schedule(WINDOW)
            .unwrap();
        // This app draws 20 pictures a second, and only while the pen moves.
        let (mut tempo, mut t) = (Tempo::default(), 0.0);
        assert_eq!(tempo.stretch(), 1.5);
        for i in 0..60 {
            t += if i % 5 == 4 { 140.0 } else { 50.0 };
            tempo.frame(t);
        }
        let k = tempo.stretch();
        assert!((3.0..3.6).contains(&k), "{k}");
        let slow: Schedule = s
            .iter()
            .map(|(t, i, b)| ((*t as f64 * k) as u64, *i, b.clone()))
            .collect();
        let right = paint(&s, 7.0, 1);
        let missing = |s: &Schedule| {
            let px = paint(s, 7.0, 50);
            let lost = right.iter().zip(&px).filter(|(a, b)| **a && !**b).count();
            lost as f64 / right.iter().filter(|p| **p).count() as f64
        };
        assert!(missing(&s) > 0.02, "the old way was fine: {}", missing(&s));
        assert!(missing(&slow) < 0.004, "still ragged: {}", missing(&slow));
        // A fast app is not held back.
        let mut fast = Tempo::default();
        (0..60).for_each(|i| fast.frame(f64::from(i) * 16.7));
        assert!(fast.stretch() < 1.1);
    }

    /// A pretend app: it looks at the mouse once per picture, keeps only the newest movement, and
    /// gets stuck now and then. `ink` is its color on white paper. Returns the points it saw,
    /// stroke by stroke, and how long it all took.
    fn live(plan: Schedule, every: u64, stuck: &[(u64, u64)], ink: u8) -> (Vec<Line>, f64) {
        const W: usize = 500;
        let mut hand = Hand::new(plan, WINDOW, 0.0);
        let mut queue: Vec<Beat> = vec![];
        let mut out: Vec<Line> = vec![];
        let mut paper = vec![255u8; W * W * 4];
        // Pictures on their way to the screen, and the one that is there.
        let mut coming: std::collections::VecDeque<(u64, Vec<u8>)> = Default::default();
        let (mut shown, mut id, mut since) = (paper.clone(), 1, 0.0);
        let mut rest = 0.0;
        for t in 0..600_000u64 {
            let now = t as f64;
            while coming.front().is_some_and(|s| s.0 <= t) {
                shown = coming.pop_front().unwrap().1;
                (id, since) = (id + 1, now);
            }
            if now >= rest {
                let look = Look {
                    id,
                    at: since,
                    frame: Frame {
                        w: W,
                        h: W,
                        row: W * 4,
                        px: &shown,
                    },
                };
                match hand.step(now, Some(&look)) {
                    Step::Rest(ms) => rest = now + ms.max(1.0),
                    Step::Done if queue.is_empty() => return (out, now),
                    Step::Done => {}
                    Step::Do(_, b) => {
                        if let (Beat::Move(_), Some(Beat::Move(_))) = (&b, queue.last()) {
                            queue.pop();
                        }
                        queue.push(b);
                    }
                }
            }
            if t % every != 0 || stuck.iter().any(|(a, b)| (*a..*b).contains(&t)) {
                continue;
            }
            let mut changed = false;
            for b in queue.drain(..) {
                match b {
                    Beat::Down(p, _) => out.push(vec![p]),
                    Beat::Move(p) | Beat::Up(p, _) => {
                        let l = out.last_mut().unwrap();
                        let q = *l.last().unwrap();
                        let n = gap(q, p).ceil().max(1.0) as usize;
                        for k in 0..=n {
                            let k = k as f64 / n as f64;
                            let at = [0, 1].map(|i| (q[i] + (p[i] - q[i]) * k) / 2.0);
                            for y in at[1] as usize - 1..=at[1] as usize + 1 {
                                for x in at[0] as usize - 1..=at[0] as usize + 1 {
                                    let i = (y * W + x) * 4;
                                    changed |= paper[i] != ink;
                                    paper[i..i + 3].fill(ink);
                                }
                            }
                        }
                        l.push(p);
                    }
                    _ => {}
                }
            }
            if changed {
                // It takes a moment until the picture is on the screen.
                coming.push_back((t + 26, paper.clone()));
            }
        }
        panic!("the hand never finished");
    }

    #[test]
    fn a_stroke_stays_whole_when_the_app_gets_stuck() {
        let circle = "M100 300a200 200 0 11400 0a200 200 0 11-400 0z";
        let plan = |d: &str| {
            let d = draw(Some([798.0, 598.0]), vec![path(d)]);
            d.schedule(WINDOW).unwrap()
        };
        // The farthest the drawn line is away from the true circle, also between its points.
        let off = |l: &Line| {
            l.windows(2).fold(0.0f64, |most, w| {
                (0..=10).fold(most, |most, k| {
                    let k = f64::from(k) / 10.0;
                    let p = [
                        w[0][0] + (w[1][0] - w[0][0]) * k,
                        w[0][1] + (w[1][1] - w[0][1]) * k,
                    ];
                    most.max((gap(p, [401.0, 401.0]) - 200.0).abs())
                })
            })
        };
        for every in [16, 33] {
            let (smooth, quick) = live(plan(circle), every, &[], 40);
            assert_eq!(smooth.len(), 1);
            assert!(off(&smooth[0]) < 1.5, "{every}: {}", off(&smooth[0]));
            assert!(quick < 6500.0, "{quick}");
            // Stuck right at the start, and again and again on the way.
            for (gap, long) in [(310, 140), (900, 600)] {
                let stuck: Vec<(u64, u64)> = (0..40)
                    .map(|i| (20 + i * gap, 20 + i * gap + long))
                    .collect();
                let (l, _) = live(plan(circle), every, &stuck, 40);
                assert!(off(&l[0]) < 2.0, "{every} {long}: {}", off(&l[0]));
            }
        }
        // Without looking, the same hiccups cut straight through the circle.
        let mut blind = vec![];
        let (mut last, mut t0) = (None, 0);
        for (t, _, b) in plan(circle) {
            let (Beat::Down(p, _) | Beat::Move(p) | Beat::Up(p, _)) = b else {
                continue;
            };
            let stuck = (400..640).contains(&t);
            if !stuck && (t / 16 != t0 / 16) {
                blind.extend(last);
            }
            (last, t0) = (Some(p), t);
        }
        assert!(off(&blind) > 10.0, "{}", off(&blind));
    }

    #[test]
    fn invisible_ink_does_not_hold_up_the_hand() {
        let plan = || {
            let wave = |i: i32| {
                let y = 60 + i * 40;
                path(&format!("M50 {y}C200 {} 400 {} 700 {y}", y - 60, y + 90))
            };
            let d = draw(Some([798.0, 598.0]), (0..12).map(wave).collect());
            d.schedule(WINDOW).unwrap()
        };
        let (seen, normal) = live(plan(), 16, &[], 40);
        // White on white: one vain wait, and then on without looking.
        let (blind, time) = live(plan(), 16, &[], 255);
        assert_eq!((seen.len(), blind.len()), (12, 12));
        assert!(time < normal * 1.5 + 1000.0, "{time} instead of {normal}");
        // Without any picture at all it still gets done.
        let mut hand = Hand::new(plan(), WINDOW, 0.0);
        let (mut now, mut ups) = (0.0, 0);
        loop {
            match hand.step(now, None) {
                Step::Rest(ms) => now += ms.max(1.0),
                Step::Do(_, Beat::Up(..)) => ups += 1,
                Step::Do(..) => {}
                Step::Done => break,
            }
        }
        assert_eq!(ups, 12);
    }

    #[test]
    fn a_background_reaches_the_edge_and_a_filler_leaves_no_dot() {
        // Written two units short of the edge, the way a model does it.
        let sky = Stroke {
            fill: 7.0,
            ..path("M2 2H794V300H2Z")
        };
        let only_tap = Stroke {
            tap: Some([30.0, 950.0]),
            ..path("M12 12")
        };
        let eye = Stroke {
            tap: Some([30.0, 950.0]),
            ..path("M400 400")
        };
        let d = draw(Some([796.0, 596.0]), vec![sky]);
        let px = paint(&d.schedule(WINDOW).unwrap(), 7.0, 17);
        for (x, y) in [(100, 300), (500, 100), (899, 300), (101, 102), (898, 102)] {
            assert!(px[y * 1000 + x], "{x},{y} is still white");
        }
        let count = |s: Stroke| {
            let d = draw(Some([796.0, 596.0]), vec![s]);
            let s = d.schedule(WINDOW).unwrap();
            s.iter().filter(|b| matches!(b.2, Beat::Down(..))).count()
        };
        assert_eq!((count(only_tap), count(eye)), (1, 2));
    }

    #[test]
    fn a_named_color_is_set_before_its_stroke() {
        let sky = Stroke {
            color: "#8a9A7b".into(),
            ..path("M0 0L500 500")
        };
        let d = draw(None, vec![path("M0 500H900"), sky]);
        let s = d.schedule(WINDOW).unwrap();
        let at = s
            .iter()
            .position(|b| b.2 == Beat::Color("8A9A7B".into()))
            .unwrap();
        assert!(matches!(s[at - 1].2, Beat::Up(..)) && matches!(s[at + 1].2, Beat::Down(..)));
        let bad = Stroke {
            color: "sky".into(),
            ..path("M0 0H9")
        };
        let why = draw(None, vec![bad]).schedule(WINDOW).unwrap_err();
        assert!(why.contains("#RRGGBB"), "{why}");
    }

    #[test]
    fn colours_are_picked_between_strokes() {
        let pick = Stroke {
            tap: Some([30.0, 950.0]),
            ..path("M0 0L500 500")
        };
        let d = draw(None, vec![path("M0 500H900"), pick]);
        let s = d.schedule(WINDOW).unwrap();
        let downs: Vec<(usize, Point)> = s
            .iter()
            .filter_map(|(_, i, b)| match b {
                Beat::Down(p, _) => Some((*i, *p)),
                _ => None,
            })
            .collect();
        assert_eq!(downs.len(), 3);
        assert_eq!(downs[1], (1, [30.0, 950.0]));
        assert_eq!((downs[0].0, downs[2].0, d.marks()), (0, 1, (2, 0)));
        assert!(s.windows(2).all(|w| w[0].0 <= w[1].0));
        let why = draw(None, vec![path("M0 0H5"), path("M0 0 L x")]);
        assert!(why.schedule(WINDOW).unwrap_err().starts_with("stroke 2"));
    }
}

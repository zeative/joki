//! Reflex: eyes and hands that run directly on the Mac, dozens of times per second, without asking
//! the model. The model only needs to say what to look for and what to do when it is found.
//!
//! This file only does the calculation. Images come from outside, and what comes out is commands
//! for the hands.

use crate::dodge::Dodger;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub type Point = [f64; 2];
/// x1, y1, x2, y2 in the image, 0 to 1000.
pub type Zone = [f64; 4];

/// One small image, 4 bytes per pixel: blue, green, red, and one that is unused.
pub struct Frame<'a> {
    pub w: usize,
    pub h: usize,
    pub row: usize,
    pub px: &'a [u8],
}

impl Frame<'_> {
    pub(crate) fn at(&self, x: usize, y: usize) -> [i32; 3] {
        let i = y * self.row + x * 4;
        [self.px[i + 2], self.px[i + 1], self.px[i]].map(i32::from)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Do {
    /// Click the target.
    #[default]
    Click,
    /// The cursor stays on the target.
    Follow,
    /// Press `keys` when the target enters `zone`.
    Press,
    /// Click the `spot` point when the target enters `zone`, for example a fire button.
    Tap,
    /// Hold the direction keys so that `me` stays aligned with the target.
    Steer,
    /// Hold the mouse and move until `me` is exactly on the target, then release.
    Aim,
    /// Run and jump: `me` jumps over everything coming from the right. The timing is measured on
    /// its own.
    Dodge,
    /// Only reports the position, for the model to calculate with.
    Report,
}

/// The reflex rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reflex {
    /// A color such as "#ff3b30", "moving", or "x,y": whatever is at that point right now.
    pub find: String,
    #[serde(rename = "do")]
    pub act: Do,
    /// The part of the image being watched. Empty means all of it.
    pub area: Option<Zone>,
    pub zone: Option<Zone>,
    pub keys: String,
    pub spot: Option<Point>,
    /// What `Steer` moves: its color or its point, same as `find`.
    pub me: String,
    /// The left, right, up, and down keys for `Steer`.
    pub arrows: Vec<String>,
    /// Offset from the center of the target.
    pub aim: Point,
    /// Milliseconds ahead of its current position, for example for a bullet that takes time to
    /// arrive.
    pub lead: f64,
    pub ms: u64,
    pub times: u32,
    /// The shortest pause between actions.
    pub every: u64,
    /// Hold the mouse button while following.
    pub hold: bool,
    /// For `Aim`: the color of the sight if its center is hollow, the difference still counted as
    /// exact, and the shortest time to hold.
    pub me_color: String,
    pub tolerance: f64,
    pub draw: u64,
    /// For `Press` and `Tap`: act when the target is this close to `me`, wherever it is.
    pub near: f64,
    /// How long the button is held each time it is pressed.
    pub down: u64,
    /// Other rules that run alongside, for example chasing a ball while pressing when the ball is
    /// near.
    pub also: Vec<Reflex>,
}

impl Default for Reflex {
    fn default() -> Self {
        Self {
            find: String::new(),
            act: Do::Click,
            area: None,
            zone: None,
            keys: String::new(),
            spot: None,
            me: String::new(),
            arrows: vec![],
            aim: [0.0; 2],
            lead: 0.0,
            ms: 10_000,
            times: 0,
            every: 120,
            hold: false,
            me_color: String::new(),
            tolerance: 7.0,
            draw: 500,
            near: 0.0,
            down: 20,
            also: vec![],
        }
    }
}

/// A blob in the image, with a position from 0 to 1000.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Blob {
    pub at: Point,
    /// Width and height.
    pub size: Point,
    /// The number of cells that matched.
    pub mass: usize,
    /// How long it stayed in place: 0 just arrived, 1 always there.
    pub stay: f64,
}

/// What is being looked for, after seeing the first image.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Color([i32; 3]),
    Moving,
}

/// What the hands must do now.
#[derive(Clone, Debug, PartialEq)]
pub enum Move {
    Click(Point),
    Go(Point),
    Press(String),
    /// Press and hold for this many milliseconds.
    Keep(String, f64),
    /// Wait this many milliseconds, then do the next one.
    Nap(f64),
    /// The keys that must be held right now. The rest are released.
    Hold(Vec<String>),
}

pub fn color(s: &str) -> Option<[i32; 3]> {
    let named = [
        ("red", "ff3b30"),
        ("merah", "ff3b30"),
        ("orange", "ff9500"),
        ("oranye", "ff9500"),
        ("yellow", "ffcc00"),
        ("kuning", "ffcc00"),
        ("green", "34c759"),
        ("hijau", "34c759"),
        ("blue", "007aff"),
        ("biru", "007aff"),
        ("purple", "af52de"),
        ("ungu", "af52de"),
        ("pink", "ff2d92"),
        ("white", "ffffff"),
        ("putih", "ffffff"),
        ("black", "000000"),
        ("hitam", "000000"),
    ];
    let s = s.trim().to_lowercase();
    let hex = named
        .iter()
        .find(|(n, _)| *n == s)
        .map_or(s.trim_start_matches('#'), |n| n.1);
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let part = |i: usize| i32::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

/// Color distance. Brightness is counted less, because shadows change that first.
pub(crate) fn apart(a: [i32; 3], b: [i32; 3]) -> i32 {
    let light = |c: [i32; 3]| (c[0] * 3 + c[1] * 6 + c[2]) / 10;
    let (la, lb) = (light(a), light(b));
    let tint = |c: [i32; 3], l: i32| [c[0] - l, c[1] - l, c[2] - l];
    let (ta, tb) = (tint(a, la), tint(b, lb));
    let hue: i32 = ta.iter().zip(&tb).map(|(x, y)| (x - y).abs()).sum();
    hue + (la - lb).abs() / 2
}

/// One counting cell is this large, in pixels of the small image.
const CELL: usize = 3;

/// Blob finder. Keeps the previous image to know what moved.
pub struct Finder {
    look: Look,
    old: Vec<[i32; 3]>,
    size: (usize, usize),
    /// How often each cell's color matched.
    stay: Vec<f32>,
    frames: u32,
}

impl Finder {
    /// `find` may be a color, "moving", or a point in this image.
    pub fn new(find: &str, f: &Frame) -> Result<Self, String> {
        let find = find.trim();
        let look = if find.is_empty()
            || ["moving", "motion", "gerak"].contains(&find.to_lowercase().as_str())
        {
            Look::Moving
        } else if let Some(c) = color(find) {
            Look::Color(c)
        } else {
            let nums: Vec<f64> = find
                .split(|c: char| !c.is_ascii_digit() && c != '.')
                .filter_map(|n| n.parse().ok())
                .collect();
            let [x, y] = nums[..] else {
                return Err(format!(
                    "{find:?} is not a colour like #ff3b30, \"moving\", or a spot like \"420,310\""
                ));
            };
            Look::Color(sample(f, [x, y]))
        };
        Ok(Self {
            look,
            old: vec![],
            size: (0, 0),
            stay: vec![],
            frames: 0,
        })
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    /// All blobs in `area`, the largest first.
    pub fn find(&mut self, f: &Frame, area: Option<Zone>) -> Vec<Blob> {
        let (cw, ch) = (f.w / CELL, f.h / CELL);
        if cw == 0 || ch == 0 {
            return vec![];
        }
        let cells: Vec<[i32; 3]> = (0..cw * ch)
            .map(|i| f.at((i % cw) * CELL + CELL / 2, (i / cw) * CELL + CELL / 2))
            .collect();
        let first = self.old.len() != cells.len() || self.size != (cw, ch);
        let inside = |i: usize| {
            let Some([x1, y1, x2, y2]) = area else {
                return true;
            };
            let x = ((i % cw) as f64 + 0.5) / cw as f64 * 1000.0;
            let y = ((i / cw) as f64 + 0.5) / ch as f64 * 1000.0;
            (x1..=x2).contains(&x) && (y1..=y2).contains(&y)
        };
        let hit: Vec<bool> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                inside(i)
                    && match self.look {
                        Look::Color(want) => apart(*c, want) < 60,
                        // The place just left also changes. Only what differs from its background
                        // now is counted, which is what just arrived.
                        Look::Moving => !first && apart(*c, self.old[i]) > 45,
                    }
            })
            .collect();
        if self.stay.len() != hit.len() {
            self.stay = vec![0.0; hit.len()];
            self.frames = 0;
        }
        self.frames += 1;
        // At first a plain average, over time the newer frames count more.
        let part = 1.0 / self.frames.min(40) as f32;
        for (s, h) in self.stay.iter_mut().zip(&hit) {
            *s += (f32::from(u8::from(*h)) - *s) * part;
        }
        let mut hit = hit;
        let across = match area {
            Some([x1, _, x2, _]) => ((x2 - x1).abs() / 1000.0 * cw as f64) as usize,
            None => cw,
        };
        unline(&mut hit, cw, ch, across);
        let out = clusters(&hit, &self.stay, cw, ch);
        if self.look == Look::Moving {
            match first {
                true => self.old = cells,
                // The background is followed slowly, so whatever stops for long becomes background.
                false => {
                    for (o, c) in self.old.iter_mut().zip(&cells) {
                        for k in 0..3 {
                            o[k] += (c[k] - o[k]) / 6;
                        }
                    }
                }
            }
        }
        self.size = (cw, ch);
        out
    }
}

/// The color around a point: the one that appears most often, not the average.
pub(crate) fn sample(f: &Frame, p: Point) -> [i32; 3] {
    let x = (p[0] / 1000.0 * f.w as f64) as i64;
    let y = (p[1] / 1000.0 * f.h as f64) as i64;
    let mut all = vec![];
    for dy in -3..=3i64 {
        for dx in -3..=3i64 {
            let (a, b) = (x + dx, y + dy);
            if a >= 0 && b >= 0 && (a as usize) < f.w && (b as usize) < f.h {
                all.push(f.at(a as usize, b as usize));
            }
        }
    }
    let near = |c: &[i32; 3]| all.iter().filter(|o| apart(*c, **o) < 30).count();
    all.iter().copied().max_by_key(near).unwrap_or_default()
}

/// A thin, long ground line makes everything standing on it look like one object. The line is
/// removed first, so the objects on it become separate again.
fn unline(hit: &mut [bool], w: usize, h: usize, across: usize) {
    let long: Vec<bool> = (0..h)
        .map(|y| {
            let (mut run, mut best, mut gap) = (0usize, 0usize, 0usize);
            for x in 0..w {
                match hit[y * w + x] {
                    true => (run, gap) = (run + 1 + gap, 0),
                    false if run > 0 && gap < 2 => gap += 1,
                    false => (run, gap) = (0, 0),
                }
                best = best.max(run);
            }
            best * 100 > across.max(8) * 45
        })
        .collect();
    let before = hit.to_vec();
    let mut y = 0;
    while y < h {
        let thick = long[y..].iter().take_while(|l| **l).count();
        if (1..=3).contains(&thick) {
            hit[y * w..(y + thick) * w].fill(false);
        }
        y += thick.max(1);
    }
    // What is being looked for turns out to be the line itself.
    if !hit.iter().any(|h| *h) {
        hit.copy_from_slice(&before);
    }
}

/// Cells that touch each other become one blob.
fn clusters(hit: &[bool], stay: &[f32], w: usize, h: usize) -> Vec<Blob> {
    let mut seen = vec![false; hit.len()];
    let mut out = vec![];
    let mut todo = vec![];
    for start in 0..hit.len() {
        if !hit[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        todo.push(start);
        let (mut n, mut sx, mut sy) = (0usize, 0usize, 0usize);
        let mut old = 0.0f64;
        let (mut x1, mut y1, mut x2, mut y2) = (w, h, 0, 0);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            n += 1;
            old += f64::from(stay[i]);
            (sx, sy) = (sx + x, sy + y);
            (x1, y1, x2, y2) = (x1.min(x), y1.min(y), x2.max(x), y2.max(y));
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let j = ny * w + nx;
                    if hit[j] && !seen[j] {
                        seen[j] = true;
                        todo.push(j);
                    }
                }
            }
        }
        // A single cell alone is almost certainly just a speck.
        if n < 2 {
            continue;
        }
        let to = |v: f64, all: usize| (v + 0.5) / all as f64 * 1000.0;
        out.push(Blob {
            at: [to(sx as f64 / n as f64, w), to(sy as f64 / n as f64, h)],
            size: [
                (x2 - x1 + 1) as f64 / w as f64 * 1000.0,
                (y2 - y1 + 1) as f64 / h as f64 * 1000.0,
            ],
            mass: n,
            stay: old / n as f64,
        });
    }
    out.sort_by_key(|b| std::cmp::Reverse(b.mass));
    out.truncate(60);
    out
}

/// Follows one object and guesses where it will be shortly.
#[derive(Default)]
pub(crate) struct Trail(VecDeque<(f64, Point)>);

impl Trail {
    pub(crate) fn push(&mut self, t: f64, p: Point) {
        // A big jump means a different object, and a bounce means the old direction no longer
        // applies.
        if let Some((_, last)) = self.0.back().copied() {
            let v = self.speed();
            let turned = |k: usize| {
                let d = p[k] - last[k];
                d.abs() > 3.0 && v[k].abs() > 0.12 && d * v[k] < 0.0
            };
            if (p[0] - last[0]).hypot(p[1] - last[1]) > 140.0 {
                self.0.clear();
            } else if turned(0) || turned(1) {
                self.0.clear();
                self.0.push_back((t - 1e-3, last));
                self.0.clear();
            }
        }
        self.0.push_back((t, p));
        while self.0.len() > 6 || self.0.front().is_some_and(|f| t - f.0 > 140.0) {
            self.0.pop_front();
        }
    }

    /// Its speed, per millisecond.
    pub(crate) fn speed(&self) -> Point {
        match (self.soon(0.0), self.soon(100.0)) {
            (Some(a), Some(b)) => [(b[0] - a[0]) / 100.0, (b[1] - a[1]) / 100.0],
            _ => [0.0; 2],
        }
    }

    /// The position `ahead` milliseconds from the last one seen.
    pub(crate) fn soon(&self, ahead: f64) -> Option<Point> {
        let (t1, last) = *self.0.back()?;
        let n = self.0.len() as f64;
        if self.0.len() < 3 {
            return Some(last);
        }
        let mt = self.0.iter().map(|p| p.0).sum::<f64>() / n;
        let vt: f64 = self.0.iter().map(|p| (p.0 - mt).powi(2)).sum();
        if vt < 1.0 {
            return Some(last);
        }
        let line = |k: usize| {
            let mp = self.0.iter().map(|p| p.1[k]).sum::<f64>() / n;
            let slope = self
                .0
                .iter()
                .map(|p| (p.0 - mt) * (p.1[k] - mp))
                .sum::<f64>()
                / vt;
            mp + slope * (t1 + ahead - mt)
        };
        Some([line(0), line(1)])
    }
}

/// Runs one reflex.
pub struct Runner {
    rule: Reflex,
    dodge: Option<Dodger>,
    find: Finder,
    me: Option<Finder>,
    /// The positions of everything the same color as `me` right now.
    mates: Vec<Point>,
    start: Option<Point>,
    trail: Trail,
    /// The trail of what it moves itself: what is visible, the direction it was told to go, and its
    /// speed while the key is held.
    mine: Trail,
    told: VecDeque<(f64, Point)>,
    pace: Point,
    /// When the image was taken and where the moved object was, used to measure the lag.
    track: VecDeque<(f64, Point)>,
    lag: Option<f64>,
    weighed: f64,
    /// The positions of the walls where the target has bounced.
    walls: [f64; 2],
    way: f64,
    /// The last target followed was indeed moving.
    brisk: bool,
    reach: [f64; 2],
    /// When the last action was, and what was just clicked.
    last: f64,
    done: VecDeque<(f64, Point)>,
    was_in: bool,
    /// What has stayed in place from the start: position and size.
    waiting: Vec<(Point, Point)>,
    lately: VecDeque<(f64, Vec<(Point, Point)>)>,
    /// The largest object of the same color that passed recently.
    big: f64,
    /// When it entered its zone, and whether it has been pressed for this time or not.
    entered: f64,
    spent: bool,
    pub hits: u32,
    pub seen: u32,
    pub frames: u32,
    /// For `Steer`: in how many images the moved object was visible, and how many times it was told
    /// to go.
    pub found: u32,
    pub drove: u32,
    /// The blobs in the last image, to be reported.
    pub blobs: Vec<Blob>,
}

/// What the hands must do now.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Nap(f64),
    Click(Point),
    /// Mouse goes there, `true` if the button is held.
    Go(Point, bool),
    Key(String, bool),
}

/// Several rules that run together on the same image. A held button is released on its own
/// schedule, so one rule never makes another wait.
pub struct Band {
    pub runs: Vec<Runner>,
    /// The keys each rule is currently holding, and those waiting to be released: when and which.
    steering: Vec<Vec<String>>,
    due: Vec<(f64, String)>,
}

impl Band {
    pub fn new(rule: &Reflex, first: &Frame) -> Result<Self, String> {
        let mut all = vec![Reflex {
            also: vec![],
            ..rule.clone()
        }];
        for r in &rule.also {
            if matches!(r.act, Do::Aim | Do::Report | Do::Dodge) {
                return Err("rules in `also` can be click, follow, press, tap or steer".into());
            }
            all.push(r.clone());
        }
        let runs = all.into_iter().map(|r| Runner::new(r, first));
        let runs: Vec<Runner> = runs.collect::<Result<_, _>>()?;
        Ok(Self {
            steering: vec![vec![]; runs.len()],
            due: vec![],
            runs,
        })
    }

    pub fn finished(&self) -> bool {
        self.runs[0].finished()
    }

    pub fn step(&mut self, f: &Frame, t: f64, age: f64, hand: f64, new: bool) -> Vec<Deed> {
        let mut out = vec![];
        self.due.retain(|(when, k)| {
            let wait = *when > t;
            if !wait {
                out.push(Deed::Key(k.clone(), false));
            }
            wait
        });
        for (i, run) in self.runs.iter_mut().enumerate() {
            let (hold, down) = (run.rule.hold, run.rule.down.clamp(15, 5000) as f64);
            let mut late = 0.0;
            for m in run.step(f, t, age, hand, new) {
                match m {
                    Move::Click(p) => out.push(Deed::Click(p)),
                    Move::Go(p) => out.push(Deed::Go(p, hold)),
                    Move::Nap(ms) => {
                        late = ms.clamp(0.0, 40.0);
                        out.push(Deed::Nap(late));
                    }
                    Move::Press(_) | Move::Keep(..) => {
                        let (keys, down) = match m {
                            Move::Keep(keys, ms) => (keys, ms),
                            Move::Press(keys) => (keys, down),
                            _ => continue,
                        };
                        for k in keys.split('+').map(|k| k.trim().to_lowercase()) {
                            // Still held from the previous press: release it first, so it counts as
                            // two.
                            if self.due.iter().any(|d| d.1 == k) {
                                self.due.retain(|d| d.1 != k);
                                out.push(Deed::Key(k.clone(), false));
                            }
                            out.push(Deed::Key(k.clone(), true));
                            self.due.push((t + late + down, k));
                        }
                    }
                    Move::Hold(want) => {
                        let old = std::mem::replace(&mut self.steering[i], want.clone());
                        let gone = old.iter().filter(|k| !want.contains(k));
                        out.extend(gone.map(|k| Deed::Key(k.clone(), false)));
                        let fresh = want.iter().filter(|k| !old.contains(k));
                        out.extend(fresh.map(|k| Deed::Key(k.clone(), true)));
                    }
                }
            }
        }
        out
    }

    /// The result of each rule, to be reported.
    pub fn told(&self, took: f64) -> String {
        let one = |r: &Runner| {
            let part = |n: u32| n * 100 / r.frames.max(1);
            if let Some(d) = &r.dodge {
                return d.told(took * 1000.0);
            }
            if r.rule.act == Do::Steer {
                // "acted 0 times" here would make the model think the steering did not work.
                let hint = match part(r.found) < 40 {
                    true => ", too rarely to steer: give `me` another colour, or its spot",
                    false => "",
                };
                return format!(
                    "the target was visible in {}% of them and `me` in {}%{hint}, steering {}% of \
                     the time",
                    part(r.seen),
                    part(r.found),
                    part(r.drove)
                );
            }
            format!(
                "the target was visible in {}% of them, acted {} times",
                r.seen * 100 / r.frames.max(1),
                r.hits
            )
        };
        let mut s = format!(
            "watched for {took:.1} s at {:.0} pictures per second, {}",
            f64::from(self.runs[0].frames) / took.max(0.001),
            one(&self.runs[0])
        );
        for (i, r) in self.runs.iter().enumerate().skip(1) {
            s += &format!("; rule {}: {}", i + 1, one(r));
        }
        s
    }
}

fn within(p: Point, z: Zone) -> bool {
    (z[0].min(z[2])..=z[0].max(z[2])).contains(&p[0])
        && (z[1].min(z[3])..=z[1].max(z[3])).contains(&p[1])
}

impl Runner {
    pub fn new(rule: Reflex, first: &Frame) -> Result<Self, String> {
        let close = rule.near > 0.0;
        if matches!(rule.act, Do::Press | Do::Tap) && rule.zone.is_none() && !close {
            return Err(
                "say the zone the target must enter, or how `near` it must come to `me`".into(),
            );
        }
        if close && rule.me.trim().is_empty() {
            return Err("`near` needs `me`: the colour or spot of what you control".into());
        }
        if matches!(rule.act, Do::Press | Do::Dodge) && rule.keys.trim().is_empty() {
            return Err("say which keys to press".into());
        }
        if rule.act == Do::Tap && rule.spot.is_none() {
            return Err("say the spot to tap".into());
        }
        if rule.act == Do::Steer && (rule.me.trim().is_empty() || rule.arrows.len() < 2) {
            return Err("steer needs `me` and the left and right keys in `arrows`".into());
        }
        let me = match rule.act {
            Do::Steer => Some(Finder::new(&rule.me, first)?),
            Do::Press | Do::Tap if close => Some(Finder::new(&rule.me, first)?),
            _ => None,
        };
        let dodge = match rule.act {
            Do::Dodge => Some(Self::dodger(&rule, first)?),
            _ => None,
        };
        // What is pointed at with that point is the one at that spot, not the largest object of the
        // same color.
        let start = crate::aim::spot(&rule.find);
        Ok(Self {
            find: Finder::new(
                match rule.act {
                    Do::Dodge => "moving",
                    _ => &rule.find,
                },
                first,
            )?,
            me,
            mates: vec![],
            start,
            dodge,
            rule,
            trail: Trail::default(),
            mine: Trail::default(),
            told: VecDeque::new(),
            pace: [0.5; 2],
            track: VecDeque::new(),
            lag: None,
            weighed: 0.0,
            walls: [0.0, 1000.0],
            way: 0.0,
            brisk: false,

            reach: [500.0; 2],
            last: f64::NEG_INFINITY,
            done: VecDeque::new(),
            was_in: false,
            waiting: vec![],
            lately: VecDeque::new(),
            big: 0.0,
            entered: 0.0,
            spent: false,
            hits: 0,
            seen: 0,
            frames: 0,
            found: 0,
            drove: 0,
            blobs: vec![],
        })
    }

    fn dodger(rule: &Reflex, first: &Frame) -> Result<Dodger, String> {
        let me = match crate::aim::spot(&rule.me) {
            Some(p) => p,
            None if rule.me.trim().is_empty() => {
                return Err(
                    "dodge needs `me`: the spot \"x,y\" in the middle of your player".into(),
                )
            }
            None => {
                let seen = Finder::new(&rule.me, first)?.find(first, rule.area);
                seen.first().ok_or("nothing has the colour of `me`")?.at
            }
        };
        // If unspecified, it is treated as a full jump.
        let hold = if rule.down > 40 {
            rule.down as f64
        } else {
            200.0
        };
        Ok(Dodger::new(me, rule.area, rule.ms as f64, rule.times, hold))
    }

    pub fn finished(&self) -> bool {
        if let Some(d) = &self.dodge {
            return d.finished();
        }
        self.rule.times > 0 && self.hits >= self.rule.times
    }

    /// The position of the self-moved object when the next command takes effect. Whatever was
    /// already commanded but is not yet visible in the image is counted, so it does not overshoot
    /// back and forth.
    fn mine_soon(&mut self, at: Point, t: f64, age: f64, hand: f64) -> Point {
        let v = self.mine.speed();
        self.track.push_back((t - age, at));
        while self.track.len() > 110 {
            self.track.pop_front();
        }
        if t - self.weighed > 300.0 && self.track.len() > 24 {
            self.weighed = t;
            self.weigh();
        }
        let from = t - age - self.lag.unwrap_or(hand);
        let was = self.told.iter().rev().find(|h| h.0 <= from).map(|h| h.1);
        let mut out = at;
        for k in 0..2 {
            // Speed is measured while the key has indeed been held, until a more reliable
            // measurement exists.
            if self.lag.is_none() && was.is_some_and(|w| w[k] * v[k] > 0.05) {
                self.pace[k] += (v[k].abs() - self.pace[k]) * 0.25;
            }
            let mut begun = from;
            let mut way = was.map_or(0.0, |w| w[k]);
            for (when, to) in self.told.iter().filter(|h| h.0 > from) {
                out[k] += way * self.pace[k] * (when - begun);
                (begun, way) = (*when, to[k]);
            }
            out[k] += way * self.pace[k] * (t - begun);
        }
        out
    }

    /// Lag measured from the self-moved object: from the key press until it is visible.
    pub fn lag(&self) -> Option<f64> {
        self.lag
    }

    /// Match the visible movement with the keys that were pressed. The lag and speed that best
    /// explain everything are the ones used.
    fn weigh(&mut self) {
        let axis = usize::from(self.rule.arrows.len() >= 4 && self.spread(1) > self.spread(0));
        if self.spread(axis) < 60.0 || self.told.len() < 4 {
            return;
        }
        // How long the key has been held to the right up to this time, minus the left.
        let pushed = |until: f64| -> f64 {
            let mut sum = 0.0;
            for (i, (from, way)) in self.told.iter().enumerate() {
                let to = self.told.get(i + 1).map_or(f64::INFINITY, |n| n.0);
                sum += way[axis] * (until.min(to) - from).max(0.0);
            }
            sum
        };
        let mut best: Option<(f64, f64, f64)> = None;
        for step in 0..=40 {
            let lag = f64::from(step) * 4.0;
            // What is compared is the displacement from image to image, so hitting the edge or
            // being pushed by something else only spoils it briefly.
            let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
            for (a, b) in self.track.iter().zip(self.track.iter().skip(3)) {
                let x = pushed(b.0 - lag) - pushed(a.0 - lag);
                let y = b.1[axis] - a.1[axis];
                (xx, xy, yy) = (xx + x * x, xy + x * y, yy + y * y);
            }
            if xx < 1.0 {
                continue;
            }
            let pace = xy / xx;
            let left = yy - pace * xy;
            if best.is_none_or(|b| left < b.2) {
                best = Some((lag, pace, left / yy.max(1.0)));
                if let Some(b) = &mut best {
                    b.2 = left;
                }
            }
        }
        let Some((lag, pace, left)) = best else {
            return;
        };
        let all: f64 = self
            .track
            .iter()
            .zip(self.track.iter().skip(3))
            .map(|(a, b)| (b.1[axis] - a.1[axis]).powi(2))
            .sum();
        // If the keys do not explain the movement, do not trust them.
        if pace > 0.02 && left < all * 0.3 {
            self.lag = Some(self.lag.map_or(lag, |l| l + (lag - l) * 0.5));
            self.pace[axis] = pace;
        }
    }

    fn spread(&self, axis: usize) -> f64 {
        let each = || self.track.iter().map(|t| t.1[axis]);
        each().fold(f64::MIN, f64::max) - each().fold(f64::MAX, f64::min)
    }

    /// Where an approaching object will reach the line `line`, including if it bounces off the side
    /// first. One moving away is simply followed.
    fn meet(&mut self, p: Point, line: f64) -> Point {
        let v = self.trail.speed();
        // The wall is remembered from the farthest point reached before the direction reversed.
        if let Some(x) = self.trail.0.back().map(|b| b.1[0]) {
            self.reach = [self.reach[0].min(x), self.reach[1].max(x)];
        }
        if v[0].abs() > 0.05 {
            if self.way * v[0] < 0.0 {
                let side = usize::from(self.way > 0.0);
                self.walls[side] = self.reach[side];
                let x = self.trail.0.back().map_or(500.0, |b| b.1[0]);
                self.reach = [x, x];
            }
            self.way = v[0];
        }
        if self.rule.arrows.len() != 2 || v[1].abs() < 0.05 {
            return p;
        }
        let left = (line - p[1]) / v[1];
        if !(0.0..1600.0).contains(&left) {
            return p;
        }
        let [lo, hi] = self.walls;
        let mut x = p[0] + v[0] * left;
        for _ in 0..4 {
            if x < lo {
                x = 2.0 * lo - x;
            } else if x > hi {
                x = 2.0 * hi - x;
            }
        }
        [x.clamp(lo, hi), p[1]]
    }

    /// Whatever has stayed in place from the start is usually the player itself, and often the same
    /// color as the obstacles. It only moves when pressed, so it is not what is being waited for.
    /// If it turns out to move on its own without being pressed, then it is indeed the target.
    fn leave_out_the_waiting(&mut self, t: f64) {
        const REST: f64 = 260.0;
        let alike = |a: Point, b: Point| (0..2).all(|k| a[k] / b[k] > 0.62 && a[k] / b[k] < 1.6);
        let here = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]) < 4.0;
        // What stayed still for more than a quarter of a second.
        let now: Vec<(Point, Point)> = self.blobs.iter().map(|b| (b.at, b.size)).collect();
        while self.lately.front().is_some_and(|l| t - l.0 > REST + 60.0) {
            self.lately.pop_front();
        }
        if self.lately.front().is_some_and(|l| t - l.0 >= REST) {
            for (at, size) in &now {
                let stood = self
                    .lately
                    .iter()
                    .all(|l| l.1.iter().any(|o| here(o.0, *at)));
                let known = |w: &(Point, Point)| here(w.0, *at) && alike(w.1, *size);
                if stood && !self.waiting.iter().any(known) {
                    self.waiting.push((*at, *size));
                }
            }
        }
        self.lately.push_back((t, now));
        // It has not been pressed for a long time but left anyway: so it is not a player waiting to
        // be told to move.
        let calm = t - self.last > 1200.0;
        let blobs = &self.blobs;
        self.waiting.retain(|(at, size)| {
            let near = |b: &Blob| (b.at[0] - at[0]).hypot(b.at[1] - at[1]) < 12.0;
            !calm || blobs.iter().any(near) || !blobs.iter().any(|b| alike(b.size, *size))
        });
        let waiting = &self.waiting;
        self.blobs.retain(|b| {
            !waiting.iter().any(|(at, size)| {
                let beside = (b.at[0] - at[0]).abs() < 12.0 || (b.at[1] - at[1]).abs() < 4.0;
                beside && alike(b.size, *size)
            })
        });
    }

    /// Look and decide. `t`: milliseconds since the start. `age`: age of the image. `hand`: time
    /// from the decision until the app feels it. `new`: the image has not been seen before. An old
    /// image is still thought about again, because the target keeps moving even if the new image is
    /// late.
    pub fn step(&mut self, f: &Frame, t: f64, age: f64, hand: f64, new: bool) -> Vec<Move> {
        if let Some(d) = &mut self.dodge {
            self.frames += u32::from(new);
            let jump = d.step(f, t, age, new);
            (self.hits, self.seen) = (d.jumps, d.seen);
            let Some((nap, hold)) = jump else {
                return vec![];
            };
            let key = Move::Keep(self.rule.keys.clone(), hold);
            return match nap > 1.0 {
                true => vec![Move::Nap(nap), key],
                false => vec![key],
            };
        }
        let late = age + self.lag.unwrap_or(hand);
        if new {
            self.frames += 1;
            self.blobs = self.find.find(f, self.rule.area);
            let waits = matches!(self.rule.act, Do::Press | Do::Tap) && self.start.is_none();
            if waits && self.rule.near == 0.0 {
                self.leave_out_the_waiting(t);
            }
            // A still object of the same color, for example a window title, is not what is being
            // looked for. Unless nothing is moving at all.
            let chases = !matches!(self.rule.act, Do::Click | Do::Report);
            if chases && self.frames > 6 && self.blobs.iter().any(|b| b.stay < 0.6) {
                self.blobs.retain(|b| b.stay < 0.85);
            }
            // Specks on the ground and dust are also the same color and move too. Something much
            // smaller than the object that just passed is not what is being waited for.
            if waits && self.frames > 6 {
                let moving = self.blobs.iter().filter(|b| b.stay < 0.6);
                let most = moving.map(|b| b.mass as f64).fold(0.0, f64::max);
                self.big = most.max(self.big * 0.998);
                let least = self.big * 0.2;
                self.blobs.retain(|b| b.mass as f64 >= least);
            }
        }
        let due = t - self.last >= self.rule.every as f64;
        self.done.retain(|(when, _)| t - when < 450.0);
        // What was just clicked needs time to disappear. Do not click it twice.
        let done = &self.done;
        let fresh = |b: &&Blob| {
            let near = |p: &Point| {
                let reach = (b.size[0].max(b.size[1]) * 0.8).max(18.0);
                (p[0] - b.at[0]).hypot(p[1] - b.at[1]) < reach
            };
            self.rule.act != Do::Click || !done.iter().any(|(_, p)| near(p))
        };
        let last = self.trail.0.back().map(|p| p.1).or(self.start);
        let pick = {
            let mut all = self.blobs.iter().filter(fresh);
            match (self.rule.act, last) {
                // The one followed stays the same as before, not the largest.
                (Do::Follow | Do::Steer | Do::Press | Do::Tap, Some(p)) => all.min_by(|a, b| {
                    let d = |b: &Blob| (b.at[0] - p[0]).hypot(b.at[1] - p[1]) - b.mass as f64 * 0.2;
                    d(a).total_cmp(&d(b))
                }),
                _ => all.next(),
            }
            .copied()
        };
        let Some(b) = pick else {
            self.was_in = false;
            if !new {
                return vec![];
            }
            // It is fine if it disappears briefly, the last direction is still remembered.
            return match self.rule.act {
                Do::Steer => vec![Move::Hold(vec![])],
                _ => vec![],
            };
        };
        if new {
            self.seen += 1;
            self.trail.push(t - age, b.at);
        }
        let ahead = late + self.rule.lead;
        let Some(p) = self.trail.soon(ahead) else {
            return vec![];
        };
        let p = [p[0] + self.rule.aim[0], p[1] + self.rule.aim[1]];
        let mut inside = self.rule.zone.is_none_or(|z| within(p, z));
        if self.rule.near > 0.0 && self.rule.act != Do::Steer {
            if let (true, Some(m)) = (new, self.me.as_mut()) {
                self.mates = m.find(f, self.rule.area).iter().map(|b| b.at).collect();
            }
            let far = |m: &Point| (m[0] - p[0]).hypot(m[1] - p[1]);
            inside &= self.mates.iter().any(|m| far(m) < self.rule.near);
        }
        if self.trail.0.len() >= 4 {
            let v = self.trail.speed();
            self.brisk = v[0].hypot(v[1]) > 0.06;
        }
        // The target usually moves, so wait two more images until its direction is known. A still
        // one is clicked right away.
        let ready = !self.brisk || self.trail.0.len() >= 3;
        match self.rule.act {
            Do::Report | Do::Dodge => vec![],
            Do::Follow => vec![Move::Go(p)],
            Do::Click if inside && due && ready => {
                self.last = t;
                self.hits += 1;
                self.done.push_back((t, b.at));
                self.trail.0.clear();
                vec![Move::Click(p)]
            }
            Do::Press | Do::Tap => {
                // The direction is not known yet, so the later position cannot be guessed.
                if self.trail.0.len() < 3 || self.frames < 9 {
                    return vec![];
                }
                // Just started: the player itself may still be landing from its first jump.
                if self.start.is_none() && self.rule.near == 0.0 && t < 700.0 {
                    return vec![];
                }
                // Once per entry, not continuously while inside.
                if inside && !self.was_in {
                    self.entered = t;
                    self.spent = false;
                }
                self.was_in = inside;
                // One that is still inside long after being pressed needs to be pressed again.
                let again = (self.rule.every as f64 * 1.6).max(420.0) + self.rule.down as f64;
                // Something that stays still inside the zone, for example the player itself, is not
                // counted.
                if inside && self.spent && self.brisk && t - self.last > again {
                    self.spent = false;
                    self.entered = t - 260.0;
                }
                if !inside || self.spent || !due {
                    return vec![];
                }
                // The safest point is the center of the zone, not its edge. One that is still far
                // is waited for, and one that arrives before the next image is waited for this many
                // milliseconds.
                let v = self.trail.speed();
                let fast = v[0].hypot(v[1]) > 0.05;
                let mid = self
                    .rule
                    .zone
                    .map_or(p, |z| [(z[0] + z[2]) / 2.0, (z[1] + z[3]) / 2.0]);
                let along = usize::from(v[1].abs() > v[0].abs());
                let left = match fast {
                    true => (mid[along] - p[along]) / v[along],
                    false => 0.0,
                };
                // A zone that stretches the whole length of the screen has no meaningful center.
                let wide = self
                    .rule
                    .zone
                    .is_some_and(|z| (z[along + 2] - z[along]).abs() > 400.0);
                if !wide && left > 22.0 && t - self.entered < 260.0 {
                    return vec![];
                }
                let nap = if wide { 0.0 } else { left.clamp(0.0, 22.0) };
                self.spent = true;
                self.last = t;
                self.hits += 1;
                let act = match (self.rule.act, self.rule.spot) {
                    (Do::Tap, Some(s)) => Move::Click(s),
                    _ => Move::Press(self.rule.keys.clone()),
                };
                match nap > 1.0 {
                    true => vec![Move::Nap(nap), act],
                    false => vec![act],
                }
            }
            Do::Steer => {
                let blobs = match new {
                    true => self
                        .me
                        .as_mut()
                        .map(|m| m.find(f, self.rule.area))
                        .unwrap_or_default(),
                    false => return vec![],
                };
                let Some(me) = blobs.first() else {
                    return vec![Move::Hold(vec![])];
                };
                let me = *me;
                self.found += 1;
                self.mine.push(t - age, me.at);
                let at = self.mine_soon(me.at, t, age, hand);
                // The hit is at its edge, not at its center.
                let edge = (me.size[1] + b.size[1]) / 2.0;
                let line = me.at[1] - edge * (me.at[1] - b.at[1]).signum();
                let p = self.meet(p, line);
                let mut keys = vec![];
                let slack = (me.size[0] * 0.14).max(6.0);
                let (dx, dy) = (p[0] - at[0], p[1] - at[1]);
                let a = &self.rule.arrows;
                if dx < -slack {
                    keys.push(a[0].clone());
                } else if dx > slack {
                    keys.push(a[1].clone());
                }
                if a.len() >= 4 {
                    let slack = (me.size[1] * 0.14).max(6.0);
                    if dy < -slack {
                        keys.push(a[2].clone());
                    } else if dy > slack {
                        keys.push(a[3].clone());
                    }
                }
                let way = |less: usize, more: usize| {
                    let has = |i: usize| a.get(i).is_some_and(|k| keys.contains(k));
                    f64::from(i8::from(has(more)) - i8::from(has(less)))
                };
                let way = [way(0, 1), way(2, 3)];
                if self.told.back().is_none_or(|h| h.1 != way) {
                    self.told.push_back((t, way));
                    if self.told.len() > 40 {
                        self.told.pop_front();
                    }
                }
                self.drove += u32::from(!keys.is_empty());
                vec![Move::Hold(keys)]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 480;
    const H: usize = 300;

    struct Canvas(Vec<u8>);

    impl Canvas {
        fn new(back: [u8; 3]) -> Self {
            Self(
                (0..W * H)
                    .flat_map(|_| [back[2], back[1], back[0], 255])
                    .collect(),
            )
        }
        /// A circle at position 0..1000 with a radius in pixels.
        fn dot(&mut self, p: Point, r: f64, c: [u8; 3]) {
            let (x, y) = (p[0] / 1000.0 * W as f64, p[1] / 1000.0 * H as f64);
            for py in (y - r).max(0.0) as usize..((y + r) as usize + 1).min(H) {
                for px in (x - r).max(0.0) as usize..((x + r) as usize + 1).min(W) {
                    if (px as f64 + 0.5 - x).hypot(py as f64 + 0.5 - y) <= r {
                        let i = (py * W + px) * 4;
                        self.0[i..i + 3].copy_from_slice(&[c[2], c[1], c[0]]);
                    }
                }
            }
        }
        fn frame(&self) -> Frame<'_> {
            Frame {
                w: W,
                h: H,
                row: W * 4,
                px: &self.0,
            }
        }
    }

    const SKY: [u8; 3] = [90, 160, 200];
    const RED: [u8; 3] = [240, 60, 50];
    const TICK: f64 = 1000.0 / 60.0;
    const DRAW: f64 = 26.0;
    const HAND: f64 = 46.0;

    /// Play to the end. `scene(t)` draws the state, `hand(t, move)` receives the action. Made as
    /// harsh as a real Mac: the image is late and sometimes skipped, its age is only roughly known,
    /// and when the new image has not arrived the old one is thought about again.
    fn play(
        rule: Reflex,
        ms: f64,
        mut scene: impl FnMut(f64) -> Canvas,
        mut hand: impl FnMut(f64, Move),
    ) -> Runner {
        let mut dice = 77u32;
        let mut roll = move || {
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12345);
            f64::from((dice >> 16) as u16) / 65536.0
        };
        let first = scene(0.0);
        let mut run = Runner::new(rule, &first.frame()).unwrap();
        let mut last = (0.0, first);
        let mut t = 0.0;
        while t < ms && !run.finished() {
            let new = roll() > 0.2;
            let age = 26.0 + 10.0 * roll();
            if new {
                // The app draws first, then it is displayed.
                last = (t - age, scene(t - age - DRAW));
            }
            let told = t - last.0 + 5.0 * (roll() - 0.5);
            // From the decision until the app feels it.
            let hand_takes = 14.0 + 14.0 * roll();
            let mut nap = 0.0;
            for m in run.step(&last.1.frame(), t, told, HAND, new) {
                match m {
                    Move::Nap(ms) => nap = ms,
                    m => hand(t + hand_takes + nap, m),
                }
            }
            t += TICK;
        }
        run
    }

    fn rule(find: &str, act: Do) -> Reflex {
        Reflex {
            find: find.into(),
            act,
            ..Reflex::default()
        }
    }

    #[test]
    fn flying_targets_are_hit_near_the_middle() {
        // Archery: the target crosses in a little over a second, each time at a different height.
        let place = |t: f64| {
            let n = (t / 1400.0).floor();
            let k = (t % 1400.0) / 1400.0;
            let back = n as i64 % 2 == 1;
            [
                if back {
                    950.0 - 900.0 * k
                } else {
                    50.0 + 900.0 * k
                },
                250.0 + (n * 137.0) % 500.0,
            ]
        };
        let mut off = vec![];
        play(
            Reflex {
                every: 300,
                ..rule("#f03c32", Do::Click)
            },
            14_000.0,
            |t| {
                let mut c = Canvas::new(SKY);
                c.dot(place(t), 9.0, RED);
                c
            },
            |t, m| {
                let Move::Click(p) = m else { panic!() };
                let q = place(t);
                let d = (p[0] - q[0]).hypot((p[1] - q[1]) * H as f64 / W as f64);
                // A target that already passed by the time the hand started moving cannot be
                // blamed.
                if (t % 1400.0) > 75.0 || d < 19.0 {
                    off.push(d);
                }
            },
        );
        off.sort_by(f64::total_cmp);
        // The target's radius is 19 out of 1000.
        let hit = off.iter().filter(|d| **d < 19.0).count();
        assert!(
            off.len() >= 18 && hit * 100 >= off.len() * 90,
            "{hit}/{} kena, tengahnya {:.1}",
            off.len(),
            off[off.len() / 2]
        );
        assert!(off[off.len() / 2] < 5.0, "{}", off[off.len() / 2]);
    }

    #[test]
    fn targets_that_pop_up_are_hit_once_each() {
        let spot = |n: usize| {
            [
                120.0 + (n * 271 % 760) as f64,
                150.0 + (n * 397 % 700) as f64,
            ]
        };
        let gone = std::cell::RefCell::new(vec![f64::INFINITY; 40]);
        let mut wrong = 0;
        let run = play(
            rule("#f03c32", Do::Click),
            12_000.0,
            |t| {
                let mut c = Canvas::new(SKY);
                let n = (t / 600.0) as usize;
                // It disappears only 80 ms after the hit, like a real animation.
                if t < gone.borrow()[n] + 80.0 {
                    c.dot(spot(n), 10.0, RED);
                }
                c
            },
            |t, m| {
                let Move::Click(p) = m else { panic!() };
                let n = (t / 600.0) as usize;
                let near = (p[0] - spot(n)[0]).abs() < 20.0 && gone.borrow()[n].is_infinite();
                match near {
                    true => gone.borrow_mut()[n] = t,
                    false => wrong += 1,
                }
            },
        );
        let hit = gone.borrow().iter().filter(|g| g.is_finite()).count();
        assert!(
            hit >= 19 && wrong == 0,
            "{hit} kena, {wrong} salah, {} klik",
            run.hits
        );
        // From appearing until being clicked.
        let first = gone.borrow()[3] - 1800.0;
        assert!(first < 110.0, "{first} ms");
    }

    #[test]
    fn a_timing_bar_is_stopped_in_the_green() {
        // Golf ball or billiard power: an indicator going back and forth, press space exactly in
        // the middle.
        let place = |t: f64| 500.0 + 430.0 * (t / 420.0).sin();
        let mut at = vec![];
        play(
            Reflex {
                zone: Some([485.0, 0.0, 515.0, 1000.0]),
                keys: "space".into(),
                every: 500,
                ..rule("white", Do::Press)
            },
            9000.0,
            |t| {
                let mut c = Canvas::new([30, 34, 40]);
                // The window title is also white, and much larger.
                for k in 0..60 {
                    c.dot([f64::from(k) * 17.0, 20.0], 6.0, [250, 250, 250]);
                }
                c.dot([place(t), 500.0], 6.0, [255, 255, 255]);
                c
            },
            |t, m| {
                assert_eq!(m, Move::Press("space".into()));
                at.push((place(t) - 500.0).abs());
            },
        );
        assert!(at.len() >= 5 && at.iter().all(|d| *d < 16.0), "{at:?}");
    }

    /// A bouncing ball approaches a player who also moves around. It jumps only when the ball is
    /// near.
    #[test]
    fn a_jump_happens_only_when_the_ball_is_close() {
        let ball = |t: f64| [500.0 + 380.0 * (t / 700.0).sin(), 420.0];
        let me = |t: f64| [640.0 + 60.0 * (t / 1900.0).sin(), 470.0];
        let mut at = vec![];
        play(
            Reflex {
                me: "#2864ff".into(),
                near: 110.0,
                keys: "up".into(),
                every: 400,
                ..rule("#ff9620", Do::Press)
            },
            12000.0,
            |t| {
                let mut c = Canvas::new([30, 34, 40]);
                c.dot(me(t), 14.0, [40, 100, 255]);
                c.dot(ball(t), 9.0, [255, 150, 32]);
                c
            },
            |t, _| at.push((ball(t)[0] - me(t)[0]).hypot(50.0)),
        );
        assert!(at.len() >= 4 && at.iter().all(|d| *d < 150.0), "{at:.0?}");
        let first = Canvas::new([0, 0, 0]);
        let bad = Reflex {
            near: 90.0,
            keys: "up".into(),
            ..rule("#ff9620", Do::Press)
        };
        assert!(Runner::new(bad, &first.frame()).is_err());
    }

    /// Chasing the ball while kicking when the ball is near. One key does not hold back the other.
    #[test]
    fn two_rules_run_at_the_same_time() {
        let ball = |t: f64| [500.0 + 330.0 * (t / 1500.0).sin(), 600.0];
        let me = std::cell::Cell::new(200.0);
        let keys = std::cell::RefCell::new(std::collections::BTreeSet::new());
        let rule = Reflex {
            me: "#2864ff".into(),
            arrows: vec!["left".into(), "right".into()],
            also: vec![Reflex {
                me: "#2864ff".into(),
                near: 90.0,
                keys: "x".into(),
                down: 200,
                every: 500,
                ..rule("#ff9620", Do::Press)
            }],
            ..rule("#ff9620", Do::Steer)
        };
        let scene = |t: f64| {
            let mut c = Canvas::new([30, 34, 40]);
            c.dot([me.get(), 640.0], 16.0, [40, 100, 255]);
            c.dot(ball(t), 9.0, [255, 150, 32]);
            c
        };
        let mut band = Band::new(&rule, &scene(0.0).frame()).unwrap();
        let (mut kicks, mut far, mut held) = (0, 0, 0.0);
        let mut t = 0.0;
        while t < 9000.0 {
            let c = scene(t - 20.0);
            for d in band.step(&c.frame(), t, 20.0, 20.0, true) {
                if let Deed::Key(k, down) = d {
                    if k == "x" && down {
                        kicks += 1;
                        far += i32::from((me.get() - ball(t)[0]).abs() > 130.0);
                    }
                    match down {
                        true => keys.borrow_mut().insert(k),
                        false => keys.borrow_mut().remove(&k),
                    };
                }
            }
            let has = |k: &str| keys.borrow().contains(k);
            let way = f64::from(i32::from(has("right")) - i32::from(has("left")));
            me.set((me.get() + way * TICK * 0.45).clamp(20.0, 980.0));
            held += if has("x") { TICK } else { 0.0 };
            t += TICK;
        }
        assert!(kicks >= 6 && far == 0, "{kicks} tendangan, {far} kejauhan");
        assert!((held / f64::from(kicks) - 200.0).abs() < 60.0, "{held}");
        assert!((me.get() - ball(t)[0]).abs() < 90.0);
        let told = band.told(9.0);
        assert!(
            told.contains("steering ") && !told.contains("too rarely"),
            "{told}"
        );
    }

    /// Cacti of the same color as the ground line and its specks. It jumps exactly once per cactus,
    /// and stays accurate as the running gets faster.
    #[test]
    fn a_runner_jumps_each_cactus_once() {
        // Cactus position: it starts from the right every 1.5 seconds, and gets faster over time.
        let speed = |t: f64| 0.30 + t / 1000.0 * 0.012;
        let gone = |t: f64| 0.30 * t + t * t / 2000.0 * 0.012;
        let start: Vec<f64> = (1..14).map(|k| k as f64 * 1500.0).collect();
        let place = |k: usize, t: f64| 1000.0 - (gone(t) - gone(start[k]));
        let jump = std::cell::Cell::new(f64::MIN);
        let mut at = vec![];
        play(
            Reflex {
                zone: Some([200.0, 500.0, 240.0, 800.0]),
                keys: "space".into(),
                lead: 220.0,
                ..rule("#535353", Do::Press)
            },
            20_000.0,
            |t| {
                let mut c = Canvas::new([247, 247, 247]);
                for k in 0..200 {
                    c.dot([k as f64 * 5.0, 750.0], 1.6, [83, 83, 83]);
                }
                for k in 0..60 {
                    let x = (k as f64 * 53.0 - gone(t)).rem_euclid(1000.0);
                    c.dot([x, 775.0], 1.3, [83, 83, 83]);
                }
                // The player is the same color too, and jumps after each press.
                let up = (t - jump.get()) / 520.0;
                let high = if (0.0..1.0).contains(&up) {
                    170.0 * (up * 3.14).sin()
                } else {
                    0.0
                };
                for y in 0..7 {
                    c.dot([222.0, 744.0 - high - y as f64 * 9.0], 6.0, [83, 83, 83]);
                }
                for (k, s) in start.iter().enumerate() {
                    if t >= *s && place(k, t) > 0.0 {
                        for y in 0..6 {
                            c.dot([place(k, t), 744.0 - y as f64 * 12.0], 4.0, [83, 83, 83]);
                        }
                    }
                }
                c
            },
            |t, _| {
                jump.set(t);
                // How much longer until the nearest cactus reaches the player at 220.
                let next = (0..start.len()).filter(|k| t >= start[*k] && place(*k, t) > 150.0);
                let near = next
                    .map(|k| (place(k, t) - 220.0) / speed(t))
                    .fold(9e9, f64::min);
                at.push(near);
            },
        );
        // Before the first cactus is visible, a speck on the ground can still cause a false start
        // once or twice.
        let real: Vec<f64> = at.iter().copied().filter(|m| *m < 1200.0).collect();
        let good = real.iter().filter(|m| (120.0..330.0).contains(*m)).count();
        assert!(good >= 9 && real.len() <= good + 3, "{good} pas: {at:.0?}");
    }

    /// The point indicates a small ball. A much larger board of the same color is not what is
    /// meant.
    #[test]
    fn a_pointed_target_is_the_one_at_that_spot() {
        let ball = |t: f64| [300.0 + t * 0.05, 700.0];
        let mut hits = 0;
        play(
            Reflex {
                zone: Some([400.0, 600.0, 480.0, 800.0]),
                spot: Some([10.0, 10.0]),
                ..rule("300,700", Do::Tap)
            },
            6000.0,
            |t| {
                let mut c = Canvas::new([30, 34, 40]);
                for k in 0..12 {
                    c.dot(
                        [
                            700.0 + f64::from(k) * 12.0,
                            200.0 + 10.0 * (t / 200.0).sin(),
                        ],
                        16.0,
                        [255, 150, 32],
                    );
                }
                c.dot(ball(t), 9.0, [255, 150, 32]);
                c
            },
            |_, _| hits += 1,
        );
        // It passes slowly, so it is pressed several times while inside.
        assert!((1..=5).contains(&hits), "{hits}");
    }

    #[test]
    fn a_paddle_keeps_up_with_the_ball() {
        // Badminton or pong: the ball bounces, and the player is sometimes slower than the ball.
        let paddle = std::cell::Cell::new(500.0f64);
        let held = std::cell::RefCell::new(VecDeque::<(f64, Vec<String>)>::new());
        let ball = |t: f64| {
            let x = (t * 0.31) % 1800.0;
            let y = (t * 0.5) % 1600.0;
            [
                50.0 + if x > 900.0 { 1800.0 - x } else { x },
                80.0 + if y > 800.0 { 1600.0 - y } else { y },
            ]
        };
        let (mut met, mut missed, mut was) = (0, 0, 0.0);
        let mut before = 0.0;
        let run = play(
            Reflex {
                me: "#2f5bff".into(),
                arrows: vec!["left".into(), "right".into()],
                ..rule("#f03c32", Do::Steer)
            },
            50_000.0,
            |t| {
                // A held key is only felt after its lag has passed.
                let mut h = held.borrow_mut();
                while h.len() > 1 && h[1].0 <= t {
                    h.pop_front();
                }
                let keys = h
                    .front()
                    .filter(|k| k.0 <= t)
                    .map(|k| k.1.clone())
                    .unwrap_or_default();
                // A skipped image does not make the toy stop.
                let step = 0.62 * (t - before).max(0.0);
                before = before.max(t);
                let d = if keys.contains(&"left".to_string()) {
                    -step
                } else if keys.contains(&"right".to_string()) {
                    step
                } else {
                    0.0
                };
                paddle.set((paddle.get() + d).clamp(60.0, 940.0));
                let b = ball(t);
                // The ball reaches the bottom.
                if was < 860.0 && b[1] >= 860.0 {
                    match (b[0] - paddle.get()).abs() < 55.0 {
                        true => met += 1,
                        false => missed += 1,
                    }
                }
                was = b[1];
                let mut c = Canvas::new([20, 60, 40]);
                c.dot(b, 7.0, RED);
                for k in -4..=4 {
                    c.dot(
                        [paddle.get() + f64::from(k) * 11.0, 930.0],
                        6.0,
                        [47, 91, 255],
                    );
                }
                c
            },
            |t, m| {
                let Move::Hold(k) = m else { panic!() };
                held.borrow_mut().push_back((t, k));
            },
        );
        assert!(met >= 14 && missed <= 1, "{met} kena, {missed} lolos");
        let lag = run.lag().expect("telatnya keukur");
        // Drawing takes 26 ms, plus the hand 14 to 28.
        assert!((lag - 42.0).abs() < 16.0, "{lag}");
    }

    #[test]
    fn a_target_can_be_pointed_at_instead_of_described() {
        let mut c = Canvas::new(SKY);
        c.dot([300.0, 400.0], 12.0, [120, 40, 160]);
        c.dot([700.0, 600.0], 12.0, RED);
        let mut f = Finder::new("300,400", &c.frame()).unwrap();
        let b = f.find(&c.frame(), None);
        assert_eq!(b.len(), 1);
        assert!(
            (b[0].at[0] - 300.0).abs() < 4.0 && (b[0].at[1] - 400.0).abs() < 6.0,
            "{b:?}"
        );
        assert!(Finder::new("bola", &c.frame()).is_err());
        assert_eq!(color("merah"), color("#FF3B30"));
        // An incomplete one is rejected with a reason, not run blindly.
        assert!(Runner::new(rule("red", Do::Press), &c.frame()).is_err());
        assert!(Runner::new(rule("red", Do::Steer), &c.frame()).is_err());
    }

    #[test]
    fn only_what_moves_is_seen() {
        let place = |t: f64| [100.0 + t * 0.4, 500.0];
        let mut seen = vec![];
        play(
            Reflex {
                every: 0,
                ..rule("moving", Do::Follow)
            },
            1500.0,
            |t| {
                let mut c = Canvas::new(SKY);
                // A larger still object is ignored.
                c.dot([700.0, 200.0], 30.0, RED);
                c.dot(place(t), 8.0, [250, 250, 250]);
                c
            },
            |t, m| {
                let Move::Go(p) = m else { panic!() };
                seen.push((p[0] - place(t)[0]).abs());
            },
        );
        seen.sort_by(f64::total_cmp);
        assert!(
            seen.len() > 60 && seen[seen.len() / 2] < 25.0,
            "{} {:?}",
            seen.len(),
            seen.get(seen.len() / 2)
        );
    }
}

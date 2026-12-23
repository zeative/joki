//! Run and jump: obstacles come from the right, the player stays in place and jumps over them.
//!
//! The model only needs to point at the player and the key. The duration and height of the jump are
//! measured from the jump itself, the obstacle speed from image to image, and the key press is
//! timed so the obstacle passes just as the player is at the peak. If it loses, it starts again
//! right away.

use crate::reflex::{apart, Frame, Point, Zone};
use std::collections::VecDeque;

/// The color difference that already counts as an object, not background.
const STANDS_OUT: i32 = 32;
/// Nothing moving for this long means the game has stopped.
const STILL: f64 = 1000.0;
/// A round this long is worth looking at the result first.
const GOOD: f64 = 26_000.0;

/// The player's box when standing, in image pixels. The end bound is not included.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Body {
    x0: usize,
    x1: usize,
    top: usize,
    feet: usize,
}

impl Body {
    fn wide(&self) -> f64 {
        (self.x1 - self.x0) as f64
    }
    fn tall(&self) -> f64 {
        (self.feet - self.top) as f64
    }
}

/// The jump, measured from the key press until it shows in the image.
#[derive(Clone, Copy, Debug)]
struct Leap {
    /// How long the key is held.
    hold: f64,
    /// When it is at the peak, how long it is in the air, and how high.
    mid: f64,
    span: f64,
    peak: f64,
    known: u32,
}

/// One approaching obstacle.
#[derive(Clone, Debug)]
struct Thing {
    /// The position of its front edge.
    path: VecDeque<(f64, f64)>,
    wide: f64,
    tall: f64,
    jumped: bool,
}

impl Thing {
    /// Its speed toward the player, in pixels per millisecond.
    fn speed(&self) -> Option<f64> {
        let n = self.path.len() as f64;
        let (first, last) = (self.path.front()?, self.path.back()?);
        if self.path.len() < 5 || last.0 - first.0 < 70.0 {
            return None;
        }
        let mt = self.path.iter().map(|p| p.0).sum::<f64>() / n;
        let mx = self.path.iter().map(|p| p.1).sum::<f64>() / n;
        let up: f64 = self.path.iter().map(|p| (p.0 - mt) * (p.1 - mx)).sum();
        let down: f64 = self.path.iter().map(|p| (p.0 - mt).powi(2)).sum();
        Some(-up / down)
    }

    /// Its front position at time `t`.
    fn front(&self, t: f64, v: f64) -> f64 {
        let n = self.path.len() as f64;
        self.path.iter().map(|p| p.1 - v * (t - p.0)).sum::<f64>() / n
    }
}

/// When to press, when the obstacle arrives and finishes passing, and which jump to use.
#[derive(Clone, Copy, Debug)]
struct Plan {
    at: f64,
    meet: f64,
    until: f64,
    kind: usize,
}

pub struct Dodger {
    hint: Point,
    area: Option<Zone>,
    /// The maximum duration, and how many rounds.
    most: f64,
    times: u32,
    body: Option<Body>,
    /// It is certain that this is the box when standing, not floating or hitting. Before it is
    /// certain, it is checked since when the box has stayed the same.
    sure: bool,
    stood: Option<(f64, Body)>,
    checked: f64,
    /// The full jump and the short jump. The short one is for tightly spaced obstacles.
    leaps: [Leap; 2],
    sizes: [Vec<[f64; 3]>; 2],
    /// What it is doing now, and when it can jump again.
    kind: usize,
    free: f64,
    tried: [u32; 2],
    things: Vec<Thing>,
    /// The tallest obstacle that has passed. One much shorter is usually just a bump, unless it was
    /// lost because of that.
    big: f64,
    small_hurts: bool,
    /// The speed of all obstacles.
    flow: Option<f64>,
    /// In the air since being pressed at this time, and the trace of its rise.
    air: Option<f64>,
    rise: Vec<(f64, f64)>,
    top: f64,
    pressed: f64,
    old: Vec<[i32; 3]>,
    /// When something last moved, and when this round started.
    moved: f64,
    begun: Option<f64>,
    /// Presses to start that have had no result yet, the screen before that, and whether it changed
    /// afterward.
    knocks: u32,
    whole: Vec<[i32; 3]>,
    stirred: bool,
    pub rounds: Vec<f64>,
    pub jumps: u32,
    pub seen: u32,
    over: bool,
    lost: bool,
}

impl Dodger {
    pub fn new(me: Point, area: Option<Zone>, ms: f64, times: u32, hold: f64) -> Self {
        let leap = |hold: f64, mid: f64| Leap {
            hold,
            mid,
            span: (mid - 60.0) * 2.0,
            peak: 0.0,
            known: 0,
        };
        Self {
            hint: me,
            area,
            most: ms,
            times,
            body: None,
            sure: false,
            stood: None,
            checked: f64::NEG_INFINITY,
            leaps: [leap(hold.max(120.0), 340.0), leap(70.0, 280.0)],
            sizes: [vec![], vec![]],
            kind: 0,
            free: f64::NEG_INFINITY,
            tried: [0; 2],
            things: vec![],
            big: 0.0,
            small_hurts: false,
            flow: None,
            air: None,
            rise: vec![],
            top: 0.0,
            pressed: f64::NEG_INFINITY,
            old: vec![],
            moved: f64::NEG_INFINITY,
            begun: None,
            knocks: 0,
            whole: vec![],
            stirred: false,
            rounds: vec![],
            jumps: 0,
            seen: 0,
            over: false,
            lost: false,
        }
    }

    pub fn finished(&self) -> bool {
        self.over
    }

    /// The result, to be reported.
    pub fn told(&self, t: f64) -> String {
        if self.lost {
            return "could not make out your player at `me`: give the spot in the middle of it"
                .into();
        }
        let mut each: Vec<String> = self
            .rounds
            .iter()
            .map(|r| format!("{:.0} s", r / 1000.0))
            .collect();
        if let Some(b) = self.begun.filter(|_| !self.over) {
            each.push(format!("{:.0} s and still running", (t - b) / 1000.0));
        }
        if each.is_empty() && self.stirred {
            return "the key changed the screen, but your player is no longer at `me`: look at \
                    the picture now and give its new spot"
                .into();
        }
        if each.is_empty() {
            return "nothing on the screen reacted to the key: start the game first".into();
        }
        let mut s = format!(
            "{} rounds, one after another, lasting {}; {} jumps",
            each.len(),
            each.join(", "),
            self.jumps
        );
        if self.leaps[0].known > 0 {
            s += &format!(", each {:.0} ms in the air", self.leaps[0].span);
        }
        s
    }

    /// Look and decide. The return value: delayed by how many milliseconds, then how long the key
    /// is held.
    pub fn step(&mut self, f: &Frame, t: f64, age: f64, new: bool) -> Option<(f64, f64)> {
        if self.over {
            return None;
        }
        if new {
            self.look(f, t - age);
        }
        if self.lost {
            self.over = true;
            return None;
        }
        // The game has stopped: not started yet, or just lost.
        if self.moved < 0.0 && t < 400.0 {
            return None;
        }
        if t - self.moved > STILL {
            return self.knock(t);
        }
        self.begun.get_or_insert(self.moved);
        // One that has never been measured waits until it truly lands.
        let guessing = self.air.is_some() && self.leaps[self.kind].known == 0;
        if t < self.free || !self.sure || guessing {
            return None;
        }
        let plan = self.plan();
        // The two jumps are measured first while the track is still empty.
        for kind in 0..2 {
            let l = self.leaps[kind];
            let clear = plan.is_none_or(|p| p.meet - t > l.span * 1.7);
            if l.known == 0 && self.tried[kind] < 3 && clear && self.air.is_none() {
                self.tried[kind] += 1;
                return Some(self.press(t, 0.0, kind));
            }
        }
        let plan = plan?;
        if plan.at - t > 7.0 {
            return None;
        }
        for i in 0..self.things.len() {
            if self.meets(i).is_some_and(|m| m.0 <= plan.until + 1.0) {
                self.things[i].jumped = true;
            }
        }
        self.jumps += 1;
        Some(self.press(t, (plan.at - t).max(0.0), plan.kind))
    }

    fn press(&mut self, t: f64, nap: f64, kind: usize) -> (f64, f64) {
        // Jump again right away: the previous landing has not been visible yet.
        if self.air.is_some() && self.sure {
            self.learn(self.rise.iter().map(|r| r.1).fold(0.0, f64::max));
        }
        self.kind = kind;
        self.free = t + nap + self.leaps[kind].span + 16.0;
        self.pressed = t + nap;
        self.air = Some(t + nap);
        self.rise.clear();
        self.top = self.body.map_or(0.0, |b| b.top as f64);
        (nap, self.leaps[kind].hold)
    }

    /// Start, or start again after losing.
    fn knock(&mut self, t: f64) -> Option<(f64, f64)> {
        if let Some(b) = self.begun.take() {
            let lasted = self.moved - b;
            if lasted > 1500.0 {
                self.rounds.push(lasted);
                self.knocks = 0;
            }
            let at = |i: &usize| {
                let (v, b) = (self.flow.unwrap_or(0.0), self.body);
                let front = self.things[*i].front(self.moved, v);
                b.is_some_and(|b| front < b.x1 as f64 && front + self.things[*i].wide > b.x0 as f64)
            };
            let mut hit = (0..self.things.len()).filter(at).peekable();
            self.small_hurts |= hit.peek().is_some() && hit.all(|i| self.is_small(i));
            self.things.clear();
            self.air = None;
            // After hitting, the player may be floating or stuck to the obstacle.
            (self.sure, self.stood) = (false, None);
            let enough = self.times > 0 && self.rounds.len() >= self.times as usize;
            if enough || lasted > GOOD || t + 6000.0 > self.most {
                self.over = true;
                return None;
            }
        }
        if t - self.pressed < 1400.0 {
            return None;
        }
        if self.knocks >= 4 {
            self.over = true;
            return None;
        }
        self.knocks += 1;
        Some(self.press(t, 0.0, 0))
    }

    /// When the obstacle starts and finishes passing at the player's place, and how tall it is.
    fn meets(&self, i: usize) -> Option<(f64, f64, f64)> {
        let (b, th) = (self.body?, &self.things[i]);
        let own = th.speed();
        let v = match (own, self.flow) {
            // Its own measurement that is still short is not yet as accurate as the speed of
            // everything.
            (Some(o), Some(f)) if (o / f - 1.0).abs() < 0.12 => f * 0.5 + o * 0.5,
            (Some(o), _) => o,
            (None, Some(f)) if th.path.len() >= 3 => f,
            _ => return None,
        };
        if v < 0.03 {
            return None;
        }
        let last = th.path.back()?.0;
        let begin = last + (th.front(last, v) - b.x1 as f64) / v;
        Some((begin, begin + (th.wide + b.wide()) / v, th.tall))
    }

    fn is_small(&self, i: usize) -> bool {
        !self.small_hurts && self.things[i].tall < self.big * 0.45
    }

    /// The next jump. Several obstacles ahead are computed together, and each jump is tried as full
    /// or short. The one chosen has the most spare time across all of them.
    fn plan(&self) -> Option<Plan> {
        let b = self.body?;
        let mut all: Vec<(f64, f64, f64)> = (0..self.things.len())
            .filter(|i| !self.things[*i].jumped && !self.is_small(*i))
            .filter_map(|i| self.meets(i))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The earliest and latest press that still passes over it.
        let room = |m: &(f64, f64, f64), kind: usize| {
            let l = &self.leaps[kind];
            let peak = match l.known {
                0 => b.tall() * 2.0,
                _ => l.peak,
            };
            let need = (m.2 + b.tall() * 0.03) / peak;
            if need > 0.96 {
                return None;
            }
            let half = l.span * 0.5 * (1.0 - need).sqrt();
            // The edge of the image is usually empty, so what it hits is slightly narrower.
            let thin = (m.1 - m.0) * 0.08;
            Some((m.1 - thin - l.mid - half, m.0 + thin - l.mid + half))
        };
        let mut jumps: Vec<(f64, f64, f64)> = vec![];
        for m in all {
            // Tight ones are jumped together, if it really fits.
            if let Some(one) = jumps.last_mut() {
                let both = (one.0, m.1, one.2.max(m.2));
                let fits = room(&both, 0).is_some_and(|(lo, hi)| lo < hi);
                if m.0 - one.1 < self.leaps[0].span * 0.45 && fits {
                    *one = both;
                    continue;
                }
            }
            jumps.push(m);
        }
        jumps.truncate(4);
        let one = *jumps.first()?;
        let mut best: Option<(f64, Plan)> = None;
        for way in 0..1usize << jumps.len() {
            let kind = |i: usize| (way >> i) & 1;
            if self.leaps[1].known == 0 && way > 0 {
                break;
            }
            let rooms: Option<Vec<(f64, f64)>> =
                (0..jumps.len()).map(|i| room(&jumps[i], kind(i))).collect();
            let Some(mut rooms) = rooms else { continue };
            // From the last one: it must have landed before the next one is too late.
            let ideal = |r: (f64, f64)| (r.0 + r.1) / 2.0;
            let mids: Vec<f64> = rooms.iter().map(|r| ideal(*r)).collect();
            for i in (0..jumps.len() - 1).rev() {
                rooms[i].1 = rooms[i]
                    .1
                    .min(rooms[i + 1].1 - self.leaps[kind(i)].span - 16.0);
            }
            let (mut from, mut spare, mut first) = (self.free, f64::INFINITY, 0.0);
            for (i, (lo, hi)) in rooms.iter().enumerate() {
                let (lo, hi) = (lo.max(from), *hi);
                let slack = ((hi - lo) / 2.0).clamp(0.0, 45.0);
                let at = mids[i].min(hi - slack).max(lo + slack);
                // Far ones are not certain, so the computation is lighter.
                let left = (at - lo).min(hi - at).min(45.0) + i as f64 * 6.0;
                spare = spare.min(left);
                if i == 0 {
                    first = at;
                }
                from = at + self.leaps[kind(i)].span + 16.0;
            }
            // Equally roomy: the full jump, because it is higher.
            spare -= kind(0) as f64 * 4.0;
            if best.as_ref().is_none_or(|o| spare > o.0 + 0.5) {
                let plan = Plan {
                    at: first,
                    meet: one.0,
                    until: one.1,
                    kind: kind(0),
                };
                best = Some((spare, plan));
            }
        }
        // Too tall for both: still jumped as best it can.
        let l = &self.leaps[0];
        Some(best.map_or(
            Plan {
                at: (one.0 + one.1) / 2.0 - l.mid,
                meet: one.0,
                until: one.1,
                kind: 0,
            },
            |b| b.1,
        ))
    }

    /// One new image: where the player is, where the obstacles are, and whether anything is moving.
    fn look(&mut self, f: &Frame, t: f64) {
        if !self.sure && t - self.checked > 60.0 {
            self.checked = t;
            self.stand(f, t);
        }
        let Some(b) = self.body else {
            self.lost = true;
            return;
        };
        // Some games move or enlarge as soon as they start.
        if self.rounds.is_empty() && self.begun.is_none() {
            let step = (f.w / 60).max(1);
            let all = (0..f.h).step_by(step);
            let now: Vec<[i32; 3]> = all
                .flat_map(|y| (0..f.w).step_by(step).map(move |x| f.at(x, y)))
                .collect();
            if self.knocks == 0 {
                self.whole = now;
            } else if now.len() == self.whole.len() {
                let new = now.iter().zip(&self.whole);
                let new = new.filter(|(a, b)| apart(**a, **b) > STANDS_OUT).count();
                self.stirred |= new * 100 > now.len() * 2;
            }
        }
        let (x0, x1) = match self.area {
            Some(a) => span(a[0], a[2], f.w),
            None => (0, f.w),
        };
        let up = (b.tall() * 4.0) as usize;
        let (y0, y1) = (b.top.saturating_sub(up), (b.feet + 4).min(f.h));
        let back = backdrop(f, &b, y0, y1);
        let solid = |x: usize, y: usize| apart(f.at(x, y), back[y - y0]) > STANDS_OUT;

        // Whether anything is moving in its path or not.
        let mut now = Vec::with_capacity(4096);
        // Only around the player: ads at the page edge keep moving even after losing.
        let wide = b.x1 - b.x0;
        let (m0, m1) = (b.x0.saturating_sub(wide).max(x0), (b.x1 + wide * 7).min(x1));
        for y in (b.top.saturating_sub(b.feet - b.top)..y1).step_by(2) {
            now.extend((m0..m1).step_by(3).map(|x| f.at(x, y)));
        }
        let same = now.len() == self.old.len();
        let changed = now
            .iter()
            .zip(&self.old)
            .filter(|(a, b)| apart(**a, **b) > 24);
        if same && changed.count() >= 4 {
            self.moved = t;
        }
        self.old = now;

        self.climb(&b, t, y0, &solid);

        // Obstacles: columns whose contents are tall enough above the ground, with adjacent ones
        // grouped together.
        let (low, gap) = (b.tall() * 0.25, (b.wide() * 0.4).max(2.0) as usize);
        let mut groups: Vec<(usize, usize, f64)> = vec![];
        for x in (b.x1 + 2).max(x0)..x1 {
            let mut hit = (b.top..b.feet).filter(|y| solid(x, *y));
            let Some(top) = hit.next() else { continue };
            let tall = (b.feet - top) as f64;
            if tall < low || hit.next().is_none() {
                continue;
            }
            match groups.last_mut() {
                Some(g) if x - g.1 <= gap => {
                    g.1 = x;
                    g.2 = g.2.max(tall);
                }
                _ => groups.push((x, x, tall)),
            }
        }
        groups.retain(|g| (g.1 - g.0 + 1) as f64 >= (b.wide() * 0.08).max(2.0));
        self.follow(&b, t, &groups);
    }

    /// Find the player's box until it is certain: the same for a quarter of a second while the game
    /// is running.
    fn stand(&mut self, f: &Frame, t: f64) {
        let Some(b) = find_body(f, self.hint, self.area) else {
            return;
        };
        let near = |a: usize, b: usize, d: usize| a.abs_diff(b) <= d;
        let same = |o: &Body| {
            near(o.top, b.top, 2)
                && near(o.feet, b.feet, 3)
                && near(o.x0, b.x0, 5)
                && near(o.x1, b.x1, 5)
        };
        match self.stood.filter(|s| same(&s.1)) {
            None => self.stood = Some((t, b)),
            Some((since, _)) if self.begun.is_some() && t - since > 240.0 => self.sure = true,
            _ => {}
        }
        if self.sure || self.body.is_none() || self.begun.is_none() {
            self.body = Some(b);
        }
    }

    fn follow(&mut self, b: &Body, t: f64, groups: &[(usize, usize, f64)]) {
        let guess = self.flow.unwrap_or(0.0);
        let near = (b.wide() * 0.6).max(10.0);
        let mut taken = vec![false; self.things.len()];
        for g in groups {
            let x = g.0 as f64;
            // One whose front has already reached the player is cut off, so its position is not
            // trusted.
            let whole = x > b.x1 as f64 + 3.0;
            let best = (0..self.things.len())
                .filter(|i| !taken[*i])
                .map(|i| {
                    let th = &self.things[i];
                    let v = th.speed().unwrap_or(guess);
                    let from = th.path.back().map_or(x, |p| p.1 - v * (t - p.0));
                    (i, (from - x).abs())
                })
                .filter(|(_, d)| *d < near)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                Some((i, _)) => {
                    taken[i] = true;
                    if whole {
                        let th = &mut self.things[i];
                        th.path.push_back((t, x));
                        while th.path.len() > 16 {
                            th.path.pop_front();
                        }
                        (th.wide, th.tall) = ((g.1 - g.0 + 1) as f64, g.2);
                    }
                }
                None if whole => {
                    self.things.push(Thing {
                        path: VecDeque::from([(t, x)]),
                        wide: (g.1 - g.0 + 1) as f64,
                        tall: g.2,
                        jumped: false,
                    });
                    taken.push(true);
                }
                None => {}
            }
        }
        let known: Vec<f64> = self.things.iter().filter_map(Thing::speed).collect();
        let quick = known.iter().copied().filter(|v| *v > 0.05);
        for v in quick {
            self.flow = Some(self.flow.map_or(v, |f| f + (v - f) * 0.06));
        }
        for th in &self.things {
            if th.speed().is_some_and(|v| v > 0.05) {
                self.big = self.big.max(th.tall);
            }
        }
        if known.iter().any(|v| *v > 0.05) {
            self.seen += 1;
        }
        let flow = self.flow.unwrap_or(0.0);
        // Those that have passed, and those that disappeared before arriving, are forgotten.
        self.things.retain(|th| {
            let Some((when, x)) = th.path.back().copied() else {
                return false;
            };
            let v = th.speed().unwrap_or(flow);
            let front = x - v * (t - when);
            let gone = front + th.wide < b.x0 as f64;
            let hidden = front > b.x1 as f64 + 8.0 && t - when > 260.0;
            !gone && !hidden
        });
    }

    /// Follow the player's own rise and fall after the press.
    fn climb(&mut self, b: &Body, t: f64, y0: usize, solid: &impl Fn(usize, usize) -> bool) {
        let Some(from) = self.air.filter(|a| t >= *a) else {
            return;
        };
        // Pieces with content in the player's column, from top to bottom.
        let least = ((b.x1 - b.x0) / 7).max(2);
        let mut runs: Vec<(usize, usize)> = vec![];
        for y in y0..b.feet {
            if (b.x0..b.x1).filter(|x| solid(*x, y)).count() < least {
                continue;
            }
            match runs.last_mut() {
                Some(r) if y - r.1 <= 2 => r.1 = y,
                _ => runs.push((y, y)),
            }
        }
        let big = |r: &&(usize, usize)| (r.1 - r.0 + 1) as f64 > b.tall() * 0.4;
        let mine = runs.iter().filter(big).min_by(|p, q| {
            let d = |r: &(usize, usize)| (r.0 as f64 - self.top).abs();
            d(p).total_cmp(&d(q))
        });
        if let Some(r) = mine {
            self.top = r.0 as f64;
            self.rise.push((t - from, b.top as f64 - self.top));
        }
        let most = self.rise.iter().map(|r| r.1).fold(0.0, f64::max);
        let landed = most > b.tall() * 0.35
            && self.rise.last().is_some_and(|r| r.1 < most * 0.12)
            && self.rise.iter().any(|r| r.1 >= most);
        if landed {
            self.air = None;
            // Departing and landing at the same place: the standing measurement is indeed correct.
            let level = self.rise.first().is_some_and(|r| r.1.abs() < 4.0);
            self.sure |= level && self.begun.is_some();
            if self.sure {
                self.learn(most);
            }
        } else if t - from > 2500.0 || (t - from > 700.0 && most < b.tall() * 0.2) {
            self.air = None;
        }
    }

    /// The jump is symmetric, so the peak is at the middle of the time between half rising and half
    /// falling.
    fn learn(&mut self, peak: f64) {
        let half = peak / 2.0;
        let cross = |a: &(f64, f64), b: &(f64, f64)| a.0 + (half - a.1) / (b.1 - a.1) * (b.0 - a.0);
        let pairs = || self.rise.iter().zip(self.rise.iter().skip(1));
        let up = pairs().find(|(a, b)| a.1 < half && b.1 >= half);
        let down = pairs().rfind(|(a, b)| a.1 >= half && b.1 < half);
        let (Some(up), Some(down)) = (up, down) else {
            return;
        };
        let (up, down) = (cross(up.0, up.1), cross(down.0, down.1));
        let (mid, span) = ((up + down) / 2.0, (down - up) * std::f64::consts::SQRT_2);
        if self.rise.len() < 5 || !(140.0..1800.0).contains(&span) || mid < span * 0.35 {
            return;
        }
        // One or two measurements may be messed up, for example by merging with a cloud. The middle
        // one is used.
        let all = &mut self.sizes[self.kind];
        all.push([mid, span, peak]);
        if all.len() > 9 {
            all.remove(0);
        }
        let middle = |k: usize| {
            let mut one: Vec<f64> = all.iter().map(|s| s[k]).collect();
            one.sort_by(f64::total_cmp);
            (one[one.len() / 2] + one[(one.len() - 1) / 2]) / 2.0
        };
        let l = &mut self.leaps[self.kind];
        (l.mid, l.span, l.peak) = (middle(0), middle(1), middle(2));
        l.known += 1;
    }
}

fn span(a: f64, b: f64, all: usize) -> (usize, usize) {
    let to = |v: f64| ((v / 1000.0 * all as f64).round().max(0.0) as usize).min(all);
    (to(a.min(b)), to(a.max(b)))
}

/// The background color of each row around the player: the median, so the ground line and a layered
/// sky also count as background.
fn backdrop(f: &Frame, b: &Body, y0: usize, y1: usize) -> Vec<[i32; 3]> {
    let wide = b.x1 - b.x0;
    let (x0, x1) = (b.x0.saturating_sub(wide * 2), (b.x1 + wide * 9).min(f.w));
    (y0..y1).map(|y| middle(f, y, x0, x1)).collect()
}

fn middle(f: &Frame, y: usize, x0: usize, x1: usize) -> [i32; 3] {
    let mut each: [Vec<i32>; 3] = Default::default();
    for x in (x0..x1).step_by(3) {
        for (all, c) in each.iter_mut().zip(f.at(x, y)) {
            all.push(c);
        }
    }
    each.map(|mut all| {
        let n = all.len() / 2;
        match all.is_empty() {
            true => 0,
            false => *all.select_nth_unstable(n).1,
        }
    })
}

/// The player: the whole object closest to the pointed position.
fn find_body(f: &Frame, hint: Point, area: Option<Zone>) -> Option<Body> {
    let (ax0, ax1) = area.map_or((0, f.w), |a| span(a[0], a[2], f.w));
    let (ay0, ay1) = area.map_or((0, f.h), |a| span(a[1], a[3], f.h));
    let hx = (hint[0] / 1000.0 * f.w as f64) as usize;
    let hy = (hint[1] / 1000.0 * f.h as f64) as usize;
    let (rx, ry) = (f.w / 10, f.h / 7);
    let (x0, x1) = (hx.saturating_sub(rx).max(ax0), (hx + rx).min(ax1));
    let (y0, y1) = (hy.saturating_sub(ry).max(ay0), (hy + ry).min(ay1));
    if x1 <= x0 + 8 || y1 <= y0 + 8 {
        return None;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let far = (x1 + f.w / 3).min(ax1);
    let back: Vec<[i32; 3]> = (y0..y1).map(|y| middle(f, y, x0, far)).collect();
    let mut hit: Vec<bool> = (0..w * h)
        .map(|i| apart(f.at(x0 + i % w, y0 + i / w), back[i / w]) > STANDS_OUT)
        .collect();
    let mut best: Option<(f64, Body)> = None;
    for start in 0..hit.len() {
        if !hit[start] {
            continue;
        }
        let (mut todo, mut all) = (vec![start], vec![]);
        hit[start] = false;
        while let Some(i) = todo.pop() {
            all.push(i);
            let (x, y) = ((i % w) as i64, (i / w) as i64);
            for (dx, dy) in (-2..=2).flat_map(|a| (-2..=2).map(move |b| (a, b))) {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if hit[j] {
                    hit[j] = false;
                    todo.push(j);
                }
            }
        }
        let Some(b) = outline(&all, w, h) else {
            continue;
        };
        // Specks on the ground and objects as wide as the screen are not the player.
        let (bw, bh) = (b.wide(), b.tall());
        if bw < 8.0 || bh < 8.0 || bw > f.w as f64 * 0.16 || bh > f.h as f64 * 0.26 {
            continue;
        }
        let b = Body {
            x0: b.x0 + x0,
            x1: b.x1 + x0,
            top: b.top + y0,
            feet: b.feet + y0,
        };
        let off = |p: usize, a: usize, z: usize| (a.saturating_sub(p)).max(p.saturating_sub(z));
        let far = (off(hx, b.x0, b.x1) as f64).hypot(off(hy, b.top, b.feet) as f64);
        if best.as_ref().is_none_or(|o| far < o.0) {
            best = Some((far, b));
        }
    }
    best.map(|b| b.1)
}

/// The object's box, without thin protrusions connected at its bottom edge, for example ground
/// specks.
fn outline(all: &[usize], w: usize, h: usize) -> Option<Body> {
    let (mut cols, mut rows) = (vec![0usize; w], vec![0usize; h]);
    for i in all {
        cols[i % w] += 1;
        rows[i / w] += 1;
    }
    let tall = rows.iter().filter(|r| **r > 0).count();
    let least = (tall / 6).max(1);
    let x0 = cols.iter().position(|c| *c > least)?;
    let x1 = cols.iter().rposition(|c| *c > least)? + 1;
    let least = ((x1 - x0) / 8).max(1);
    let top = rows.iter().position(|r| *r >= least)?;
    let feet = rows.iter().rposition(|r| *r >= least)? + 1;
    (x1 > x0 + 1 && feet > top + 1).then_some(Body { x0, x1, top, feet })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
        fn upto(&mut self, a: f64, b: f64) -> f64 {
            a + self.next() * (b - a)
        }
    }

    /// The Chrome dinosaur game, with numbers from the original code: 60 frames per second, getting
    /// faster over time, and starting again when the key is released after losing.
    struct Dino {
        rng: Rng,
        speed: f64,
        ran: f64,
        y: f64,
        vy: f64,
        air: bool,
        live: bool,
        crashed: Option<f64>,
        /// Position, width, height, distance from the ground, and distance to the next one.
        things: Vec<[f64; 5]>,
        scores: Vec<f64>,
        clock: f64,
        ground: f64,
        night: bool,
    }

    const FLOOR: f64 = 140.0;

    impl Dino {
        fn new(seed: u64) -> Self {
            Self {
                rng: Rng(seed | 1),
                speed: 6.0,
                ran: 0.0,
                y: 0.0,
                vy: 0.0,
                air: false,
                live: false,
                crashed: None,
                things: vec![],
                scores: vec![],
                clock: 0.0,
                ground: 0.0,
                night: false,
            }
        }
        fn key(&mut self, down: bool) {
            match (down, self.crashed) {
                (false, Some(at)) if self.clock - at > 750.0 => {
                    let rng = Rng(self.rng.0);
                    let (scores, clock) = (std::mem::take(&mut self.scores), self.clock);
                    *self = Self::new(1);
                    (self.rng, self.scores, self.clock, self.live) = (rng, scores, clock, true);
                }
                (true, None) if !self.air => {
                    self.live = true;
                    self.air = true;
                    self.vy = -10.0 - self.speed / 10.0;
                }
                (false, None) if self.air && self.y > 30.0 && self.vy < -5.0 => self.vy = -5.0,
                _ => {}
            }
        }
        fn tick(&mut self) {
            self.clock += 1000.0 / 60.0;
            if !self.live || self.crashed.is_some() {
                return;
            }
            self.ran += self.speed;
            self.ground += self.speed;
            self.speed = (self.speed + 0.001).min(13.0);
            self.night = self.ran * 0.025 > 700.0;
            if self.air {
                self.y -= self.vy.round();
                self.vy += 0.6;
                if self.y > 63.0 && self.vy < -5.0 {
                    self.vy = -5.0;
                }
                if self.y <= 0.0 {
                    (self.y, self.air) = (0.0, false);
                }
            }
            for th in &mut self.things {
                th[0] -= self.speed;
            }
            self.things.retain(|th| th[0] + th[1] > -10.0);
            let free = self
                .things
                .last()
                .is_none_or(|th| th[0] + th[1] + th[4] < 600.0);
            if self.ran > 1080.0 && free {
                // At most two of the same kind in a row.
                let alike = |a: f64| {
                    let last = self.things.iter().rev().take(2);
                    last.filter(|th| th[2] == a).count() == 2
                };
                let mut kind = self.rng.next();
                if alike(35.0) && kind < 0.45 {
                    kind = 0.5;
                } else if alike(50.0) && (0.45..0.9).contains(&kind) {
                    kind = 0.1;
                }
                let many = |r: &mut Rng, from: f64, s: f64| match s >= from {
                    true => (r.next() * 3.0).floor() + 1.0,
                    false => 1.0,
                };
                let (w, h, up, least) = if kind < 0.45 {
                    (
                        17.0 * many(&mut self.rng, 4.0, self.speed),
                        35.0,
                        0.0,
                        120.0,
                    )
                } else if kind < 0.9 || self.speed < 8.5 {
                    (
                        25.0 * many(&mut self.rng, 7.0, self.speed),
                        50.0,
                        0.0,
                        120.0,
                    )
                } else {
                    let up = [0.0, 25.0, 50.0][(self.rng.next() * 3.0) as usize];
                    (46.0, 40.0, up, 150.0)
                };
                let gap = (w * self.speed + least * 0.6).round();
                let gap = self.rng.upto(gap, gap * 1.5);
                self.things.push([600.0, w, h, up, gap]);
            }
            // The collision box is slightly smaller than the image, just like the original.
            let hit = self.things.iter().any(|th| {
                let across = th[0] + 3.0 < 50.0 + 38.0 && th[0] + th[1] - 3.0 > 50.0 + 8.0;
                across && self.y < th[3] + th[2] - 5.0 && self.y + 44.0 > th[3]
            });
            if hit {
                self.crashed = Some(self.clock);
                self.scores.push(self.ran * 0.025);
            }
        }
        /// Drawn at the size visible in the Chrome window, with the title and page margins.
        fn draw(&self, px: &mut [u8], w: usize) {
            let (dark, light) = match self.night {
                true => ([0xac; 3], [0x20; 3]),
                false => ([0x53; 3], [0xf7; 3]),
            };
            for (i, p) in px.chunks_exact_mut(4).enumerate() {
                let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
                let (cx, cy) = ((x - 130.0) / 0.68, (y - 200.0) / 0.68);
                let page = !(0.0..600.0).contains(&cx) || !(0.0..150.0).contains(&cy);
                let title = page && (300.0..420.0).contains(&x) && (60.0..80.0).contains(&y);
                let c = match (page, title) {
                    (true, true) => [0x30; 3],
                    (true, false) => [0xff; 3],
                    _ if self.at(cx, cy) => dark,
                    _ => light,
                };
                p[..3].copy_from_slice(&c);
            }
        }
        fn at(&self, x: f64, y: f64) -> bool {
            let up = FLOOR - y;
            // The body: head at the top right, tail at the left, legs at the bottom.
            let me = up - self.y;
            let (mx, body) = (x - 50.0, (0.0..47.0).contains(&me));
            let body = body
                && match me {
                    m if m > 30.0 => (22.0..44.0).contains(&mx),
                    m if m > 12.0 => (0.0..34.0).contains(&mx),
                    _ => (10.0..16.0).contains(&mx) || (22.0..28.0).contains(&mx),
                };
            let line = (12.0..13.5).contains(&up);
            let speck = (3.0..9.0).contains(&up) && ((x + self.ground) % 83.0) < 5.0;
            let bump = (13.0..17.0).contains(&up) && ((x + self.ground) % 341.0) < 14.0;
            let cloud = (95.0..108.0).contains(&up) && ((x + self.ground * 0.2) % 260.0) < 40.0;
            let score = (125.0..136.0).contains(&up) && x > 530.0 && (x as i64 / 4) % 2 == 0;
            let any = self.things.iter().any(|th| {
                let side = (x - th[0]).rem_euclid(if th[2] > 40.0 { 25.0 } else { 17.0 });
                (th[0]..th[0] + th[1]).contains(&x)
                    && (th[3]..th[3] + th[2]).contains(&up)
                    && (side > 1.5 || up < 20.0)
            });
            body || line || speck || bump || any || score || cloud
        }
    }

    /// Play without a brain: delayed images, delayed keys, and occasional stutters.
    fn play(seed: u64, ms: f64, me: Point, fps: f64) -> (Dino, Dodger) {
        let (w, h) = (720usize, 420usize);
        let mut game = Dino::new(seed);
        let mut dodger = Dodger::new(me, None, ms, 0, 200.0);
        let mut rng = Rng(seed.wrapping_mul(77) | 1);
        let mut px = vec![0u8; w * h * 4];
        let mut shots: VecDeque<(f64, Vec<u8>)> = VecDeque::new();
        let mut keys: Vec<(f64, bool)> = vec![];
        game.draw(&mut px, w);
        let mut now = (0.0, px.clone());
        let (mut t, mut due, mut first) = (0.0, 0.0, true);
        while t < ms && !dodger.finished() {
            while game.clock < t {
                game.tick();
                keys.retain(|k| {
                    let felt = k.0 <= game.clock;
                    if felt {
                        game.key(k.1);
                    }
                    !felt
                });
            }
            if t >= due {
                due = t + 1000.0 / fps + rng.upto(-3.0, 3.0) + f64::from(rng.next() < 0.02) * 60.0;
                game.draw(&mut px, w);
                shots.push_back((t, px.clone()));
            }
            // The image only arrives about 20 milliseconds after it is displayed.
            let mut new = std::mem::take(&mut first);
            while shots.front().is_some_and(|s| t - s.0 > 22.0) {
                now = shots.pop_front().unwrap();
                new = true;
            }
            let f = Frame {
                w,
                h,
                row: w * 4,
                px: &now.1,
            };
            if let Some((nap, hold)) = dodger.step(&f, t, t - now.0, new) {
                let at = t + nap + rng.upto(25.0, 40.0);
                keys.extend([(at, true), (at + hold, false)]);
            }
            t += rng.upto(4.0, 13.0);
        }
        if game.crashed.is_none() {
            game.scores.push(game.ran * 0.025);
        }
        (game, dodger)
    }

    #[test]
    fn the_dinosaur_gets_past_300() {
        let mut best = vec![];
        for seed in [11, 22, 33, 44, 55, 66] {
            // The point is estimated by the model, so it is never exact.
            let off = (seed % 5) as f64 * 6.0 - 12.0;
            let (game, dodger) = play(seed * 7919, 120_000.0, [264.0 + off, 666.0 - off], 52.0);
            println!("{seed}: {:?} | {}", game.scores, dodger.told(120_000.0));
            best.push(game.scores.iter().copied().fold(0.0, f64::max));
        }
        best.sort_by(f64::total_cmp);
        assert!(best[0] > 300.0, "{best:?}");
    }

    #[test]
    fn a_slow_screen_still_gets_far() {
        let (game, dodger) = play(4242, 120_000.0, [264.0, 660.0], 24.0);
        println!("{:?} | {}", game.scores, dodger.told(120_000.0));
        assert!(game.scores.iter().any(|s| *s > 300.0));
    }

    #[test]
    fn an_empty_spot_or_a_dead_key_is_reported() {
        let (_, dodger) = play(5, 20_000.0, [900.0, 100.0], 50.0);
        assert!(dodger.told(0.0).contains("could not make out"));
        let game = Dino::new(3);
        let mut px = vec![0u8; 720 * 420 * 4];
        game.draw(&mut px, 720);
        let f = Frame {
            w: 720,
            h: 420,
            row: 720 * 4,
            px: &px,
        };
        let mut dodger = Dodger::new([264.0, 666.0], None, 60_000.0, 0, 200.0);
        let mut presses = 0;
        for i in 0..4000 {
            let t = f64::from(i) * 10.0;
            presses += u32::from(dodger.step(&f, t, 0.0, i == 0).is_some());
        }
        assert!(dodger.finished() && presses == 4, "{presses}");
        assert!(dodger.told(0.0).contains("nothing on the screen reacted"));
    }

    /// As soon as it starts, the game is drawn somewhere else.
    #[test]
    fn a_player_that_moved_elsewhere_is_reported() {
        let game = Dino::new(3);
        let mut px = vec![0u8; 720 * 420 * 4];
        game.draw(&mut px, 720);
        // Everything shifts up by 120 pixels.
        let mut later = vec![0xff; px.len()];
        let gone = 120 * 720 * 4;
        later[..px.len() - gone].copy_from_slice(&px[gone..]);
        let mut dodger = Dodger::new([264.0, 666.0], None, 60_000.0, 0, 200.0);
        for i in 0..4000 {
            let t = f64::from(i) * 10.0;
            let f = Frame {
                w: 720,
                h: 420,
                row: 720 * 4,
                px: if t < 700.0 { &px } else { &later },
            };
            dodger.step(&f, t, 0.0, i % 2 == 0 && t < 900.0);
        }
        assert!(dodger.finished());
        let told = dodger.told(0.0);
        assert!(told.contains("no longer at `me`"), "{told}");
    }
}

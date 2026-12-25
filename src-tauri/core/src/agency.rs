//! Which one obeys my button? A baby learns to tell its own hand apart from the movement that
//! appears every time it wants to. It is the same here: after each press, which part starts moving,
//! compared with just before. That reveals which player is the user's own. If the numbers are not
//! confident enough, the image sequence is shown to the model: the human eye also looks at it that
//! way.

use crate::media::sheet;
use crate::picture::Picture;
use crate::reflex::Frame;
use std::collections::VecDeque;

const ACROSS: usize = 20;
const DOWN: usize = 14;
/// From the button being pressed until its effect becomes visible, and how wide the window is.
const LATE: f64 = 50.0;
const WIDE: f64 = 190.0;

type Map = [f32; ACROSS * DOWN];

#[derive(Default)]
pub struct Agency {
    frames: VecDeque<(f64, Picture)>,
    waiting: VecDeque<f64>,
    /// Movement after subtracting the earlier movement, per cell, and what share of the total it
    /// is.
    gains: Vec<Map>,
    shares: Vec<f64>,
}

fn moved(a: &Picture, b: &Picture) -> Map {
    let mut m = [0.0; ACROSS * DOWN];
    if (a.w, a.h) != (b.w, b.h) || a.gray.is_empty() {
        return m;
    }
    for (i, (x, y)) in a.gray.iter().zip(&b.gray).enumerate() {
        if x.abs_diff(*y) > 14 {
            m[(i / a.w * DOWN / a.h) * ACROSS + i % a.w * ACROSS / a.w] += 1.0;
        }
    }
    m
}

/// The key pressed most often.
pub fn main_key(beats: &[(u64, crate::gesture::Beat)]) -> Option<String> {
    let mut count = std::collections::BTreeMap::<&str, u32>::new();
    for (_, b) in beats {
        if let crate::gesture::Beat::KeyDown(k) = b {
            *count.entry(k).or_default() += 1;
        }
    }
    let (k, _) = count.into_iter().max_by_key(|c| c.1)?;
    Some(k.to_string())
}

impl Agency {
    pub fn press(&mut self, t: f64) {
        // Presses that are too close together cannot have their effects told apart.
        if self.waiting.back().is_none_or(|p| t - p > WIDE * 2.0) {
            self.waiting.push_back(t);
        }
    }

    pub fn frame(&mut self, t: f64, p: Picture) {
        self.frames.push_back((t, p));
        while self.frames.front().is_some_and(|f| t - f.0 > 1200.0) {
            self.frames.pop_front();
        }
        while let Some(at) = self.waiting.front().copied() {
            if t < at + LATE + WIDE {
                break;
            }
            self.waiting.pop_front();
            let near = |want: f64| {
                let f = self.frames.iter();
                let best = f.min_by(|a, b| (a.0 - want).abs().total_cmp(&(b.0 - want).abs()));
                best.filter(|f| (f.0 - want).abs() < 60.0).map(|f| &f.1)
            };
            let (a, b, c) = (
                near(at + LATE - WIDE),
                near(at + LATE),
                near(at + LATE + WIDE),
            );
            let (Some(a), Some(b), Some(c)) = (a, b, c) else {
                continue;
            };
            let (before, after) = (moved(a, b), moved(b, c));
            let sum = |m: &Map| f64::from(m.iter().sum::<f32>());
            let all = sum(&before) + sum(&after);
            if all < 2.0 {
                continue;
            }
            self.shares.push((sum(&after) - sum(&before)) / all);
            let mut gain = after;
            gain.iter_mut().zip(before).for_each(|(g, b)| *g -= b);
            self.gains.push(gain);
        }
    }

    /// How confident we are that the average is really not zero.
    fn sure(all: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
        let n = all.clone().count() as f64;
        let mean = all.clone().sum::<f64>() / n.max(1.0);
        let var = all.map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
        (mean, mean / (var / n.max(1.0)).sqrt().max(1e-6))
    }

    /// A sentence for the model, or `None` if the evidence is not yet sufficient.
    pub fn told(&self, keys: &str) -> Option<String> {
        let n = self.gains.len();
        if n < 6 {
            return None;
        }
        let (mean, t) = Self::sure(self.shares.iter().copied());
        if t > 2.6 && mean > 0.06 {
            // The opponent sometimes happens to move at the same time. One's own player moves every
            // time, so what is looked for is the place that almost always has movement in the most
            // recent presses.
            let late = &self.gains[self.gains.len().saturating_sub(7)..];
            let score = |i: usize| -> (usize, f32) {
                let (x, y) = (i % ACROSS, i / ACROSS);
                let best = late.iter().map(|g| {
                    let mut top = 0.0f32;
                    for yy in y.saturating_sub(2)..(y + 3).min(DOWN) {
                        for xx in x.saturating_sub(1)..(x + 2).min(ACROSS) {
                            top = top.max(g[yy * ACROSS + xx]);
                        }
                    }
                    top
                });
                let best: Vec<f32> = best.collect();
                let hits = best.iter().filter(|v| **v >= 2.0).count();
                (hits, best.iter().sum())
            };
            let mut top: Vec<(usize, (usize, f32))> =
                (0..ACROSS * DOWN).map(|i| (i, score(i))).collect();
            top.retain(|t| t.1 .0 + 1 >= late.len());
            top.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1));
            let mut spots: Vec<[usize; 2]> = vec![];
            for (i, _) in top {
                let p = [i % ACROSS, i / ACROSS];
                if spots.iter().all(|s| s[0].abs_diff(p[0]) > 2) {
                    spots.push(p);
                }
            }
            let mid = |v: usize, all: usize| (v * 2 + 1) * 500 / all;
            let each: Vec<String> = spots
                .iter()
                .take(2)
                .map(|p| crate::spot([mid(p[0], ACROSS) as f64, mid(p[1], DOWN) as f64]))
                .collect();
            return Some(match each.is_empty() {
                true => format!("Something does answer to {keys}"),
                false => format!(
                    "What starts moving right after you press {keys} is around {}: that is yours",
                    each.join(" and ")
                ),
            });
        }
        None
    }
}

/// The image sequence after one press: at the moment of the press, then a few moments afterwards.
const WHEN: [f64; 4] = [0.0, 150.0, 350.0, 700.0];

type Shots = [Option<Vec<u8>>; 4];

/// Collects that sequence for the first press and for one of the later ones.
#[derive(Default)]
pub struct Film {
    size: (usize, usize),
    first: Option<Shots>,
    last: Option<Shots>,
    open: Vec<(f64, Shots)>,
    /// Everywhere there is movement, used to cut away the unnecessary parts.
    small: Option<(f64, Picture)>,
    moved: Vec<u32>,
    looked: u32,
}

/// The finished sheet: four-byte pixels, width, height, and the caption.
pub type Strip = (Vec<u8>, usize, usize, String);

impl Film {
    pub fn press(&mut self, t: f64) {
        if self.open.last().is_none_or(|o| t - o.0 > 800.0) {
            self.open.push((t, Default::default()));
        }
    }

    pub fn frame(&mut self, t: f64, f: &Frame, small: &Picture) {
        self.size = (f.w, f.h);
        let copy = || -> Vec<u8> {
            let rows = (0..f.h).flat_map(|y| f.px[y * f.row..][..f.w * 4].as_chunks::<4>().0);
            rows.flat_map(|p| [p[2], p[1], p[0]]).collect()
        };
        for (at, shots) in &mut self.open {
            for (k, when) in WHEN.iter().enumerate() {
                // The one numbered zero is the last image before the effect becomes visible.
                if shots[k].is_none() && t >= *at + when {
                    shots[k] = Some(copy());
                    break;
                }
            }
        }
        while self
            .open
            .first()
            .is_some_and(|o| o.1[3].is_some() || t - o.0 > 1500.0)
        {
            let (_, shots) = self.open.remove(0);
            if shots.iter().all(Option::is_some) {
                match self.first.is_none() {
                    true => self.first = Some(shots),
                    false => self.last = Some(shots),
                }
            }
        }
        if self.small.as_ref().is_none_or(|s| t - s.0 > 300.0) {
            if let Some((_, old)) = &self.small {
                let m = moved(old, small);
                self.moved.resize(m.len(), 0);
                self.looked += 1;
                self.moved
                    .iter_mut()
                    .zip(m)
                    .for_each(|(a, b)| *a += u32::from(b > 0.0));
            }
            self.small = Some((t, small.clone()));
        }
    }

    /// Cropped to the part that moves, and arranged side by side.
    pub fn strip(&self, keys: &str) -> Option<Strip> {
        let first = self.first.as_ref()?;
        let (w, h) = self.size;
        let busy = |i: &usize| self.moved[*i] * 5 >= self.looked;
        let on: Vec<usize> = (0..self.moved.len()).filter(busy).collect();
        let (mut x0, mut y0, mut x1, mut y1) = (0, 0, w, h);
        if on.len() > 3 {
            let xs = || on.iter().map(|i| i % ACROSS);
            let ys = || on.iter().map(|i| i / ACROSS);
            (x0, x1) = (xs().min()? * w / ACROSS, (xs().max()? + 1) * w / ACROSS);
            (y0, y1) = (
                ys().min()?.saturating_sub(1) * h / DOWN,
                (ys().max()? + 1) * h / DOWN,
            );
        }
        let (cw, ch) = (x1 - x0, y1 - y0);
        let wide = 320.min(cw.max(1));
        let tall = (ch * wide / cw.max(1)).clamp(40, 400);
        let cell = |px: &Vec<u8>| -> Vec<u8> {
            let mut out = Vec::with_capacity(wide * tall * 3);
            for y in 0..tall {
                for x in 0..wide {
                    let i = ((y0 + y * ch / tall) * w + x0 + x * cw / wide) * 3;
                    out.extend_from_slice(px.get(i..i + 3).unwrap_or(&[0, 0, 0]));
                }
            }
            out
        };
        let rows = std::iter::once(first).chain(&self.last);
        let cells: Vec<Vec<u8>> = rows.flat_map(|s| s.iter().flatten().map(cell)).collect();
        let two = cells.len() > 4;
        let (px, sw, sh) = sheet(&cells, wide, tall, 4);
        let more = match two {
            true => "; 5 to 8 the same after a later press",
            false => "",
        };
        Some((
            px,
            sw,
            sh,
            format!(
                "your last keys, cropped to where things move: frames 1 to 4 are 0, 150, 350 and 700 \
                 ms after your first press of {keys}{more}. Compare them: what moved right after the \
                 press is yours, and if nothing did, that key does nothing"
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dice(u32);
    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12345);
            f64::from((self.0 >> 16) as u16) / 65536.0
        }
    }

    /// Four players. The two on the right jump every time a key is pressed if `mine`, and the two
    /// on the left jump at random. `scroll`: the background keeps moving like a running game.
    fn game(mine: bool, scroll: bool, seed: u32) -> Agency {
        let mut dice = Dice(seed);
        let mut a = Agency::default();
        let mut jump = [f64::MIN; 4];
        let mut x = [150.0f64, 300.0, 620.0, 800.0];
        let mut next = 700.0;
        let mut t = 0.0;
        while t < 26_000.0 {
            if t >= next {
                a.press(t);
                next += 950.0;
                if mine {
                    jump[2] = t;
                    jump[3] = t;
                }
            }
            for k in 0..4 {
                let own = k >= 2 && mine;
                if !own && dice.roll() < 0.018 && t - jump[k] > 600.0 {
                    jump[k] = t;
                }
            }
            let mut p = Picture {
                w: 160,
                h: 100,
                gray: vec![200; 16000],
            };
            if scroll {
                for i in 0..16000 {
                    if (i % 160 + (t / 9.0) as usize) % 23 < 3 && i / 160 > 80 {
                        p.gray[i] = 60;
                    }
                }
            }
            for k in 0..4 {
                let up = (t - jump[k] - 30.0) / 560.0;
                let high = if (0.0..1.0).contains(&up) {
                    34.0 * (up * 3.1416).sin()
                } else {
                    0.0
                };
                if high > 0.0 {
                    x[k] = (x[k] + (dice.roll() - 0.5) * 6.0).clamp(60.0, 940.0);
                }
                let (px, py) = ((x[k] / 1000.0 * 160.0) as usize, (62.0 - high) as usize);
                for yy in py..py + 16 {
                    p.gray[yy * 160 + px..yy * 160 + px + 5].fill(30);
                }
            }
            a.frame(t, p);
            t += 16.7;
        }
        a
    }

    #[test]
    fn what_obeys_the_keys_is_found() {
        for seed in [3, 8, 21, 40] {
            let said = game(true, false, seed).told("up").expect("ketahuan");
            assert!(said.contains("that is yours"), "{said}");
            // Both are on the right, not the opposing players.
            let spots = said.split("around ").nth(1).unwrap();
            let x = spots.trim_start_matches('⟦').split(',').next().unwrap();
            let x: f64 = x.parse().unwrap();
            assert!(x > 500.0, "{said}");
        }
    }

    #[test]
    fn nothing_is_claimed_without_proof() {
        for seed in [3, 8, 21, 40, 55, 71] {
            let said = game(false, false, seed).told("w");
            assert!(said.is_none(), "{said:?}");
        }
    }

    /// A box that jumps when a key is pressed, in the corner of a large screen. The sheet is
    /// cropped to it.
    #[test]
    fn a_strip_shows_what_a_press_did() {
        let (w, h) = (400usize, 300usize);
        let mut film = Film::default();
        let mut t = 0.0;
        let mut next = 500.0;
        let mut jump = f64::MIN;
        while t < 9000.0 {
            if t >= next {
                film.press(t);
                jump = t;
                next += 1500.0;
            }
            let up = ((t - jump) / 600.0).clamp(0.0, 1.0);
            let y = 220 - (60.0 * (up * 3.1).sin().max(0.0)) as usize;
            let mut px = vec![90u8; w * h * 4];
            for yy in y..y + 30 {
                px[(yy * w + 300) * 4..(yy * w + 330) * 4].fill(250);
            }
            let f = Frame {
                w,
                h,
                row: w * 4,
                px: &px,
            };
            let small = Picture::new(&px, w, h, w * 4, 4, 0, 4);
            film.frame(t, &f, &small);
            t += 16.7;
        }
        let (px, sw, sh, text) = film.strip("up").unwrap();
        assert_eq!(px.len(), sw * sh * 4);
        assert!(text.contains("first press of up; 5 to 8"), "{text}");
        // Only the area around the box is shown, so it is much smaller than four full screens.
        assert!(sw < 700 && sh < 700, "{sw}x{sh}");
        assert!(Film::default().strip("up").is_none());
    }
}

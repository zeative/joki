//! Yang mana yang nurut sama tombolku? Bayi belajar bedain tangannya sendiri dari gerak yang muncul
//! tiap kali dia mau. Di sini sama: tiap habis mencet, bagian mana yang mulai bergerak, dibanding
//! sesaat sebelumnya. Dari situ ketahuan pemain sendiri yang mana, dan tombol yang nggak ngapa-ngapain.

use crate::picture::Picture;
use std::collections::VecDeque;

const ACROSS: usize = 20;
const DOWN: usize = 14;
/// Dari tombolnya dipencet sampai akibatnya kelihatan, dan selebar apa jendelanya.
const LATE: f64 = 50.0;
const WIDE: f64 = 190.0;

type Map = [f32; ACROSS * DOWN];

#[derive(Default)]
pub struct Agency {
    frames: VecDeque<(f64, Picture)>,
    waiting: VecDeque<f64>,
    /// Gerak setelah dikurangi sebelum, per petak, dan berapa bagian dari semuanya.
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

/// Tombol yang paling sering dipencet, kalau cukup sering buat dipelajari.
pub fn main_key(beats: &[(u64, crate::gesture::Beat)]) -> Option<String> {
    let mut count = std::collections::BTreeMap::<&str, u32>::new();
    for (_, b) in beats {
        if let crate::gesture::Beat::KeyDown(k) = b {
            *count.entry(k).or_default() += 1;
        }
    }
    let (k, n) = count.into_iter().max_by_key(|c| c.1)?;
    (n >= 6).then(|| k.to_string())
}

impl Agency {
    pub fn press(&mut self, t: f64) {
        // Pencetan yang terlalu rapat nggak bisa dibedain akibatnya.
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

    /// Seberapa yakin rata-ratanya memang bukan nol.
    fn sure(all: impl Iterator<Item = f64> + Clone) -> (f64, f64) {
        let n = all.clone().count() as f64;
        let mean = all.clone().sum::<f64>() / n.max(1.0);
        let var = all.map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
        (mean, mean / (var / n.max(1.0)).sqrt().max(1e-6))
    }

    /// Kalimat buat model, atau `None` kalau buktinya belum cukup.
    pub fn told(&self, keys: &str) -> Option<String> {
        let n = self.gains.len();
        if n < 6 {
            return None;
        }
        let (mean, t) = Self::sure(self.shares.iter().copied());
        // Lompat di tempat yang sama terus, misalnya di game yang latarnya jalan sendiri.
        let steady = (0..ACROSS * DOWN)
            .map(|i| Self::sure(self.gains.iter().map(move |g| f64::from(g[i]))).1)
            .fold(0.0, f64::max);
        if t > 2.6 && mean > 0.06 {
            // Lawan kadang kebetulan bergerak barengan. Punya sendiri bergerak tiap kali, jadi yang
            // dicari tempat yang hampir selalu ada geraknya di pencetan-pencetan terakhir.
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
                .map(|p| format!("{},{}", mid(p[0], ACROSS), mid(p[1], DOWN)))
                .collect();
            return Some(match each.is_empty() {
                true => format!("Something does answer to {keys}"),
                false => format!(
                    "What starts moving right after you press {keys} is around {}: that is yours",
                    each.join(" and ")
                ),
            });
        }
        (n >= 10 && mean < 0.05 && t < 1.6 && steady < 4.5).then(|| {
            format!(
                "Nothing moved in step with your {n} presses of {keys}, so that key most likely \
                 does nothing here. Find the key that does before you play on"
            )
        })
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

    /// Empat pemain. Dua yang kanan lompat tiap kali dipencet kalau `mine`, dua yang kiri lompat
    /// semaunya. `scroll`: latarnya jalan terus kayak game lari.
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
            // Dua-duanya di kanan, bukan pemain lawan.
            let spots = said.split("around ").nth(1).unwrap();
            let x: f64 = spots.split(',').next().unwrap().parse().unwrap();
            assert!(x > 500.0, "{said}");
        }
    }

    #[test]
    fn a_dead_key_is_called_out_but_a_running_game_is_not() {
        let mut dead = 0;
        for seed in [3, 8, 21, 40, 55, 71] {
            let said = game(false, false, seed).told("w");
            assert!(
                said.as_ref().is_none_or(|s| !s.contains("yours")),
                "{said:?}"
            );
            dead += u32::from(said.is_some_and(|s| s.contains("does nothing here")));
            let run = game(true, true, seed).told("space");
            assert!(run.as_ref().is_none_or(|s| s.contains("yours")), "{run:?}");
        }
        assert!(dead >= 4, "{dead} dari 6");
    }
}

//! A tiny paint app to practice on: a palette at the top, one white sheet below it, and a round brush. Every
//! stroke is written down with its colour and all of its points, so the drawing can be judged point by point.
//!   easel <score file>
#![windows_subsystem = "windows"]

use practice::{run, Paper, Point, Program, Score};
use serde_json::json;

/// The height of the palette. Each colour is as wide as it is high.
const PALETTE: f64 = 40.0;
const INKS: [u32; 4] = [0x808080, 0x8a9a7b, 0x2e261b, 0xc0392b];

struct Easel {
    score: Score,
    ink: u32,
    strokes: Vec<(u32, Vec<Point>)>,
    drawing: bool,
}

impl Easel {
    fn add(&mut self, at: Point) {
        if let Some((_, points)) = self.strokes.last_mut() {
            points.push([at[0], at[1] - PALETTE]);
        }
    }
}

impl Program for Easel {
    fn draw(&self, on: &mut Paper) {
        let (w, h) = (on.w as f64, on.h as f64);
        on.fill(0.0, 0.0, w, PALETTE, 0xd8d8d8);
        on.fill(0.0, PALETTE, w, h, 0xffffff);
        for (i, ink) in INKS.iter().enumerate() {
            let side = PALETTE - 8.0;
            on.fill(i as f64 * PALETTE + 4.0, 4.0, side, side, *ink);
        }
        for (ink, points) in &self.strokes {
            for (i, to) in points.iter().enumerate() {
                let from = points[i.saturating_sub(1)];
                let steps = (to[0] - from[0]).hypot(to[1] - from[1]).ceil().max(1.0);
                for k in 0..=steps as usize {
                    let k = k as f64 / steps;
                    let p = [0, 1].map(|i| from[i] + (to[i] - from[i]) * k);
                    on.round([p[0], p[1] + PALETTE], 3.0, None, *ink);
                }
            }
        }
    }

    fn down(&mut self, at: Point) {
        if at[1] < PALETTE {
            let chosen = INKS.get((at[0] / PALETTE) as usize);
            self.ink = chosen.copied().unwrap_or(self.ink);
            return;
        }
        self.drawing = true;
        self.strokes.push((self.ink, vec![]));
        self.add(at);
    }

    fn drag(&mut self, at: Point) {
        if self.drawing {
            self.add(at);
        }
    }

    fn up(&mut self, at: Point) {
        if !std::mem::take(&mut self.drawing) {
            return;
        }
        self.add(at);
        let all = self.strokes.iter();
        let all = all.map(|(ink, points)| json!({"color": format!("{ink:06X}"), "points": points}));
        self.score.write(all.collect());
    }
}

fn main() {
    let file = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "easel.json".into());
    let easel = Easel {
        score: Score::new(file),
        ink: INKS[0],
        strokes: vec![],
        drawing: false,
    };
    run("Easel", (600, 400 + PALETTE as u32), easel);
}

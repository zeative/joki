//! A place to practice reflexes: appearing targets, archery, a time indicator and a paddle.
//!   practice target|arrow|timing|paddle <score file>
#![windows_subsystem = "windows"]

use practice::{run, KeyCode, Paper, Point, Program, Score};
use serde_json::json;
use std::time::Instant;

const W: f64 = 900.0;
const H: f64 = 600.0;
const RED: u32 = 0xf03b30;
const GOAL: Point = [380.0, 300.0];

struct Board {
    mode: String,
    score: Score,
    begun: Instant,
    last: f64,
    luck: u32,
    /// The target, and since when it is there or gone.
    spot: Point,
    alive: bool,
    born: f64,
    pad: f64,
    ball: Point,
    speed: Point,
    left: bool,
    right: bool,
    grab: Point,
    mouse: Point,
    down: bool,
    land: Option<(Point, f64)>,
}

impl Board {
    fn t(&self) -> f64 {
        self.begun.elapsed().as_secs_f64()
    }

    fn dice(&mut self, most: u32) -> f64 {
        self.luck = self.luck.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        f64::from((self.luck >> 16) % most)
    }

    fn sight(&self) -> Point {
        let t = self.t();
        let k = if self.down { 0.62 } else { 0.0 };
        [
            560.0
                + (self.mouse[0] - self.grab[0]) * k
                + 9.0 * (t * 4.1).sin()
                + 3.0 * (t * 11.0).sin(),
            400.0
                + (self.mouse[1] - self.grab[1]) * k
                + 8.0 * (t * 3.3 + 1.0).sin()
                + 3.0 * (t * 9.0).cos(),
        ]
    }

    fn needle(&self) -> f64 {
        W / 2.0 + W * 0.4 * (self.t() * 2.3).sin()
    }
}

fn far(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Program for Board {
    fn tick(&mut self) {
        let t = self.t();
        let dt = t - self.last;
        self.last = t;
        match self.mode.as_str() {
            "target" => {
                if self.alive && t - self.born > 0.75 {
                    self.alive = false;
                    self.born = t;
                    self.score.add(json!({"hit": 0}));
                }
                if !self.alive && t - self.born > 0.35 && t > 1.0 {
                    self.alive = true;
                    self.born = t;
                    self.spot = [
                        80.0 + self.dice(W as u32 - 160),
                        80.0 + self.dice(H as u32 - 160),
                    ];
                }
            }
            "paddle" => {
                let way = f64::from(self.right) - f64::from(self.left);
                self.pad = (self.pad + way * 620.0 * dt).clamp(60.0, W - 60.0);
                self.ball = [
                    self.ball[0] + self.speed[0] * dt,
                    self.ball[1] + self.speed[1] * dt,
                ];
                if self.ball[0] < 12.0 || self.ball[0] > W - 12.0 {
                    self.speed[0] = -self.speed[0];
                    self.ball[0] = self.ball[0].clamp(12.0, W - 12.0);
                }
                if self.ball[1] < 12.0 {
                    self.speed[1] = self.speed[1].abs();
                }
                if self.speed[1] > 0.0 && self.ball[1] > H - 60.0 {
                    let off = (self.ball[0] - self.pad).abs();
                    self.score.add(json!({"hit": off < 62.0, "distance": off}));
                    self.speed[1] = -self.speed[1].abs();
                }
            }
            _ => {}
        }
    }

    fn draw(&self, on: &mut Paper) {
        on.fill(0.0, 0.0, W, H, 0x5c9ec7);
        on.fill(0.0, H * 0.55, W, H, 0x4d9952);
        // A busy meadow, the same one every time.
        let mut luck = 9u32;
        let mut dice = |most: u32| {
            luck = luck.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (luck >> 16) % most
        };
        for _ in 0..160 {
            let (red, green) = (0x33 + dice(51), 0x73 + dice(76));
            let (x, y) = (dice(W as u32), dice(H as u32 / 2));
            on.fill(
                x.into(),
                H * 0.5 + f64::from(y),
                14.0,
                5.0,
                red << 16 | green << 8 | 0x33,
            );
        }
        match self.mode.as_str() {
            "target" if self.alive => on.round(self.spot, 16.0, None, RED),
            "arrow" => {
                for (i, c) in [0xffffff, 0x000000, 0x1a80e6, RED, 0xffff00]
                    .iter()
                    .enumerate()
                {
                    on.round(GOAL, 40.0 - i as f64 * 8.0, None, *c);
                }
                if let Some((p, _)) = self.land.filter(|(_, since)| self.t() - since < 1.2) {
                    on.round(p, 4.0, None, 0xff00ff);
                }
                let p = self.sight();
                on.round(p, 24.0, Some(5.0), 0x0f0f0f);
                on.fill(p[0] + 26.0, p[1] - 2.0, 60.0, 4.0, 0x0f0f0f);
            }
            "timing" => {
                let m = W / 2.0;
                on.fill(m - W * 0.42, 180.0, W * 0.84, 60.0, 0x000000);
                on.fill(m - 26.0, 180.0, 52.0, 60.0, 0x00ff00);
                on.round([self.needle(), 210.0], 11.0, None, 0xffffff);
            }
            "paddle" => {
                on.round(self.ball, 11.0, None, RED);
                on.fill(self.pad - 55.0, H - 46.0, 110.0, 14.0, 0x2e5cff);
            }
            _ => {}
        }
    }

    fn down(&mut self, at: Point) {
        (self.grab, self.mouse, self.down) = (at, at, true);
        if self.mode == "target" {
            let d = far(at, self.spot);
            let hit = self.alive && d <= 18.0;
            let ms = (self.t() - self.born) * 1000.0;
            self.score.add(json!({"hit": hit, "distance": d, "ms": ms}));
            if hit {
                self.alive = false;
                self.born = self.t();
            }
        }
    }

    fn drag(&mut self, at: Point) {
        self.mouse = at;
    }

    fn up(&mut self, at: Point) {
        if self.mode == "arrow" {
            self.mouse = at;
            let land = self.sight();
            self.land = Some((land, self.t()));
            self.score.add(json!({"distance": far(land, GOAL)}));
        }
        self.down = false;
    }

    fn key(&mut self, key: KeyCode, down: bool, again: bool) {
        match key {
            KeyCode::ArrowLeft => self.left = down,
            KeyCode::ArrowRight => self.right = down,
            // A positive "late" means it was pressed after passing the centre.
            KeyCode::Space if down && !again => {
                let d = self.needle() - W / 2.0;
                let late = if (self.t() * 2.3).cos() > 0.0 { d } else { -d };
                self.score.add(json!({"distance": d.abs(), "late": late}));
            }
            _ => {}
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    let score = Score::new(args.next().unwrap_or_else(|| "practice.json".into()));
    let board = Board {
        mode,
        score,
        begun: Instant::now(),
        last: 0.0,
        luck: 4,
        spot: [0.0; 2],
        alive: false,
        born: 0.0,
        pad: 400.0,
        ball: [300.0, 100.0],
        speed: [330.0, 390.0],
        left: false,
        right: false,
        grab: [0.0; 2],
        mouse: [0.0; 2],
        down: false,
        land: None,
    };
    run("Practice", (W as u32, H as u32), board);
}

//! Refleks: mata dan tangan yang jalan langsung di laptop, puluhan kali per detik, tanpa nanya
//! model. Modelnya cukup bilang apa yang dicari dan apa yang dilakukan waktu ketemu.
//!
//! Di sini cuma hitungannya. Gambar datang dari luar, dan yang keluar perintah buat tangannya.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub type Point = [f64; 2];
/// x1, y1, x2, y2 di gambar, 0 sampai 1000.
pub type Zone = [f64; 4];

/// Satu gambar kecil, 4 byte per piksel: biru, hijau, merah, dan satu yang nggak dipakai.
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
    /// Klik targetnya.
    #[default]
    Click,
    /// Kursor nempel terus di targetnya.
    Follow,
    /// Tekan `keys` waktu targetnya masuk `zone`.
    Press,
    /// Klik titik `spot` waktu targetnya masuk `zone`, misalnya tombol tembak.
    Tap,
    /// Tahan tombol arah supaya `me` sejajar terus sama targetnya.
    Steer,
    /// Tahan mouse dan geser sampai `me` pas di targetnya, lalu lepas.
    Aim,
    /// Cuma lapor letaknya, buat dihitung modelnya.
    Report,
}

/// Aturan refleksnya.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reflex {
    /// Warna kayak "#ff3b30", "moving", atau "x,y": apa pun yang sekarang ada di titik itu.
    pub find: String,
    #[serde(rename = "do")]
    pub act: Do,
    /// Bagian gambar yang diawasi. Kosong berarti semuanya.
    pub area: Option<Zone>,
    pub zone: Option<Zone>,
    pub keys: String,
    pub spot: Option<Point>,
    /// Yang digerakkan `Steer`: warnanya atau titiknya, sama kayak `find`.
    pub me: String,
    /// Tombol kiri, kanan, atas, bawah buat `Steer`.
    pub arrows: Vec<String>,
    /// Geser dari tengah targetnya.
    pub aim: Point,
    /// Milidetik lebih awal dari letaknya sekarang, misalnya buat peluru yang butuh waktu sampai.
    pub lead: f64,
    pub ms: u64,
    pub times: u32,
    /// Jeda paling singkat antar aksi.
    pub every: u64,
    /// Tahan tombol mouse selama mengikuti.
    pub hold: bool,
    /// Buat `Aim`: warna bidikannya kalau tengahnya bolong, selisih yang masih dianggap pas, dan
    /// paling sebentar ditahan berapa lama.
    pub me_color: String,
    pub tolerance: f64,
    pub draw: u64,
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
        }
    }
}

/// Gumpalan di gambar, dengan letak 0 sampai 1000.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Blob {
    pub at: Point,
    /// Lebar dan tinggi.
    pub size: Point,
    /// Banyaknya kotak yang kena.
    pub mass: usize,
}

/// Apa yang dicari, setelah dilihat di gambar pertama.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Color([i32; 3]),
    Moving,
}

/// Yang harus dilakukan tangannya sekarang.
#[derive(Clone, Debug, PartialEq)]
pub enum Move {
    Click(Point),
    Go(Point),
    Press(String),
    /// Tombol yang harus lagi ditahan. Sisanya dilepas.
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

/// Jarak warna. Terang gelapnya kurang dihitung, karena bayangan mengubah itu duluan.
pub(crate) fn apart(a: [i32; 3], b: [i32; 3]) -> i32 {
    let light = |c: [i32; 3]| (c[0] * 3 + c[1] * 6 + c[2]) / 10;
    let (la, lb) = (light(a), light(b));
    let tint = |c: [i32; 3], l: i32| [c[0] - l, c[1] - l, c[2] - l];
    let (ta, tb) = (tint(a, la), tint(b, lb));
    let hue: i32 = ta.iter().zip(&tb).map(|(x, y)| (x - y).abs()).sum();
    hue + (la - lb).abs() / 2
}

/// Satu kotak hitungan sebesar ini, dalam piksel gambar kecilnya.
const CELL: usize = 3;

/// Pencari gumpalan. Menyimpan gambar sebelumnya buat tahu apa yang bergerak.
pub struct Finder {
    look: Look,
    old: Vec<[i32; 3]>,
    size: (usize, usize),
}

impl Finder {
    /// `find` boleh warna, "moving", atau titik di gambar ini.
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
        })
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    /// Semua gumpalan di `area`, yang paling besar duluan.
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
                        // Tempat yang baru ditinggalkan juga berubah. Yang dihitung cuma yang
                        // sekarang beda dari latarnya, yaitu yang barusan datang.
                        Look::Moving => !first && apart(*c, self.old[i]) > 45,
                    }
            })
            .collect();
        let out = clusters(&hit, cw, ch);
        if self.look == Look::Moving {
            match first {
                true => self.old = cells,
                // Latarnya diikuti pelan-pelan, jadi yang berhenti lama-lama jadi latar.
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

/// Warna di sekitar satu titik: yang paling sering muncul, bukan rata-ratanya.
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

/// Kotak yang saling nempel jadi satu gumpalan.
fn clusters(hit: &[bool], w: usize, h: usize) -> Vec<Blob> {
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
        let (mut x1, mut y1, mut x2, mut y2) = (w, h, 0, 0);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            n += 1;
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
        // Satu kotak sendirian hampir pasti cuma bintik.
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
        });
    }
    out.sort_by_key(|b| std::cmp::Reverse(b.mass));
    out.truncate(60);
    out
}

/// Ngikutin satu benda, dan nebak letaknya sebentar lagi.
#[derive(Default)]
pub(crate) struct Trail(VecDeque<(f64, Point)>);

impl Trail {
    pub(crate) fn push(&mut self, t: f64, p: Point) {
        // Loncat jauh berarti benda lain, atau arahnya baru dibalik.
        if let Some((_, last)) = self.0.back() {
            if (p[0] - last[0]).hypot(p[1] - last[1]) > 140.0 {
                self.0.clear();
            }
        }
        self.0.push_back((t, p));
        while self.0.len() > 6 || self.0.front().is_some_and(|f| t - f.0 > 140.0) {
            self.0.pop_front();
        }
    }

    /// Letak `ahead` milidetik dari yang terakhir terlihat.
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

/// Jalannya satu refleks.
pub struct Runner {
    rule: Reflex,
    find: Finder,
    me: Option<Finder>,
    trail: Trail,
    /// Kapan aksi terakhir, dan yang sudah diklik barusan.
    last: f64,
    done: VecDeque<(f64, Point)>,
    was_in: bool,
    pub hits: u32,
    pub seen: u32,
    pub frames: u32,
    /// Gumpalan di gambar terakhir, buat dilaporkan.
    pub blobs: Vec<Blob>,
}

fn within(p: Point, z: Zone) -> bool {
    (z[0].min(z[2])..=z[0].max(z[2])).contains(&p[0])
        && (z[1].min(z[3])..=z[1].max(z[3])).contains(&p[1])
}

impl Runner {
    pub fn new(rule: Reflex, first: &Frame) -> Result<Self, String> {
        if matches!(rule.act, Do::Press | Do::Tap) && rule.zone.is_none() {
            return Err("say the zone the target must enter".into());
        }
        if rule.act == Do::Press && rule.keys.trim().is_empty() {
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
            _ => None,
        };
        Ok(Self {
            find: Finder::new(&rule.find, first)?,
            me,
            rule,
            trail: Trail::default(),
            last: f64::NEG_INFINITY,
            done: VecDeque::new(),
            was_in: false,
            hits: 0,
            seen: 0,
            frames: 0,
            blobs: vec![],
        })
    }

    pub fn finished(&self) -> bool {
        self.rule.times > 0 && self.hits >= self.rule.times
    }

    /// Satu gambar baru. `t`: milidetik sejak mulai. `late`: umur gambarnya ditambah waktu sampai
    /// tangannya bergerak.
    pub fn step(&mut self, f: &Frame, t: f64, late: f64) -> Vec<Move> {
        self.frames += 1;
        self.blobs = self.find.find(f, self.rule.area);
        let due = t - self.last >= self.rule.every as f64;
        self.done.retain(|(when, _)| t - when < 450.0);
        // Yang barusan diklik butuh waktu buat hilang. Jangan diklik dua kali.
        let done = &self.done;
        let fresh = |b: &&Blob| {
            let near = |p: &Point| {
                let reach = (b.size[0].max(b.size[1]) * 0.8).max(18.0);
                (p[0] - b.at[0]).hypot(p[1] - b.at[1]) < reach
            };
            self.rule.act != Do::Click || !done.iter().any(|(_, p)| near(p))
        };
        let last = self.trail.0.back().map(|p| p.1);
        let pick = {
            let mut all = self.blobs.iter().filter(fresh);
            match (self.rule.act, last) {
                // Yang diikuti tetap yang tadi, bukan yang paling besar.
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
            // Sebentar hilang nggak apa-apa, arah terakhirnya tetap diingat.
            return match self.rule.act {
                Do::Steer => vec![Move::Hold(vec![])],
                _ => vec![],
            };
        };
        self.seen += 1;
        self.trail.push(t, b.at);
        let ahead = late + self.rule.lead;
        let Some(p) = self.trail.soon(ahead) else {
            return vec![];
        };
        let p = [p[0] + self.rule.aim[0], p[1] + self.rule.aim[1]];
        let inside = self.rule.zone.is_none_or(|z| within(p, z));
        match self.rule.act {
            Do::Report => vec![],
            Do::Follow => vec![Move::Go(p)],
            Do::Click if inside && due => {
                self.last = t;
                self.hits += 1;
                self.done.push_back((t, b.at));
                self.trail.0.clear();
                vec![Move::Click(p)]
            }
            Do::Press | Do::Tap => {
                // Arahnya belum ketahuan, jadi letak nantinya belum bisa ditebak.
                if self.trail.0.len() < 3 {
                    return vec![];
                }
                // Sekali tiap masuk, bukan terus selama di dalam.
                let enters = inside && !self.was_in;
                self.was_in = inside;
                if !enters || !due {
                    return vec![];
                }
                self.last = t;
                self.hits += 1;
                match (self.rule.act, self.rule.spot) {
                    (Do::Tap, Some(s)) => vec![Move::Click(s)],
                    _ => vec![Move::Press(self.rule.keys.clone())],
                }
            }
            Do::Steer => {
                let mine = self
                    .me
                    .as_mut()
                    .map(|m| m.find(f, self.rule.area))
                    .unwrap_or_default();
                let Some(me) = mine.first() else {
                    return vec![Move::Hold(vec![])];
                };
                let mut keys = vec![];
                let slack = (me.size[0] * 0.18).max(6.0);
                let (dx, dy) = (p[0] - me.at[0], p[1] - me.at[1]);
                let a = &self.rule.arrows;
                if dx < -slack {
                    keys.push(a[0].clone());
                } else if dx > slack {
                    keys.push(a[1].clone());
                }
                if a.len() >= 4 {
                    let slack = (me.size[1] * 0.18).max(6.0);
                    if dy < -slack {
                        keys.push(a[2].clone());
                    } else if dy > slack {
                        keys.push(a[3].clone());
                    }
                }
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
        /// Lingkaran di letak 0..1000 dengan jari-jari piksel.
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

    /// Main sampai habis. `scene(t)` menggambar keadaannya, `hand(t, gerakan)` menerima aksinya
    /// setelah telat 45 milidetik, kayak di Mac beneran.
    fn play(
        rule: Reflex,
        ms: f64,
        mut scene: impl FnMut(f64) -> Canvas,
        mut hand: impl FnMut(f64, Move),
    ) -> Runner {
        const LATE: f64 = 45.0;
        let first = scene(0.0);
        let mut run = Runner::new(rule, &first.frame()).unwrap();
        let mut t = 0.0;
        while t < ms && !run.finished() {
            let c = scene(t);
            for m in run.step(&c.frame(), t, LATE) {
                hand(t + LATE, m);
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
        // Panahan: sasaran melintas dalam sedetik lebih, tiap kali di ketinggian lain.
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
                off.push((p[0] - q[0]).hypot((p[1] - q[1]) * H as f64 / W as f64));
            },
        );
        off.sort_by(f64::total_cmp);
        // Jari-jari sasarannya 19 dari 1000.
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
                // Hilangnya baru 80 ms setelah kena, kayak animasi beneran.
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
        // Dari muncul sampai diklik.
        let first = gone.borrow()[3] - 1800.0;
        assert!(first < 110.0, "{first} ms");
    }

    #[test]
    fn a_timing_bar_is_stopped_in_the_green() {
        // Bola golf atau tenaga biliar: penunjuk bolak-balik, tekan spasi pas di tengah.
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
                c.dot([place(t), 500.0], 6.0, [255, 255, 255]);
                c
            },
            |t, m| {
                assert_eq!(m, Move::Press("space".into()));
                at.push((place(t) - 500.0).abs());
            },
        );
        assert!(at.len() >= 5 && at.iter().all(|d| *d < 20.0), "{at:?}");
    }

    #[test]
    fn a_paddle_keeps_up_with_the_ball() {
        // Badminton atau pong: bola mantul, pemainnya lebih lambat dari bolanya sesekali.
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
        play(
            Reflex {
                me: "#2f5bff".into(),
                arrows: vec!["left".into(), "right".into()],
                ..rule("#f03c32", Do::Steer)
            },
            20_000.0,
            |t| {
                // Tombol yang ditahan baru terasa setelah telatnya lewat.
                let mut h = held.borrow_mut();
                while h.len() > 1 && h[1].0 <= t {
                    h.pop_front();
                }
                let keys = h
                    .front()
                    .filter(|k| k.0 <= t)
                    .map(|k| k.1.clone())
                    .unwrap_or_default();
                let step = 0.62 * TICK;
                let d = if keys.contains(&"left".to_string()) {
                    -step
                } else if keys.contains(&"right".to_string()) {
                    step
                } else {
                    0.0
                };
                paddle.set((paddle.get() + d).clamp(60.0, 940.0));
                let b = ball(t);
                // Bolanya sampai di bawah.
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
        assert!(met >= 6 && missed == 0, "{met} kena, {missed} lolos");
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
        // Yang nggak lengkap ditolak dengan alasan, bukan jalan asal.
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
                // Benda diam yang lebih besar nggak dihiraukan.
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

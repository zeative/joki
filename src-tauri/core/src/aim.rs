//! Membidik: mouse ditahan dan digeser sambil terus melihat bidikannya, dikoreksi puluhan kali per
//! detik, lalu dilepas tepat waktu pas. Berlaku buat apa pun yang harus digeser sampai cocok:
//! panahan, ketapel, slider, atau menempelkan gambar ke garisnya.
//!
//! Nggak ada yang diasumsikan soal app-nya. Seberapa jauh bidikannya ikut bergerak waktu mouse
//! digeser diukur sendiri di awal, termasuk kalau arahnya terbalik.

use crate::reflex::{apart, color, sample, Frame, Point, Trail};
use std::collections::VecDeque;

/// Benda kecil yang diikuti dari bentuk warnanya, jadi titik acuannya nggak pernah geser walaupun
/// bendanya nempel ke yang lain.
struct Patch {
    /// Letak piksel yang harus sewarna, dan yang harus beda, dihitung dari titik acuannya.
    on: Vec<(i32, i32)>,
    off: Vec<(i32, i32)>,
    color: [i32; 3],
    at: Point,
    /// Seberapa mirip waktu terakhir ketemu, 0 sampai 1.
    fit: f64,
}

/// Titik tengah yang sebenarnya. Yang nunjuk letaknya cuma kira-kira, padahal bidikan dan sasaran
/// hampir selalu simetris: lingkaran, silang, atau titik. Tengahnya itu tempat semua pikselnya
/// punya kembaran di seberangnya.
fn centred(f: &Frame, c: Point, tint: [i32; 3], reach: i32, roam: i32) -> Point {
    let (cx, cy) = (c[0].round() as i32, c[1].round() as i32);
    let far = reach + roam;
    let side = (far * 2 + 1) as usize;
    let mut on = vec![false; side * side];
    for y in 0..side as i32 {
        for x in 0..side as i32 {
            let (px, py) = (cx - far + x, cy - far + y);
            let inside = px >= 0 && py >= 0 && (px as usize) < f.w && (py as usize) < f.h;
            on[y as usize * side + x as usize] =
                inside && apart(f.at(px as usize, py as usize), tint) < 70;
        }
    }
    let at = |x: i32, y: i32| on[((y + far) as usize) * side + (x + far) as usize];
    // Berapa pasang yang cocok, dan berapa semuanya, kalau tengahnya di situ.
    let pairs = |ox: i32, oy: i32| {
        let (mut both, mut all) = (0i32, 0i32);
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                if dx * dx + dy * dy <= reach * reach && at(ox + dx, oy + dy) {
                    all += 1;
                    both += i32::from(at(ox - dx, oy - dy));
                }
            }
        }
        (both, all)
    };
    let own = pairs(0, 0).0;
    let mut best = (f64::from(own), 0, 0);
    for oy in -roam..=roam {
        for ox in -roam..=roam {
            let (both, all) = pairs(ox, oy);
            if all < 10 || f64::from(both) < f64::from(all) * 0.6 {
                continue;
            }
            let s = f64::from(both) - 0.02 * f64::from(ox * ox + oy * oy);
            if s > best.0 {
                best = (s, ox, oy);
            }
        }
    }
    // Bidang yang polos simetris di mana-mana, jadi nggak ada alasan buat pindah.
    match best.0 > f64::from(own) * 1.08 + 2.0 {
        true => [f64::from(cx + best.1), f64::from(cy + best.2)],
        false => c,
    }
}

impl Patch {
    fn new(f: &Frame, p: Point, tint: Option<[i32; 3]>, reach: i32, roam: i32) -> Option<Self> {
        let tint = tint.unwrap_or_else(|| sample(f, p));
        let [cx, cy] = [p[0] / 1000.0 * f.w as f64, p[1] / 1000.0 * f.h as f64];
        let [cx, cy] = centred(f, [cx, cy], tint, reach, roam);
        let (mut on, mut off) = (vec![], vec![]);
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                let inside = x >= 0 && y >= 0 && (x as usize) < f.w && (y as usize) < f.h;
                if !inside || dx * dx + dy * dy > reach * reach {
                    continue;
                }
                match apart(f.at(x as usize, y as usize), tint) < 70 {
                    true => on.push((dx, dy)),
                    false => off.push((dx, dy)),
                }
            }
        }
        // Yang jauh lebih banyak dari perlunya cukup diwakili sebagian.
        let thin = |v: Vec<(i32, i32)>| {
            let step = (v.len() / 220).max(1);
            v.into_iter().step_by(step).collect::<Vec<_>>()
        };
        (on.len() >= 10).then(|| Self {
            on: thin(on),
            off: thin(off),
            color: tint,
            at: [cx, cy],
            fit: 1.0,
        })
    }

    fn score(&self, f: &Frame, x: i32, y: i32) -> f64 {
        let same = |(dx, dy): &(i32, i32)| {
            let (px, py) = (x + dx, y + dy);
            px >= 0
                && py >= 0
                && (px as usize) < f.w
                && (py as usize) < f.h
                && apart(f.at(px as usize, py as usize), self.color) < 70
        };
        let hit = self.on.iter().filter(|p| same(p)).count() as f64 / self.on.len() as f64;
        let wrong = self.off.iter().filter(|p| same(p)).count() as f64;
        hit - 0.6 * wrong / self.off.len().max(1) as f64
    }

    /// Cari lagi di sekitar `near` (piksel). `None` kalau nggak ada yang cukup mirip.
    fn find(&mut self, f: &Frame, near: Point, reach: i32) -> Option<Point> {
        let (cx, cy) = (near[0].round() as i32, near[1].round() as i32);
        let mut best = (f64::MIN, cx, cy);
        for step in [3, 1] {
            let (bx, by) = (best.1, best.2);
            let span = if step == 3 { reach } else { 3 };
            let mut d = -span;
            while d <= span {
                let mut e = -span;
                while e <= span {
                    let s = self.score(f, bx + e, by + d);
                    // Kalau sama bagusnya, yang lebih dekat yang benar.
                    let s = s - 0.0004 * f64::from((bx + e - cx).abs() + (by + d - cy).abs());
                    if s > best.0 {
                        best = (s, bx + e, by + d);
                    }
                    e += step;
                }
                d += step;
            }
        }
        self.fit = best.0;
        if best.0 < 0.5 {
            return None;
        }
        // Setengah piksel dari perbandingan tetangganya.
        let (x, y) = (best.1, best.2);
        let part = |a: f64, b: f64| {
            let c = best.0;
            let d = a - 2.0 * c + b;
            if d < -1e-6 {
                ((a - b) / (2.0 * d)).clamp(-0.5, 0.5)
            } else {
                0.0
            }
        };
        let fx = part(self.score(f, x - 1, y), self.score(f, x + 1, y));
        let fy = part(self.score(f, x, y - 1), self.score(f, x, y + 1));
        self.at = [f64::from(x) + fx, f64::from(y) + fy];
        Some(self.at)
    }
}

/// Piksel yang sewarna di seluruh gambar.
fn mask(f: &Frame, tint: [i32; 3]) -> Vec<bool> {
    let all = (0..f.w * f.h).map(|i| (i % f.w, i / f.w));
    all.map(|(x, y)| apart(f.at(x, y), tint) < 70).collect()
}

/// Contoh kasar gambarnya, buat tahu seluruh pemandangannya berubah atau cuma sedikit.
fn glance(f: &Frame) -> Vec<[i32; 3]> {
    let step = 9;
    let rows = (step / 2..f.h).step_by(step);
    rows.flat_map(|y| (step / 2..f.w).step_by(step).map(move |x| (x, y)))
        .map(|(x, y)| f.at(x, y))
        .collect()
}

/// Bagian gambar yang berubah, 0 sampai 1.
fn changed(a: &[[i32; 3]], b: &[[i32; 3]]) -> f64 {
    let n = a
        .iter()
        .zip(b)
        .filter(|(x, y)| apart(**x, **y) > 34)
        .count();
    n as f64 / a.len().max(1) as f64
}

/// Semua pikselnya, buat dibandingkan dengan sebelum mouse digeser.
fn copy(f: &Frame) -> Vec<[i32; 3]> {
    (0..f.w * f.h).map(|i| f.at(i % f.w, i / f.w)).collect()
}

/// Warna yang paling banyak muncul di bagian yang berubah. Bidikan warnanya rata, sedangkan latar
/// yang tersingkap warnanya campur-campur.
fn movers(f: &Frame, before: &[[i32; 3]]) -> Vec<[i32; 3]> {
    let mut count: std::collections::HashMap<[i32; 3], (usize, [i64; 3])> = Default::default();
    for (i, old) in before.iter().enumerate() {
        let now = f.at(i % f.w, i / f.w);
        if apart(now, *old) > 60 {
            let c = count.entry(now.map(|v| v / 24)).or_default();
            c.0 += 1;
            for (s, v) in c.1.iter_mut().zip(now) {
                *s += i64::from(v);
            }
        }
    }
    let mut all: Vec<_> = count.into_values().collect();
    all.sort_by_key(|c| std::cmp::Reverse(c.0));
    let mean = |(n, sum): (usize, [i64; 3])| sum.map(|s| (s / n as i64) as i32);
    let mut out: Vec<[i32; 3]> = vec![];
    for c in all.into_iter().take(12).map(mean) {
        if out.iter().all(|o| apart(*o, c) > 60) {
            out.push(c);
        }
    }
    out.truncate(3);
    out
}

/// Lingkaran yang barusan pindah ke sini. Yang ikut gerak waktu mouse digeser itulah bidikannya,
/// seberapa pun besarnya sekarang. Hasilnya tengahnya dan jari-jarinya, dalam piksel.
fn moved_ring(now: &[bool], before: &[bool], w: usize, h: usize) -> Option<(Point, f64, f64)> {
    const ANGLES: usize = 32;
    let new = |x: i32, y: i32| {
        let inside = x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h;
        inside && {
            let i = y as usize * w + x as usize;
            now[i] && !before[i]
        }
    };
    // Dicari di sekitar yang berubah aja.
    let (mut x0, mut y0, mut x1, mut y1, mut n) = (w, h, 0, 0, 0usize);
    for y in 0..h {
        for x in 0..w {
            if new(x as i32, y as i32) {
                (x0, y0) = (x0.min(x), y0.min(y));
                (x1, y1) = (x1.max(x), y1.max(y));
                n += 1;
            }
        }
    }
    if n < 24 {
        return None;
    }
    // Diacak, supaya yang bukan lingkaran ketahuan dari beberapa arah pertama.
    let ways: Vec<(f64, f64)> = (0..ANGLES)
        .map(|k| {
            let a = (k * 13 % ANGLES) as f64 / ANGLES as f64 * std::f64::consts::TAU;
            (a.cos(), a.sin())
        })
        .collect();
    let cover = |cx: i32, cy: i32, r: f64| -> f64 {
        let (mut hit, mut miss) = (0, 0);
        for (c, s) in &ways {
            let at = |r: f64| new(cx + (r * c).round() as i32, cy + (r * s).round() as i32);
            if at(r) || at(r + 1.0) {
                hit += 1;
            } else {
                miss += 1;
                if miss > ANGLES * 3 / 10 {
                    return 0.0;
                }
            }
        }
        hit as f64 / ANGLES as f64
    };
    let most = 76.min(w.min(h) as i32 / 2 - 2);
    let mut best = (0.0, 0, 0, 0.0);
    for cy in (y0 as i32..=y1 as i32).step_by(2) {
        for cx in (x0 as i32..=x1 as i32).step_by(2) {
            for r in 6..most {
                let c = cover(cx, cy, f64::from(r));
                // Yang sama penuhnya, yang lebih besar yang lebih meyakinkan.
                let c = c + f64::from(r) * 0.0008;
                if c > best.0 {
                    best = (c, cx, cy, f64::from(r));
                }
            }
        }
    }
    if best.0 < 0.72 {
        return None;
    }
    // Bekas tempatnya yang lama juga berbentuk lingkaran, isinya latar yang barusan tersingkap.
    // Bedanya, di luar dan di dalamnya warnanya sama aja.
    let full = |r: f64| {
        let on = |(c, s): &&(f64, f64)| {
            let x = f64::from(best.1) + r * c;
            let y = f64::from(best.2) + r * s;
            let inside = x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h;
            inside && now[y as usize * w + x as usize]
        };
        ways.iter().filter(on).count() as f64 / ANGLES as f64
    };
    let ends = |way: f64| (1..=11).any(|k| full((best.3 + way * f64::from(k)).max(0.0)) < 0.45);
    if !ends(1.0) || !ends(-1.0) {
        return None;
    }
    // Tengah yang paling pas: rata-rata dari semua yang hampir sama bagusnya di dekatnya.
    let (mut sum, mut sx, mut sy, mut sr) = (0.0, 0.0, 0.0, 0.0);
    for cy in best.2 - 3..=best.2 + 3 {
        for cx in best.1 - 3..=best.1 + 3 {
            for r in -4..=4 {
                let r = best.3 + f64::from(r);
                let c = cover(cx, cy, r);
                if r >= 5.0 && c > best.0 - 0.08 {
                    let k = c.powi(8);
                    sum += k;
                    sx += k * f64::from(cx);
                    sy += k * f64::from(cy);
                    sr += k * r;
                }
            }
        }
    }
    match sum > 0.0 {
        true => Some(([sx / sum, sy / sum], sr / sum, best.0)),
        false => Some(([f64::from(best.1), f64::from(best.2)], best.3, best.0)),
    }
}

/// Apa yang harus dilakukan tangannya.
#[derive(Clone, Debug, PartialEq)]
pub enum Pull {
    Down(Point),
    Drag(Point),
    Up,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Aim {
    /// Yang dituju, dan bidikannya: letaknya di gambar pertama.
    pub target: Point,
    pub me: Point,
    /// Warna bidikannya, kalau titik tengahnya bolong.
    pub tint: Option<[i32; 3]>,
    /// Tempat mouse-nya mulai ditekan.
    pub grab: Point,
    /// Geser dari sasarannya, misalnya melawan angin.
    pub aim: Point,
    pub tolerance: f64,
    /// Paling sebentar ditahan segini sebelum dilepas, misalnya sampai busurnya penuh.
    pub least: f64,
    /// Paling lama per tembakan.
    pub most: f64,
}

enum Phase {
    /// Baru ditekan. Nunggu pemandangannya tenang: banyak game nge-zoom dulu.
    Pressed(f64),
    /// Bidikannya berubah bentuk, jadi dicari lagi dari yang ikut gerak waktu mouse digeser.
    Seek(u8, f64),
    /// Digeser sedikit ke beberapa arah buat mengukur: yang ke berapa, dan sejak kapan.
    Probe(usize, f64),
    Track,
    /// Telatnya nggak tentu, jadi tiap geseran ditunggu sampai diam dulu. Lambat tapi pasti: yang
    /// ke berapa, dan sejak kapan.
    Slow(usize, f64),
    Done,
}

/// Satu tembakan dari ditekan sampai dilepas.
pub struct Aimer {
    rule: Aim,
    phase: Phase,
    me: Option<Patch>,
    goal: Option<Patch>,
    /// Letak sasaran, 0 sampai 1000.
    target: Point,
    begun: f64,
    /// Geseran mouse dari `grab`, dan riwayatnya.
    hand: Point,
    past: VecDeque<(f64, Point)>,
    /// Bidikan bergerak berapa kalau mouse digeser satu: kolom x dan kolom y.
    gain: [Point; 2],
    trail: Trail,
    /// Terakhir kelihatan di mana, dan geseran mouse yang terasa waktu itu.
    seen: Option<(Point, Point)>,
    misses: i32,
    /// Hasil ukuran: kapan gambarnya diambil, dan letak bidikannya di situ.
    sizes: Vec<(f64, Point)>,
    /// Dari mouse digerakkan sampai kelihatan di gambar. Tiap app dan tiap Mac beda, jadi diukur.
    lag: Option<f64>,
    /// Pemandangan sebelum ditekan, gambar terakhir, dan sudah tenang sejak kapan.
    start: Vec<[i32; 3]>,
    view: Vec<[i32; 3]>,
    quiet: Option<f64>,
    before: Vec<[i32; 3]>,
    /// Bidikannya sudah dipastikan dari geraknya, bukan cuma dari letak yang dikasih tahu.
    known: bool,
    /// Letak-letak terakhirnya, dan letak diamnya di tiap geseran waktu pelan-pelan.
    lately: VecDeque<(f64, Point)>,
    rests: Vec<Point>,
    slow: bool,
    /// Letaknya tepat sebelum mouse digeser buat mastiin.
    from: Option<Point>,
    doubts: u32,
    calm: Option<f64>,
    /// Selisih terakhir yang diperkirakan waktu dilepas.
    pub off: Option<f64>,
    pub why: Option<&'static str>,
}

/// Geseran buat mengukur. Bolak-balik, supaya goyangan alaminya bisa dipisahkan dari pengaruh mouse.
const PROBE: f64 = 44.0;
const AROUND: [Point; 5] = [
    [1.0, 1.0],
    [-1.0, 1.0],
    [-1.0, -1.0],
    [1.0, -1.0],
    [1.0, 1.0],
];

/// Bidikan = asal + goyangan yang pelan + gain x geseran. Dicari yang paling pas dari semua ukuran.
/// Hasilnya gain-nya dan sisa yang nggak bisa dijelaskan.
fn fit(all: &[(f64, Point, Point)], axis: usize) -> Option<([f64; 2], f64)> {
    const N: usize = 6;
    let (t0, t1) = (all.first()?.0, all.last()?.0);
    let long = (t1 - t0).max(1.0);
    let row = |t: f64, hand: Point| {
        let u = (t - t0) / long * 2.0 - 1.0;
        [1.0, u, u * u, u * u * u, hand[0] / 50.0, hand[1] / 50.0]
    };
    let mut m = [[0.0f64; N + 1]; N];
    for (t, hand, me) in all {
        let row = row(*t, *hand);
        for i in 0..N {
            for j in 0..N {
                m[i][j] += row[i] * row[j];
            }
            m[i][N] += row[i] * me[axis];
        }
    }
    for i in 0..N {
        let p = (i..N).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, p);
        if m[i][i].abs() < 1e-9 {
            return None;
        }
        for k in 0..N {
            if k != i {
                let q = m[k][i] / m[i][i];
                let base = m[i];
                for (v, b) in m[k].iter_mut().zip(base) {
                    *v -= q * b;
                }
            }
        }
    }
    let x: Vec<f64> = (0..N).map(|i| m[i][N] / m[i][i]).collect();
    let left = all.iter().map(|(t, hand, me)| {
        let made: f64 = row(*t, *hand).iter().zip(&x).map(|(a, b)| a * b).sum();
        (me[axis] - made).powi(2)
    });
    Some(([x[4] / 50.0, x[5] / 50.0], left.sum()))
}

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

impl Aimer {
    pub fn new(rule: Aim, f: &Frame, now: f64) -> (Self, Vec<Pull>) {
        let this = Self {
            me: Patch::new(f, rule.me, rule.tint, 26, 14),
            goal: Patch::new(f, rule.target, None, 9, 7),
            target: rule.target,
            phase: Phase::Pressed(now),
            begun: now,
            hand: [0.0; 2],
            past: VecDeque::from([(f64::NEG_INFINITY, [0.0; 2])]),
            gain: [[1.0, 0.0], [0.0, 1.0]],
            trail: Trail::default(),
            seen: None,
            misses: 0,
            sizes: vec![],
            lag: None,
            start: glance(f),
            view: glance(f),
            quiet: None,
            before: vec![],
            known: false,
            lately: VecDeque::new(),
            rests: vec![],
            slow: false,
            from: None,
            doubts: 0,
            calm: None,
            off: None,
            why: None,
            rule,
        };
        let mut this = this;
        if let Some(g) = &this.goal {
            this.target = [g.at[0] / f.w as f64 * 1000.0, g.at[1] / f.h as f64 * 1000.0];
        }
        let down = Pull::Down(this.rule.grab);
        (this, vec![down])
    }

    pub fn finished(&self) -> bool {
        matches!(self.phase, Phase::Done)
    }

    /// Tembakan berikutnya. Ukuran yang tadi masih berlaku, jadi langsung membidik.
    pub fn again(&mut self, f: &Frame, now: f64) -> Vec<Pull> {
        self.phase = Phase::Pressed(now);
        self.quiet = None;
        self.view = glance(f);
        self.begun = now;
        self.hand = [0.0; 2];
        self.past = VecDeque::from([(f64::NEG_INFINITY, [0.0; 2])]);
        self.trail = Trail::default();
        self.lately.clear();
        self.seen = None;
        // Bidikannya balik ke tempat semula, kurang lebih.
        self.misses = 4;
        self.calm = None;
        self.off = None;
        self.why = None;
        if let Some(m) = &mut self.me {
            let p = self.rule.me;
            m.at = [p[0] / 1000.0 * f.w as f64, p[1] / 1000.0 * f.h as f64];
        }
        vec![Pull::Down(self.rule.grab)]
    }

    /// Pemandangannya sudah balik kayak sebelum nembak, jadi siap buat yang berikutnya.
    pub fn is_ready(&self, f: &Frame) -> bool {
        changed(&self.start, &glance(f)) < 0.14
    }

    /// Telat yang diukur, dari mouse digerakkan sampai kelihatan.
    pub fn lag(&self) -> Option<f64> {
        self.lag
    }

    /// Letak sasaran dan bidikannya yang terakhir.
    pub fn where_now(&self) -> (Point, Option<Point>) {
        (self.target, self.seen.map(|s| s.0))
    }

    /// Geseran mouse yang sudah terasa di gambar ini.
    fn felt(&self, t: f64) -> Point {
        let at = self.past.iter().rev().find(|p| p.0 <= t);
        at.map_or([0.0; 2], |p| p.1)
    }

    fn push(&self, hand: Point) -> Point {
        let [x, y] = self.gain;
        [
            x[0] * hand[0] + y[0] * hand[1],
            x[1] * hand[0] + y[1] * hand[1],
        ]
    }

    fn drag(&mut self, t: f64, to: Point) -> Vec<Pull> {
        // Jangan sampai mouse-nya keluar jendela.
        let g = self.rule.grab;
        let at = [
            (g[0] + to[0]).clamp(4.0, 996.0),
            (g[1] + to[1]).clamp(4.0, 996.0),
        ];
        self.hand = minus(at, g);
        self.past.push_back((t, self.hand));
        while self.past.len() > 90 {
            self.past.pop_front();
        }
        vec![Pull::Drag(at)]
    }

    fn stop(&mut self, why: &'static str) -> Vec<Pull> {
        self.why = Some(why);
        self.phase = Phase::Done;
        vec![Pull::Up]
    }

    /// Yang diikuti ternyata bukan bidikannya. Cari lagi, daripada panahnya dilepas asal-asalan.
    fn doubt(&mut self, f: &Frame, t: f64, why: &'static str) -> Vec<Pull> {
        self.doubts += 1;
        if self.doubts > 2 && !self.slow && self.misses == 0 && self.seen.is_some() {
            // Kelihatan terus, cuma ukurannya kacau. Cara yang sabar dulu sebelum nyerah.
            return self.patiently(t);
        }
        if self.doubts > 3 || t - self.begun > self.rule.most * 0.6 {
            return self.stop(why);
        }
        self.known = false;
        self.lag = None;
        self.sizes.clear();
        self.gain = [[1.0, 0.0], [0.0, 1.0]];
        self.trail = Trail::default();
        self.before = copy(f);
        self.phase = Phase::Seek(0, t);
        let way = if self.doubts.is_multiple_of(2) {
            PROBE
        } else {
            -PROBE
        };
        self.drag(t, [way, way])
    }

    fn patiently(&mut self, t: f64) -> Vec<Pull> {
        self.slow = true;
        self.rests.clear();
        self.phase = Phase::Slow(0, t);
        self.drag(t, AROUND[0].map(|v| v * PROBE))
    }

    /// Rata-rata letaknya belakangan ini, kalau sudah nggak pindah lagi selain goyang.
    fn rested(&self, t: f64, since: f64) -> Option<Point> {
        const CALM: f64 = 190.0;
        if t - since < CALM + 130.0 {
            return None;
        }
        let part = |from: f64, to: f64| {
            let all = self.lately.iter().filter(|l| l.0 >= from && l.0 < to);
            let (n, x, y) = all.fold((0.0, 0.0, 0.0), |s, l| {
                (s.0 + 1.0, s.1 + l.1[0], s.2 + l.1[1])
            });
            (n > 1.0).then(|| [x / n, y / n])
        };
        let (a, b) = (
            part(t - CALM, t - CALM / 2.0)?,
            part(t - CALM / 2.0, t + 1.0)?,
        );
        let still = (a[0] - b[0]).hypot(a[1] - b[1]) < 13.0;
        // Yang goyangnya lebar nggak pernah benar-benar diam, jadi ada batasnya.
        (still || t - since > 700.0).then(|| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0])
    }

    /// Ukur dua-duanya sekaligus: seberapa jauh bidikannya ikut mouse, dan seberapa telat.
    fn measure(&self) -> Option<([Point; 2], f64, f64)> {
        let mut best: Option<([Point; 2], f64, f64)> = None;
        for step in 0..=75 {
            let lag = f64::from(step) * 4.0;
            let felt = |s: &(f64, Point)| (s.0, self.felt(s.0 - lag), s.1);
            let all: Vec<_> = self.sizes.iter().map(felt).collect();
            let (Some((x, a)), Some((y, b))) = (fit(&all, 0), fit(&all, 1)) else {
                continue;
            };
            if best.as_ref().is_none_or(|l| a + b < l.2) {
                best = Some(([[x[0], y[0]], [x[1], y[1]]], lag, a + b));
            }
        }
        // Sisa rata-rata yang nggak bisa dijelaskan oleh gerakan mouse.
        let n = self.sizes.len().max(1) as f64;
        best.map(|b| (b.0, b.1, (b.2 / n).sqrt()))
    }

    /// Satu gambar baru. `age`: umur gambarnya. `hand`: kira-kira waktu dari mouse digerakkan
    /// sampai kelihatan, dipakai sebelum yang sebenarnya diukur.
    pub fn step(&mut self, f: &Frame, t: f64, age: f64, hand: f64) -> Vec<Pull> {
        if self.finished() {
            return vec![];
        }
        let late = age + self.lag.unwrap_or(hand);
        let px = |p: Point| [p[0] / 1000.0 * f.w as f64, p[1] / 1000.0 * f.h as f64];
        let per = |p: Point| [p[0] / f.w as f64 * 1000.0, p[1] / f.h as f64 * 1000.0];
        // Sasarannya boleh bergerak. Waktu ketutup bidikannya, letak terakhirnya yang dipakai.
        if let Some(g) = &mut self.goal {
            let near = px(self.target);
            if let Some(p) = g.find(f, near, 7) {
                self.target = per(p);
            }
        }
        if self.me.is_none() {
            // Sebagian bidikan baru muncul setelah ditekan.
            self.me = Patch::new(f, self.rule.me, self.rule.tint, 26, 14);
        }
        // Dicari di tempat yang seharusnya, dihitung dari geseran mouse sejak terakhir kelihatan.
        let felt = self.felt(t - late);
        let near = match (self.seen, &self.me) {
            (Some((at, was)), _) => {
                let d = self.push(minus(felt, was));
                Some(px([at[0] + d[0], at[1] + d[1]]))
            }
            (None, Some(m)) => Some(m.at),
            _ => None,
        };
        let reach = (36 + self.misses * 14).min(130);
        let mut seen = near.and_then(|near| self.me.as_mut()?.find(f, near, reach));
        if let (None, Some((at, _)), true) = (seen, self.seen, self.misses > 0) {
            // Mouse-nya mungkin belum terasa di sana, jadi bidikannya masih di tempat yang tadi.
            seen = self.me.as_mut().and_then(|m| m.find(f, px(at), reach));
        }
        self.misses = if seen.is_some() { 0 } else { self.misses + 1 };
        if let Some(p) = seen {
            self.seen = Some((per(p), felt));
        }
        let now = glance(f);
        let moving = changed(&self.view, &now) > 0.1;
        self.view = now;
        self.quiet = match (moving, self.quiet) {
            (true, _) => None,
            (false, None) => Some(t),
            (false, q) => q,
        };
        match self.phase {
            Phase::Pressed(since) => {
                let settled = self.quiet.is_some_and(|q| t - q >= 50.0) && t - since >= 150.0;
                if !settled && t - since < 1100.0 {
                    return vec![];
                }
                // Sasarannya juga bisa membesar. Warnanya tetap, jadi tengahnya dicari lagi.
                if let Some(g) = self.goal.as_ref().filter(|g| g.fit < 0.82) {
                    if let Some(p) = Patch::new(f, self.target, Some(g.color), 12, 16) {
                        self.target = per(p.at);
                        self.goal = Some(p);
                    }
                }
                // Letak yang dikasih tahu cuma kira-kira, dan bisa kena benda lain yang sewarna.
                // Yang pertama selalu dipastikan dari geraknya.
                let sure = self.me.as_ref().is_some_and(|m| m.fit >= 0.74) && seen.is_some();
                if !(sure && self.known) {
                    self.from = seen.map(per).filter(|_| sure);
                    self.before = copy(f);
                    self.phase = Phase::Seek(0, t);
                    return self.drag(t, [PROBE, PROBE]);
                }
            }
            Phase::Seek(n, since) => {
                if t - since < 190.0 {
                    return vec![];
                }
                let felt = self.felt(t - late);
                let old = |tint: [i32; 3]| -> Vec<bool> {
                    self.before.iter().map(|c| apart(*c, tint) < 70).collect()
                };
                let tints = self.rule.tint.into_iter().chain(movers(f, &self.before));
                let rings = tints.filter_map(|tint| {
                    moved_ring(&mask(f, tint), &old(tint), f.w, f.h).map(|r| (tint, r))
                });
                let best = rings.max_by(|a, b| a.1 .2.total_cmp(&b.1 .2));
                let fits = self.me.as_ref().is_some_and(|m| m.fit >= 0.74) && seen.is_some();
                // Yang ditunjuk dari awal masih mirip dan memang ikut geser, jadi itu orangnya.
                // Nggak usah diganti sama benda lain yang kebetulan ikut gerak.
                let from = self.from.take();
                let follows = match (from, seen.map(per)) {
                    (Some(a), Some(b)) => (0..2).all(|k| (b[k] - a[k]).abs() > 9.0),
                    _ => false,
                };
                // Lingkaran yang nempel di situ berarti benda yang sama, dan tengahnya lebih pas.
                let same = best.is_some_and(|(_, (c, r, _))| {
                    seen.is_some_and(|p| (c[0] - p[0]).hypot(c[1] - p[1]) < r + 40.0)
                });
                // Belum ada yang bergerak sama sekali: Mac-nya lagi berat, bukan bidikannya hilang.
                if best.is_none() && !follows && t - since < 560.0 {
                    self.from = from;
                    return vec![];
                }
                if follows && !same && self.me.as_ref().is_some_and(|m| m.fit >= 0.9) {
                    self.known = true;
                } else if let Some((tint, (c, r, _))) = best {
                    let reach = (r + 6.0).round() as i32;
                    if let Some(p) = Patch::new(f, per(c), Some(tint), reach, 0) {
                        self.me = Some(p);
                        self.seen = Some((per(c), felt));
                        self.misses = 0;
                        self.known = true;
                    }
                } else if n < 3 && !fits {
                    // Sekali lagi ke arah sebaliknya. Melepas sekarang berarti panahnya kebuang.
                    self.before = copy(f);
                    self.phase = Phase::Seek(n + 1, t);
                    let way = if n % 2 == 0 { -PROBE } else { PROBE };
                    return self.drag(t, [way, way]);
                }
                if self.lag.is_some() {
                    self.phase = Phase::Track;
                    return vec![];
                }
                self.sizes.clear();
                self.phase = Phase::Probe(0, t);
                return self.drag(t, AROUND[0].map(|v| v * PROBE));
            }
            _ => {}
        }
        let Some(me) = seen.map(per) else {
            // Satu dua gambar yang kelewat itu biasa.
            let lost = self.misses > 7
                && t - self.begun > 1500.0
                && !matches!(self.phase, Phase::Track | Phase::Slow(..));
            return match t - self.begun > self.rule.most {
                true => self.stop("the thing you aim with could not be seen"),
                false if lost || self.misses > 14 => {
                    self.misses = 0;
                    self.doubt(f, t, "the thing you aim with could not be seen")
                }
                false => vec![],
            };
        };
        if t - self.begun > self.rule.most {
            return self.stop("it never lined up");
        }
        self.lately.push_back((t, me));
        while self.lately.front().is_some_and(|l| t - l.0 > 400.0) {
            self.lately.pop_front();
        }
        match self.phase {
            Phase::Seek(..) => vec![],
            Phase::Slow(n, since) => {
                let goal = [
                    self.target[0] + self.rule.aim[0],
                    self.target[1] + self.rule.aim[1],
                ];
                let ready = n > 4 && t - self.begun >= self.rule.least;
                let near = minus(goal, me);
                let Some(at) = self.rested(t, since) else {
                    return vec![];
                };
                if n < 4 {
                    self.rests.push(at);
                    self.phase = Phase::Slow(n + 1, t);
                    if n < 3 {
                        return self.drag(t, AROUND[n + 1].map(|v| v * PROBE));
                    }
                    let p = &self.rests;
                    let half = |a: usize, b: usize, c: usize, d: usize, k: usize| {
                        (p[a][k] - p[b][k] + p[c][k] - p[d][k]) / (4.0 * PROBE)
                    };
                    self.gain = [
                        [half(0, 1, 3, 2, 0), half(0, 1, 3, 2, 1)],
                        [half(0, 3, 1, 2, 0), half(0, 3, 1, 2, 1)],
                    ];
                    let weak = |g: &Point| g[0].hypot(g[1]) < 0.05;
                    if self.gain.iter().any(weak) {
                        return self.doubt(f, t, "it did not move when the mouse was dragged");
                    }
                } else {
                    let err = minus(goal, at);
                    let far = err[0].hypot(err[1]);
                    let long = ((t - since) / 1000.0).min(2.0);
                    let good = far < self.rule.tolerance * (1.0 + long);
                    if good && ready {
                        // Rata-ratanya sudah pas. Tinggal nunggu goyangannya lewat tengah.
                        if near[0].hypot(near[1]) < self.rule.tolerance * (1.0 + long) {
                            self.off = Some(far);
                            self.phase = Phase::Done;
                            return vec![Pull::Up];
                        }
                        return vec![];
                    }
                    if good {
                        self.phase = Phase::Slow(n + 1, since);
                        return vec![];
                    }
                }
                let err = minus(goal, at);
                let [x, y] = self.gain;
                let det = x[0] * y[1] - y[0] * x[1];
                if det.abs() < 1e-4 {
                    return self.doubt(f, t, "it only moves in one direction");
                }
                let to = [
                    self.hand[0] + (y[1] * err[0] - y[0] * err[1]) / det,
                    self.hand[1] + (x[0] * err[1] - x[1] * err[0]) / det,
                ];
                self.phase = Phase::Slow(n.max(4) + 1, t);
                self.drag(t, to)
            }
            Phase::Pressed(_) => {
                if self.slow {
                    return self.patiently(t);
                }
                if !self.sizes.is_empty() {
                    self.phase = Phase::Track;
                    return vec![];
                }
                self.phase = Phase::Probe(0, t);
                self.drag(t, AROUND[0].map(|v| v * PROBE))
            }
            Phase::Probe(n, since) => {
                self.sizes.push((t - age, me));
                if t - since < 84.0 {
                    return vec![];
                }
                if let Some(next) = AROUND.get(n + 1) {
                    self.phase = Phase::Probe(n + 1, t);
                    return self.drag(t, next.map(|v| v * PROBE));
                }
                let Some((mut gain, lag, rough)) = self.measure() else {
                    return self.doubt(f, t, "it could not be measured");
                };
                if rough > 9.0 && !self.slow {
                    // Kelihatan dan ikut geser, cuma telatnya berubah terus.
                    return self.patiently(t);
                }
                if rough > 9.0 {
                    return self.doubt(f, t, "it does not follow the mouse");
                }
                self.lag = Some(lag);
                for (k, g) in gain.iter_mut().enumerate() {
                    if g[0].hypot(g[1]) < 0.05 {
                        return self.doubt(f, t, "it did not move when the mouse was dragged");
                    }
                    // Hampir semua app gerakannya lurus. Sisanya dianggap goyangan.
                    if g[1 - k].abs() < g[k].abs() * 0.35 {
                        g[1 - k] = 0.0;
                    }
                }
                self.gain = gain;
                self.phase = Phase::Track;
                self.trail = Trail::default();
                // Letak terakhirnya dihitung ulang dengan telat yang benar.
                self.seen = Some((me, self.felt(t - age - lag)));
                vec![]
            }
            Phase::Track => {
                if !self.slow && t - self.begun > self.rule.least + 4200.0 {
                    return self.patiently(t);
                }
                // Yang tersisa setelah pengaruh mouse dibuang: posisi dasarnya dan goyangannya.
                let rest = minus(me, self.push(self.felt(t - late)));
                self.trail.push(t - late, rest);
                let Some(soon) = self.trail.soon(late) else {
                    return vec![];
                };
                let goal = [
                    self.target[0] + self.rule.aim[0],
                    self.target[1] + self.rule.aim[1],
                ];
                let err = minus(
                    goal,
                    [
                        soon[0] + self.push(self.hand)[0],
                        soon[1] + self.push(self.hand)[1],
                    ],
                );
                let far = err[0].hypot(err[1]);
                let real = minus(goal, me);
                let real = real[0].hypot(real[1]);
                // Makin lama makin mau nerima yang hampir pas. Nggak pernah dilepas itu lebih buruk.
                let long = ((t - self.begun - self.rule.least - 1800.0) / 1000.0).clamp(0.0, 4.0);
                let fine = self.rule.tolerance * (0.55 + 0.22 * long);
                let close = far < fine && real < self.rule.tolerance * (3.0 + long);
                self.calm = match (close, self.calm) {
                    (true, None) => Some(t),
                    (true, c) => c,
                    (false, _) => None,
                };
                let steady = self.calm.is_some_and(|c| t - c >= 48.0);
                if steady && t - self.begun >= self.rule.least {
                    self.off = Some(far);
                    self.phase = Phase::Done;
                    return vec![Pull::Up];
                }
                let [x, y] = self.gain;
                let det = x[0] * y[1] - y[0] * x[1];
                if det.abs() < 1e-4 {
                    return self.doubt(f, t, "it only moves in one direction");
                }
                let want = [
                    (y[1] * err[0] - y[0] * err[1]) / det,
                    (x[0] * err[1] - x[1] * err[0]) / det,
                ];
                // Makin dekat makin halus, supaya nggak bolak-balik melewatinya.
                let k = if far > 60.0 { 0.75 } else { 0.5 };
                let step = |v: f64| (v * k).clamp(-80.0, 80.0);
                let to = [self.hand[0] + step(want[0]), self.hand[1] + step(want[1])];
                self.drag(t, to)
            }
            Phase::Done => vec![],
        }
    }
}

/// "x,y" jadi titik, atau warna yang dicari di gambar.
pub fn spot(s: &str) -> Option<Point> {
    if color(s).is_some() {
        return None;
    }
    let n: Vec<f64> = s
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter_map(|n| n.parse().ok())
        .collect();
    match n[..] {
        [x, y] => Some([x, y]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 720;
    const H: usize = 480;

    /// Pemandangan yang ramai, kayak pohon dan rumput.
    fn scenery() -> Vec<u8> {
        let mut x = 9u32;
        (0..W * H)
            .flat_map(|i| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let n = (x >> 16) as u8 % 60;
                match i / W < H / 2 {
                    true => [60 + n, 120 + n, 140 + n, 255],
                    false => [50 + n / 2, 150 + n, 90 + n, 255],
                }
            })
            .collect()
    }

    fn ring(px: &mut [u8], p: Point, r: f64, thick: f64, c: [u8; 3]) {
        let (x, y) = (p[0] / 1000.0 * W as f64, p[1] / 1000.0 * H as f64);
        let o = r + thick;
        for py in (y - o).max(0.0) as usize..((y + o) as usize + 2).min(H) {
            for qx in (x - o).max(0.0) as usize..((x + o) as usize + 2).min(W) {
                let d = (qx as f64 + 0.5 - x).hypot(py as f64 + 0.5 - y);
                if d <= r + thick / 2.0 && d >= r - thick / 2.0 {
                    let i = (py * W + qx) * 4;
                    px[i..i + 3].copy_from_slice(&[c[2], c[1], c[0]]);
                }
            }
        }
    }

    /// Satu tembakan panah. `gain`: seberapa jauh bidikan ikut mouse. Hasilnya jarak dari tengah
    /// sasaran, dalam satuan 0..1000.
    fn shoot(
        gain: Point,
        start: Point,
        target: Point,
        drift: f64,
        seed: f64,
    ) -> Result<(f64, f64), &'static str> {
        shoot_in(gain, start, target, drift, seed, false)
    }

    /// `zoom`: begitu ditekan, pemandangannya membesar dan bidikannya jadi dua kali lipat dan
    /// pindah, persis kayak Archery World Tour.
    fn shoot_in(
        gain: Point,
        start: Point,
        target: Point,
        drift: f64,
        seed: f64,
        zoom: bool,
    ) -> Result<(f64, f64), &'static str> {
        shoot_told(gain, start, target, drift, seed, zoom, 7.0, true, 0.0)
    }

    /// `vague`: seberapa meleset letak bidikan yang dikasih tahu. `named`: warnanya disebut.
    #[allow(clippy::too_many_arguments)]
    fn shoot_told(
        gain: Point,
        start: Point,
        target: Point,
        drift: f64,
        seed: f64,
        zoom: bool,
        vague: f64,
        named: bool,
        slow: f64,
    ) -> Result<(f64, f64), &'static str> {
        let grown = move |t: f64| match zoom {
            true => (t / 380.0).clamp(0.0, 1.0),
            false => 0.0,
        };
        // Mac beneran: telatnya nggak ketahuan, gambarnya kadang kelewat, dan letak bidikannya
        // cuma dikira-kira.
        let comp = [8.0, 24.0, 45.0, 80.0][(seed * 10.0) as usize % 4];
        // Mac yang lagi berat berhenti `slow` milidetik tiap sebentar. Yang datang di situ, mouse
        // maupun gambar, baru kerasa setelahnya.
        let wave = move |t: f64| 5.0 + (slow - (t + seed * 90.0) % 620.0).max(0.0);
        let mut dice = (seed * 1000.0) as u32 + 5;
        let mut roll = move || {
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12345);
            f64::from((dice >> 16) as u16) / 65536.0
        };
        const TICK: f64 = 1000.0 / 60.0;
        let back = scenery();
        let grab = [560.0, 640.0];
        // Tangannya goyang, dan nggak pernah berhenti.
        let sway = |t: f64| {
            let t = t / 1000.0 + seed;
            [
                11.0 * (t * 4.1).sin() + 4.0 * (t * 11.0).sin(),
                9.0 * (t * 3.3 + 1.0).sin() + 4.0 * (t * 9.0).cos(),
            ]
        };
        let goal = |t: f64| {
            let g = grown(t);
            [
                target[0] + drift * t / 1000.0 + 4.0 * g,
                target[1] - 6.0 * g,
            ]
        };
        let mut moves: Vec<(f64, Point)> = vec![(f64::NEG_INFINITY, grab)];
        let sight = |moves: &[(f64, Point)], t: f64| {
            let m = moves.iter().rev().find(|m| m.0 <= t).unwrap().1;
            let s = sway(t);
            let g = grown(t);
            [
                start[0] + gain[0] * (m[0] - grab[0]) + s[0] + 85.0 * g,
                start[1] + gain[1] * (m[1] - grab[1]) + s[1] - 45.0 * g,
            ]
        };
        let draw = |t: f64, at: Point| {
            let big = grown(t);
            let mut px = match big > 0.0 {
                false => back.clone(),
                // Latarnya ikut membesar dari tengah.
                true => {
                    let k = 1.0 + 0.45 * big;
                    let from = |v: usize, all: usize| {
                        let mid = all as f64 / 2.0;
                        ((v as f64 - mid) / k + mid) as usize
                    };
                    (0..W * H)
                        .flat_map(|i| {
                            let j = (from(i / W, H) * W + from(i % W, W)) * 4;
                            [back[j], back[j + 1], back[j + 2], 255]
                        })
                        .collect()
                }
            };
            let grow = 1.0 + 0.5 * big;
            let g = goal(t);
            for (r, c) in [
                (22.0, [240, 240, 240]),
                (16.0, [40, 90, 200]),
                (10.0, [220, 60, 40]),
                (4.0, [250, 215, 40]),
            ] {
                ring(&mut px, g, r * grow / 2.0, r * grow, c);
            }
            let wide = 17.0 * (1.0 + big);
            ring(&mut px, at, wide, 4.0 + 2.0 * big, [15, 15, 18]);
            // Batang yang nyambung ke busurnya.
            let (x, y) = (
                (at[0] / 1000.0 * W as f64) as usize,
                (at[1] / 1000.0 * H as f64) as usize,
            );
            for qx in x + wide as usize + 2..(x + 60 + wide as usize).min(W) {
                for qy in y.saturating_sub(1)..(y + 2).min(H) {
                    let i = (qy * W + qx) * 4;
                    px[i..i + 3].copy_from_slice(&[18, 15, 15]);
                }
            }
            px
        };
        let first = draw(0.0, sight(&moves, 0.0));
        let frame = |px: &'static [u8]| Frame {
            w: W,
            h: H,
            row: W * 4,
            px,
        };
        let rule = Aim {
            target,
            me: [
                sight(&moves, 0.0)[0] + 2.0 * vague * (roll() - 0.5),
                sight(&moves, 0.0)[1] + 2.0 * vague * (roll() - 0.5),
            ],
            tint: named.then_some([15, 15, 18]),
            grab,
            aim: [0.0; 2],
            tolerance: 8.0,
            least: 700.0,
            most: 9000.0,
        };
        let (mut a, _) = Aimer::new(rule, &frame(Box::leak(first.into_boxed_slice())), 0.0);
        let mut t = 0.0;
        while t < 10_000.0 {
            t += TICK;
            if roll() < 0.2 || wave(t) > 6.0 {
                continue;
            }
            let age = 20.0 + 10.0 * roll();
            let then = t - age - comp;
            let px = draw(then, sight(&moves, then));
            let f = Frame {
                w: W,
                h: H,
                row: W * 4,
                px: &px,
            };
            for p in a.step(&f, t, age, 24.0) {
                match p {
                    Pull::Drag(p) => moves.push((t + wave(t), p)),
                    Pull::Up => {
                        if let Some(w) = a.why {
                            return Err(w);
                        }
                        let hit = sight(&moves, t + wave(t));
                        let g = goal(t + wave(t));
                        return Ok(((hit[0] - g[0]).hypot(hit[1] - g[1]), t));
                    }
                    Pull::Down(_) => {}
                }
            }
        }
        Err("nggak pernah dilepas")
    }

    #[test]
    fn arrows_land_in_the_yellow() {
        let mut off = vec![];
        let mut took = vec![];
        for (n, gain) in [
            [1.0, 1.0],
            [0.55, 0.5],
            [1.6, 1.4],
            [-0.8, -0.8],
            [0.7, -0.9],
        ]
        .iter()
        .enumerate()
        {
            for k in 0..3 {
                let start = [430.0 + 40.0 * k as f64, 470.0 + 30.0 * n as f64];
                let target = [360.0 + 60.0 * n as f64, 330.0 + 45.0 * k as f64];
                let (d, t) = shoot(*gain, start, target, 0.0, n as f64 * 1.7 + k as f64)
                    .unwrap_or_else(|e| panic!("{gain:?} {k}: {e}"));
                off.push(d);
                took.push(t);
            }
        }
        off.sort_by(f64::total_cmp);
        took.sort_by(f64::total_cmp);
        println!(
            "meleset tengahnya {:.1}, terjauh {:.1}, lama {:.0} ms",
            off[7], off[14], took[7]
        );
        assert!(off[7] < 5.0 && off[13] < 11.0, "{off:?}");
        assert!(took[7] < 2600.0, "{took:?}");
    }

    #[test]
    fn a_game_that_zooms_in_while_drawing_is_still_hit() {
        let mut off = vec![];
        for k in 0..8 {
            let gain = [[0.6, 0.6], [0.9, 0.8], [1.3, 1.2], [-0.7, -0.7]][k % 4];
            let start = [395.0 + 9.0 * k as f64, 470.0 + 7.0 * k as f64];
            let target = [390.0 + 12.0 * k as f64, 420.0 + 6.0 * k as f64];
            let got = shoot_in(gain, start, target, 0.0, 0.3 + 0.7 * k as f64, true);
            off.push(got.unwrap_or_else(|e| panic!("{k} {gain:?}: {e}")).0);
        }
        off.sort_by(f64::total_cmp);
        println!("nge-zoom: {off:.1?}");
        assert!(off[4] < 6.0 && off[6] < 12.0, "{off:?}");
    }

    #[test]
    fn a_vague_or_nameless_sight_is_found_by_how_it_moves() {
        let mut off = vec![];
        for k in 0..10 {
            let gain = [
                [0.6, 0.6],
                [1.0, 0.9],
                [1.3, 1.2],
                [-0.7, -0.7],
                [0.62, 0.62],
            ][k % 5];
            let start = [440.0 + 8.0 * k as f64, 500.0 + 6.0 * k as f64];
            let target = [400.0 + 10.0 * k as f64, 430.0 + 5.0 * k as f64];
            // Letaknya meleset sampai 5 persen layar, dan warnanya sering nggak disebut.
            let got = shoot_told(
                gain,
                start,
                target,
                0.0,
                0.2 + 0.9 * k as f64,
                k % 3 == 0,
                50.0,
                k % 2 == 0,
                0.0,
            );
            off.push(got.unwrap_or_else(|e| panic!("{k} {gain:?}: {e}")).0);
        }
        off.sort_by(f64::total_cmp);
        println!("asal tunjuk: {off:.1?}");
        assert!(off[5] < 6.0 && off[8] < 12.0, "{off:?}");
    }

    /// Mesin yang tersendat: mouse-nya baru terasa sampai seperempat detik kemudian. Boleh kurang
    /// tepat, tapi bidikannya nggak boleh hilang.
    #[test]
    fn a_struggling_computer_still_gets_its_arrow_off() {
        let mut off = vec![];
        for k in 0..12 {
            let start = [560.0 + 6.0 * k as f64, 520.0 + 5.0 * k as f64];
            let got = shoot_told(
                [0.62, 0.62],
                start,
                [421.0, 524.0],
                0.0,
                0.4 + 0.63 * k as f64,
                false,
                7.0,
                k % 2 == 0,
                240.0,
            );
            off.push(got.map_or_else(
                |e| {
                    println!("{k}: {e}");
                    999.0
                },
                |g| g.0,
            ));
        }
        off.sort_by(f64::total_cmp);
        println!("tersendat: {off:.0?}");
        assert!(off[9] < 40.0 && off[11] < 900.0, "{off:?}");
    }

    #[test]
    fn a_target_that_moves_is_still_hit() {
        let (d, _) = shoot([0.8, 0.8], [450.0, 520.0], [380.0, 360.0], 22.0, 0.4).unwrap();
        assert!(d < 12.0, "{d}");
    }

    #[test]
    fn what_cannot_be_moved_is_admitted() {
        let e = shoot([0.0, 0.0], [450.0, 520.0], [380.0, 360.0], 0.0, 0.0);
        assert!(e.is_err(), "{e:?}");
        assert_eq!(spot("420, 310.5"), Some([420.0, 310.5]));
        assert_eq!(spot("#101010"), None);
    }
}

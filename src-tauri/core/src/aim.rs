//! Membidik: mouse ditahan dan digeser sambil terus melihat bidikannya, dikoreksi puluhan kali per
//! detik, lalu dilepas tepat waktu pas. Berlaku buat apa pun yang harus digeser sampai cocok:
//! panahan, ketapel, slider, atau menempelkan gambar ke garisnya.
//!
//! Nggak ada yang diasumsikan soal app-nya. Seberapa jauh bidikannya ikut bergerak waktu mouse
//! digeser diukur sendiri di awal, termasuk kalau arahnya terbalik.

use crate::reflex::{apart, color, sample, Finder, Frame, Point, Reflex, Trail, Zone};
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
    /// Cocok di mana-mana, misalnya cuma sepotong latar. Yang begini kelihatannya selalu ada persis
    /// di tempat yang ditebak, jadi nggak membuktikan apa-apa.
    plain: bool,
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
        if on.len() < 10 {
            return None;
        }
        let mut new = Self {
            on: thin(on),
            off: thin(off),
            color: tint,
            at: [cx, cy],
            fit: 1.0,
            plain: false,
        };
        let d = reach.max(8);
        let around = [(d, 0), (-d, 0), (0, d), (0, -d), (d, d), (-d, -d)];
        let like = |(x, y): &(i32, i32)| new.score(f, cx as i32 + x, cy as i32 + y) > 0.7;
        new.plain = around.iter().filter(|p| like(p)).count() >= 3;
        Some(new)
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
/// Dicari di sekitar `near`: yang jauh dari letak yang dikasih tahu makin nggak dipercaya.
fn moved_ring(
    now: &[bool],
    before: &[bool],
    w: usize,
    h: usize,
    near: Point,
) -> Option<(Point, f64, f64)> {
    const ANGLES: usize = 32;
    const FAR: usize = 80;
    // Pinggirnya ditebelin, supaya nggak perlu dicek satu-satu: ini dipanggil jutaan kali.
    let row = w + FAR * 2;
    let mut fresh = vec![false; row * (h + FAR * 2)];
    for y in 0..h {
        for x in 0..w {
            fresh[(y + FAR) * row + x + FAR] = now[y * w + x] && !before[y * w + x];
        }
    }
    let new = |x: usize, y: usize| fresh[(y + FAR) * row + x + FAR];
    // Dicari di sekitar yang berubah aja.
    let (mut x0, mut y0, mut x1, mut y1, mut n) = (w, h, 0, 0, 0usize);
    let reach = w as f64 * 0.3;
    let span = |c: f64, all: usize| {
        let from = (c - reach).clamp(0.0, all as f64) as usize;
        from..(c + reach).clamp(0.0, all as f64) as usize
    };
    for y in span(near[1], h) {
        for x in span(near[0], w) {
            if new(x, y) {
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
    let steps: Vec<[isize; ANGLES]> = (0..FAR)
        .map(|r| {
            std::array::from_fn(|k| {
                let (c, s) = ways[k];
                let r = r as f64;
                (r * s).round() as isize * row as isize + (r * c).round() as isize
            })
        })
        .collect();
    let cover = |cx: i32, cy: i32, r: i32| -> f64 {
        if cx < 0 || cy < 0 || cx as usize >= w || cy as usize >= h || r < 1 {
            return 0.0;
        }
        let mid = ((cy as usize + FAR) * row + cx as usize + FAR) as isize;
        let (near, far) = (&steps[r as usize], &steps[r as usize + 1]);
        let (mut hit, mut miss) = (0, 0);
        for k in 0..ANGLES {
            if fresh[(mid + near[k]) as usize] || fresh[(mid + far[k]) as usize] {
                hit += 1;
            } else {
                miss += 1;
                if miss > ANGLES * 3 / 10 || (k < 8 && miss > 4) {
                    return 0.0;
                }
            }
        }
        f64::from(hit) / ANGLES as f64
    };
    // Di tempat yang ramai, misalnya daun yang tersingkap, lingkaran mana pun kelihatan penuh.
    // Lingkaran beneran cuma penuh di garisnya, bukan di dalam dan di luarnya.
    let around = |cx: i32, cy: i32, r: i32| -> f64 {
        let mid = ((cy as usize + FAR) * row + cx as usize + FAR) as isize;
        let sides = [r - 7, r - 5, r + 6, r + 8];
        let sides = sides.iter().filter(|r| (3..FAR as i32).contains(*r));
        let (mut hit, mut all) = (0, 0);
        for r in sides {
            for d in &steps[*r as usize] {
                all += 1;
                hit += i32::from(fresh[(mid + d) as usize]);
            }
        }
        f64::from(hit) / f64::from(all.max(1))
    };
    let most = 76.min(w.min(h) as i32 / 2 - 2);
    let mut best = (0.0, 0, 0, 0.0);
    let mut most_sure = 0.0;
    for cy in (y0 as i32..=y1 as i32).step_by(2) {
        for cx in (x0 as i32..=x1 as i32).step_by(2) {
            let far = (f64::from(cx) - near[0]).hypot(f64::from(cy) - near[1]) / reach;
            for r in 6..most {
                let c = cover(cx, cy, r);
                if c <= 0.0 {
                    continue;
                }
                // Yang sama penuhnya, yang lebih besar yang lebih meyakinkan.
                let c = c + f64::from(r) * 0.0008;
                if c - far * 0.3 <= most_sure {
                    continue;
                }
                let sure = c - far * 0.3 - around(cx, cy, r) * 0.8;
                if sure > most_sure {
                    most_sure = sure;
                    best = (c, cx, cy, f64::from(r));
                }
            }
        }
    }
    if best.0 < 0.72 || around(best.1, best.2, best.3 as i32) > 0.35 {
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
                let r = best.3 as i32 + r;
                let c = cover(cx, cy, r.min(FAR as i32 - 2));
                if r >= 5 && c > best.0 - 0.08 {
                    let k = c.powi(8);
                    sum += k;
                    sx += k * f64::from(cx);
                    sy += k * f64::from(cy);
                    sr += k * f64::from(r);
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
    /// Tempat mouse-nya mulai ditekan, dan sejauh mana boleh digeser.
    pub grab: Point,
    pub room: Zone,
    /// Geser dari sasarannya, misalnya melawan angin.
    pub aim: Point,
    pub tolerance: f64,
    /// Paling sebentar ditahan segini sebelum dilepas, misalnya sampai busurnya penuh.
    pub least: f64,
    /// Paling lama per tembakan.
    pub most: f64,
}

/// Gimana bidikannya ngejawab mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// Ikut letak mouse-nya. Angkanya seberapa lembam, dalam milidetik.
    Place(f64),
    /// Kayak joystick: makin jauh digeser dari tempat ditekan, makin cepat jalannya. Angkanya
    /// berapa lama sampai lajunya berubah.
    Rate(f64),
}

/// Jejak tangannya, sudah dihitung jadi jejak yang seharusnya kebaca di bidikannya: sejak kapan,
/// letak mouse, letak bidikan, dan lajunya di awal potongan itu.
type Path = Vec<(f64, Point, Point, Point)>;

/// Letak dan lajunya setelah `long` milidetik dengan mouse di `hand`.
fn roll(way: Way, hand: Point, from: Point, speed: Point, long: f64) -> (Point, Point) {
    let (mut p, mut v) = (from, speed);
    for k in 0..2 {
        match way {
            Way::Place(0.0) => p[k] = hand[k],
            Way::Place(tau) => p[k] = hand[k] + (from[k] - hand[k]) * (-long / tau).exp(),
            Way::Rate(tau) => {
                let fade = if tau > 0.0 {
                    1.0 - (-long / tau).exp()
                } else {
                    1.0
                };
                p[k] += (hand[k] * long + (v[k] - hand[k]) * tau * fade) / 1000.0;
                v[k] += (hand[k] - v[k]) * fade;
            }
        }
    }
    (p, v)
}

impl Way {
    fn is_rate(self) -> bool {
        matches!(self, Way::Rate(_))
    }
}

/// Seluruh jendelanya, disisain pinggirnya sedikit.
const WINDOW: Zone = [4.0, 4.0, 996.0, 996.0];

impl Aim {
    /// Dari aturannya model. Sasaran dan bidikannya boleh titik, boleh warna.
    pub fn plan(rule: &Reflex, f: &Frame) -> Result<Self, String> {
        let place = |s: &str, what: &str| -> Result<Point, String> {
            if let Some(p) = spot(s) {
                return Ok(p);
            }
            if color(s).is_none() {
                return Err(format!(
                    "for aim, `{what}` must be a spot \"x,y\" or a colour"
                ));
            }
            let found = Finder::new(s, f)?.find(f, rule.area);
            let first = found.first().map(|b| b.at);
            first.ok_or_else(|| {
                format!("nothing of the colour of `{what}` is there, give the spot \"x,y\" instead")
            })
        };
        let (target, me) = (place(&rule.find, "find")?, place(&rule.me, "me")?);
        let inside = |z: &Zone, p: Point| p[0] > z[0] && p[0] < z[2] && p[1] > z[1] && p[1] < z[3];
        let mut grab = rule.spot.unwrap_or(me);
        // Di luar kotak game-nya geserannya nggak kerasa, jadi jangan mulai dari pinggirnya.
        let game = rule.area.filter(|z| {
            z[2] - z[0] > 150.0 && z[3] - z[1] > 150.0 && inside(z, me) && inside(z, target)
        });
        if let Some(z) = game {
            for k in 0..2 {
                let edge = (z[k + 2] - z[k]) * 0.18;
                if (grab[k] - me[k]).abs() > 60.0 {
                    grab[k] = grab[k].clamp(z[k] + edge, z[k + 2] - edge);
                }
            }
        } else if (grab[0] - me[0]).hypot(grab[1] - me[1]) > 120.0 {
            // Kotaknya nggak dikasih tahu. Kalau yang ditekan bukan benda apa-apa, berarti boleh di
            // mana aja, dan makin dekat ke bidikannya makin banyak tempat buat digeser.
            let there = [
                grab[0] + (me[0] - grab[0]) * 0.12,
                grab[1] + (me[1] - grab[1]) * 0.12,
            ];
            if Patch::new(f, there, None, 9, 0).is_none_or(|p| p.plain) {
                (0..2).for_each(|k| grab[k] += (me[k] - grab[k]) * 0.45);
            }
        }
        Ok(Self {
            target,
            me,
            tint: color(&rule.me_color),
            grab,
            room: game.map_or(WINDOW, |z| [z[0] + 3.0, z[1] + 3.0, z[2] - 3.0, z[3] - 3.0]),
            aim: rule.aim,
            tolerance: rule.tolerance.clamp(2.0, 60.0),
            least: rule.draw as f64,
            most: (rule.ms as f64).clamp(1500.0, 60_000.0),
        })
    }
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
    /// Sama sabarnya, buat yang jawabannya kayak joystick: disentil sebentar, balik ke tengah, lalu
    /// ditunggu diam. Yang terakhir: sudah balik ke tengah atau belum.
    Pulse(usize, f64, bool),
    Done,
}

/// Ukuran yang terbukti: jawaban bidikannya ke geseran mouse.
#[derive(Clone, Copy)]
struct Proven {
    way: Way,
    gain: [Point; 2],
    lag: Option<f64>,
    pace: f64,
    slow: bool,
}

/// Satu tembakan dari ditekan sampai dilepas.
pub struct Aimer {
    rule: Aim,
    phase: Phase,
    me: Option<Patch>,
    goal: Option<Patch>,
    covered: bool,
    /// Letak sasaran, 0 sampai 1000.
    target: Point,
    begun: f64,
    /// Geseran mouse dari `grab`, dan riwayatnya.
    hand: Point,
    past: VecDeque<(f64, Point)>,
    /// Bidikan bergerak berapa kalau mouse digeser satu: kolom x dan kolom y.
    gain: [Point; 2],
    way: Way,
    trail: Trail,
    /// Terakhir kelihatan di mana, dan geseran mouse yang terasa waktu itu.
    seen: Option<(Point, Point)>,
    misses: i32,
    /// Hasil ukuran: kapan gambarnya diambil, dan letak bidikannya di situ.
    sizes: Vec<(f64, Point)>,
    /// Letak sasarannya sebelum ditekan, dan selama diukur.
    still: Point,
    goals: Vec<Point>,
    /// Dari mouse digerakkan sampai kelihatan di gambar. Tiap app dan tiap Mac beda, jadi diukur.
    lag: Option<f64>,
    /// Pemandangan sebelum ditekan, gambar terakhir, dan sudah tenang sejak kapan.
    start: Vec<[i32; 3]>,
    view: Vec<[i32; 3]>,
    viewed: f64,
    quiet: Option<f64>,
    /// Pemandangannya sudah pernah berubah sejak ditekan.
    stirred: bool,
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
    /// Ukuran yang dipakai waktu tembakan yang terakhir berhasil dilepas, dan sudah dicoba lagi atau
    /// belum di tembakan ini.
    proven: Option<Proven>,
    leaned: bool,
    calm: Option<f64>,
    /// Selisih terakhir yang diperkirakan waktu dilepas.
    pub off: Option<f64>,
    pub why: Option<&'static str>,
    /// Jalan ceritanya, buat nyari tahu kenapa meleset. Nggak dibaca model.
    pub tale: Vec<String>,
    told: Option<f64>,
    /// Sudah berapa ukuran sejak terakhir dihitung ulang.
    fresh: usize,
    /// Yang tersisa setelah pengaruh mouse dibuang, buat tahu hanyutnya ke mana.
    left: VecDeque<(f64, Point)>,
    /// Sudah berapa kali bolak-balik melewati sasarannya, dan terakhir di sebelah mana.
    swings: u32,
    side: Point,
    /// Terakhir dicek makin dekat atau nggak: kapan, dan seberapa jauh waktu itu.
    mark: Option<(f64, f64)>,
    /// Lama tiap geseran buat mengukur. Dipanjangin kalau ukurannya ternyata salah.
    pace: f64,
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

/// Hasil ukuran.
#[derive(Clone, Copy, Debug)]
struct Measure {
    way: Way,
    gain: [Point; 2],
    lag: f64,
    rough: f64,
}

/// Bidikan = asal + goyangan yang pelan + gain x geseran. Dicari yang paling pas dari semua ukuran.
/// Hasilnya gain-nya dan sisa yang nggak bisa dijelaskan.
/// `bend`: goyangannya boleh sebengkok apa. Geser ke samping dianggap nggak ngaruh ke atas bawah:
/// yang begitu hampir nggak ada, dan kalau dibolehin, goyangan gampang kebaca sebagai jawaban.
fn fit(all: &[(f64, Point, Point)], axis: usize, bend: usize) -> Option<([f64; 2], f64)> {
    const N: usize = 6;
    let (t0, t1) = (all.first()?.0, all.last()?.0);
    let long = (t1 - t0).max(1.0);
    let row = |t: f64, hand: Point| {
        let u = (t - t0) / long * 2.0 - 1.0;
        let on = |n: usize, v: f64| if bend >= n { v } else { 0.0 };
        let sway = [on(2, u * u), on(3, u * u * u)];
        let on = |k: usize| {
            if k == axis {
                hand[k] / 50.0
            } else {
                0.0
            }
        };
        [1.0, u, sway[0], sway[1], on(0), on(1)]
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
    // Yang nggak dipakai dibiarkan nol.
    (bend + 1..4).for_each(|i| m[i][i] = 1.0);
    m[5 - axis][5 - axis] = 1.0;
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
        // Yang ketutup bidikannya gampang ketuker sama bidikannya. Kalau warnanya mirip, letak yang
        // dikasih tahu yang dipakai.
        let over = minus(rule.me, rule.target);
        let covered = over[0].hypot(over[1]) < 70.0;
        let own = rule.tint.unwrap_or_else(|| sample(f, rule.me));
        let goal = Patch::new(f, rule.target, None, 9, if covered { 3 } else { 7 });
        let goal = goal.filter(|g| !covered || apart(g.color, own) > 120);
        let this = Self {
            me: Patch::new(f, rule.me, rule.tint, 26, 14),
            goal,
            covered,
            target: rule.target,
            phase: Phase::Pressed(now),
            begun: now,
            hand: [0.0; 2],
            past: VecDeque::from([(f64::NEG_INFINITY, [0.0; 2])]),
            gain: [[1.0, 0.0], [0.0, 1.0]],
            way: Way::Place(0.0),
            trail: Trail::default(),
            seen: None,
            misses: 0,
            sizes: vec![],
            still: rule.target,
            goals: vec![],
            lag: None,
            start: glance(f),
            view: glance(f),
            viewed: now,
            quiet: None,
            stirred: false,
            before: vec![],
            known: false,
            lately: VecDeque::new(),
            rests: vec![],
            slow: false,
            from: None,
            doubts: 0,
            proven: None,
            leaned: false,
            calm: None,
            off: None,
            why: None,
            tale: vec![],
            told: None,
            fresh: 0,
            left: VecDeque::new(),
            swings: 0,
            side: [0.0; 2],
            mark: None,
            pace: 84.0,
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
        self.stirred = false;
        self.view = glance(f);
        self.viewed = now;
        self.begun = now;
        self.doubts = 0;
        self.leaned = false;
        // Cara megangnya masih sama kayak tembakan yang barusan pas.
        self.lean();
        self.hand = [0.0; 2];
        self.past = VecDeque::from([(f64::NEG_INFINITY, [0.0; 2])]);
        self.trail = Trail::default();
        self.lately.clear();
        self.left.clear();
        self.swings = 0;
        self.side = [0.0; 2];
        self.mark = None;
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

    /// Bidikannya barusan hilang dari pandangan.
    pub fn lost(&self) -> bool {
        self.misses == 5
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

    /// Yang sudah dikerjakan tangannya sampai saat itu: letaknya, atau jumlah geserannya selama ini
    /// kalau jawabannya kayak joystick.
    fn made(&self, way: Way, t: f64) -> Point {
        if way == Way::Place(0.0) {
            return self.felt(t);
        }
        Self::on(way, &self.path(way), t).0
    }

    fn path(&self, way: Way) -> Path {
        let mut out: Path = Vec::with_capacity(self.past.len());
        let (mut p, mut v) = ([0.0; 2], [0.0; 2]);
        for (from, hand) in self.past.iter().filter(|p| p.0.is_finite()) {
            if let Some((then, held, ..)) = out.last() {
                (p, v) = roll(way, *held, p, v, from - then);
            }
            out.push((*from, *hand, p, v));
        }
        out
    }

    /// Letak dan lajunya di saat `t`.
    fn on(way: Way, path: &Path, t: f64) -> (Point, Point) {
        let n = path.partition_point(|p| p.0 <= t);
        match n.checked_sub(1).map(|n| path[n]) {
            Some((from, hand, p, v)) => roll(way, hand, p, v, t - from),
            None => ([0.0; 2], [0.0; 2]),
        }
    }

    fn push(&self, hand: Point) -> Point {
        let [x, y] = self.gain;
        [
            x[0] * hand[0] + y[0] * hand[1],
            x[1] * hand[0] + y[1] * hand[1],
        ]
    }

    /// Geseran buat nyoba-nyoba, duluan ke arah bidikannya: ke situ pasti ada tempatnya.
    fn probe(&self, way: Point) -> Point {
        let d = minus(self.rule.me, self.rule.grab);
        let sign = |k: usize| if d[k] < -80.0 { -1.0 } else { 1.0 };
        [way[0] * sign(0) * PROBE, way[1] * sign(1) * PROBE]
    }

    fn drag(&mut self, t: f64, to: Point) -> Vec<Pull> {
        // Jangan sampai mouse-nya keluar dari tempatnya.
        let (g, z) = (self.rule.grab, self.rule.room);
        let keep = |k: usize| {
            let (a, b) = (z[k].min(g[k]), z[k + 2].max(g[k]));
            (g[k] + to[k]).clamp(a, b)
        };
        let at = [keep(0), keep(1)];
        self.hand = minus(at, g);
        self.past.push_back((t, self.hand));
        while self.past.len() > 1500 {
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
        // Tadi bisa pakai ukuran yang itu. Layar yang nyendat sebentar bikin ukuran barunya kacau.
        if self.known && !self.leaned && self.lean() {
            self.leaned = true;
            self.phase = Phase::Track;
            self.mark = None;
            return vec![];
        }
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
        self.way = Way::Place(0.0);
        self.trail = Trail::default();
        self.before = copy(f);
        self.phase = Phase::Seek(0, t);
        let way = if self.doubts.is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        let to = self.probe([way; 2]);
        self.drag(t, to)
    }

    /// Pakai lagi ukuran dari tembakan yang berhasil.
    fn lean(&mut self) -> bool {
        let Some(p) = self.proven else { return false };
        (self.way, self.gain, self.lag) = (p.way, p.gain, p.lag);
        (self.pace, self.slow) = (p.pace, p.slow);
        self.trail = Trail::default();
        self.left.clear();
        true
    }

    /// Lepas: ukurannya terbukti.
    fn loose(&mut self, off: f64) -> Vec<Pull> {
        self.off = Some(off);
        self.phase = Phase::Done;
        self.proven = Some(Proven {
            way: self.way,
            gain: self.gain,
            lag: self.lag,
            pace: self.pace,
            slow: self.slow,
        });
        vec![Pull::Up]
    }

    /// Bidikannya sering nutupin sasarannya, jadi yang kekunci bisa bidikannya sendiri. Sasaran yang
    /// ikut ke mana pun bidikannya pergi itu bukan sasaran: letak yang semula yang dipakai.
    fn unstick(&mut self) {
        let goals = std::mem::take(&mut self.goals);
        let (Some(g), Some(s)) = (goals.first(), self.sizes.first()) else {
            return;
        };
        let (mut own, mut both) = (0.0, 0.0);
        for (goal, (_, me)) in goals.iter().zip(&self.sizes) {
            let (a, b) = (minus(*goal, *g), minus(*me, s.1));
            own += b[0] * b[0] + b[1] * b[1];
            both += a[0] * b[0] + a[1] * b[1];
        }
        if own > 60.0 && both > own * 0.5 {
            self.goal = None;
            self.target = self.still;
        }
    }

    /// Ukuran awalnya cuma dari sekejap, jadi dibenerin terus sambil jalan. Selama mouse-nya masih
    /// banyak gerak, ukurannya makin tepat, dan kalau bolak-balik justru paling gampang diukur.
    /// Setelah dekat geserannya kecil, dan yang keukur tinggal goyangannya: ukuran lama dipakai.
    fn refine(&mut self, t: f64, me: Point) {
        self.sizes.push((t, me));
        while self.sizes.first().is_some_and(|s| t - s.0 > 1900.0) {
            self.sizes.remove(0);
        }
        self.fresh += 1;
        if self.fresh < 8 || self.sizes.len() < 12 {
            return;
        }
        self.fresh = 0;
        let near = |tau: f64| Way::Rate(tau);
        let Some(m) = self.measure(&[near(0.0), near(60.0), near(120.0), near(200.0)]) else {
            return;
        };
        // Sejauh mana mouse-nya mestinya mindahin bidikannya selama itu.
        let path = self.path(m.way);
        let all = self.sizes.iter();
        let all: Vec<Point> = all.map(|s| Self::on(m.way, &path, s.0 - m.lag).0).collect();
        let wide = |k: usize| {
            let on = all.iter().map(|p| p[k]);
            let far = on.clone().fold(f64::MIN, f64::max) - on.fold(f64::MAX, f64::min);
            far * m.gain[k][k].abs()
        };
        let sane = (0..2).all(|k| {
            let (a, b) = (self.gain[k][k], m.gain[k][k]);
            a * b > 0.0 && (0.4..2.5).contains(&(b / a))
        });
        if sane && m.rough < 6.0 && wide(0).max(wide(1)) > 24.0 {
            (self.way, self.lag) = (m.way, Some(m.lag));
            let old = self.gain;
            for k in 0..2 {
                // Sumbu yang hampir nggak digerakkan ikut perubahan sumbu yang satunya.
                let other = m.gain[1 - k][1 - k] / old[1 - k][1 - k];
                let new = match wide(k) > 16.0 {
                    true => m.gain[k][k],
                    false => old[k][k] * other,
                };
                self.gain[k] = [0.0; 2];
                self.gain[k][k] = new;
            }
            self.trail = Trail::default();
            self.left.clear();
        }
    }

    fn patiently(&mut self, t: f64) -> Vec<Pull> {
        self.slow = true;
        self.rests.clear();
        if self.way.is_rate() {
            self.phase = Phase::Pulse(0, t, true);
            return self.drag(t, [0.0; 2]);
        }
        self.phase = Phase::Slow(0, t);
        {
            let to = self.probe(AROUND[0]);
            self.drag(t, to)
        }
    }

    /// Sudah disetir hampir sedetik tapi nggak makin dekat, berarti ukurannya yang salah. Diukur
    /// lagi, lebih pelan dan lebih lama: yang tersendat jawabannya datang belakangan.
    fn astray(&mut self, t: f64, far: f64) -> Option<Vec<Pull>> {
        let (then, was) = *self.mark.get_or_insert((t, far));
        // Yang malah kabur menjauh nggak usah ditunggu.
        let away = far > was + 45.0 && t - then > 220.0;
        if t - then < 850.0 && !away {
            return None;
        }
        self.mark = Some((t, far));
        if far < self.rule.tolerance * 4.0 || far < was * 0.75 || self.pace > 200.0 || self.slow {
            return None;
        }
        self.pace *= 2.2;
        self.mark = None;
        self.sizes.clear();
        self.goals.clear();
        self.left.clear();
        self.trail = Trail::default();
        self.lag = None;
        self.way = Way::Place(0.0);
        self.gain = [[1.0, 0.0], [0.0, 1.0]];
        self.phase = Phase::Probe(0, t);
        let to = self.probe(AROUND[0]);
        Some(self.drag(t, to))
    }

    /// Membidik yang jawabannya kayak joystick: mouse-nya nentuin laju, bukan letak.
    fn steer(&mut self, f: &Frame, t: f64, age: f64, me: Point) -> Vec<Pull> {
        self.refine(t - age, me);
        let late = age + self.lag.unwrap_or(0.0);
        let path = self.path(self.way);
        let rest = minus(me, self.push(Self::on(self.way, &path, t - late).0));
        self.left.push_back((t - late, rest));
        while self.left.front().is_some_and(|l| t - late - l.0 > 360.0) {
            self.left.pop_front();
        }
        // Hanyutnya sendiri, misalnya tangan yang goyang. Dari beberapa gambar, soalnya yang dari
        // dua gambar aja isinya getaran.
        let n = self.left.len() as f64;
        let mean = |of: &dyn Fn(&(f64, Point)) -> f64| self.left.iter().map(of).sum::<f64>() / n;
        let mt = mean(&|l| l.0);
        let vt = mean(&|l| (l.0 - mt).powi(2));
        let (mut base, mut drift) = ([0.0; 2], [0.0; 2]);
        for k in 0..2 {
            let mp = mean(&|l| l.1[k]);
            if n > 5.0 && vt > 400.0 {
                drift[k] = mean(&|l| (l.0 - mt) * (l.1[k] - mp)) / vt;
            }
            base[k] = mp + drift[k] * (t - mt);
        }
        // Letak dan lajunya begitu semua geseran sampai sekarang sudah terasa.
        let (there, speed) = Self::on(self.way, &path, t);
        let (there, speed) = (self.push(there), self.push(speed));
        let goal = [
            self.target[0] + self.rule.aim[0],
            self.target[1] + self.rule.aim[1],
        ];
        let err = minus(goal, [base[0] + there[0], base[1] + there[1]]);
        let far = err[0].hypot(err[1]);
        let real = minus(goal, me);
        let real = real[0].hypot(real[1]);
        if let Some(out) = self.astray(t, real) {
            return out;
        }
        let long = ((t - self.begun - self.rule.least - 1800.0) / 1000.0).clamp(0.0, 4.0);
        let fine = self.rule.tolerance * (0.55 + 0.22 * long);
        // Yang masih melaju bakal lewat.
        let slide = [err[0] - speed[0] * 0.06, err[1] - speed[1] * 0.06];
        let slide = slide[0].hypot(slide[1]);
        let close = far.max(slide * 0.8) < fine && real < fine * 1.8;
        self.calm = match (close, self.calm) {
            (true, None) => Some(t),
            (true, c) => c,
            (false, _) => None,
        };
        let steady = self.calm.is_some_and(|c| t - c >= 40.0);
        if steady && t - self.begun >= self.rule.least {
            return self.loose(far);
        }
        // Bolak-balik melewati sasarannya berarti kekencengan, jadi makin lama makin kalem.
        for k in 0..2 {
            if err[k].abs() > fine {
                if err[k] * self.side[k] < 0.0 {
                    self.swings += 1;
                }
                self.side[k] = err[k];
            }
        }
        if t - self.begun > self.rule.most * 0.75 && self.swings > 12 && !self.slow {
            return self.patiently(t);
        }
        let gain = [self.gain[0][0], self.gain[1][1]];
        if gain.iter().any(|g| g.abs() < 1e-3) {
            return self.doubt(f, t, "it only moves in one direction");
        }
        let heavy = match self.way {
            Way::Rate(tau) => tau,
            Way::Place(_) => 0.0,
        };
        let soon =
            (late * 0.8).max(150.0).max(heavy * 1.6) * 1.12f64.powi(self.swings.min(9) as i32);
        let mut to = [0.0; 2];
        for k in 0..2 {
            // Seberapa kencang supaya sampai sebentar lagi, dikurangi hanyutnya sendiri.
            to[k] = (err[k] / soon - drift[k]) * 1000.0 / gain[k];
        }
        let size = to[0].hypot(to[1]).max(1e-6);
        // Geseran yang kekecilan sering nggak dianggap.
        let k = match far > fine {
            true => size.clamp(5.0, 170.0) / size,
            false => size.min(170.0) / size,
        };
        self.drag(t, to.map(|v| v * k))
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

    /// Ukur semuanya sekaligus: gimana jawabannya, seberapa jauh bidikannya ikut mouse, dan
    /// seberapa telat.
    fn measure(&self, ways: &[Way]) -> Option<Measure> {
        let n = self.sizes.len().max(1) as f64;
        let mut best: Option<(f64, Measure)> = None;
        for way in ways {
            // Yang paling sederhana yang dipercaya, kecuali yang lain jelas lebih pas.
            let (handicap, bend) = match way {
                Way::Place(0.0) => (1.0, 3),
                Way::Place(_) => (1.5, 1),
                Way::Rate(_) => (1.1, 1),
            };
            let path = self.path(*way);
            for step in 0..=110 {
                let lag = f64::from(step) * 4.0;
                let felt = |s: &(f64, Point)| {
                    let hand = match way {
                        Way::Place(0.0) => self.felt(s.0 - lag),
                        _ => Self::on(*way, &path, s.0 - lag).0,
                    };
                    (s.0, hand, s.1)
                };
                let all: Vec<_> = self.sizes.iter().map(felt).collect();
                let (Some((x, a)), Some((y, b))) = (fit(&all, 0, bend), fit(&all, 1, bend)) else {
                    continue;
                };
                // Jawaban yang selemah ini lebih mungkin cuma goyangannya yang kebetulan mirip.
                let weak = !way.is_rate() && x[0].abs().max(y[1].abs()) < 0.16;
                let score = ((a + b) / n + 0.4) * handicap * if weak { 3.0 } else { 1.0 };
                if best.as_ref().is_none_or(|l| score < l.0) {
                    let gain = [[x[0], y[0]], [x[1], y[1]]];
                    // Sisa rata-rata yang nggak bisa dijelaskan oleh gerakan mouse.
                    let rough = ((a + b) / n).sqrt();
                    best = Some((
                        score,
                        Measure {
                            way: *way,
                            gain,
                            lag,
                            rough,
                        },
                    ));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Satu gambar baru. `age`: umur gambarnya. `hand`: kira-kira waktu dari mouse digerakkan
    /// sampai kelihatan, dipakai sebelum yang sebenarnya diukur.
    pub fn step(&mut self, f: &Frame, t: f64, age: f64, hand: f64) -> Vec<Pull> {
        if self.finished() {
            return vec![];
        }
        let was = self.stage();
        let out = self.think(f, t, age, hand);
        let due = self.told.is_none_or(|b| t - b > 240.0);
        if self.stage() != was || due || self.finished() {
            self.told = Some(t);
            let at = |p: Point| format!("{:.0},{:.0}", p[0], p[1]);
            let [x, y] = self.gain;
            self.tale.push(format!(
                "{:.0} {} {:?} me {} fit {:.2} target {} hand {} gain {:.2},{:.2},{:.2},{:.2} lag {:.0} age {age:.0} doubts {} misses {}{}",
                t - self.begun,
                self.stage(),
                self.way,
                self.seen.map_or("-".into(), |s| at(s.0)),
                self.me.as_ref().map_or(0.0, |m| m.fit),
                at(self.target),
                at(self.hand),
                x[0],
                x[1],
                y[0],
                y[1],
                self.lag.unwrap_or(-1.0),
                self.doubts,
                self.misses,
                self.why.map_or(String::new(), |w| format!(" STOP {w}")),
            ));
            if self.tale.len() > 400 {
                self.tale.remove(0);
            }
        }
        out
    }

    fn stage(&self) -> String {
        match self.phase {
            Phase::Pressed(_) => "pressed".into(),
            Phase::Seek(n, _) => format!("seek{n}"),
            Phase::Probe(n, _) => format!("probe{n}"),
            Phase::Track => "track".into(),
            Phase::Slow(n, _) => format!("slow{n}"),
            Phase::Pulse(n, ..) => format!("pulse{n}"),
            Phase::Done => "done".into(),
        }
    }

    fn think(&mut self, f: &Frame, t: f64, age: f64, hand: f64) -> Vec<Pull> {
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
        let felt = self.made(self.way, t - late);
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
        let shaky = self.known && self.me.as_ref().is_some_and(|m| m.fit < 0.8);
        let mut waits = false;
        if let (true, Some((at, _))) = (shaky || seen.is_none() && self.misses > 0, self.seen) {
            // Mouse-nya mungkin belum terasa di sana, jadi bidikannya masih di tempat yang tadi.
            // Yang paling mirip yang dipercaya.
            let first = (seen, self.me.as_ref().map_or(0.0, |m| m.fit));
            seen = self.me.as_mut().and_then(|m| m.find(f, px(at), reach));
            waits = seen.is_some();
            if let Some(m) = self.me.as_mut().filter(|m| m.fit < first.1) {
                seen = first.0;
                m.fit = first.1;
                m.at = seen.unwrap_or(m.at);
                waits = false;
            }
        }
        self.misses = if seen.is_some() { 0 } else { self.misses + 1 };
        if seen.is_none() && self.misses < 4 {
            let (near, old) = (near.map(per), self.seen.map(|s| s.0));
            self.tale.push(format!(
                "{t:.0} hilang, dicari di {near:.0?} dan {old:.0?}, terasa {felt:.0?}, jangkauan {reach}"
            ));
        }
        if let Some(p) = seen {
            // Yang masih di tempat lama belum merasakan geserannya. Kalau dicatat sudah, begitu
            // loncat dia dicari di tempat yang salah terus.
            let was = self.seen.filter(|_| waits).map_or(felt, |s| s.1);
            self.seen = Some((per(p), was));
        }
        // Nge-zoom yang pelan bedanya tipis dari satu gambar ke gambar berikutnya, jadi
        // dibandingkannya sama yang agak lama.
        if t - self.viewed >= 80.0 {
            let now = glance(f);
            let moving = changed(&self.view, &now) > 0.05;
            (self.view, self.viewed) = (now, t);
            self.stirred |= moving;
            self.quiet = match (moving, self.quiet) {
                (true, _) => None,
                (false, None) => Some(t),
                (false, q) => q,
            };
        }
        match self.phase {
            Phase::Pressed(since) => {
                // Yang belum bergerak sama sekali mungkin baru mau mulai.
                let least = if self.stirred { 150.0 } else { 330.0 };
                let settled = self.quiet.is_some() && t - since >= least;
                if !settled && t - since < 1400.0 {
                    return vec![];
                }
                // Sasarannya juga bisa membesar. Warnanya tetap, jadi tengahnya dicari lagi.
                if let Some(g) = self.goal.as_ref().filter(|g| g.fit < 0.82) {
                    let new = Patch::new(f, self.target, Some(g.color), 12, 16);
                    let near = |p: &Patch| {
                        let d = minus(per(p.at), self.still);
                        !self.covered || d[0].hypot(d[1]) < 18.0
                    };
                    match new.filter(near) {
                        Some(p) => {
                            self.target = per(p.at);
                            self.goal = Some(p);
                        }
                        None if self.covered => {
                            self.goal = None;
                            self.target = self.still;
                        }
                        None => {}
                    }
                }
                // Letak yang dikasih tahu cuma kira-kira, dan bisa kena benda lain yang sewarna.
                // Yang pertama selalu dipastikan dari geraknya.
                let sure =
                    self.me.as_ref().is_some_and(|m| m.fit >= 0.74 && !m.plain) && seen.is_some();

                if !(sure && self.known) {
                    self.from = seen.map(per).filter(|_| sure);
                    self.before = copy(f);
                    self.phase = Phase::Seek(0, t);
                    return {
                        let to = self.probe([1.0; 2]);
                        self.drag(t, to)
                    };
                }
            }
            Phase::Seek(n, since) => {
                if t - since < 190.0 {
                    return vec![];
                }
                let felt = self.made(self.way, t - late);
                let old = |tint: [i32; 3]| -> Vec<bool> {
                    self.before.iter().map(|c| apart(*c, tint) < 100).collect()
                };
                let near = self.me.as_ref().map_or(px(self.rule.me), |m| m.at);
                let named = self.rule.tint.into_iter();
                let tints = named.chain(std::iter::once_with(|| movers(f, &self.before)).flatten());
                let rings = tints.filter_map(|tint| {
                    moved_ring(&mask(f, tint), &old(tint), f.w, f.h, near).map(|r| (tint, r))
                });
                // Yang nongol persis di mouse-nya itu keterangan tombol, bukan bidikannya.
                let mouse = px([
                    self.rule.grab[0] + self.hand[0],
                    self.rule.grab[1] + self.hand[1],
                ]);
                let gap = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]);
                let away = gap(near, mouse) > 90.0;
                let rings = rings.filter(|(_, (c, r, _))| !away || gap(*c, mouse) > r + 26.0);
                let mut best = None::<([i32; 3], (Point, f64, f64))>;
                for ring in rings {
                    if best.is_none_or(|b| ring.1 .2 > b.1 .2) {
                        best = Some(ring);
                    }
                    // Sudah jelas, jadi warna lainnya nggak usah dicari: tiap milidetik berharga.
                    if ring.1 .2 > 0.9 {
                        break;
                    }
                }
                let fits =
                    self.me.as_ref().is_some_and(|m| m.fit >= 0.74 && !m.plain) && seen.is_some();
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
                // Yang ketemunya jauh juga ditunggu dulu: bidikannya mungkin baru mau jalan.
                let away = best.is_none_or(|b| gap(b.1 .0, near) > 0.09 * f.w as f64);
                if away && !follows && t - since < 620.0 {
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
                    let to = self.probe([if n % 2 == 0 { -1.0 } else { 1.0 }; 2]);
                    return self.drag(t, to);
                }
                if self.lag.is_some() {
                    self.phase = Phase::Track;
                    return vec![];
                }
                self.sizes.clear();
                self.goals.clear();
                self.phase = Phase::Probe(0, t);
                return {
                    let to = self.probe(AROUND[0]);
                    self.drag(t, to)
                };
            }
            _ => {}
        }
        let Some(me) = seen.map(per) else {
            // Satu dua gambar yang kelewat itu biasa.
            let lost = self.misses > 7
                && t - self.begun > 1500.0
                && !matches!(
                    self.phase,
                    Phase::Track | Phase::Slow(..) | Phase::Pulse(..)
                );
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
            let goal = [
                self.target[0] + self.rule.aim[0],
                self.target[1] + self.rule.aim[1],
            ];
            let off = minus(goal, me);
            let off = off[0].hypot(off[1]);
            // Kurang pas sedikit tetap tembakan. Yang berikutnya nggak usah ikut batal.
            return match off < self.rule.tolerance * 3.0 {
                true => self.loose(off),
                false => self.stop("it never lined up"),
            };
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
                        return {
                            let to = self.probe(AROUND[n + 1]);
                            self.drag(t, to)
                        };
                    }
                    let p = &self.rests;
                    let one = self.probe([4.0; 2]);
                    let half = |a: usize, b: usize, c: usize, d: usize, k: usize| {
                        p[a][k] - p[b][k] + p[c][k] - p[d][k]
                    };
                    self.gain = [
                        [half(0, 1, 3, 2, 0) / one[0], half(0, 1, 3, 2, 1) / one[0]],
                        [half(0, 3, 1, 2, 0) / one[1], half(0, 3, 1, 2, 1) / one[1]],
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
                            return self.loose(far);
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
            Phase::Pulse(n, since, back) => {
                const LONG: f64 = 160.0;
                if !back {
                    if t - since < LONG {
                        return vec![];
                    }
                    self.phase = Phase::Pulse(n, t, true);
                    return self.drag(t, [0.0; 2]);
                }
                let Some(at) = self.rested(t, since) else {
                    return vec![];
                };
                if n < 3 {
                    self.rests.push(at);
                }
                if n < 2 {
                    self.phase = Phase::Pulse(n + 1, t, false);
                    let to = self.probe([[1.5; 2], [-1.5, 1.5]][n]);
                    return self.drag(t, to);
                }
                if n == 2 {
                    let p = &self.rests;
                    let (a, b) = (minus(p[1], p[0]), minus(p[2], p[1]));
                    let one = self.probe([3.0; 2]);
                    self.gain = [
                        [(a[0] - b[0]) / one[0], (a[1] - b[1]) / one[0]],
                        [(a[0] + b[0]) / one[1], (a[1] + b[1]) / one[1]],
                    ];
                    if self.gain.iter().any(|g| g[0].hypot(g[1]) < 0.03) {
                        return self.doubt(f, t, "it did not move when the mouse was dragged");
                    }
                }
                let goal = [
                    self.target[0] + self.rule.aim[0],
                    self.target[1] + self.rule.aim[1],
                ];
                let (err, near) = (minus(goal, at), minus(goal, me));
                let fine = self.rule.tolerance * (1.0 + ((t - since) / 1000.0).min(2.0));
                if err[0].hypot(err[1]) < fine {
                    if t - self.begun >= self.rule.least && near[0].hypot(near[1]) < fine {
                        return self.loose(err[0].hypot(err[1]));
                    }
                    return vec![];
                }
                let [x, y] = self.gain;
                let det = x[0] * y[1] - y[0] * x[1];
                if det.abs() < 1e-4 {
                    return self.doubt(f, t, "it only moves in one direction");
                }
                let to = [
                    (y[1] * err[0] - y[0] * err[1]) / det,
                    (x[0] * err[1] - x[1] * err[0]) / det,
                ];
                let long = to[0].hypot(to[1]).max(1e-6);
                let k = long.clamp(6.0, 260.0) / long;
                self.phase = Phase::Pulse(3, t, false);
                self.drag(t, to.map(|v| v * k))
            }
            Phase::Pressed(_) => {
                if self.slow {
                    return self.patiently(t);
                }
                if !self.sizes.is_empty() || self.proven.is_some() {
                    self.phase = Phase::Track;
                    return vec![];
                }
                self.phase = Phase::Probe(0, t);
                {
                    let to = self.probe(AROUND[0]);
                    self.drag(t, to)
                }
            }
            Phase::Probe(n, since) => {
                self.sizes.push((t - age, me));
                self.goals.push(self.target);
                if t - since < self.pace {
                    return vec![];
                }
                if let Some(next) = AROUND.get(n + 1) {
                    self.phase = Phase::Probe(n + 1, t);
                    return {
                        let to = self.probe(*next);
                        self.drag(t, to)
                    };
                }
                const WAYS: [Way; 6] = [
                    Way::Place(0.0),
                    Way::Place(70.0),
                    Way::Place(160.0),
                    Way::Rate(0.0),
                    Way::Rate(80.0),
                    Way::Rate(180.0),
                ];
                let Some(found) = self.measure(&WAYS) else {
                    return self.doubt(f, t, "it could not be measured");
                };
                let Measure {
                    way,
                    mut gain,
                    lag,
                    rough,
                } = found;
                self.way = way;
                self.unstick();
                if rough > 9.0 && !self.slow {
                    // Kelihatan dan ikut geser, cuma telatnya berubah terus.
                    return self.patiently(t);
                }
                if rough > 9.0 {
                    return self.doubt(f, t, "it does not follow the mouse");
                }
                self.lag = Some(lag);
                for (k, g) in gain.iter_mut().enumerate() {
                    if g[0].hypot(g[1]) < if way.is_rate() { 0.12 } else { 0.05 } {
                        return self.doubt(f, t, "it did not move when the mouse was dragged");
                    }
                    // Hampir semua app gerakannya lurus. Sisanya dianggap goyangan.
                    if g[1 - k].abs() < g[k].abs() * 0.35 {
                        g[1 - k] = 0.0;
                    }
                }
                if !way.is_rate() && (0..2).all(|k| gain[k][k].abs() < 0.12) {
                    // Sekecil itu lebih mungkin salah ukur daripada beneran begitu.
                    return self.doubt(f, t, "it did not move when the mouse was dragged");
                }
                self.gain = gain;
                self.phase = Phase::Track;
                self.trail = Trail::default();
                // Letak terakhirnya dihitung ulang dengan telat yang benar.
                self.seen = Some((me, self.made(way, t - age - lag)));
                vec![]
            }
            Phase::Track if self.way.is_rate() => self.steer(f, t, age, me),
            Phase::Track => {
                if !self.slow && t - self.begun > self.rule.least + 4200.0 {
                    return self.patiently(t);
                }
                // Yang tersisa setelah pengaruh mouse dibuang: posisi dasarnya dan goyangannya.
                let late = age + self.lag.unwrap_or(hand);
                let rest = minus(me, self.push(self.made(self.way, t - late)));
                self.trail.push(t - late, rest);
                let Some(soon) = self.trail.soon(late) else {
                    return vec![];
                };
                // Letaknya nanti waktu semua geseran sampai sekarang sudah terasa.
                let there = self.push(self.made(self.way, t));
                let goal = [
                    self.target[0] + self.rule.aim[0],
                    self.target[1] + self.rule.aim[1],
                ];
                let now = minus(goal, [soon[0] + there[0], soon[1] + there[1]]);
                let far = now[0].hypot(now[1]);
                // Yang lembam masih mau jalan terus sampai letaknya sama dengan mouse-nya.
                let end = self.push(self.hand);
                let err = minus(goal, [soon[0] + end[0], soon[1] + end[1]]);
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
                    return self.loose(far);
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
        shoot_told(
            gain, start, target, drift, seed, zoom, 7.0, true, 0.0, false,
        )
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
        joystick: bool,
    ) -> Result<(f64, f64), &'static str> {
        let all = shoot_many(
            gain, start, target, drift, seed, zoom, vague, named, slow, joystick, 1, 0, None,
        );
        all.into_iter().next().unwrap()
    }

    /// Beberapa tembakan berturut-turut. Komputernya baru berat mulai tembakan ke-`heavy`.
    #[allow(clippy::too_many_arguments)]
    fn shoot_many(
        gain: Point,
        start: Point,
        target: Point,
        drift: f64,
        seed: f64,
        zoom: bool,
        vague: f64,
        named: bool,
        slow: f64,
        joystick: bool,
        shots: usize,
        heavy: usize,
        behind: Option<f64>,
    ) -> Vec<Result<(f64, f64), &'static str>> {
        let from = std::cell::Cell::new(if heavy == 0 { 0.0 } else { f64::INFINITY });
        let grown = move |t: f64| match zoom {
            true => (t / 380.0).clamp(0.0, 1.0),
            false => 0.0,
        };
        // Mac beneran: telatnya nggak ketahuan, gambarnya kadang kelewat, dan letak bidikannya
        // cuma dikira-kira.
        let comp = [8.0, 24.0, 45.0, 80.0][(seed * 10.0) as usize % 4];
        let comp = behind.unwrap_or(comp);
        // Game yang aslinya buat layar sentuh sering menghaluskan jarinya dulu.
        let comp = if joystick { comp * 2.6 } else { comp };
        // Mac yang lagi berat berhenti `slow` milidetik tiap sebentar. Yang datang di situ, mouse
        // maupun gambar, baru kerasa setelahnya.
        let wave = |t: f64| match t >= from.get() {
            true => 5.0 + (slow - (t + seed * 90.0) % 620.0).max(0.0),
            false => 5.0,
        };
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
            let m = match joystick {
                false => moves.iter().rev().find(|m| m.0 <= t).unwrap().1,
                // Mouse-nya nentuin laju, dan lajunya sendiri butuh waktu buat berubah.
                true => {
                    let (mut p, mut v) = (grab, [0.0; 2]);
                    for (i, (from, m)) in moves.iter().enumerate().skip(1) {
                        let long = moves.get(i + 1).map_or(t, |n| n.0.min(t)) - from;
                        if long <= 0.0 {
                            continue;
                        }
                        for k in 0..2 {
                            let want = (m[k] - grab[k]) * 2.9 / 1000.0;
                            let fade = 1.0 - (-long / 80.0).exp();
                            p[k] += want * long + (v[k] - want) * 80.0 * fade;
                            v[k] += (want - v[k]) * fade;
                        }
                    }
                    p
                }
            };
            let s = sway(t).map(|v| if joystick { v * 0.3 } else { v });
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
            room: WINDOW,
            aim: [0.0; 2],
            tolerance: 8.0,
            least: 700.0,
            most: 9000.0,
        };
        let (mut a, _) = Aimer::new(rule, &frame(Box::leak(first.into_boxed_slice())), 0.0);
        let mut t = 0.0;
        let (mut done, mut begun): (Vec<Result<(f64, f64), _>>, f64) = (vec![], 0.0);
        while t < begun + 10_000.0 && done.len() < shots {
            t += TICK;
            if roll() < 0.2 || wave(t) > 6.0 {
                continue;
            }
            let age = 20.0 + 10.0 * roll();
            // Telatnya naik turun kalau komputernya lagi berat.
            let comp = match behind {
                Some(d) => comp - d * 0.75 * (0.5 + 0.5 * (t / 230.0 + seed).sin()),
                None => comp,
            };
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
                        let (hit, g) = (sight(&moves, t + wave(t)), goal(t + wave(t)));
                        let off = (hit[0] - g[0]).hypot(hit[1] - g[1]);
                        if std::env::var("CERITA").is_ok() && (off > 20.0 || a.why.is_some()) {
                            println!("{}\nkena {hit:.0?} sasaran {g:.0?}", a.tale.join("\n"));
                        }
                        done.push(a.why.map_or(Ok((off, t - begun)), Err));
                    }
                    Pull::Down(_) => {}
                }
            }
            if a.finished() && done.len() < shots {
                // Tangannya balik ke tempat semula, terus narik lagi.
                t += 900.0;
                moves.push((t - 500.0, grab));
                if done.len() == heavy {
                    from.set(t);
                }
                let px = draw(t, sight(&moves, t));
                let f = Frame {
                    w: W,
                    h: H,
                    row: W * 4,
                    px: &px,
                };
                begun = t;
                a.again(&f, t);
            }
        }
        while done.len() < shots {
            done.push(Err("nggak pernah dilepas"));
        }
        done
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
                false,
            );
            off.push(got.unwrap_or_else(|e| panic!("{k} {gain:?}: {e}")).0);
        }
        off.sort_by(f64::total_cmp);
        println!("asal tunjuk: {off:.1?}");
        assert!(off[5] < 6.0 && off[8] < 12.0, "{off:?}");
    }

    /// Layar yang telatnya jauh lebih lama dari dugaan. Selama itu bidikannya masih kelihatan di
    /// tempat lama, dan begitu loncat harus tetap ketemu.
    #[test]
    fn a_very_late_screen_does_not_lose_the_sight() {
        let (mut off, mut lost) = (vec![], vec![]);
        for k in 0..10 {
            let (start, seed) = ([622.0, 683.0], 0.4 + 0.63 * k as f64);
            let late = Some(160.0 + 5.0 * k as f64);
            let all = shoot_many(
                [0.62, 0.62],
                start,
                [421.0, 524.0],
                0.0,
                seed,
                false,
                7.0,
                true,
                0.0,
                false,
                5,
                0,
                late,
            );
            for (n, one) in all.into_iter().enumerate() {
                match one {
                    Ok((d, _)) => off.push(d),
                    Err(e) => lost.push(format!("{k} panah {}: {e}", n + 1)),
                }
            }
        }
        off.sort_by(f64::total_cmp);
        println!("layar telat: {off:.1?}, hilang {lost:?}");
        assert!(lost.is_empty(), "{lost:?}");
        assert!(off[off.len() * 8 / 10] < 18.0, "{off:?}");
    }

    /// Empat panah pertama lancar, terus komputernya mendadak berat. Ukuran yang barusan terbukti
    /// dipakai terus, bukan nyerah karena ukuran barunya kacau.
    #[test]
    fn a_good_measurement_is_kept_when_the_computer_gets_heavy() {
        let (mut off, mut lost) = (vec![], vec![]);
        for k in 0..10 {
            let gain = [[0.62, 0.62], [1.0, 0.9]][k % 2];
            let (start, seed) = ([560.0 + 6.0 * k as f64, 520.0], 0.4 + 0.63 * k as f64);
            let target = [421.0, 524.0];
            let all = shoot_many(
                gain, start, target, 0.0, seed, false, 7.0, true, 330.0, false, 6, 3, None,
            );
            for (n, one) in all.into_iter().enumerate() {
                match one {
                    Ok((d, _)) => off.push(d),
                    Err(e) => lost.push(format!("{k} panah {}: {e}", n + 1)),
                }
            }
        }
        off.sort_by(f64::total_cmp);
        println!("mendadak berat: {:.1?}, hilang {lost:?}", off);
        assert!(lost.is_empty(), "{lost:?}");
        assert!(off[off.len() / 2] < 8.0, "{off:?}");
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
                false,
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

    /// Digeser sedikit terus ditahan, bidikannya jalan terus: Archery World Tour, dan semua game
    /// yang aslinya buat layar sentuh dengan joystick.
    #[test]
    fn a_sight_that_answers_like_a_joystick_is_steered() {
        for (slow, zoom, named) in [(0.0, false, true), (0.0, true, false), (200.0, true, true)] {
            let mut off = vec![];
            for k in 0..12 {
                let gain = [[1.0, 1.0], [0.5, 0.5], [1.4, -1.2], [-0.8, -0.8]][k % 4];
                let start = [395.0 + 9.0 * k as f64, 520.0 - 9.0 * k as f64];
                let target = [330.0 + 16.0 * k as f64, 400.0 + 8.0 * k as f64];
                let seed = 0.3 + 0.7 * k as f64;
                let got = shoot_told(gain, start, target, 0.0, seed, zoom, 7.0, named, slow, true);
                off.push(got.map_or_else(
                    |e| {
                        println!("{k} {gain:?}: {e}");
                        (999.0, 0.0)
                    },
                    |g| g,
                ));
            }
            off.sort_by(|a, b| a.0.total_cmp(&b.0));
            println!("joystick, tersendat {slow}, zoom {zoom}: {off:.0?}");
            let most = if slow > 0.0 { 40.0 } else { 14.0 };
            assert!(off[6].0 < most / 2.0 && off[10].0 < most, "{off:?}");
        }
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

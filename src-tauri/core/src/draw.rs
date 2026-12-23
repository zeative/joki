//! Tangan yang bisa ngelukis. Model nulis bentuknya kayak SVG, dan di sini jadi gerakan mouse yang
//! mulus: lengkungannya dihitung, sudutnya nggak kepotong, dan bagian dalamnya disapu sampai penuh
//! tanpa keluar garis. Yang mencet beneran ada di app-nya.

use crate::gesture::{Beat, LONGEST};
use crate::tr;
use serde::{Deserialize, Serialize};

type Point = [f64; 2];
type Line = Vec<Point>;

/// Satu goresan, satu bentuk, atau satu ketukan ke warna atau alat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stroke {
    /// Path SVG di koordinat gambarnya sendiri.
    pub d: String,
    /// Ditarik dari pojok ke pojok, buat alat kotak atau elips.
    #[serde(rename = "box")]
    pub corners: Option<[f64; 4]>,
    /// Lebar kuasnya di layar. Kalau diisi, bagian dalam `d` disapu sampai penuh.
    pub fill: f64,
    /// Titik di gambar layar, 0 sampai 1000, yang diketuk lebih dulu.
    pub tap: Option<Point>,
    /// Titik-titik gambarnya yang diklik satu-satu, misalnya tempat ember cat.
    pub clicks: Vec<Point>,
    /// Pakai alat poligon: `d` dijadikan sudut-sudut yang diklik, dan ditutup sendiri.
    pub polygon: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drawing {
    /// Kertasnya di gambar layar, 0 sampai 1000: kiri, atas, kanan, bawah.
    pub canvas: [f64; 4],
    /// Lebar dan tinggi koordinat gambarnya, kayak viewBox. Kosong berarti 1000 x 1000 yang
    /// ditarik sepenuh kertas.
    pub size: Option<Point>,
    pub strokes: Vec<Stroke>,
}

/// Jadwalnya. Angka tengahnya nomor goresan, supaya ketahuan sampai mana kalau berhenti di jalan.
pub type Schedule = Vec<(u64, usize, Beat)>;

/// Jarak dua titik mouse di lengkungan, dan sejauh apa boleh lari dalam satu gambar, dalam piksel.
const BEND: f64 = 9.0;
const RUSH: f64 = 150.0;
/// Jarak dua gerakan paling rapat, dan lama satu gambar di layar, dalam milidetik.
const TICK: f64 = 5.0;
const FRAME: f64 = 17.0;
/// Diam di tiap sudut. App baca mouse sekali per gambar, jadi sudut yang dilewati begitu saja hilang.
const REST: u64 = 22;
/// Jeda setelah milih warna atau alat.
const PICKED: u64 = 140;

/// Tempat gambarnya di layar.
struct Paper {
    /// Piksel per satuan gambar, mendatar dan menurun.
    scale: Point,
    from: Point,
    /// Kiri, atas, kanan, bawah kertasnya dalam piksel.
    edge: [f64; 4],
}

impl Paper {
    fn place(&self, q: Point) -> Point {
        [
            self.from[0] + q[0] * self.scale[0],
            self.from[1] + q[1] * self.scale[1],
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
    /// Tempatnya di jendela sebesar `window` piksel.
    fn paper(&self, window: Point) -> Result<Paper, String> {
        let [x1, y1, x2, y2] = self.canvas;
        let (w, h) = (window[0] / 1000.0, window[1] / 1000.0);
        // Dua piksel dari pinggir, supaya nggak kena gagang ukuran kertasnya.
        let edge = [
            x1.min(x2) * w + 2.0,
            y1.min(y2) * h + 2.0,
            x1.max(x2) * w - 2.0,
            y1.max(y2) * h - 2.0,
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

    /// Semua gerakannya, urut waktu, dalam 0 sampai 1000 di jendelanya.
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
            if let Some(p) = s.tap {
                pen.tap(p);
            }
            for p in &s.clicks {
                let q = paper.hold(paper.place(*p));
                pen.tap(pen.at(q));
            }
            let why = |e: String| format!("stroke {}: {e}", i + 1);
            if s.polygon && s.corners.is_none() {
                for ring in outline(&s.d, paper.scale).map_err(why)? {
                    let ring: Line = ring.iter().map(|p| paper.hold(paper.place(*p))).collect();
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

    /// Ukuran gambarnya di layar, buat dikasih tahu ke model.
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

    /// Yang beneran ngegambar, bukan cuma milih warna: goresan bebas, dan bentuk yang ditarik.
    pub fn marks(&self) -> (usize, usize) {
        let shape = |s: &&Stroke| s.corners.is_some() || s.polygon;
        let shapes = self.strokes.iter().filter(shape).count();
        let free = |s: &&Stroke| !s.polygon && s.corners.is_none() && !s.d.trim().is_empty();
        (self.strokes.iter().filter(free).count(), shapes)
    }

    /// Buat ditulis di layar.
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
    fn lines(&self, p: &Paper) -> Result<Vec<Line>, String> {
        let place = |q: Point| p.place(q);
        if let Some([x1, y1, x2, y2]) = self.corners {
            // Pojoknya ditahan di dalam kertas. Bentuknya ikut kepotong, tapi mouse-nya nggak nyasar.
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
            return Ok(cover(&shape, self.fill.max(2.0), p.edge));
        }
        Ok(shape.iter().flat_map(|l| inside(l, p.edge)).collect())
    }
}

fn gap(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

struct Pen {
    t: u64,
    out: Schedule,
    stroke: usize,
    /// Dari piksel ke 0 sampai 1000.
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

    /// Di Paint, sisi pertamanya ditarik, sudut lainnya diklik, dan klik di sudut pertama nutup.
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

    /// Ikuti satu garis dari ujung ke ujung. App baca mouse sekali per gambar, jadi makin tajam
    /// beloknya makin pelan, supaya lengkungannya nggak jadi patah-patah.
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
            // Jarak satu gambar yang melencengnya nggak sampai sepertiga piksel.
            let round = far.max(1.0) / curve.max(1e-6);
            // Sudut bukan lengkungan: garis lurus menujunya boleh ngebut.
            let reach = match bend || end {
                true => RUSH,
                false => (2.4 * round).sqrt().clamp(4.0, RUSH),
            };
            // Titik yang rapat dilewati, kecuali sudut dan ujungnya.
            if far < (reach / 2.0).min(BEND) && !end && !bend {
                continue;
            }
            // Bentuk yang ditarik butuh beberapa gerakan dulu, baru app-nya yakin ini geseran.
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

/// Sudut-sudut yang cukup buat ngegantiin lengkungannya, melencengnya paling jauh sepiksel.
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
    // Dua klik yang terlalu dekat dikira klik dua kali, dan poligonnya ketutup duluan.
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

/// Seberapa belok di `b`, dalam radian.
fn turn(a: Point, b: Point, c: Point) -> f64 {
    let one = (b[1] - a[1]).atan2(b[0] - a[0]);
    let two = (c[1] - b[1]).atan2(c[0] - b[0]);
    let d = (two - one).abs();
    d.min(std::f64::consts::TAU - d)
}

/// Bagian garis yang ada di dalam kertas.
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

/// Bentuknya sebagai kotak-kotak satu piksel: mana yang di dalam.
struct Mask {
    from: Point,
    w: usize,
    h: usize,
    on: Vec<bool>,
    /// Sisi yang kepotong pinggir kertas: kiri, atas, kanan, bawah.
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
                    // Selalu dianggap ketutup.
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

    /// Kuas selebar `r` ke segala arah masih di dalam bentuknya.
    fn fits(&self, x: f64, y: f64, r: f64) -> bool {
        // Pinggir kertas bukan pinggir bentuk, jadi boleh mepet.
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

    /// Garis lurus dari `a` ke `b` nggak pernah keluar.
    fn clear(&self, a: Point, b: Point) -> bool {
        let n = (gap(a, b) / 2.0).ceil().max(1.0);
        (0..=n as usize).all(|i| {
            let k = i as f64 / n;
            self.has(a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k)
        })
    }

    /// Terusin garisnya ke `p`. Kalau jalan pintasnya keluar garis, kuasnya diangkat dulu.
    fn go(&self, l: &mut Line, out: &mut Vec<Line>, p: Point) {
        match l.last() {
            Some(q) if gap(*q, p) < 0.5 => return,
            Some(q) if !self.clear(*q, p) => out.push(std::mem::take(l)),
            _ => {}
        }
        l.push(p);
    }

    /// Tebalnya ke atas dan ke bawah di titik ini.
    fn thick(&self, x: f64, y: f64) -> f64 {
        let go = |s: f64| (0..self.h).take_while(move |i| self.has(x, y + s * *i as f64));
        (go(-1.0).count() + go(1.0).count()) as f64 - 1.0
    }
}

/// Sapu bagian dalamnya bolak-balik pakai kuas selebar `brush`, lalu rapikan pinggirnya.
fn cover(shape: &[Line], brush: f64, edge: [f64; 4]) -> Vec<Line> {
    // Disapu searah sisi yang panjang, jadi beloknya lebih sedikit.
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

/// Bagian satu baris yang boleh dilewati tengah kuasnya.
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
        // Lebih sempit dari kuasnya: lewat tengah-tengahnya aja.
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

/// Garis pinggir bentuknya, digeser ke dalam selebar `r`. Yang nggak muat dilewati.
fn rim(m: &Mask, ring: &[Point], r: f64) -> Vec<Line> {
    // Sisi yang panjang dipecah dulu, supaya ujung yang sempit nggak ngebuang seluruh sisinya.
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
    // Arah ke samping di tiap titik, dan sejauh apa biar kedua sisinya sama-sama selebar `r`.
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
    // Mulai dari tempat yang putus, supaya potongannya nggak kebelah dua.
    let first = spots.iter().position(Option::is_none);
    let from = first.unwrap_or(0);
    let mut out: Vec<Line> = vec![];
    let mut now: Line = vec![];
    for i in 0..n + usize::from(first.is_none()) {
        match spots[(from + i) % n] {
            Some(p) => {
                // Yang masih lurus digabung.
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
        // Terlalu tipis buat disapu, jadi digaris aja.
        return shape.iter().flat_map(|l| inside(l, edge)).collect();
    };
    // Sedikit lebih mepet, karena pembulatannya selalu ke dalam.
    let r = (brush / 2.0 - 0.8).max(0.6);
    let tall = m.h as f64;
    let ys: Vec<f64> = match tall <= brush {
        true => vec![tall / 2.0],
        false => {
            let n = ((tall - r * 2.0) / (brush * 0.72)).ceil().max(1.0);
            (0..=n as usize)
                .map(|i| r + (tall - 1.0 - r * 2.0) * i as f64 / n)
                .collect()
        }
    };
    // Baris-baris yang nyambung ke bawah dikumpulkan jadi satu lajur, supaya kuasnya jarang diangkat.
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
    // Pinggirnya ditelusuri sekali lagi, supaya nggak bergerigi.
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

/// Path SVG jadi garis-garis patah yang rapat. `scale` cuma nentuin serapat apa.
pub fn outline(d: &str, scale: Point) -> Result<Vec<Line>, String> {
    let px = scale[0].max(scale[1]).max(0.001);
    let mut r = Reader {
        c: d.chars().collect(),
        i: 0,
    };
    let mut out: Vec<Line> = vec![];
    let (mut here, mut start) = ([0.0, 0.0], [0.0, 0.0]);
    // Titik kendali terakhir, buat S dan T.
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
        // Setelah Z, garis berikutnya mulai dari titik awalnya lagi.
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

/// Busur elips, dihitung dari ujung ke ujung kayak di standar SVG.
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

    /// Nol atau satu, yang boleh nempel ke angka berikutnya.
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

    /// App gambar tiruan: mouse-nya dibaca tiap `every` milidetik, titiknya disambung garis lurus,
    /// dan kuasnya bulat.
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
            // Gerakan yang belum sempat dibaca ditimpa yang lebih baru.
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
        // Dua bagian, dan yang kedua mulai dari titik awal yang pertama.
        let two = one("M10 10h20v20zl5 5M50 50h9");
        assert_eq!((two.len(), two[1][0]), (3, [10.0, 10.0]));
        let end = |d: &str| *one(d)[0].last().unwrap();
        assert_eq!(end("M0 0C0 50 100 50 100 0S200-50 200 0"), [200.0, 0.0]);
        assert_eq!(end("M0 0Q50 80 100 0T200 0"), [200.0, 0.0]);
        // Lingkaran dari dua busur: semua titiknya sejauh jari-jarinya.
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
        // Busur 0 1 lewat atas kalau jalannya ke kanan.
        assert!(one("M0 0A50 50 0 0 1 100 0")[0]
            .iter()
            .all(|p| p[1] <= 0.01));
        for bad in ["", "M10", "M1 1 X3", "M0 0 L a", "M0 0z5"] {
            assert!(outline(bad, [1.0, 1.0]).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_circle_stays_round_and_corners_stay_sharp_even_when_the_app_is_slow() {
        // Kertasnya mendatar, gambarnya kotak: ditaruh di tengah, nggak melar.
        let d = draw(
            Some([200.0, 200.0]),
            vec![path("M20 100a80 80 0 11160 0a80 80 0 11-160 0z")],
        );
        let px = paint(&d.schedule(WINDOW).unwrap(), 6.0, 17);
        let k = 596.0 / 200.0;
        for (i, _) in px.iter().enumerate().filter(|p| *p.1) {
            let p = [(i % 1000) as f64, (i / 1000) as f64];
            let off = gap(p, [500.0, 400.0]) - 80.0 * k;
            assert!(off.abs() < 6.0, "{p:?} meleset {off}");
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
            // Kotak, elips, cincin dengan lubang, bentuk U, dan bintang.
            ("kotak", "M100 100H700V500H100Z"),
            ("elips", "M100 300a300 180 0 11600 0a300 180 0 11-600 0z"),
            (
                "cincin",
                "M200 300a200 200 0 11400 0a200 200 0 11-400 0zM300 300a100 100 0 11200 0a100 100 0 11-200 0z",
            ),
            ("U", "M100 100H250V400H550V100H700V560H100Z"),
            ("bintang", "M400 20L480 230L700 240L525 375L590 590L400 465L210 590L275 375L100 240L320 230Z"),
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
                            // Satu piksel itu pembulatan.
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
                    "{name} kuas {brush}: bolong {:.1}%, keluar {:.1}%, {secs:.1} s",
                    miss / want * 100.0,
                    out / want * 100.0
                );
                assert!(
                    miss / want < if brush > 20.0 { 0.04 } else { 0.015 },
                    "{name} {brush} bolong"
                );
                assert!(out / want < 0.01, "{name} {brush} keluar garis");
                assert!(
                    secs < if brush > 20.0 { 8.0 } else { 20.0 },
                    "{name} {brush} {secs} s"
                );
            }
        }
    }

    #[test]
    fn thin_and_tiny_shapes_are_not_lost() {
        // Helai rambut yang lebih tipis dari kuasnya, dan bintik.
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
            assert!(ok, "goresan {i} keluar di {p:?}");
        }
        // Kertasnya penuh sampai pinggir.
        let px = paint(&s, 20.0, 17);
        for (x, y) in [(104, 104), (895, 104), (104, 695), (895, 695), (500, 400)] {
            assert!(px[y * 1000 + x], "{x},{y} kosong");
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
        // Sisi pertama ditarik, sisanya klik di tempat, dan yang terakhir di titik awal.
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
            assert!((e - 1.0).abs() < 0.01, "{p:?} di luar elipsnya");
        }
        assert_eq!(plan.marks(), (0, 1));
        // Kotak tetap empat sudut, walaupun titik akhirnya ditulis lagi.
        assert_eq!(
            corners(&outline("M0 0H90V50H0V0Z", [1.0, 1.0]).unwrap()[0]).len(),
            4
        );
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

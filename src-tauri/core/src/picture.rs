//! Eyes for apps that draw their own windows, for example Blender, Premiere, Figma, and Google
//! Sheets. macOS does not know what buttons are there, so they are found from the picture.

/// A gray image, one dot per screen point.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub gray: Vec<u8>,
}

/// x, y, width, height.
pub type Area = [i32; 4];

/// Knows when the game is over: the parts that were busy suddenly go still. Without this the button
/// keeps being pressed on the victory screen. Filled with one frame every half second.
#[derive(Default)]
pub struct Lull {
    last: Option<Picture>,
    /// How many tiles moved in each frame while the game was running.
    busy: Vec<usize>,
    calm: u32,
    /// How many consecutive frames are busy again.
    stir: u32,
}

impl Lull {
    pub fn is_over(&mut self, now: Picture) -> bool {
        const ACROSS: usize = 32;
        const DOWN: usize = 20;
        let Some(old) = self.last.replace(now) else {
            return false;
        };
        let now = self.last.as_ref().expect("just filled");
        if (now.w, now.h) != (old.w, old.h) || now.gray.is_empty() {
            self.busy.clear();
            self.calm = 0;
            return false;
        }
        let mut hot = [false; ACROSS * DOWN];
        for (i, (a, b)) in now.gray.iter().zip(&old.gray).enumerate() {
            if a.abs_diff(*b) > 14 {
                hot[(i / now.w * DOWN / now.h) * ACROSS + i % now.w * ACROSS / now.w] = true;
            }
        }
        let count = hot.iter().filter(|h| **h).count();
        let mut usual = self.busy.clone();
        usual.sort_unstable();
        let usual = usual.get(usual.len() / 2).copied().unwrap_or(0);
        let quiet = self.busy.len() >= 8 && usual >= 4 && count * 4 < usual;
        self.stir = if quiet { 0 } else { self.stir + 1 };
        if quiet {
            self.calm += 1;
        } else if self.calm == 0 || self.stir > 1 {
            // A single spike in the middle of the stillness is an ad changing, not the game
            // continuing.
            self.calm = 0;
            self.busy.push(count);
            if self.busy.len() > 60 {
                self.busy.remove(0);
            }
        }
        self.calm >= 6
    }
}

impl Picture {
    /// From raw pixels. `step` = bytes per pixel, `row` = bytes per row, `scale` = pixels per
    /// point, `first` = the position of the first color.
    pub fn new(
        raw: &[u8],
        w: usize,
        h: usize,
        row: usize,
        step: usize,
        first: usize,
        scale: usize,
    ) -> Self {
        let scale = scale.max(1);
        let (pw, ph) = (w / scale, h / scale);
        let mut gray = Vec::with_capacity(pw * ph);
        for y in 0..ph {
            for x in 0..pw {
                let mut sum = 0u32;
                let mut n = 0;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let i = (y * scale + dy) * row + (x * scale + dx) * step + first;
                        if let Some(p) = raw.get(i..i + 3) {
                            sum += p.iter().map(|v| u32::from(*v)).sum::<u32>();
                            n += 3;
                        }
                    }
                }
                gray.push((sum / n.max(1)) as u8);
            }
        }
        Self { w: pw, h: ph, gray }
    }

    fn at(&self, x: usize, y: usize) -> i32 {
        i32::from(self.gray[y * self.w + x])
    }

    /// The part that changed compared with the previous frame, 0 to 1.
    pub fn differs(&self, old: &Self) -> f32 {
        if (self.w, self.h) != (old.w, old.h) {
            return 1.0;
        }
        let pairs = self.gray.iter().zip(&old.gray).step_by(3);
        let total = pairs.len().max(1);
        let changed = pairs.filter(|(a, b)| a.abs_diff(**b) > 18).count();
        changed as f32 / total as f32
    }

    /// Nothing moved, apart from what is as small as a text cursor that blinks.
    pub fn same(&self, old: &Self) -> bool {
        const FAINT: u8 = 6;
        if (self.w, self.h) != (old.w, old.h) {
            return false;
        }
        let (mut left, mut right) = (usize::MAX, 0);
        let (mut top, mut bottom) = (usize::MAX, 0);
        for (i, (a, b)) in self.gray.iter().zip(&old.gray).enumerate() {
            if a.abs_diff(*b) > FAINT {
                let (x, y) = (i % self.w, i / self.w);
                (left, right) = (left.min(x), right.max(x));
                (top, bottom) = (top.min(y), bottom.max(y));
            }
        }
        left == usize::MAX || left == right && bottom - top < 6
    }

    /// The part that changed compared with the previous frame, in 0..1000 like the points the model
    /// uses. The largest first. `None` if the window size changed.
    pub fn changed(&self, old: &Self) -> Option<Vec<Area>> {
        const CELL: usize = 4;
        if (self.w, self.h) != (old.w, old.h) || self.gray.is_empty() {
            return None;
        }
        let (cw, ch) = (self.w.div_ceil(CELL), self.h.div_ceil(CELL));
        let mut hot = vec![false; cw * ch];
        for (i, (a, b)) in self.gray.iter().zip(&old.gray).enumerate() {
            if a.abs_diff(*b) > 12 {
                hot[(i / self.w / CELL) * cw + i % self.w / CELL] = true;
            }
        }
        let mut out: Vec<(usize, Area)> = vec![];
        for start in 0..hot.len() {
            if !hot[start] {
                continue;
            }
            // Those that are close together are treated as one part.
            hot[start] = false;
            let (mut x0, mut y0, mut x1, mut y1) = (cw, ch, 0, 0);
            let mut todo = vec![start];
            while let Some(i) = todo.pop() {
                let (x, y) = (i % cw, i / cw);
                (x0, y0) = (x0.min(x), y0.min(y));
                (x1, y1) = (x1.max(x), y1.max(y));
                for ny in y.saturating_sub(2)..(y + 3).min(ch) {
                    for nx in x.saturating_sub(2)..(x + 3).min(cw) {
                        if std::mem::take(&mut hot[ny * cw + nx]) {
                            todo.push(ny * cw + nx);
                        }
                    }
                }
            }
            let part = |v: usize, n: usize| ((v * CELL).min(n) * 1000 / n) as i32;
            let (left, top) = (part(x0, self.w), part(y0, self.h));
            let (right, low) = (part(x1 + 1, self.w), part(y1 + 1, self.h));
            let size = (x1 + 1 - x0) * (y1 + 1 - y0);
            out.push((size, [left, top, right - left, low - top]));
        }
        out.sort_by_key(|o| std::cmp::Reverse(o.0));
        Some(out.into_iter().map(|o| o.1).collect())
    }

    /// A fingerprint of the picture, to know whether it is still exactly the same.
    pub fn print(&self) -> u64 {
        self.gray
            .iter()
            .step_by(7)
            .fold(0xcbf2_9ce4_8422_2325, |h, v| {
                (h ^ u64::from(*v >> 2)).wrapping_mul(0x0100_0000_01b3)
            })
    }

    /// A fingerprint of one icon, tolerant of slight differences in background color.
    pub fn face(&self, [x, y, w, h]: Area) -> u64 {
        let cell = |i: i32, n: i32, from: i32, len: i32| from + (i * 2 + 1) * len / (n * 2);
        let mut all = [0i32; 64];
        for (k, v) in all.iter_mut().enumerate() {
            let (cx, cy) = (cell(k as i32 % 8, 8, x, w), cell(k as i32 / 8, 8, y, h));
            let inside = cx >= 0 && cy >= 0 && (cx as usize) < self.w && (cy as usize) < self.h;
            *v = if inside {
                self.at(cx as usize, cy as usize)
            } else {
                0
            };
        }
        let mean = all.iter().sum::<i32>() / 64;
        all.iter()
            .enumerate()
            .fold(0, |h, (i, v)| h | u64::from(*v > mean + 6) << i)
    }

    /// What looks like an icon button: a small blob separate from its surroundings, and not part of
    /// the text in `taken`.
    pub fn icons(&self, taken: &[Area]) -> Vec<Area> {
        const REACH: i32 = 3;
        let (w, h) = (self.w, self.h);
        if w < 40 || h < 40 {
            return vec![];
        }
        // Edges: points that clearly differ from their neighbors.
        let mut edge = vec![false; w * h];
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let v = self.at(x, y);
                let far = (v - self.at(x + 1, y))
                    .abs()
                    .max((v - self.at(x, y + 1)).abs());
                edge[y * w + x] = far > 26;
            }
        }
        for [tx, ty, tw, th] in taken {
            for y in (ty - 2).max(0)..(ty + th + 2).min(h as i32) {
                for x in (tx - 2).max(0)..(tx + tw + 2).min(w as i32) {
                    edge[y as usize * w + x as usize] = false;
                }
            }
        }
        let mut seen = vec![false; w * h];
        let mut out: Vec<Area> = vec![];
        for start in 0..w * h {
            if !edge[start] || seen[start] {
                continue;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, 0, 0);
            let mut stack = vec![start];
            seen[start] = true;
            let mut size = 0;
            while let Some(i) = stack.pop() {
                let (x, y) = ((i % w) as i32, (i / w) as i32);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                size += 1;
                // Table and panel lines connect everywhere. That is not an icon.
                if x1 - x0 > 64 || y1 - y0 > 64 {
                    size = i32::MIN / 2;
                }
                for dy in -REACH..=REACH {
                    for dx in -REACH..=REACH {
                        let (nx, ny) = (x + dx, y + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        let n = ny as usize * w + nx as usize;
                        if edge[n] && !seen[n] {
                            seen[n] = true;
                            stack.push(n);
                        }
                    }
                }
            }
            let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
            let shaped = (9..=60).contains(&bw) && (9..=60).contains(&bh);
            let even = bw * 10 >= bh * 4 && bh * 10 >= bw * 4;
            if size >= 14 && shaped && even {
                out.push([x0, y0, bw, bh]);
            }
        }
        out
    }

    /// The box `inner` is inside this image.
    pub fn holds(&self, [x, y, w, h]: Area) -> bool {
        x >= 0 && y >= 0 && x + w <= self.w as i32 && y + h <= self.h as i32
    }
}

/// The digits 0 to 9, three points wide and five points tall.
const DIGITS: [u16; 10] = [
    0b111_101_101_101_111,
    0b010_110_010_010_111,
    0b111_001_111_100_111,
    0b111_001_111_001_111,
    0b101_101_111_001_001,
    0b111_100_111_001_111,
    0b111_100_111_101_111,
    0b111_001_010_010_010,
    0b111_101_111_101_111,
    0b111_101_111_001_111,
];

/// Stick a number in the corner of each icon, so the model can name which one. `raw` = the pixels
/// of the image.
pub fn tag(
    raw: &mut [u8],
    row: usize,
    step: usize,
    first: usize,
    scale: usize,
    at: Area,
    id: usize,
) {
    let dot = scale.max(1);
    let text = id.to_string();
    let (w, h) = (text.len() * 4 * dot + dot, 7 * dot);
    let (x0, y0) = (at[0].max(0) as usize * scale, at[1].max(0) as usize * scale);
    let y0 = y0.saturating_sub(h);
    let mut paint = |x: usize, y: usize, c: [u8; 3]| {
        if (x + 1) * step <= row {
            if let Some(p) = raw.get_mut(y * row + x * step + first..y * row + x * step + first + 3)
            {
                p.copy_from_slice(&c);
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            paint(x0 + x, y0 + y, [255, 225, 0]);
        }
    }
    for (n, c) in text.bytes().enumerate() {
        let bits = DIGITS[usize::from(c - b'0')];
        for i in 0..15 {
            if bits >> (14 - i) & 1 == 0 {
                continue;
            }
            let (cx, cy) = (n * 4 * dot + dot + i % 3 * dot, dot + i / 3 * dot);
            for y in 0..dot {
                for x in 0..dot {
                    paint(x0 + cx + x, y0 + cy + y, [0, 0, 0]);
                }
            }
        }
    }
}

/// How many lines contain that piece of text. For checking typing in a field that cannot be read
/// back: image reading often gets one or two letters wrong, so the piece is what is matched.
pub fn sightings(text: &str, lines: &[String]) -> usize {
    const PIECE: usize = 7;
    let plain = |s: &str| -> Vec<char> {
        let letters = s.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let want = plain(text);
    if want.len() < 3 {
        return 0;
    }
    let size = want.len().min(PIECE);
    let has = |line: &String| {
        let line = plain(line);
        want.windows(size)
            .any(|w| line.windows(size).any(|l| l == w))
    };
    lines.iter().filter(|l| has(l)).count()
}

#[cfg(test)]
mod tests {
    #[test]
    fn typed_text_is_recognised_even_when_a_letter_is_misread() {
        let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let path = "/Users/runner/Movies/Klip";
        let seen = lines(&["Go to Folder", "/Users/runncr/Movies/Klip", "Cancel"]);
        assert_eq!(super::sightings(path, &seen), 1);
        assert_eq!(
            super::sightings(path, &lines(&["Go to Folder", "Cancel"])),
            0
        );
        assert_eq!(
            super::sightings("LIBURAN", &lines(&["Liburan", "LIBURAN"])),
            2
        );
        assert_eq!(super::sightings("3", &lines(&["3"])), 0);
    }

    use super::*;

    fn blank(w: usize, h: usize) -> Picture {
        Picture {
            w,
            h,
            gray: vec![40; w * h],
        }
    }
    fn fill(p: &mut Picture, [x, y, w, h]: Area, v: u8) {
        for yy in y..y + h {
            for xx in x..x + w {
                p.gray[yy as usize * p.w + xx as usize] = v;
            }
        }
    }

    #[test]
    fn icons_are_found_and_lines_are_not() {
        let mut p = blank(400, 300);
        for x in [20, 60, 100] {
            fill(&mut p, [x, 20, 18, 18], 200);
            fill(&mut p, [x + 5, 25, 6, 6], 60);
        }
        // A panel line, and a line of text that has been recognized.
        fill(&mut p, [0, 60, 400, 2], 180);
        fill(&mut p, [200, 100, 14, 12], 220);
        let found = p.icons(&[[190, 95, 80, 22]]);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!((found[0][0] - 20).abs() <= 1 && (found[0][2] - 18).abs() <= 2);
        assert!(p.face(found[0]) == p.face(found[1]));
    }

    #[test]
    fn the_end_of_a_round_is_noticed_even_next_to_an_advert() {
        let play = |i: i32, over: bool| {
            let mut p = blank(160, 100);
            // The player runs around in the middle, and the ad changes every three seconds at the
            // bottom.
            let at = if over { 0 } else { i };
            for k in 0..5 {
                fill(
                    &mut p,
                    [
                        10 + (at * 7 + k * 29) % 120,
                        20 + (at * 5 + k * 13) % 50,
                        12,
                        12,
                    ],
                    0,
                );
            }
            fill(&mut p, [0, 88, 160, 12], (i / 6 * 40 % 200) as u8);
            p
        };
        let mut lull = Lull::default();
        for i in 0..60 {
            assert!(!lull.is_over(play(i, false)), "ended too early at {i}");
        }
        let end = (60..90).find(|i| lull.is_over(play(*i, true)));
        assert!(end.is_some_and(|i| i <= 70), "{end:?}");
        // One that is still from the start is never considered finished.
        let mut still = Lull::default();
        assert!((0..40).all(|_| !still.is_over(play(0, true))));
    }

    #[test]
    fn a_blinking_cursor_is_not_a_move() {
        let old = blank(180, 112);
        assert!(old.same(&old));
        let mut now = old.clone();
        fill(&mut now, [40, 20, 1, 4], 0);
        assert!(now.same(&old));
        // A tick, a line below a tab, and a picture of another size.
        fill(&mut now, [41, 20, 1, 1], 0);
        assert!(!now.same(&old));
        let mut line = old.clone();
        fill(&mut line, [60, 9, 20, 1], 100);
        assert!(!line.same(&old));
        assert!(!blank(90, 56).same(&old));
    }

    #[test]
    fn changed_places_are_named() {
        let old = blank(320, 200);
        assert_eq!(old.changed(&old), Some(vec![]));
        let mut now = old.clone();
        fill(&mut now, [32, 100, 64, 40], 0);
        fill(&mut now, [240, 8, 4, 4], 0);
        let all = now.changed(&old).unwrap();
        assert_eq!(all, [[100, 500, 200, 200], [750, 40, 12, 20]]);
        assert_eq!(now.changed(&blank(100, 100)), None);
    }

    #[test]
    fn changes_are_measured() {
        let a = blank(200, 100);
        let mut b = a.clone();
        fill(&mut b, [0, 0, 100, 100], 250);
        assert!(a.differs(&a) == 0.0 && (0.4..0.6).contains(&b.differs(&a)));
        assert!(a.print() == a.clone().print() && a.print() != b.print());
    }

    #[test]
    fn retina_pixels_become_points() {
        // 2x2 pixels per point, RGBA.
        let (w, h) = (80usize, 80usize);
        let mut raw = vec![10u8; w * h * 4];
        for y in 0..h {
            for x in 40..w {
                raw[(y * w + x) * 4..(y * w + x) * 4 + 3].fill(210);
            }
        }
        let p = Picture::new(&raw, w, h, w * 4, 4, 0, 2);
        assert_eq!((p.w, p.h, p.gray[0], p.gray[39]), (40, 40, 10, 210));
        tag(&mut raw, w * 4, 4, 0, 2, [5, 20, 10, 10], 42);
        assert_eq!(raw[(27 * w + 10) * 4..(27 * w + 10) * 4 + 3], [255, 225, 0]);
        // It must not blow up at the edge of the image either.
        tag(&mut raw, w * 4, 4, 0, 2, [39, 0, 10, 10], 1234);
    }
}

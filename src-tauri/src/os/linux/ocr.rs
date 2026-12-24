//! Reads the text in a picture, on this computer. Linux has nothing for that itself, so Joki brings the
//! two smallest models of PaddleOCR (PP-OCRv6 tiny, Apache License 2.0). The first finds the lines, the
//! second reads one line at a time, in about fifty languages.

use super::screen;
use crate::os::absent::missing;
use crate::os::photo::Photo;
use crate::os::Layout;
use rten::{Model, ModelOptions};
use rten_tensor::NdTensor;
use rten_tensor::{AsView, Layout as _};
use std::sync::OnceLock;

const FIND: &[u8] = include_bytes!("ocr/find.onnx");
const READ: &[u8] = include_bytes!("ocr/read.onnx");
/// One letter per line. Before the first comes the one that says "nothing here", and after the last
/// a space.
const LETTERS: &str = include_str!("ocr/letters.txt");

/// The models look at the picture in this unit.
const CELL: usize = 32;
/// A larger picture is made smaller first.
const LONGEST: f64 = 2560.0;
/// How high a line is for the second model, and how many of its pixels go into one step.
const LINE: usize = 48;
const STEP: usize = 8;
const AT_ONCE: usize = 8;
/// The second model needs a little room around a short word.
const NARROWEST: usize = 96;

struct Reader {
    find: Model,
    read: Model,
    letters: Vec<&'static str>,
}

fn reader() -> Option<&'static Reader> {
    static READER: OnceLock<Option<Reader>> = OnceLock::new();
    let load = |data| {
        let mut how = ModelOptions::with_all_ops();
        how.prepack_weights(true);
        how.load_static_slice(data).ok()
    };
    READER
        .get_or_init(|| {
            Some(Reader {
                find: load(FIND)?,
                read: load(READ)?,
                letters: LETTERS.split('\n').collect(),
            })
        })
        .as_ref()
}

/// A line of text in the picture, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// Every line of text with its place: x, y, width and height from 0 to 1, from the top left.
pub fn words(photo: &Photo) -> Result<Vec<(String, [f64; 4])>, String> {
    let none = || missing("ngebaca teks di gambar", "read the text in a picture");
    let reader = reader().ok_or_else(none)?;
    let (layout, px) = photo.pixels().ok_or_else(none)?;
    let lines = reader.find(&layout, px).ok_or_else(none)?;
    let (w, h) = (layout.w as f64, layout.h as f64);
    let mut out = vec![];
    for (text, l) in reader.read(&layout, px, &lines) {
        let [x, y, wide, tall] = [l.x, l.y, l.w, l.h].map(f64::from);
        out.push((text, [x / w, y / h, wide / w, tall / h]));
    }
    Ok(out)
}

/// One colour of the picture between its pixels, from -1 to 1.
fn sample(l: &Layout, px: &[u8], x: f32, y: f32, colour: usize) -> f32 {
    let (x, y) = (x.max(0.0), y.max(0.0));
    let (x0, y0) = ((x as usize).min(l.w - 1), (y as usize).min(l.h - 1));
    let (x1, y1) = ((x0 + 1).min(l.w - 1), (y0 + 1).min(l.h - 1));
    let (a, b) = (x - x0 as f32, y - y0 as f32);
    let at = |x: usize, y: usize| f32::from(px[y * l.row + x * l.step + l.first + colour]);
    let top = at(x0, y0) * (1.0 - a) + at(x1, y0) * a;
    let low = at(x0, y1) * (1.0 - a) + at(x1, y1) * a;
    (top * (1.0 - b) + low * b) / 127.5 - 1.0
}

impl Reader {
    fn find(&self, l: &Layout, px: &[u8]) -> Option<Vec<Line>> {
        // On a sharp display the letters have twice the pixels that are needed.
        let sharp = screen::scale().max(1.0);
        let k = (1.0 / sharp).min(LONGEST / l.w.max(l.h) as f64) as f32;
        let size = |s: usize| ((s as f32 * k) as usize).max(1);
        let (w, h) = (size(l.w), size(l.h));
        let (wide, tall) = (w.next_multiple_of(CELL), h.next_multiple_of(CELL));
        let mut input = vec![0f32; 3 * wide * tall];
        for c in 0..3 {
            for y in 0..h {
                let row = (c * tall + y) * wide;
                for (x, to) in input[row..row + w].iter_mut().enumerate() {
                    let at = |v: usize| (v as f32 + 0.5) / k - 0.5;
                    *to = sample(l, px, at(x), at(y), c);
                }
            }
        }
        let input = NdTensor::from_data([1, 3, tall, wide], input);
        let map = self.find.run_one(input.view().into(), None).ok()?;
        let map: NdTensor<f32, 4> = map.try_into().ok()?;
        let map: Vec<f32> = map.iter().copied().collect();
        let lines = lines(&map, wide, (w, h));
        let real = lines.into_iter().map(|b| Line {
            x: b.x / k,
            y: b.y / k,
            w: b.w / k,
            h: b.h / k,
        });
        Some(real.collect())
    }

    /// Reads all lines, those of about the same length together.
    fn read(&self, l: &Layout, px: &[u8], lines: &[Line]) -> Vec<(String, Line)> {
        let long = |b: &Line| ((LINE as f32 * b.w / b.h).ceil() as usize).clamp(LINE / 2, 6000);
        let mut order: Vec<usize> = (0..lines.len()).collect();
        order.sort_by_key(|i| long(&lines[*i]));
        let mut out: Vec<(usize, Vec<(String, Line)>)> = vec![];
        for part in order.chunks(AT_ONCE) {
            let widest = part.iter().map(|i| long(&lines[*i])).max().unwrap_or(0);
            let widest = widest.max(NARROWEST).next_multiple_of(CELL);
            let mut input = vec![0f32; part.len() * 3 * LINE * widest];
            for (n, i) in part.iter().enumerate() {
                let b = &lines[*i];
                let own = long(b).min(widest);
                let (kx, ky) = (b.w / own as f32, b.h / LINE as f32);
                for c in 0..3 {
                    for y in 0..LINE {
                        let row = ((n * 3 + c) * LINE + y) * widest;
                        let from = b.y + (y as f32 + 0.5) * ky - 0.5;
                        for (x, to) in input[row..row + own].iter_mut().enumerate() {
                            *to = sample(l, px, b.x + (x as f32 + 0.5) * kx - 0.5, from, c);
                        }
                    }
                }
            }
            let input = NdTensor::from_data([part.len(), 3, LINE, widest], input);
            let Ok(said) = self.read.run_one(input.view().into(), None) else {
                continue;
            };
            let Ok(said): Result<NdTensor<f32, 3>, _> = said.try_into() else {
                continue;
            };
            for (n, i) in part.iter().enumerate() {
                let steps = said.size(1);
                let best = |t: usize| {
                    let all = said.slice([n, t]);
                    let all = all.iter().copied().enumerate();
                    all.fold((0, 0f32), |a, b| if b.1 > a.1 { b } else { a })
                };
                let steps: Vec<(usize, f32)> = (0..steps).map(best).collect();
                let own = long(&lines[*i]).min(widest) as f32;
                let pieces = spell(&steps, &self.letters).into_iter().map(|p| {
                    let b = &lines[*i];
                    // The place of a piece, counted in steps, back in the picture.
                    let at =
                        |t: f32| (t * widest as f32 / steps.len() as f32 / own).clamp(0.0, 1.0);
                    let (from, to) = match p.whole {
                        true => (0.0, 1.0),
                        false => (at(p.from as f32 - 0.5), at(p.to as f32 + 1.5)),
                    };
                    let x = b.x + b.w * from;
                    (
                        p.text,
                        Line {
                            x,
                            w: b.w * (to - from),
                            ..*b
                        },
                    )
                });
                out.push((*i, pieces.collect()));
            }
        }
        // From top to bottom again.
        out.sort_by_key(|(i, _)| *i);
        out.into_iter().flat_map(|(_, p)| p).collect()
    }
}

/// The places where the first model is sure that there is text. It marks only the core of each line, so
/// each is made as much larger as the model was trained for.
fn lines(map: &[f32], wide: usize, (w, h): (usize, usize)) -> Vec<Line> {
    const SEEN: f32 = 0.3;
    const SURE: f32 = 0.5;
    const GROW: f32 = 1.6;
    let mut known = vec![false; map.len()];
    let mut out = vec![];
    let mut todo = vec![];
    for start in 0..map.len() {
        if known[start] || map[start] <= SEEN {
            continue;
        }
        known[start] = true;
        todo.push(start);
        let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
        let (mut sum, mut n) = (0.0, 0);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % wide, i / wide);
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
            sum += map[i];
            n += 1;
            let mut look = |i: usize| {
                if !known[i] && map[i] > SEEN {
                    known[i] = true;
                    todo.push(i);
                }
            };
            if x > 0 {
                look(i - 1);
            }
            if x + 1 < wide {
                look(i + 1);
            }
            if y > 0 {
                look(i - wide);
            }
            if i + wide < map.len() {
                look(i + wide);
            }
        }
        let (bw, bh) = ((right - left + 1) as f32, (bottom - top + 1) as f32);
        if bw < 3.0 || bh < 3.0 || sum / (n as f32) < SURE {
            continue;
        }
        let grow = bw * bh * GROW / (2.0 * (bw + bh));
        let (x, y) = ((left as f32 - grow).max(0.0), (top as f32 - grow).max(0.0));
        let right = (right as f32 + 1.0 + grow).min(w as f32);
        let bottom = (bottom as f32 + 1.0 + grow).min(h as f32);
        if right > x && bottom > y {
            out.push(Line {
                x,
                y,
                w: right - x,
                h: bottom - y,
            });
        }
    }
    out
}

/// A piece of a line, and from which step to which it goes.
#[derive(Debug, PartialEq)]
struct Piece {
    text: String,
    from: usize,
    to: usize,
    /// It is all there is in the line.
    whole: bool,
}

/// From the best letter of every step to text. The same letter twice in a row is one letter, unless
/// there was nothing in between. Words that are far apart are separate, because they are often the names
/// of buttons in a row.
fn spell(steps: &[(usize, f32)], letters: &[&str]) -> Vec<Piece> {
    const FAR: usize = 9;
    const SURE: f32 = 0.6;
    let mut pieces: Vec<(Piece, f32, usize)> = vec![];
    let mut last = 0;
    for (t, (i, sure)) in steps.iter().enumerate() {
        let again = *i == last;
        last = *i;
        if *i == 0 || again {
            if *i != 0 {
                if let Some(p) = pieces.last_mut() {
                    p.0.to = t;
                }
            }
            continue;
        }
        let letter = letters.get(i - 1).copied().unwrap_or(" ");
        let far = pieces.last().is_none_or(|(p, ..)| t - p.to > FAR);
        if far {
            let new = Piece {
                text: String::new(),
                from: t,
                to: t,
                whole: false,
            };
            pieces.push((new, 0.0, 0));
        }
        if let Some((p, sum, n)) = pieces.last_mut() {
            p.text.push_str(letter);
            p.to = t;
            *sum += sure;
            *n += 1;
        }
    }
    let only = pieces.len() == 1;
    let real = pieces.into_iter().filter_map(|(mut p, sum, n)| {
        let sure = sum / n.max(1) as f32;
        p.text = p.text.trim().to_string();
        p.whole = only;
        let mut letters = p.text.chars();
        let single = letters.next().filter(|_| letters.next().is_none());
        // A small picture often looks like one rare sign, and is more useful as a picture.
        let picture = single.is_some_and(|c| !c.is_ascii_alphanumeric() || sure < 0.9);
        (!p.text.is_empty() && sure > SURE && !picture).then_some(p)
    });
    real.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_become_words() {
        let letters = ["a", "b", "c"];
        let step = |all: &[usize]| all.iter().map(|i| (*i, 0.99)).collect::<Vec<_>>();
        let piece = |text: &str, from, to, whole| Piece {
            text: text.into(),
            from,
            to,
            whole,
        };
        // 4 is the space after the last letter.
        let one = spell(&step(&[0, 1, 1, 0, 1, 4, 2, 0]), &letters);
        assert_eq!(one, [piece("aa b", 1, 6, true)]);
        let mut far = vec![1, 2];
        far.extend([0; 12]);
        far.extend([3, 1]);
        let two = spell(&step(&far), &letters);
        assert_eq!(two, [piece("ab", 0, 1, false), piece("ca", 14, 15, false)]);
        assert!(spell(&[(1, 0.3), (2, 0.3)], &letters).is_empty());
    }

    #[test]
    fn text_in_a_picture_is_read_with_its_place() {
        use gtk::cairo::{Context, Format, ImageSurface};
        let mut picture = ImageSurface::create(Format::Rgb24, 640, 300).unwrap();
        {
            let g = Context::new(&picture).unwrap();
            g.set_source_rgb(1.0, 1.0, 1.0);
            g.paint().unwrap();
            g.set_source_rgb(0.1, 0.1, 0.1);
            g.set_font_size(15.0);
            for (text, x, y) in [
                ("Simpan berkas", 40.0, 60.0),
                ("Rp1.250.000", 420.0, 60.0),
                ("Cancel", 40.0, 240.0),
            ] {
                g.move_to(x, y);
                g.show_text(text).unwrap();
            }
        }
        let row = picture.stride() as usize;
        let data = picture.data().unwrap().to_vec();
        let photo = Photo::new(640, 300, row, &data).unwrap();
        let _ = words(&photo);
        let begun = std::time::Instant::now();
        let seen = words(&photo).unwrap();
        println!("{} ms: {seen:?}", begun.elapsed().as_millis());
        let find = |text: &str| {
            let found = seen.iter().find(|(t, _)| t == text);
            found.map(|(_, b)| [b[0] * 640.0, (b[1] + b[3] / 2.0) * 300.0])
        };
        for (text, x, y) in [
            ("Simpan berkas", 40.0, 55.0),
            ("Rp1.250.000", 420.0, 55.0),
            ("Cancel", 40.0, 235.0),
        ] {
            let at = find(text).unwrap_or_else(|| panic!("{text} was not read: {seen:?}"));
            assert!(
                (at[0] - x).abs() < 8.0 && (at[1] - y).abs() < 6.0,
                "{text} {at:?}"
            );
        }
    }
}

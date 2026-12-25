//! How the model counts positions. Joki itself always counts from 0 to 1000 across the window. The
//! models that point best do it in the pixels of the picture they were given, so for them every
//! number is translated on the way in and on the way out.

use crate::reflex::Reflex;
use crate::types::Action;

type Point = [f64; 2];

/// The width and height the model counts with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame(pub Point);

impl Default for Frame {
    fn default() -> Self {
        Self([1000.0; 2])
    }
}

/// A position in a sentence for the model. It is written in the model's own numbers by `Frame::tell`.
pub fn spot(p: Point) -> String {
    format!("⟦{:.1},{:.1}⟧", p[0], p[1])
}

/// The same for a size or a distance.
pub fn span(p: Point) -> String {
    format!("⟦{:.1}x{:.1}⟧", p[0], p[1])
}

/// Two numbers written as "x,y".
fn pair(s: &str) -> Option<Point> {
    let (x, y) = s.split_once(',')?;
    Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
}

impl Frame {
    /// The size of a JPEG, read from its first bytes. The picture is in base64.
    pub fn of(picture: &str) -> Option<Self> {
        let b = head(picture);
        let mut i = 2;
        while let Some(&[mark, kind, high, low]) = b.get(i..i + 4) {
            if mark != 0xFF {
                return None;
            }
            // The one that says how large the picture is. Three of its neighbours mean other things.
            if (0xC0..=0xCF).contains(&kind) && ![0xC4, 0xC8, 0xCC].contains(&kind) {
                let n = |at: usize| Some(f64::from(b.get(at)?.to_owned()) * 256.0 + f64::from(*b.get(at + 1)?));
                return Some(Self([n(i + 7)?, n(i + 5)?]));
            }
            i += 2 + usize::from(high) * 256 + usize::from(low);
        }
        None
    }

    fn is_own(&self) -> bool {
        *self == Self::default()
    }

    /// From Joki's numbers to those of the model.
    pub fn put(&self, p: Point) -> Point {
        [p[0] * self.0[0] / 1000.0, p[1] * self.0[1] / 1000.0]
    }

    fn take(&self, p: Point) -> Point {
        [p[0] * 1000.0 / self.0[0], p[1] * 1000.0 / self.0[1]]
    }

    fn take_box(&self, b: [f64; 4]) -> [f64; 4] {
        let ([x1, y1], [x2, y2]) = (self.take([b[0], b[1]]), self.take([b[2], b[3]]));
        [x1, y1, x2, y2]
    }

    /// A sentence with the positions in it written in the numbers of the model.
    pub fn tell(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('⟦') {
            let Some((inside, next)) = after.split_once('⟧') else {
                break;
            };
            out += before;
            let mark = if inside.contains('x') { 'x' } else { ',' };
            let p = inside.split_once(mark);
            let p = p.and_then(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?]));
            match p.map(|p| self.put(p)) {
                Some([x, y]) => out += &format!("{x:.0}{mark}{y:.0}"),
                None => out += inside,
            }
            rest = next;
        }
        out + rest
    }

    /// What the model asked for, in Joki's numbers.
    pub fn read(&self, action: Action) -> Action {
        if self.is_own() {
            return action;
        }
        match action {
            Action::ClickAt { x, y, how } => {
                let [x, y] = self.take([x, y]);
                Action::ClickAt { x, y, how }
            }
            Action::HoverAt { x, y } => {
                let [x, y] = self.take([x, y]);
                Action::HoverAt { x, y }
            }
            Action::Drag { x1, y1, x2, y2 } => {
                let [x1, y1, x2, y2] = self.take_box([x1, y1, x2, y2]);
                Action::Drag { x1, y1, x2, y2 }
            }
            Action::Look { window, all, area } => Action::Look {
                window,
                all,
                area: area.map(|a| self.take_box(a)),
            },
            Action::GiveFiles { paths, id, x, y } => {
                let p = x.zip(y).map(|(x, y)| self.take([x, y]));
                let (x, y) = (p.map(|p| p[0]), p.map(|p| p[1]));
                Action::GiveFiles { paths, id, x, y }
            }
            Action::Reflex { mut rule } => {
                self.read_rule(&mut rule);
                Action::Reflex { rule }
            }
            Action::Gesture { mut hands, times } => {
                for p in hands.iter_mut().flat_map(|h| &mut h.path) {
                    *p = self.take(*p);
                }
                Action::Gesture { hands, times }
            }
            Action::Draw { mut drawing } => {
                drawing.canvas = self.take_box(drawing.canvas);
                for p in drawing.strokes.iter_mut().filter_map(|s| s.tap.as_mut()) {
                    *p = self.take(*p);
                }
                Action::Draw { drawing }
            }
            a => a,
        }
    }

    fn read_rule(&self, r: &mut Reflex) {
        for b in [&mut r.area, &mut r.zone].into_iter().flatten() {
            *b = self.take_box(*b);
        }
        r.spot = r.spot.map(|p| self.take(p));
        r.aim = self.take(r.aim);
        r.near = self.take([r.near, 0.0])[0];
        for s in [&mut r.find, &mut r.me] {
            if let Some(p) = pair(s) {
                let [x, y] = self.take(p);
                *s = format!("{x:.1},{y:.1}");
            }
        }
        r.also.iter_mut().for_each(|r| self.read_rule(r));
    }
}

/// The first few thousand bytes of something in base64.
fn head(text: &str) -> Vec<u8> {
    let digit = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let (mut out, mut held, mut bits) = (vec![], 0u32, 0);
    // A thumbnail inside can push the size far to the back.
    for d in text.bytes().take(120_000).map_while(digit) {
        held = held << 6 | u32::from(d);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Press;

    #[test]
    fn positions_are_translated_both_ways() {
        let f = Frame([1440.0, 860.0]);
        let click = |x, y| Action::ClickAt {
            x,
            y,
            how: Press::Left,
        };
        assert_eq!(f.read(click(720.0, 215.0)), click(500.0, 250.0));
        assert_eq!(Frame::default().read(click(720.0, 215.0)), click(720.0, 215.0));
        let told = format!("it is at {} and {} large", spot([500.0, 250.0]), span([10.0, 100.0]));
        assert_eq!(f.tell(&told), "it is at 720,215 and 14x86 large");
        assert_eq!(Frame::default().tell(&told), "it is at 500,250 and 10x100 large");
        assert_eq!(f.tell("nothing to see"), "nothing to see");
    }

    #[test]
    fn a_rule_is_translated_with_everything_in_it() {
        let f = Frame([2000.0, 1000.0]);
        let rule = Reflex {
            find: "#ff0000".into(),
            me: "400,300".into(),
            zone: Some([0.0, 0.0, 2000.0, 500.0]),
            near: 100.0,
            also: vec![Reflex {
                spot: Some([1000.0, 1000.0]),
                ..Default::default()
            }],
            ..Default::default()
        };
        let Action::Reflex { rule } = f.read(Action::Reflex { rule }) else {
            panic!()
        };
        assert_eq!((rule.find.as_str(), rule.me.as_str()), ("#ff0000", "200.0,300.0"));
        assert_eq!(rule.zone, Some([0.0, 0.0, 1000.0, 500.0]));
        assert_eq!((rule.near, rule.also[0].spot), (50.0, Some([500.0, 1000.0])));
    }

    #[test]
    fn the_size_of_a_picture_is_read_from_the_picture() {
        // 255 216, then a part to skip, then the one with the size: 860 high and 1440 wide.
        let jpeg: [u8; 21] = [
            0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xC0, 0, 11, 8, 3, 92, 5, 160, 1, 1, 0x11, 0,
        ];
        const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let text: String = jpeg
            .chunks(3)
            .flat_map(|c| {
                let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b));
                [18, 12, 6, 0].map(|s| ALL[(n >> s & 63) as usize] as char)
            })
            .collect();
        assert_eq!(Frame::of(&text), Some(Frame([1440.0, 860.0])));
        assert_eq!(Frame::of("QUJD"), None);
    }
}

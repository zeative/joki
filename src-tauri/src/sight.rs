//! Reads the contents of a window from its image, directly on the computer. For apps that draw
//! everything themselves, so the system does not know what text and buttons are inside.

use crate::os::photo::Photo;
use crate::os::{about, eyes, Point, Rect};
use joki_core::{tag, Picture};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Anything larger than this is shrunk again by the server, and the small text is lost.
const SEEN: f64 = 1568.0;

/// What was found in the image.
#[derive(Clone, Default)]
pub struct View {
    pub texts: Vec<(String, Rect)>,
    pub icons: Vec<(String, Rect)>,
    pub picture: Picture,
}

struct Last {
    window: i64,
    print: u64,
    at: Instant,
    view: View,
}
static LAST: Mutex<Option<Last>> = Mutex::new(None);
/// The names of icons already learned from their descriptions. The key is the fingerprint of the
/// image.
static NAMES: Mutex<Option<HashMap<u64, String>>> = Mutex::new(None);

/// A photo of the front app's window, through the fastest route available here.
fn shot(window: i64, pid: i32, area: &Rect) -> Result<Photo, String> {
    eyes::ready(false)?;
    eyes::snap(*area, pid, 0.0).or_else(|_| eyes::window(window))
}

/// The text visible there right now, to check typing that cannot be read back.
pub fn words(pid: i32, area: &Rect) -> Option<Vec<String>> {
    about::pool(|| {
        let words = eyes::snap(*area, pid, 0.0).ok()?.words().ok()?;
        Some(words.into_iter().map(|w| w.0).collect())
    })
}

/// Where these words are written in the window: left, top, width and height, from 0 to 1. Nothing if they
/// are there more than once.
pub fn place_of(pid: i32, area: &Rect, text: &str) -> Option<[f64; 4]> {
    about::pool(|| {
        let all = eyes::snap(*area, pid, 0.0).ok()?.words().ok()?;
        let want = text.trim().to_lowercase();
        let mut hits = all.into_iter().filter(|(s, _)| s.trim().to_lowercase() == want);
        let one = hits.next()?;
        hits.next().is_none().then_some(one.1)
    })
}

/// A part of the window as large as it can be shown, so small things in it are easy to tell apart.
pub fn closer(pid: i32, area: &Rect) -> Result<String, String> {
    about::pool(|| {
        eyes::ready(false)?;
        let photo = eyes::closer(*area, pid, 1200.0)?;
        photo.jpeg().ok_or("the picture could not be encoded".into())
    })
}

/// The window image for the model, without numbers.
pub fn plain(pid: i32, area: &Rect) -> Option<String> {
    about::pool(|| eyes::snap(*area, pid, SEEN).ok()?.jpeg())
}

/// A small image of one window, to know whether its contents changed, and where.
pub fn scene(window: i64, pid: i32, area: &Rect) -> Option<Picture> {
    let rep = shot(window, pid, area).ok()?;
    Some(picture(&rep, 8)).filter(|p| !p.gray.is_empty())
}

fn picture(rep: &Photo, scale: usize) -> Picture {
    match rep.pixels() {
        Some((l, raw)) => Picture::new(raw, l.w, l.h, l.row, l.step, l.first, scale),
        None => Picture::default(),
    }
}

fn ints(r: &Rect, area: &Rect) -> [i32; 4] {
    [
        (r.x - area.x) as i32,
        (r.y - area.y) as i32,
        r.w as i32,
        r.h as i32,
    ]
}

/// All the text and icons in that window. `known`: what is already known from Accessibility, so it
/// does not need to be searched for again.
pub fn look(window: i64, pid: i32, area: &Rect, known: &[Rect]) -> Result<View, String> {
    about::pool(|| {
        let begun = Instant::now();
        let rep = shot(window, pid, area)?;
        let scale = (rep.w() as f64 / area.w.max(1.0)).round() as usize;
        let picture = picture(&rep, scale);
        let print = picture.print();
        let same = |l: &Last| l.window == window && l.print == print;
        if let Some(l) = LAST.lock().unwrap().as_ref().filter(|l| same(l)) {
            return Ok(l.view.clone());
        }
        let place = |b: [f64; 4]| Rect {
            x: area.x + b[0] * area.w,
            y: area.y + b[1] * area.h,
            w: b[2] * area.w,
            h: b[3] * area.h,
        };
        let covered = |r: &Rect| {
            let middle = Rect {
                x: r.x + r.w * 0.3,
                y: r.y + r.h * 0.3,
                w: r.w * 0.4,
                h: r.h * 0.4,
            };
            known.iter().any(|k| middle.overlaps(k))
        };
        let all: Vec<(String, Rect)> = rep
            .words()?
            .into_iter()
            .map(|(s, b)| (s.trim().to_string(), place(b)))
            .filter(|(s, _)| !s.is_empty())
            .collect();
        let taken: Vec<[i32; 4]> = all
            .iter()
            .map(|(_, r)| ints(r, area))
            .chain(known.iter().map(|k| ints(k, area)))
            .collect();
        let names = NAMES.lock().unwrap();
        let icons = picture.icons(&taken);
        let icons = icons.into_iter().map(|i| {
            let known = names.as_ref().and_then(|n| n.get(&picture.face(i)));
            let [x, y, w, h] = i.map(f64::from);
            let r = Rect::new(area.x + x, area.y + y, w, h);
            (known.cloned().unwrap_or_default(), r)
        });
        let view = View {
            icons: icons.collect(),
            texts: all.into_iter().filter(|(_, r)| !covered(r)).collect(),
            picture: picture.clone(),
        };
        drop(names);
        let took = begun.elapsed().as_millis();
        if took > 700 {
            crate::log::write(&format!("slow: read image {took} ms"));
        }
        *LAST.lock().unwrap() = Some(Last {
            window,
            print,
            at: Instant::now(),
            view: view.clone(),
        });
        Ok(view)
    })
}

/// The window image for the model, with a number on each icon.
pub fn marked(
    window: i64,
    pid: i32,
    area: &Rect,
    icons: &[(usize, Rect)],
) -> Result<String, String> {
    about::pool(|| {
        let mut rep = shot(window, pid, area)?;
        let scale = (rep.w() as f64 / area.w.max(1.0)).round() as usize;
        if let Some((l, raw)) = rep.pixels_mut() {
            for (id, r) in icons {
                tag(raw, l.row, l.step, l.first, scale, ints(r, area), *id);
            }
        }
        rep.jpeg_within(SEEN)
    })
}

/// The description that appears when the mouse rests on an icon.
pub fn tooltip(at: Point) -> Option<String> {
    let before = LAST
        .lock()
        .unwrap()
        .as_ref()
        .filter(|l| l.at.elapsed() < Duration::from_secs(20))
        .map(|l| {
            l.view
                .texts
                .iter()
                .map(|(s, _)| s.clone())
                .collect::<Vec<_>>()
        });
    let before = before.unwrap_or_default();
    about::pool(|| {
        // The description can be a window of its own, so what is photographed is the screen.
        let words = eyes::around(at).ok()?.words().ok()?;
        let new: Vec<String> = words
            .into_iter()
            .map(|(s, _)| s)
            .filter(|s| s.len() > 2 && !before.iter().any(|b| b.contains(s) || s.contains(b)))
            .take(3)
            .collect();
        (!new.is_empty()).then(|| new.join(" "))
    })
}

/// Remembers the name of this icon, so that next time it is visible in the list straight away.
pub fn learn(icon: &Rect, area: &Rect, name: &str) {
    let mut last = LAST.lock().unwrap();
    let Some(l) = last.as_mut() else { return };
    let face = l.view.picture.face(ints(icon, area));
    let short: String = name.chars().take(80).collect();
    let mut names = NAMES.lock().unwrap();
    names.get_or_insert_default().insert(face, short.clone());
    for (n, r) in &mut l.view.icons {
        if l.view.picture.face(ints(r, area)) == face {
            n.clone_from(&short);
        }
    }
}

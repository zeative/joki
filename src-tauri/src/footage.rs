//! Watches and listens to video, song and image files directly from their content, without playing
//! them.

use crate::os::film::{self, Film};
use crate::os::{about, photo};
use joki_core::media::{
    flaws, hear, hear_report, letterbox, see, see_report, sheet, Seen, Still, FIX,
};
use joki_core::Cancel;
use std::path::Path;
use std::time::Instant;

pub struct Watched {
    pub report: String,
    pub sheet: Option<String>,
}

/// Width of each image in the sheet.
const WIDE: usize = 256;
const MOST: usize = 30;
/// A small image for measuring.
const SMALL: (usize, usize) = (32, 18);

/// Shrinks the pixels. `order`: the position of red, green and blue in each point.
pub(crate) fn squeeze(
    raw: &[u8],
    (iw, ih): (usize, usize),
    row: usize,
    step: usize,
    order: [usize; 3],
    w: usize,
    h: usize,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            // The average of the box, so thin lines do not disappear.
            let (x0, x1) = (x * iw / w, ((x + 1) * iw / w).max(x * iw / w + 1).min(iw));
            let (y0, y1) = (y * ih / h, ((y + 1) * ih / h).max(y * ih / h + 1).min(ih));
            let mut sum = [0u32; 3];
            let mut n = 0;
            for yy in (y0..y1).step_by(((y1 - y0) / 3).max(1)) {
                for xx in (x0..x1).step_by(((x1 - x0) / 3).max(1)) {
                    let i = yy * row + xx * step;
                    for (s, c) in sum.iter_mut().zip(order) {
                        *s += u32::from(raw[i + c]);
                    }
                    n += 1;
                }
            }
            out.extend_from_slice(&sum.map(|s| (s / n) as u8));
        }
    }
    out
}

fn picture(path: &Path) -> Result<Option<Watched>, String> {
    let Some(p) = film::picture(path, 1400.0)? else {
        return Ok(None);
    };
    let (w, h) = p.real;
    let full: Vec<u8> = p
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    Ok(Some(Watched {
        report: match p.photo {
            true => format!("Picture, {w} by {h} pixels."),
            false => "Preview of the first page.".into(),
        },
        sheet: photo::jpeg(full, p.w, p.h),
    }))
}

pub fn watch(
    path: &str,
    from: Option<f64>,
    to: Option<f64>,
    cancel: &Cancel,
) -> Result<Watched, String> {
    about::pool(|| look(path, from, to, cancel))
}

fn look(
    path: &str,
    from: Option<f64>,
    to: Option<f64>,
    cancel: &Cancel,
) -> Result<Watched, String> {
    let full = match path.trim().strip_prefix("~/") {
        Some(rest) => about::home().join(rest).display().to_string(),
        None => path.trim().to_string(),
    };
    let file = Path::new(&full);
    if !file.is_file() {
        return Err(format!("there is no file {full}"));
    }
    let size = std::fs::metadata(file).map_or(0, |m| m.len());
    let begun = Instant::now();
    let Some(film) = Film::open(file)? else {
        return picture(file)?.ok_or(
            "this file cannot be played here. Convert it first with `run` in the shell".into(),
        );
    };
    let long = film.long;
    let from = from.unwrap_or(0.0).clamp(0.0, long);
    let to = to.unwrap_or(long).clamp(from, long);
    let mut out = vec![];
    let head = format!(
        "{}, {long:.2} seconds, {:.1} MB",
        file.file_name().unwrap_or_default().to_string_lossy(),
        size as f64 / 1e6
    );
    let mut picture = None;
    let mut watched = None;
    if let Some(v) = &film.video {
        let (w, h, rate) = (v.w, v.h, v.rate);
        out.push(format!(
            "{head}. Video {w:.0} by {h:.0}, {rate:.0} frames per second."
        ));
        let tall = (WIDE as f64 * h / w.max(1.0)).round().clamp(60.0, 460.0) as usize;
        // Reading in order is much faster than jumping around, as long as the video is not long.
        let quick = !v.turned && to - from <= 150.0;
        (picture, watched) = frames(&film, quick, from, to, (WIDE, tall), cancel, &mut out);
    } else {
        out.push(format!("{head}. No picture, only sound."));
    }
    if cancel.is_cancelled() {
        return Err("stopped by the user".into());
    }
    let mut heard = None;
    let sound = film.sound.then(|| film::sound(file, from, to)).flatten();
    match sound {
        Some(pcm) if !pcm.is_empty() => {
            if from > 0.0 {
                out.push(format!("Sound times below count from second {from:.2}."));
            }
            let h = hear(&pcm, 16000);
            out.push(hear_report(&h));
            heard = (from == 0.0).then_some(h);
        }
        _ => out.push("No sound track.".into()),
    }
    if let Some((fine, seen)) = watched {
        out.extend(letterbox(&fine, SMALL.0));
        let bad = flaws(&fine, SMALL.0, &seen, heard.as_ref());
        if !bad.is_empty() {
            out.push(format!("{FIX}\n- {}", bad.join("\n- ")));
        }
    }
    let took = begun.elapsed().as_millis();
    if took > 4000 {
        crate::log::write(&format!("slow: watch file {took} ms"));
    }
    Ok(Watched {
        report: out.join("\n"),
        sheet: picture,
    })
}

/// Takes images evenly along the video: small ones for measuring, large ones for the model to see.
fn frames(
    film: &Film,
    quick: bool,
    from: f64,
    to: f64,
    (w, h): (usize, usize),
    cancel: &Cancel,
    out: &mut Vec<String>,
) -> (Option<String>, Option<(Vec<Still>, Seen)>) {
    let long = to - from;
    let shots = ((long * 6.0) as usize).clamp(8, 260);
    let gap = long / shots as f64;
    let many = ((long * 2.0) as usize).clamp(6, MOST);
    let step = long / many as f64;
    let (mut stills, mut all, mut when) = (vec![], vec![], vec![]);
    // When read in order, every image is measured. Even a two-frame flicker is detected.
    let mut fine: Vec<Still> = vec![];
    let read = quick && {
        let keep = |s: f64, px: &[u8], size: (usize, usize), row: usize| {
            let bgra = [2, 1, 0];
            let tiny = Still {
                at: s,
                px: squeeze(px, size, row, 4, bgra, SMALL.0, SMALL.1),
            };
            if s >= from + (stills.len() as f64 + 0.5) * gap {
                stills.push(tiny.clone());
            }
            fine.push(tiny);
            if s >= from + (all.len() as f64 + 0.5) * step && all.len() < many {
                all.push(squeeze(px, size, row, 4, bgra, w, h));
                when.push(format!("{}={s:.2}", all.len()));
            }
        };
        film.in_order((from, to), (w * 2, h * 2), cancel, keep)
    };
    if cancel.is_cancelled() {
        return (None, None);
    }
    if !read || stills.len() < 3 {
        (stills, all, when) = (vec![], vec![], vec![]);
        fine.clear();
        // Long video: the nearest image that can be opened directly is enough.
        let slack = |s: f64| if long > 150.0 { gap } else { s };
        let small = film.stills(160.0, slack(gap / 3.0));
        for i in 0..shots {
            if cancel.is_cancelled() {
                return (None, None);
            }
            let s = from + (i as f64 + 0.5) * gap;
            if let Some(px) = small.at(s, SMALL.0, SMALL.1) {
                stills.push(Still { at: s, px });
            }
        }
        let big = film.stills(WIDE.max(h) as f64 * 1.6, slack(step / 4.0));
        for i in 0..many {
            if cancel.is_cancelled() {
                return (None, None);
            }
            let s = from + (i as f64 + 0.5) * step;
            if let Some(px) = big.at(s, w, h) {
                all.push(px);
                when.push(format!("{}={s:.2}", all.len()));
            }
        }
    }
    if stills.is_empty() {
        out.push("The picture could not be read.".into());
        return (None, None);
    }
    let mut seen = see(&stills);
    let exact = fine.len() > 24;
    if exact {
        let f = see(&fine);
        (seen.cuts, seen.fades, seen.black) = (f.cuts, f.fades, f.black);
    }
    out.push(see_report(&seen));
    out.push(format!(
        "Attached sheet, frame number = second: {}",
        when.join(" ")
    ));
    let across = if w > h { 6 } else { 10 };
    let (px, sw, sh) = sheet(&all, w, h, across);
    (photo::jpeg(px, sw, sh), exact.then_some((fine, seen)))
}

//! Reading the text in a picture, with the recogniser that comes with Windows.

use super::ready_for_com;
use crate::os::photo::Photo;
use joki_core::t;
use std::sync::Mutex;
use windows::core::Interface;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrLine};
use windows::Storage::Streams::Buffer;
use windows::Win32::System::WinRT::IBufferByteAccess;

/// Letters on an ordinary display are smaller than the recogniser likes, so the picture is made this
/// much larger first, but never longer than `MOST` pixels.
const LARGER: f64 = 2.0;
const MOST: f64 = 4200.0;

/// Reads in the languages of the user. If none of them has a recogniser, any language is better than
/// nothing: most of them know the same letters.
fn engine() -> windows::core::Result<OcrEngine> {
    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(engine);
    }
    let all = OcrEngine::AvailableRecognizerLanguages()?;
    OcrEngine::TryCreateFromLanguage(&all.GetAt(0)?)
}

/// The brightness of every pixel, made larger by `k`.
fn grey(photo: &Photo, k: f64) -> Option<(Vec<u8>, usize, usize)> {
    let (l, px) = photo.pixels()?;
    let at = |x: usize, y: usize| {
        let p = &px[y * l.row + x * l.step + l.first..];
        // Blue, green, red, in 256ths.
        (u32::from(p[0]) * 29 + u32::from(p[1]) * 150 + u32::from(p[2]) * 77) / 256
    };
    let small: Vec<u32> = (0..l.h)
        .flat_map(|y| (0..l.w).map(move |x| (x, y)))
        .map(|(x, y)| at(x, y))
        .collect();
    let (w, h) = ((l.w as f64 * k) as usize, (l.h as f64 * k) as usize);
    // Between which two pixels each new one lies, and how close to the second, in 256ths.
    let steps = |new: usize, old: usize| -> Vec<(usize, usize, u32)> {
        let one = |i: usize| {
            let from = ((i as f64 + 0.5) / k - 0.5).clamp(0.0, old as f64 - 1.0);
            let a = from as usize;
            (a, (a + 1).min(old - 1), (from.fract() * 256.0) as u32)
        };
        (0..new).map(one).collect()
    };
    let (across, down) = (steps(w, l.w), steps(h, l.h));
    let mut out = Vec::with_capacity(w * h);
    for (top, bottom, v) in down {
        let (top, bottom) = (&small[top * l.w..], &small[bottom * l.w..]);
        out.extend(across.iter().map(|(a, b, u)| {
            let mix = |row: &[u32]| row[*a] * (256 - u) + row[*b] * u;
            ((mix(top) * (256 - v) + mix(bottom) * v) >> 16) as u8
        }));
    }
    Some((out, w, h))
}

/// Pieces of one line that belong together. What stands far apart on the same height is not one text
/// but, for example, two buttons.
fn pieces(line: &OcrLine) -> windows::core::Result<Vec<(String, [f64; 4])>> {
    let mut words = vec![];
    for w in &line.Words()? {
        let r = w.BoundingRect()?;
        words.push((
            w.Text()?.to_string(),
            [r.X, r.Y, r.X + r.Width, r.Y + r.Height].map(f64::from),
        ));
    }
    Ok(join(words))
}

/// Words with left, top, right and bottom, to texts with left, top, right and bottom.
fn join(words: Vec<(String, [f64; 4])>) -> Vec<(String, [f64; 4])> {
    // The usual space is a third of the height of a line.
    const APART: f64 = 1.1;
    let tall = words.iter().fold(0.0, |m: f64, (_, r)| m.max(r[3] - r[1]));
    // Chinese and Japanese are written without spaces.
    let tight = |c: Option<char>| {
        c.is_some_and(|c| {
            ('\u{2e80}'..'\u{a000}').contains(&c) || ('\u{f900}'..'\u{ffa0}').contains(&c)
        })
    };
    let mut out: Vec<(String, [f64; 4])> = vec![];
    for (word, r) in words {
        match out
            .last_mut()
            .filter(|(_, last)| r[0] - last[2] < tall * APART)
        {
            Some((text, last)) => {
                if !(tight(text.chars().last()) && tight(word.chars().next())) {
                    text.push(' ');
                }
                text.push_str(&word);
                *last = [
                    last[0].min(r[0]),
                    last[1].min(r[1]),
                    last[2].max(r[2]),
                    last[3].max(r[3]),
                ];
            }
            None => out.push((word, r)),
        }
    }
    out
}

fn read(photo: &Photo) -> windows::core::Result<Vec<(String, [f64; 4])>> {
    // One at a time: it uses every core by itself.
    static ENGINE: Mutex<Option<OcrEngine>> = Mutex::new(None);
    let mut kept = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    let engine = match kept.take() {
        Some(e) => e,
        None => engine()?,
    };
    let longest = photo.w().max(photo.h()) as f64;
    let most = f64::from(OcrEngine::MaxImageDimension()?).min(MOST);
    let Some((px, w, h)) = grey(photo, (most / longest).min(LARGER)) else {
        return Ok(vec![]);
    };
    let buffer = Buffer::Create(px.len() as u32)?;
    buffer.SetLength(px.len() as u32)?;
    unsafe {
        let to = buffer.cast::<IBufferByteAccess>()?.Buffer()?;
        std::ptr::copy_nonoverlapping(px.as_ptr(), to, px.len());
    }
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        w as i32,
        h as i32,
    )?;
    let found = engine.RecognizeAsync(&bitmap)?.join()?;
    *kept = Some(engine);
    let mut out = vec![];
    let (w, h) = (w as f64, h as f64);
    for line in &found.Lines()? {
        for (text, [a, b, c, d]) in pieces(&line)? {
            out.push((text, [a / w, b / h, (c - a) / w, (d - b) / h]));
        }
    }
    Ok(out)
}

/// Every line of text with its place: x, y, width and height from 0 to 1, from the top left.
pub fn words(photo: &Photo) -> Result<Vec<(String, [f64; 4])>, String> {
    ready_for_com();
    read(photo).map_err(|e| {
        crate::log::write(&format!("reading a picture: {}", e.message()));
        t(
            "Pengenal teks Windows nggak ada. Tambahin satu bahasa di Pengaturan Windows.",
            "Windows has no text recognition. Add a language in the Windows settings.",
        )
        .into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_next_to_each_other_stay_apart() {
        let word = |t: &str, x: f64, w: f64| (t.to_string(), [x, 10.0, x + w, 26.0]);
        let line = vec![
            word("Save", 0.0, 30.0),
            word("as", 35.0, 14.0),
            word("Cancel", 90.0, 40.0),
        ];
        let texts: Vec<String> = join(line).into_iter().map(|t| t.0).collect();
        assert_eq!(texts, ["Save as", "Cancel"]);
        let line = vec![word("保", 0.0, 16.0), word("存", 17.0, 16.0)];
        assert_eq!(join(line)[0].0, "保存");
    }

    #[test]
    fn a_larger_picture_keeps_its_brightness() {
        let photo = Photo::new(2, 1, 8, &[0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
        let (px, w, h) = grey(&photo, 2.0).unwrap();
        assert_eq!((w, h), (4, 2));
        assert_eq!((px[0], px[3]), (0, 255));
        assert!(px[1] > 40 && px[1] < px[2] && px[2] < 220, "{px:?}");
    }
}

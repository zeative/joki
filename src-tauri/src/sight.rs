//! Reads the contents of a window from its image, directly on the Mac. For apps that draw
//! everything themselves, so macOS does not know what text and buttons are inside.

use crate::desktop::{overlaps, screen_granted};
use base64::Engine;
use joki_core::{t, tag, Picture};
use objc2::rc::{autoreleasepool, Retained};
use objc2::AnyThread;
use objc2_app_kit::{NSBitmapFormat, NSBitmapImageFileType, NSBitmapImageRep};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSData, NSDictionary};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Anything larger than this is shrunk again by the server, and the small text is lost.
const SEEN: f64 = 1568.0;

/// What was found in the image.
#[derive(Clone, Default)]
pub struct View {
    pub texts: Vec<(String, CGRect)>,
    pub icons: Vec<(String, CGRect)>,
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

fn shot_path(kind: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("joki-mata-{}-{n}.{kind}", std::process::id()))
}

/// A screenshot, turned straight into pixels. The file is in the user's private folder and is
/// deleted immediately.
fn capture(what: &[String]) -> Result<Retained<NSBitmapImageRep>, String> {
    if !screen_granted(false) {
        return Err(t(
            "Screen Recording belum aktif.",
            "Screen Recording is off, allow it in Permissions",
        )
        .into());
    }
    let path = shot_path("tiff");
    let ok = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-t", "tiff"])
        .args(what)
        .arg(&path)
        .status();
    let bytes = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    match (ok, bytes) {
        (Ok(s), Ok(b)) if s.success() => {
            NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&b))
                .ok_or("the picture could not be decoded".into())
        }
        _ => Err(t("Screenshot gagal.", "Screenshot failed.").into()),
    }
}

/// A photo of the front app's window, through the fastest route available on this macOS.
fn shot(window: i64, pid: i32, area: &CGRect) -> Result<Retained<NSBitmapImageRep>, String> {
    if !screen_granted(false) {
        return capture(&[]);
    }
    crate::eyes::snap(*area, pid, 0.0).or_else(|_| capture(&[format!("-l{window}")]))
}

/// The text visible there right now, to check typing that cannot be read back.
pub fn words(pid: i32, area: &CGRect) -> Option<Vec<String>> {
    autoreleasepool(|_| {
        let rep = crate::eyes::snap(*area, pid, 0.0).ok()?;
        Some(recognise(&rep, false).into_iter().map(|w| w.0).collect())
    })
}

/// The window image for the model, without numbers.
pub fn plain(pid: i32, area: &CGRect) -> Option<String> {
    autoreleasepool(|_| {
        let rep = crate::eyes::snap(*area, pid, SEEN).ok()?;
        let jpeg = unsafe {
            rep.representationUsingType_properties(
                NSBitmapImageFileType::JPEG,
                &NSDictionary::new(),
            )
        }?;
        Some(base64::engine::general_purpose::STANDARD.encode(jpeg.to_vec()))
    })
}

/// A small image of one window, to know whether its contents changed, and where.
pub fn scene(window: i64, pid: i32, area: &CGRect) -> Option<Picture> {
    let rep = shot(window, pid, area).ok()?;
    Some(picture(&rep, 8)).filter(|p| !p.gray.is_empty())
}

/// The pixel layout of one image.
struct Layout {
    w: usize,
    h: usize,
    row: usize,
    step: usize,
    first: usize,
}

fn layout(rep: &NSBitmapImageRep) -> Option<Layout> {
    let step = rep.bitsPerPixel() as usize / 8;
    let kind = rep.bitmapFormat();
    // Flipped in groups of four bytes, so the alpha is at the end again.
    let flipped = kind.contains(NSBitmapFormat::ThirtyTwoBitLittleEndian);
    let alpha_first = kind.contains(NSBitmapFormat::AlphaFirst) != flipped;
    (rep.bitsPerSample() == 8 && step >= 3 && !rep.isPlanar()).then(|| Layout {
        w: rep.pixelsWide() as usize,
        h: rep.pixelsHigh() as usize,
        row: rep.bytesPerRow() as usize,
        step,
        first: usize::from(alpha_first),
    })
}

fn picture(rep: &NSBitmapImageRep, scale: usize) -> Picture {
    let Some(l) = layout(rep) else {
        return Picture::default();
    };
    let data = rep.bitmapData();
    if data.is_null() {
        return Picture::default();
    }
    // The length is exactly what the image itself reports, and `rep` is still alive while it is
    // being read.
    let raw = unsafe { std::slice::from_raw_parts(data, l.row * l.h) };
    Picture::new(raw, l.w, l.h, l.row, l.step, l.first, scale)
}

/// Recognises the text. Positions run from 0 to 1, counted from the top left.
fn recognise(rep: &NSBitmapImageRep, quick: bool) -> Vec<(String, [f64; 4])> {
    let Some(image) = rep.CGImage() else {
        return vec![];
    };
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(match quick {
        true => VNRequestTextRecognitionLevel::Fast,
        false => VNRequestTextRecognitionLevel::Accurate,
    });
    // Button names and table contents are not sentences, so they must not be "corrected".
    request.setUsesLanguageCorrection(false);
    let options = NSDictionary::new();
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &image,
            &options,
        )
    };
    let base: &VNRequest = &request;
    if handler
        .performRequests_error(&NSArray::from_slice(&[base]))
        .is_err()
    {
        return vec![];
    }
    let found = request.results().map(|r| r.to_vec()).unwrap_or_default();
    found
        .iter()
        .filter_map(|o| {
            let text = o.topCandidates(1).firstObject()?.string().to_string();
            let b = unsafe { o.boundingBox() };
            let top = 1.0 - b.origin.y - b.size.height;
            Some((text, [b.origin.x, top, b.size.width, b.size.height]))
        })
        .collect()
}

fn ints(r: &CGRect, area: &CGRect) -> [i32; 4] {
    [
        (r.origin.x - area.origin.x) as i32,
        (r.origin.y - area.origin.y) as i32,
        r.size.width as i32,
        r.size.height as i32,
    ]
}

/// All the text and icons in that window. `known`: what is already known from Accessibility, so it
/// does not need to be searched for again.
pub fn look(window: i64, pid: i32, area: &CGRect, known: &[CGRect]) -> Result<View, String> {
    autoreleasepool(|_| {
        let begun = Instant::now();
        let rep = shot(window, pid, area)?;
        let scale = (rep.pixelsWide() as f64 / area.size.width.max(1.0)).round() as usize;
        let picture = picture(&rep, scale);
        let print = picture.print();
        let same = |l: &Last| l.window == window && l.print == print;
        if let Some(l) = LAST.lock().unwrap().as_ref().filter(|l| same(l)) {
            return Ok(l.view.clone());
        }
        let place = |b: [f64; 4]| CGRect {
            origin: CGPoint {
                x: area.origin.x + b[0] * area.size.width,
                y: area.origin.y + b[1] * area.size.height,
            },
            size: CGSize {
                width: b[2] * area.size.width,
                height: b[3] * area.size.height,
            },
        };
        let covered = |r: &CGRect| {
            let middle = CGRect {
                origin: CGPoint {
                    x: r.origin.x + r.size.width * 0.3,
                    y: r.origin.y + r.size.height * 0.3,
                },
                size: CGSize {
                    width: r.size.width * 0.4,
                    height: r.size.height * 0.4,
                },
            };
            known.iter().any(|k| overlaps(&middle, k))
        };
        let all: Vec<(String, CGRect)> = recognise(&rep, false)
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
            let r = CGRect {
                origin: CGPoint {
                    x: area.origin.x + f64::from(i[0]),
                    y: area.origin.y + f64::from(i[1]),
                },
                size: CGSize {
                    width: f64::from(i[2]),
                    height: f64::from(i[3]),
                },
            };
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
            crate::log::write(&format!("lambat: baca gambar {took} ms"));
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
    area: &CGRect,
    icons: &[(usize, CGRect)],
) -> Result<String, String> {
    autoreleasepool(|_| {
        let rep = shot(window, pid, area)?;
        let scale = (rep.pixelsWide() as f64 / area.size.width.max(1.0)).round() as usize;
        if let (Some(l), data) = (layout(&rep), rep.bitmapData()) {
            if !data.is_null() {
                // Only we hold this image, and its length is exactly what was reported.
                let raw = unsafe { std::slice::from_raw_parts_mut(data, l.row * l.h) };
                for (id, r) in icons {
                    tag(raw, l.row, l.step, l.first, scale, ints(r, area), *id);
                }
            }
        }
        let jpeg = unsafe {
            rep.representationUsingType_properties(
                NSBitmapImageFileType::JPEG,
                &NSDictionary::new(),
            )
        };
        let jpeg = jpeg.ok_or("the picture could not be encoded")?;
        let path = shot_path("jpg");
        std::fs::write(&path, jpeg.to_vec()).map_err(|e| e.to_string())?;
        let _ = Command::new("/usr/bin/sips")
            .args(["-Z", &format!("{SEEN:.0}")])
            .arg(&path)
            .output();
        let bytes = std::fs::read(&path);
        let _ = std::fs::remove_file(&path);
        bytes
            .map(|b| base64::engine::general_purpose::STANDARD.encode(b))
            .map_err(|e| e.to_string())
    })
}

/// The description that appears when the mouse rests on an icon.
pub fn tooltip(at: CGPoint) -> Option<String> {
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
    autoreleasepool(|_| {
        // The description can be a window of its own, so what is photographed is the screen, as
        // small as possible.
        let area = format!("-R{:.0},{:.0},460,190", at.x - 160.0, at.y - 60.0);
        let rep = capture(&[area]).ok()?;
        let new: Vec<String> = recognise(&rep, false)
            .into_iter()
            .map(|(s, _)| s)
            .filter(|s| s.len() > 2 && !before.iter().any(|b| b.contains(s) || s.contains(b)))
            .take(3)
            .collect();
        (!new.is_empty()).then(|| new.join(" "))
    })
}

/// Remembers the name of this icon, so that next time it is visible in the list straight away.
pub fn learn(icon: &CGRect, area: &CGRect, name: &str) {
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

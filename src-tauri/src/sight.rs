//! Baca isi jendela dari gambarnya, langsung di laptop. Buat app yang menggambar sendiri, jadi
//! macOS nggak tahu ada tulisan dan tombol apa di dalamnya.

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

/// Lebih besar dari ini dikecilkan lagi sama servernya, dan tulisan kecilnya hilang.
const SEEN: f64 = 1568.0;

/// Yang ketemu di gambar.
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
/// Nama ikon yang sudah pernah ketahuan dari keterangannya. Kuncinya sidik gambarnya.
static NAMES: Mutex<Option<HashMap<u64, String>>> = Mutex::new(None);

fn shot_path(kind: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("joki-mata-{}-{n}.{kind}", std::process::id()))
}

/// Potret, langsung jadi piksel. File-nya di folder privat user dan langsung dihapus.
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

/// Foto jendela app yang di depan, lewat jalur paling cepat yang ada di macOS ini.
fn shot(window: i64, pid: i32, area: &CGRect) -> Result<Retained<NSBitmapImageRep>, String> {
    if !screen_granted(false) {
        return capture(&[]);
    }
    crate::eyes::snap(*area, pid, 0.0).or_else(|_| capture(&[format!("-l{window}")]))
}

/// Tulisan yang kelihatan di situ sekarang, buat ngecek ketikan yang nggak bisa dibaca balik.
pub fn words(pid: i32, area: &CGRect) -> Option<Vec<String>> {
    autoreleasepool(|_| {
        let rep = crate::eyes::snap(*area, pid, 0.0).ok()?;
        Some(recognise(&rep, false).into_iter().map(|w| w.0).collect())
    })
}

/// Gambar jendelanya buat model, tanpa nomor.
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

/// Gambar kecil satu jendela, buat tahu isinya berubah atau nggak, dan di mana.
pub fn scene(window: i64, pid: i32, area: &CGRect) -> Option<Picture> {
    let rep = shot(window, pid, area).ok()?;
    Some(picture(&rep, 8)).filter(|p| !p.gray.is_empty())
}

/// Susunan piksel satu gambar.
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
    // Dibalik per empat byte, jadi alfanya di ujung lagi.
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
    // Panjangnya persis yang dilaporkan gambarnya sendiri, dan `rep` masih hidup selama dibaca.
    let raw = unsafe { std::slice::from_raw_parts(data, l.row * l.h) };
    Picture::new(raw, l.w, l.h, l.row, l.step, l.first, scale)
}

/// Kenali tulisannya. Letaknya 0 sampai 1, dihitung dari kiri atas.
fn recognise(rep: &NSBitmapImageRep, quick: bool) -> Vec<(String, [f64; 4])> {
    let Some(image) = rep.CGImage() else {
        return vec![];
    };
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(match quick {
        true => VNRequestTextRecognitionLevel::Fast,
        false => VNRequestTextRecognitionLevel::Accurate,
    });
    // Nama tombol dan isi tabel bukan kalimat, jadi jangan "dibetulkan".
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

/// Semua tulisan dan ikon di jendela itu. `known`: yang sudah diketahui dari Accessibility, jadi
/// nggak usah dicari lagi.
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

/// Gambar jendelanya buat model, dengan nomor di tiap ikon.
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
                // Cuma kita yang pegang gambar ini, dan panjangnya persis yang dilaporkan.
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

/// Keterangan yang muncul waktu mouse diam di atas ikon.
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
        // Keterangannya bisa jendela sendiri, jadi yang difoto layarnya, sekecil mungkin.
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

/// Ingat nama ikon ini, jadi berikutnya langsung kelihatan di daftar.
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

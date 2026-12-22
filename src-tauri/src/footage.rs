//! Tonton dan dengerin file video, lagu, dan gambar langsung dari isinya, tanpa memutarnya.

use base64::Engine;
use joki_core::media::{hear, hear_report, see, see_report, sheet, Still};
use joki_core::Cancel;
use objc2::rc::{autoreleasepool, Retained};
use objc2::AnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_av_foundation::{
    AVAsset, AVAssetImageGenerator, AVMediaTypeAudio, AVMediaTypeVideo, AVURLAsset,
};
use objc2_core_foundation::CGSize;
use objc2_core_graphics::CGImage;
use objc2_core_media::CMTime;
use objc2_foundation::{NSDictionary, NSString, NSURL};
use std::path::Path;
use std::process::Command;
use std::time::Instant;

pub struct Watched {
    pub report: String,
    pub sheet: Option<String>,
}

/// Lebar tiap gambar di lembarnya.
const WIDE: usize = 256;
const MOST: usize = 30;

fn seconds(t: CMTime) -> f64 {
    let (value, scale) = (t.value, t.timescale);
    match scale > 0 {
        true => value as f64 / f64::from(scale),
        false => 0.0,
    }
}

fn at(s: f64) -> CMTime {
    unsafe { CMTime::with_seconds(s, 600) }
}

/// Piksel gambarnya, tiga byte per titik, dikecilkan ke ukuran itu.
fn shrink(image: &CGImage, w: usize, h: usize) -> Option<Vec<u8>> {
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), image);
    let (iw, ih) = (rep.pixelsWide() as usize, rep.pixelsHigh() as usize);
    let step = rep.bitsPerPixel() as usize / 8;
    let row = rep.bytesPerRow() as usize;
    let data = rep.bitmapData();
    if data.is_null() || step < 3 || rep.bitsPerSample() != 8 || iw == 0 || ih == 0 {
        return None;
    }
    use objc2_app_kit::NSBitmapFormat as F;
    let kind = rep.bitmapFormat();
    let flipped = kind.contains(F::ThirtyTwoBitLittleEndian);
    let first = usize::from(kind.contains(F::AlphaFirst) != flipped);
    // Panjangnya persis yang dilaporkan gambarnya sendiri, dan `rep` masih hidup selama dibaca.
    let raw = unsafe { std::slice::from_raw_parts(data, row * ih) };
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            // Rata-rata kotaknya, supaya garis tipis nggak hilang.
            let (x0, x1) = (x * iw / w, ((x + 1) * iw / w).max(x * iw / w + 1).min(iw));
            let (y0, y1) = (y * ih / h, ((y + 1) * ih / h).max(y * ih / h + 1).min(ih));
            let mut sum = [0u32; 3];
            let mut n = 0;
            for yy in (y0..y1).step_by(((y1 - y0) / 3).max(1)) {
                for xx in (x0..x1).step_by(((x1 - x0) / 3).max(1)) {
                    let i = yy * row + xx * step + first;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u32::from(raw[i + c]);
                    }
                    n += 1;
                }
            }
            let mut p = sum.map(|s| (s / n) as u8);
            if flipped {
                p.reverse();
            }
            out.extend_from_slice(&p);
        }
    }
    Some(out)
}

fn jpeg(mut px: Vec<u8>, w: usize, h: usize) -> Option<String> {
    let color = NSString::from_str("NSDeviceRGBColorSpace");
    let mut planes = [px.as_mut_ptr()];
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            planes.as_mut_ptr(),
            w as isize,
            h as isize,
            8,
            4,
            true,
            false,
            &color,
            (w * 4) as isize,
            32,
        )
    }?;
    let made = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::JPEG, &NSDictionary::new())
    }?;
    // `rep` memakai piksel milik `px`, jadi `px` harus hidup sampai JPEG-nya jadi.
    let out = base64::engine::general_purpose::STANDARD.encode(made.to_vec());
    drop(rep);
    drop(px);
    Some(out)
}

/// Suaranya, satu saluran, 16 ribu contoh per detik.
fn sound(path: &Path, from: f64, to: f64) -> Option<Vec<f32>> {
    let dir = std::env::temp_dir().join(format!("joki-dengar-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let (wav, m4a) = (dir.join("a.wav"), dir.join("a.m4a"));
    let convert = |from: &Path| {
        Command::new("/usr/bin/afconvert")
            .args(["-f", "WAVE", "-d", "LEI16@16000", "-c", "1"])
            .args([from, &wav])
            .output()
            .is_ok_and(|o| o.status.success())
    };
    // Sebagian wadah video cuma bisa dibuka lewat pengubah videonya macOS.
    let ok = convert(path)
        || Command::new("/usr/bin/avconvert")
            .args(["--preset", "PresetAppleM4A", "--replace", "--source"])
            .arg(path)
            .arg("--output")
            .arg(&m4a)
            .output()
            .is_ok_and(|o| o.status.success())
            && convert(&m4a);
    let bytes = ok.then(|| std::fs::read(&wav).ok()).flatten();
    let _ = std::fs::remove_dir_all(&dir);
    let bytes = bytes?;
    let data = bytes.windows(4).position(|w| w == b"data")? + 8;
    let all = bytes.get(data..)?.as_chunks::<2>().0.iter();
    let skip = (from * 16000.0) as usize;
    let take = ((to - from) * 16000.0) as usize;
    let one = |b: &[u8; 2]| f32::from(i16::from_le_bytes(*b)) / 32768.0;
    Some(all.skip(skip).take(take).map(one).collect())
}

/// Halaman pertama PDF, atau pratinjau Finder dari dokumen apa pun yang dikenal macOS.
fn preview(path: &Path) -> Option<Vec<u8>> {
    let dir = std::env::temp_dir().join(format!("joki-intip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let _ = Command::new("/usr/bin/qlmanage")
        .args(["-t", "-s", "1600", "-o"])
        .arg(&dir)
        .arg(path)
        .output();
    let made = std::fs::read_dir(&dir).ok()?.flatten().next();
    let bytes = made.and_then(|f| std::fs::read(f.path()).ok());
    let _ = std::fs::remove_dir_all(&dir);
    bytes
}

fn picture(path: &Path) -> Option<Watched> {
    let data = objc2_foundation::NSData::dataWithContentsOfFile(&NSString::from_str(
        &path.to_string_lossy(),
    ))?;
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    let photo = [
        "png", "jpg", "jpeg", "heic", "tif", "tiff", "gif", "bmp", "webp",
    ];
    let whole = photo.contains(&ext.to_lowercase().as_str());
    let made = (!whole).then(|| preview(path)).flatten();
    let data = made.map_or(data, |b| objc2_foundation::NSData::with_bytes(&b));
    let rep = NSBitmapImageRep::imageRepWithData(&data)?;
    let image = rep.CGImage()?;
    let (w, h) = (CGImage::width(Some(&image)), CGImage::height(Some(&image)));
    let scale = (1400.0 / w.max(h) as f64).min(1.0);
    let (sw, sh) = ((w as f64 * scale) as usize, (h as f64 * scale) as usize);
    let px = shrink(&image, sw.max(1), sh.max(1))?;
    let full: Vec<u8> = px
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    Some(Watched {
        report: match whole {
            true => format!("Picture, {w} by {h} pixels."),
            false => "Preview of the first page.".into(),
        },
        sheet: jpeg(full, sw.max(1), sh.max(1)),
    })
}

pub fn watch(
    path: &str,
    from: Option<f64>,
    to: Option<f64>,
    cancel: &Cancel,
) -> Result<Watched, String> {
    autoreleasepool(|_| look(path, from, to, cancel))
}

fn look(
    path: &str,
    from: Option<f64>,
    to: Option<f64>,
    cancel: &Cancel,
) -> Result<Watched, String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let full = match path.trim().strip_prefix("~/") {
        Some(rest) => format!("{home}/{rest}"),
        None => path.trim().to_string(),
    };
    let file = Path::new(&full);
    if !file.is_file() {
        return Err(format!("there is no file {full}"));
    }
    let size = std::fs::metadata(file).map_or(0, |m| m.len());
    let begun = Instant::now();
    let url = NSURL::fileURLWithPath(&NSString::from_str(&full));
    let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
    let long = seconds(unsafe { asset.duration() });
    if long <= 0.0 {
        return picture(file).ok_or(
            "this file cannot be played here. Convert it first with `run` in the shell".into(),
        );
    }
    let from = from.unwrap_or(0.0).clamp(0.0, long);
    let to = to.unwrap_or(long).clamp(from, long);
    #[allow(deprecated)]
    let track = |kind| unsafe { asset.tracksWithMediaType(kind) }.firstObject();
    let video = unsafe { AVMediaTypeVideo }.and_then(track);
    let audio = unsafe { AVMediaTypeAudio }.and_then(track);
    let mut out = vec![];
    let head = format!(
        "{}, {long:.2} seconds, {:.1} MB",
        file.file_name().unwrap_or_default().to_string_lossy(),
        size as f64 / 1e6
    );
    let mut picture = None;
    if let Some(v) = &video {
        let size = unsafe { v.naturalSize() };
        let turn = unsafe { v.preferredTransform() };
        // Video dari HP sering direkam miring, dan diputar waktu ditampilkan.
        let (w, h) = match turn.b.abs() > 0.5 {
            true => (size.height, size.width),
            false => (size.width, size.height),
        };
        let rate = unsafe { v.nominalFrameRate() };
        out.push(format!(
            "{head}. Video {w:.0} by {h:.0}, {rate:.0} frames per second."
        ));
        let tall = (WIDE as f64 * h / w.max(1.0)).round().clamp(60.0, 460.0) as usize;
        picture = frames(&asset, from, to, (WIDE, tall), cancel, &mut out);
    } else {
        out.push(format!("{head}. No picture, only sound."));
    }
    if cancel.is_cancelled() {
        return Err("stopped by the user".into());
    }
    match audio.and_then(|_| sound(file, from, to)) {
        Some(pcm) if !pcm.is_empty() => {
            if from > 0.0 {
                out.push(format!("Sound times below count from second {from:.2}."));
            }
            out.push(hear_report(&hear(&pcm, 16000)));
        }
        _ => out.push("No sound track.".into()),
    }
    let took = begun.elapsed().as_millis();
    if took > 4000 {
        crate::log::write(&format!("lambat: nonton file {took} ms"));
    }
    Ok(Watched {
        report: out.join("\n"),
        sheet: picture,
    })
}

/// Ambil gambarnya rata sepanjang videonya: yang kecil buat ngukur, yang besar buat dilihat model.
fn frames(
    asset: &AVAsset,
    from: f64,
    to: f64,
    (w, h): (usize, usize),
    cancel: &Cancel,
    out: &mut Vec<String>,
) -> Option<String> {
    let long = to - from;
    let shots = ((long * 6.0) as usize).clamp(8, 260);
    let gap = long / shots as f64;
    let maker = |side: f64, slack: f64| -> Retained<AVAssetImageGenerator> {
        unsafe {
            let m = AVAssetImageGenerator::assetImageGeneratorWithAsset(asset);
            m.setAppliesPreferredTrackTransform(true);
            m.setMaximumSize(CGSize::new(side, side));
            m.setRequestedTimeToleranceBefore(at(slack));
            m.setRequestedTimeToleranceAfter(at(slack));
            m
        }
    };
    let take = |m: &AVAssetImageGenerator, s: f64, w: usize, h: usize| {
        #[allow(deprecated)]
        let image = unsafe { m.copyCGImageAtTime_actualTime_error(at(s), std::ptr::null_mut()) };
        shrink(&*image.ok()?, w, h)
    };
    let small = maker(160.0, gap / 3.0);
    let mut stills = vec![];
    for i in 0..shots {
        if cancel.is_cancelled() {
            return None;
        }
        let s = from + (i as f64 + 0.5) * gap;
        if let Some(px) = autoreleasepool(|_| take(&small, s, 32, 18)) {
            stills.push(Still { at: s, px });
        }
    }
    if stills.is_empty() {
        out.push("The picture could not be read.".into());
        return None;
    }
    let seen = see(&stills);
    out.push(see_report(&seen));
    let many = ((long * 2.0) as usize).clamp(6, MOST);
    let step = long / many as f64;
    let big = maker(WIDE.max(h) as f64 * 1.6, step / 4.0);
    let (mut all, mut when) = (vec![], vec![]);
    for i in 0..many {
        if cancel.is_cancelled() {
            return None;
        }
        let s = from + (i as f64 + 0.5) * step;
        if let Some(px) = autoreleasepool(|_| take(&big, s, w, h)) {
            all.push(px);
            when.push(format!("{}={s:.2}", all.len()));
        }
    }
    out.push(format!(
        "Attached sheet, frame number = second: {}",
        when.join(" ")
    ));
    let across = if w > h { 6 } else { 10 };
    let (px, sw, sh) = sheet(&all, w, h, across);
    jpeg(px, sw, sh)
}

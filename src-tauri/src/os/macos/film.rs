//! The pictures and the sound inside media files, through AVFoundation and Quick Look.

use crate::footage::squeeze;
use crate::os::{Still, Video};
use joki_core::Cancel;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2::AnyThread;
use objc2_app_kit::NSBitmapImageRep;
use objc2_av_foundation::{
    AVAssetImageGenerator, AVAssetReader, AVAssetReaderTrackOutput, AVAssetTrack, AVMediaTypeAudio,
    AVMediaTypeVideo, AVURLAsset,
};
use objc2_core_foundation::CGSize;
use objc2_core_graphics::CGImage;
use objc2_core_media::{CMTime, CMTimeRange};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use std::path::Path;
use std::process::Command;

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

/// The image's pixels, three bytes per point, shrunk to that size.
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
    // The length is exactly what the image itself reports, and `rep` is still alive while it is
    // read.
    let raw = unsafe { std::slice::from_raw_parts(data, row * ih) };
    let order = match flipped {
        true => [first + 2, first + 1, first],
        false => [first, first + 1, first + 2],
    };
    Some(squeeze(raw, (iw, ih), row, step, order, w, h))
}

/// A video or a song.
pub struct Film {
    asset: Retained<AVURLAsset>,
    track: Option<Retained<AVAssetTrack>>,
    /// Its length in seconds.
    pub long: f64,
    pub video: Option<Video>,
    pub sound: bool,
}

impl Film {
    /// `None` if it is not something that plays, for example a picture or a document.
    pub fn open(path: &Path) -> Result<Option<Self>, String> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        let long = seconds(unsafe { asset.duration() });
        if long <= 0.0 {
            return Ok(None);
        }
        #[allow(deprecated)]
        let track = |kind| unsafe { asset.tracksWithMediaType(kind) }.firstObject();
        let video = unsafe { AVMediaTypeVideo }.and_then(track);
        let sound = unsafe { AVMediaTypeAudio }.and_then(track).is_some();
        let about = |v: &Retained<AVAssetTrack>| {
            let size = unsafe { v.naturalSize() };
            let turn = unsafe { v.preferredTransform() };
            // Phone videos are often recorded sideways, and rotated when displayed.
            let (w, h) = match turn.b.abs() > 0.5 {
                true => (size.height, size.width),
                false => (size.width, size.height),
            };
            Video {
                w,
                h,
                rate: unsafe { v.nominalFrameRate() },
                turned: turn.b.abs() > 0.01 || turn.a < 0.0,
            }
        };
        Ok(Some(Self {
            video: video.as_ref().map(about),
            track: video,
            asset,
            long,
            sound,
        }))
    }

    /// Reads the pictures one after the other, made about `w` by `h`. `keep` gets the second, the
    /// pixels (four bytes, blue first), their size and the bytes per row. `false` if the format cannot
    /// be read this way.
    pub fn in_order(
        &self,
        (from, to): (f64, f64),
        (w, h): (usize, usize),
        cancel: &Cancel,
        mut keep: impl FnMut(f64, &[u8], (usize, usize), usize),
    ) -> bool {
        let Some(track) = &self.track else {
            return false;
        };
        let Ok(reader) = (unsafe { AVAssetReader::assetReaderWithAsset_error(&self.asset) }) else {
            return false;
        };
        // The key names are from Core Video: BGRA, shrunk by macOS itself when opened.
        let keys = ["PixelFormatType", "Width", "Height"].map(NSString::from_str);
        let numbers = [0x4247_5241, w as i64, h as i64].map(NSNumber::new_i64);
        let values: Vec<&AnyObject> = numbers.iter().map(|n| &***n as &AnyObject).collect();
        let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
        let how = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
        unsafe {
            let out = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                track,
                Some(&how),
            );
            out.setAlwaysCopiesSampleData(false);
            if !reader.canAddOutput(&out) {
                return false;
            }
            reader.addOutput(&out);
            reader.setTimeRange(CMTimeRange {
                start: at(from),
                duration: at(to - from),
            });
            if !reader.startReading() {
                return false;
            }
            while !cancel.is_cancelled() {
                let more = autoreleasepool(|_| {
                    let Some(buffer) = out.copyNextSampleBuffer() else {
                        return false;
                    };
                    let Some(image) = buffer.image_buffer() else {
                        return true;
                    };
                    let read = CVPixelBufferLockFlags::ReadOnly;
                    if CVPixelBufferLockBaseAddress(&image, read) == 0 {
                        let size = (
                            CVPixelBufferGetWidth(&image),
                            CVPixelBufferGetHeight(&image),
                        );
                        let row = CVPixelBufferGetBytesPerRow(&image);
                        let base = CVPixelBufferGetBaseAddress(&image).cast::<u8>();
                        if !base.is_null() && row >= size.0 * 4 {
                            // The length is exactly what the buffer reports, and it is still locked.
                            let px = std::slice::from_raw_parts(base, row * size.1);
                            keep(seconds(buffer.presentation_time_stamp()), px, size, row);
                        }
                        CVPixelBufferUnlockBaseAddress(&image, read);
                    }
                    true
                });
                if !more {
                    break;
                }
            }
            reader.cancelReading();
        }
        true
    }

    /// Opens single pictures. `side`: about their longest side. `slack`: how many seconds beside the
    /// asked time is still fine, because a nearby one opens much faster.
    pub fn stills(&self, side: f64, slack: f64) -> Stills {
        Stills(unsafe {
            let m = AVAssetImageGenerator::assetImageGeneratorWithAsset(&self.asset);
            m.setAppliesPreferredTrackTransform(true);
            m.setMaximumSize(CGSize::new(side, side));
            m.setRequestedTimeToleranceBefore(at(slack));
            m.setRequestedTimeToleranceAfter(at(slack));
            m
        })
    }
}

pub struct Stills(Retained<AVAssetImageGenerator>);

impl Stills {
    /// The picture at that second, three bytes per pixel and made exactly that size.
    pub fn at(&self, s: f64, w: usize, h: usize) -> Option<Vec<u8>> {
        autoreleasepool(|_| {
            #[allow(deprecated)]
            let image = unsafe {
                self.0
                    .copyCGImageAtTime_actualTime_error(at(s), std::ptr::null_mut())
            };
            shrink(&*image.ok()?, w, h)
        })
    }
}

/// The sound, one channel, 16 thousand samples per second.
pub fn sound(path: &Path, from: f64, to: f64) -> Option<Vec<f32>> {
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
    // Some video containers can only be opened through macOS's video converter.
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

/// The first page of a PDF, or the Finder preview of any document macOS recognises.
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

/// A photo, or the first page of a document, with its longest side at most `most` pixels.
pub fn picture(path: &Path, most: f64) -> Result<Option<Still>, String> {
    Ok(autoreleasepool(|_| look(path, most)))
}

fn look(path: &Path, most: f64) -> Option<Still> {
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
    let scale = (most / w.max(h) as f64).min(1.0);
    let (sw, sh) = ((w as f64 * scale) as usize, (h as f64 * scale) as usize);
    let (sw, sh) = (sw.max(1), sh.max(1));
    Some(Still {
        rgb: shrink(&image, sw, sh)?,
        w: sw,
        h: sh,
        real: (w, h),
        photo: whole,
    })
}

//! A picture in memory, and what macOS can do with it: reading the text in it, and making a JPEG.

use crate::os::Layout;
use base64::Engine;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::AnyThread;
use objc2_app_kit::{
    NSBitmapFormat, NSBitmapImageFileType, NSBitmapImageRep, NSImageCompressionFactor,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use std::path::PathBuf;
use std::process::Command;

pub struct Photo(pub(super) Retained<NSBitmapImageRep>);

/// A name for a temporary file. The macOS temp folder is private to each user.
pub(super) fn shot_path(kind: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("joki-mata-{}-{n}.{kind}", std::process::id()))
}

impl Photo {
    pub fn w(&self) -> usize {
        self.0.pixelsWide() as usize
    }

    fn layout(&self) -> Option<Layout> {
        let rep = &self.0;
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

    /// The pixels. `None` if they lie in memory in a way that Joki does not know.
    pub fn pixels(&self) -> Option<(Layout, &[u8])> {
        let l = self.layout()?;
        let data = self.0.bitmapData();
        if data.is_null() {
            return None;
        }
        // The length is exactly what the image itself reports, and it stays alive as long as `self`.
        let raw = unsafe { std::slice::from_raw_parts(data, l.row * l.h) };
        Some((l, raw))
    }

    pub fn pixels_mut(&mut self) -> Option<(Layout, &mut [u8])> {
        let l = self.layout()?;
        let data = self.0.bitmapData();
        if data.is_null() {
            return None;
        }
        // Only we hold this image, and its length is exactly what was reported.
        let raw = unsafe { std::slice::from_raw_parts_mut(data, l.row * l.h) };
        Some((l, raw))
    }

    /// Recognises the text. Positions run from 0 to 1, counted from the top left.
    pub fn words(&self) -> Result<Vec<(String, [f64; 4])>, String> {
        let Some(image) = self.0.CGImage() else {
            return Ok(vec![]);
        };
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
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
            return Ok(vec![]);
        }
        let found = request.results().map(|r| r.to_vec()).unwrap_or_default();
        Ok(found
            .iter()
            .filter_map(|o| {
                let text = o.topCandidates(1).firstObject()?.string().to_string();
                let b = unsafe { o.boundingBox() };
                let top = 1.0 - b.origin.y - b.size.height;
                Some((text, [b.origin.x, top, b.size.width, b.size.height]))
            })
            .collect())
    }

    /// Small enough to be sent at every step. Text stays sharp at this quality.
    fn jpeg_bytes(&self) -> Option<Vec<u8>> {
        let quality = NSNumber::new_f64(0.72);
        let quality: &AnyObject = &quality;
        let how = NSDictionary::from_slices(&[unsafe { NSImageCompressionFactor }], &[quality]);
        let made = unsafe {
            self.0
                .representationUsingType_properties(NSBitmapImageFileType::JPEG, &how)
        }?;
        Some(made.to_vec())
    }

    /// As a JPEG in base64.
    pub fn jpeg(&self) -> Option<String> {
        let bytes = self.jpeg_bytes()?;
        Some(base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    /// The same, with its longest side made at most that many pixels.
    pub fn jpeg_within(&self, most: f64) -> Result<String, String> {
        let jpeg = self
            .jpeg_bytes()
            .ok_or("the picture could not be encoded")?;
        let path = shot_path("jpg");
        std::fs::write(&path, jpeg).map_err(|e| e.to_string())?;
        let _ = Command::new("/usr/bin/sips")
            .args(["-Z", &format!("{most:.0}")])
            .arg(&path)
            .output();
        let bytes = std::fs::read(&path);
        let _ = std::fs::remove_file(&path);
        bytes
            .map(|b| base64::engine::general_purpose::STANDARD.encode(b))
            .map_err(|e| e.to_string())
    }
}

/// Loose pixels, four bytes each with red first, as a JPEG in base64.
pub fn jpeg(mut px: Vec<u8>, w: usize, h: usize) -> Option<String> {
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
    // `rep` uses pixels owned by `px`, so `px` must stay alive until the JPEG is made.
    let out = base64::engine::general_purpose::STANDARD.encode(made.to_vec());
    drop(rep);
    drop(px);
    Some(out)
}

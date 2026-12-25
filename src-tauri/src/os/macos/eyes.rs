//! Pictures of the screen, straight from macOS: single photos, and up to 60 per second. Without
//! another program where that is possible, and Joki's own window is not included.

use super::photo::Photo;
use crate::eyes::Feed;
use crate::os::{Point, Rect};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use joki_core::t;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{available, define_class, msg_send, AnyThread, DefinedClass};
use objc2_app_kit::NSBitmapImageRep;
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::{CGImage, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_core_media::{CMClock, CMSampleBuffer, CMTime};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSData, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCRunningApplication, SCScreenshotManager, SCShareableContent,
    SCStream, SCStreamConfiguration, SCStreamOutput, SCStreamOutputType, SCWindow,
};
use std::process::Command;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) fn granted(prompt: bool) -> bool {
    CGPreflightScreenCaptureAccess() || (prompt && CGRequestScreenCaptureAccess())
}

/// The permission is asked for if it is missing and `prompt` says so.
pub fn ready(prompt: bool) -> Result<(), String> {
    match granted(prompt) {
        true => Ok(()),
        false if prompt => {
            Err(t("Screen Recording belum aktif.", "Screen Recording is off.").into())
        }
        false => Err(t(
            "Screen Recording belum aktif.",
            "Screen Recording is off, allow it in Permissions",
        )
        .into()),
    }
}

/// A screenshot, turned straight into pixels. The file is in the user's private folder and is
/// deleted immediately.
fn capture(what: &str) -> Result<Photo, String> {
    ready(false)?;
    let path = super::photo::shot_path("tiff");
    let ok = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-t", "tiff"])
        .arg(what)
        .arg(&path)
        .status();
    let bytes = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    match (ok, bytes) {
        (Ok(s), Ok(b)) if s.success() => {
            NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&b))
                .map(Photo)
                .ok_or("the picture could not be decoded".into())
        }
        _ => Err(t("Screenshot gagal.", "Screenshot failed.").into()),
    }
}

/// One window by its number, also if it is behind another one. Slower than `snap`.
pub fn window(id: i64) -> Result<Photo, String> {
    capture(&format!("-l{id}"))
}

/// What the user sees around that place, also what belongs to other apps.
pub fn around(at: Point) -> Result<Photo, String> {
    // As small as possible, but large enough for a description next to the mouse.
    capture(&format!("-R{:.0},{:.0},460,190", at.x - 160.0, at.y - 60.0))
}

/// One window by its number, as a JPEG for the model.
pub fn window_jpeg(id: i64) -> Result<String, String> {
    use base64::Engine;
    // The macOS temp folder is private per user; the file is deleted right after it is read.
    let path = std::env::temp_dir().join(format!("joki-{}.jpg", std::process::id()));
    let shot = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-o", "-t", "jpg", &format!("-l{id}")])
        .arg(&path)
        .status();
    let _ = Command::new("/usr/bin/sips")
        .args(["-Z", "1280"])
        .arg(&path)
        .output();
    let bytes = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    match (shot, bytes) {
        (Ok(s), Ok(b)) if s.success() => Ok(base64::engine::general_purpose::STANDARD.encode(b)),
        _ => Err(t("Screenshot gagal.", "Screenshot failed.").into()),
    }
}

/// The window of that app at that place, for when `snap` refuses it.
pub fn window_at(pid: i32, area: &Rect) -> Result<String, String> {
    let id = super::screen::any_window(pid, area)
        .ok_or(t("Jendela aktif nggak ketemu.", "No active window found."))?;
    window_jpeg(id)
}

define_class!(
    // A plain NSObject subclass, and its content is safe to use from any thread.
    #[unsafe(super(NSObject))]
    #[name = "JokiLens"]
    #[ivars = Arc<Feed>]
    struct Lens;

    unsafe impl NSObjectProtocol for Lens {}

    unsafe impl SCStreamOutput for Lens {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _: &SCStream, buffer: &CMSampleBuffer, _: SCStreamOutputType) {
            // An image identical to the previous one is delivered without content.
            let Some(image) = (unsafe { buffer.image_buffer() }) else { return };
            let read = CVPixelBufferLockFlags::ReadOnly;
            if unsafe { CVPixelBufferLockBaseAddress(&image, read) } != 0 {
                return;
            }
            let (w, h) = (CVPixelBufferGetWidth(&image), CVPixelBufferGetHeight(&image));
            let row = CVPixelBufferGetBytesPerRow(&image);
            let base = CVPixelBufferGetBaseAddress(&image).cast::<u8>();
            let px = match base.is_null() || row < w * 4 {
                true => vec![],
                // The length is exactly what the buffer reports, and it is still locked while being
                // copied.
                false => unsafe { std::slice::from_raw_parts(base, row * h) }.to_vec(),
            };
            unsafe { CVPixelBufferUnlockBaseAddress(&image, read) };
            if px.is_empty() {
                return;
            }
                        // The display time comes from macOS itself, so the queue before it reaches
                        // here is counted too.
            let (shown, now) = unsafe {
                (buffer.presentation_time_stamp(), CMClock::host_time_clock().time())
            };
            let s = |t: CMTime| t.value as f64 / f64::from(t.timescale.max(1));
            let old = (s(now) - s(shown)).clamp(0.0, 0.5);
            let at = Instant::now() - Duration::from_secs_f64(old);
            self.ivars().show(w, h, row, px, at);
        }
    }
);

impl Lens {
    fn new(feed: Arc<Feed>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(feed);
        unsafe { msg_send![super(this), init] }
    }
}

/// ScreenCaptureKit objects may be used from any thread, but Rust does not know that.
struct Carry<T>(T);
unsafe impl<T> Send for Carry<T> {}

fn content() -> Result<Retained<SCShareableContent>, String> {
    content_within(Duration::from_secs(4))
}

fn content_within(most: Duration) -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = channel();
    let done = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| {
        let got = unsafe { Retained::retain(c) }.ok_or_else(|| {
            let e = unsafe { e.as_ref() };
            e.map(|e| e.localizedDescription().to_string())
                .unwrap_or_default()
        });
        let _ = tx.send(Carry(got));
    });
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            false, true, &done,
        );
    }
    let got = rx.recv_timeout(most);
    got.map_err(|_| "the screen did not answer".to_string())?.0
}

/// The display that contains the centre point of that area.
fn display_of(all: &SCShareableContent, area: &CGRect) -> Option<Retained<SCDisplay>> {
    let mid = CGPoint {
        x: area.origin.x + area.size.width / 2.0,
        y: area.origin.y + area.size.height / 2.0,
    };
    let displays = unsafe { all.displays() };
    let holds = |r: CGRect| {
        (r.origin.x..r.origin.x + r.size.width).contains(&mid.x)
            && (r.origin.y..r.origin.y + r.size.height).contains(&mid.y)
    };
    let found = displays.iter().find(|d| holds(unsafe { d.frame() }));
    found.or_else(|| displays.firstObject())
}

/// A single-shot photo of this part of the screen. Only that app is included, with its menus,
/// dialogs and the file picker windows it opened. Other apps and Joki itself are never included.
/// `most`: the longest side of the image in pixels, 0 means as sharp as the screen.
pub fn snap(area: Rect, pid: i32, most: f64) -> Result<Photo, String> {
    shoot(area, pid, |sharp, long| match most > 0.0 {
        true => (most / long).min(sharp),
        false => sharp,
    })
}

/// A small part of the screen enlarged to about that many pixels.
pub fn closer(area: Rect, pid: i32, most: f64) -> Result<Photo, String> {
    shoot(area, pid, |sharp, long| (most / long).clamp(1.0, sharp.max(4.0)))
}

/// `scale`: how many pixels one point gets, from what the display has and how long the area is.
fn shoot(area: Rect, pid: i32, scale: impl Fn(f64, f64) -> f64) -> Result<Photo, String> {
    let area: CGRect = area.into();
    if !available!(macos = 14.0) {
        return Err("this macOS cannot take quick pictures".into());
    }
    let all = content()?;
    let display = display_of(&all, &area).ok_or("there is no screen")?;
    let screen = unsafe { display.frame() };
    let (x, y) = (
        area.origin.x - screen.origin.x,
        area.origin.y - screen.origin.y,
    );
    let (w, h) = (area.size.width, area.size.height);
    // A window that straddles onto another screen cannot be photographed from a single screen.
    if w < 2.0
        || h < 2.0
        || x < -1.0
        || y < -1.0
        || x + w > screen.size.width + 1.0
        || y + h > screen.size.height + 1.0
    {
        return Err("the window is not on one screen".into());
    }
    // The "Open" and "Save" windows are drawn by a macOS program itself, not by the app.
    let panel = |a: &SCRunningApplication| {
        let id = unsafe { a.bundleIdentifier() }.to_string();
        id.ends_with("openAndSavePanelService")
    };
    let apps: Vec<_> = unsafe { all.applications() }
        .iter()
        .filter(|a| unsafe { a.processID() } == pid || panel(a))
        .collect();
    if !apps.iter().any(|a| unsafe { a.processID() } == pid) {
        return Err("that app has no window on screen".into());
    }
    let (tx, rx) = channel();
    let done = RcBlock::new(move |image: *mut CGImage, e: *mut NSError| {
        let rep = unsafe { image.as_ref() }.map(|i| {
            Photo(NSBitmapImageRep::initWithCGImage(
                NSBitmapImageRep::alloc(),
                i,
            ))
        });
        let got = rep.ok_or_else(|| {
            let e = unsafe { e.as_ref() };
            e.map(|e| e.localizedDescription().to_string())
                .unwrap_or_default()
        });
        let _ = tx.send(Carry(got));
    });
    unsafe {
        let filter = SCContentFilter::initWithDisplay_includingApplications_exceptingWindows(
            SCContentFilter::alloc(),
            &display,
            &NSArray::from_retained_slice(&apps),
            &NSArray::new(),
        );
        let sharp = f64::from(filter.pointPixelScale()).max(1.0);
        let scale = scale(sharp, w.max(h));
        let look = SCStreamConfiguration::new();
        look.setSourceRect(CGRect {
            origin: CGPoint {
                x: x.max(0.0),
                y: y.max(0.0),
            },
            size: area.size,
        });
        look.setWidth((w * scale).round() as usize);
        look.setHeight((h * scale).round() as usize);
        look.setScalesToFit(true);
        look.setShowsCursor(false);
        // "BGRA"
        look.setPixelFormat(0x4247_5241);
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            &filter,
            &look,
            Some(&done),
        );
    }
    let got = rx.recv_timeout(Duration::from_secs(3));
    got.map_err(|_| "the screen did not answer".to_string())?.0
}

/// Every display as the user sees it, with the mouse, the menu bar, the Dock and the desktop. macOS
/// itself leaves out Joki's layers, the windows in `hide`, and everything of an app that is `private`.
pub fn screens(
    hide: &[i64],
    private: &dyn Fn(&str, &str) -> bool,
    most: f64,
) -> Result<Vec<(usize, Photo)>, String> {
    ready(false)?;
    if !available!(macos = 14.0) {
        return Err("this macOS cannot take quick pictures".into());
    }
    let all = content_within(Duration::from_secs(1))?;
    let me = std::process::id() as i32;
    let out = |w: &SCWindow| {
        if hide.contains(&i64::from(unsafe { w.windowID() })) {
            return true;
        }
        let Some(app) = (unsafe { w.owningApplication() }) else {
            return false;
        };
        let (pid, layer) = unsafe { (app.processID(), w.windowLayer()) };
        let (name, id) = unsafe { (app.applicationName(), app.bundleIdentifier()) };
        pid == me && layer != 0 || private(&name.to_string(), &id.to_string())
    };
    let windows = unsafe { all.windows() };
    let out: Vec<_> = windows.iter().filter(|w| out(w)).collect();
    let out = NSArray::from_retained_slice(&out);
    let displays = unsafe { all.displays() };
    let (tx, rx) = channel();
    let mut asked = 0;
    for (i, d) in super::screen::displays().into_iter().enumerate() {
        let spot: CGRect = d.spot.into();
        let Some(display) = display_of(&all, &spot) else {
            continue;
        };
        let tx = tx.clone();
        let done = RcBlock::new(move |image: *mut CGImage, _: *mut NSError| {
            let rep = unsafe { image.as_ref() }.map(|i| {
                Photo(NSBitmapImageRep::initWithCGImage(
                    NSBitmapImageRep::alloc(),
                    i,
                ))
            });
            let _ = tx.send(Carry((i + 1, rep)));
        });
        unsafe {
            let filter = SCContentFilter::initWithDisplay_excludingWindows(
                SCContentFilter::alloc(),
                &display,
                &out,
            );
            let (w, h) = (d.spot.w, d.spot.h);
            let sharp = f64::from(filter.pointPixelScale()).max(1.0);
            let scale = (most / w.max(h)).min(sharp);
            let look = SCStreamConfiguration::new();
            look.setWidth((w * scale).round() as usize);
            look.setHeight((h * scale).round() as usize);
            look.setScalesToFit(true);
            look.setShowsCursor(true);
            // "BGRA"
            look.setPixelFormat(0x4247_5241);
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &look,
                Some(&done),
            );
        }
        asked += 1;
    }
    let end = Instant::now() + Duration::from_millis(1500);
    let mut got = vec![];
    for _ in 0..asked {
        let left = end.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Carry((i, Some(photo)))) => got.push((i, photo)),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    got.sort_by_key(|(i, _)| *i);
    match got.is_empty() {
        true => Err(format!("{} displays did not answer", displays.len())),
        false => Ok(got),
    }
}

/// The live picture of a part of the screen. It stops when dropped.
pub struct Stream {
    stream: Retained<SCStream>,
    _lens: Retained<Lens>,
}

impl Stream {
    /// Watches this part of the screen. Every new picture goes to `feed`, `wide` pixels wide, at most
    /// 60 per second, and none while nothing changes.
    pub fn open(area: Rect, wide: f64, feed: Arc<Feed>) -> Result<Self, String> {
        let area: CGRect = area.into();
        let all = content()?;
        let display = display_of(&all, &area).ok_or("there is no screen")?;
        let me = std::process::id() as i32;
        let own: Vec<_> = unsafe { all.applications() }
            .iter()
            .filter(|a| unsafe { a.processID() } == me)
            .collect();
        let lens = Lens::new(feed);
        let stream = unsafe {
            let filter = SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                SCContentFilter::alloc(),
                &display,
                &NSArray::from_retained_slice(&own),
                &NSArray::new(),
            );
            let screen = display.frame();
            let look = SCStreamConfiguration::new();
            look.setSourceRect(CGRect {
                origin: CGPoint {
                    x: area.origin.x - screen.origin.x,
                    y: area.origin.y - screen.origin.y,
                },
                size: area.size,
            });
            let scale = (wide / area.size.width).min(1.5);
            look.setWidth((area.size.width * scale).round().max(8.0) as usize);
            look.setHeight((area.size.height * scale).round().max(8.0) as usize);
            look.setScalesToFit(true);
            look.setShowsCursor(false);
            look.setMinimumFrameInterval(CMTime::new(1, 60));
            look.setQueueDepth(3);
            // "BGRA"
            look.setPixelFormat(0x4247_5241);
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &look,
                None,
            );
            let queue = DispatchQueue::new("id.zeative.joki.mata", None);
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*lens),
                    SCStreamOutputType::Screen,
                    Some(&queue),
                )
                .map_err(|e| e.localizedDescription().to_string())?;
            stream
        };
        let (tx, rx) = channel();
        let done = RcBlock::new(move |e: *mut NSError| {
            let e = unsafe { e.as_ref() };
            let _ = tx.send(e.map(|e| e.localizedDescription().to_string()));
        });
        unsafe { stream.startCaptureWithCompletionHandler(Some(&done)) };
        if let Some(e) = rx
            .recv_timeout(Duration::from_secs(4))
            .map_err(|_| "the screen did not start")?
        {
            return Err(e);
        }
        Ok(Self {
            stream,
            _lens: lens,
        })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}

//! Fast eye: screen images straight from macOS, up to 60 per second, without files and without
//! another program. The images only pass through memory, and Joki's own window is not included.

use block2::RcBlock;
use dispatch2::DispatchQueue;
use joki_core::reflex::Frame;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{available, define_class, msg_send, AnyThread, DefinedClass};
use objc2_app_kit::NSBitmapImageRep;

use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::CGImage;
use objc2_core_media::{CMClock, CMSampleBuffer, CMTime};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCRunningApplication, SCScreenshotManager, SCShareableContent,
    SCStream, SCStreamConfiguration, SCStreamOutput, SCStreamOutputType,
};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Width of the captured image. Enough to find objects, and cheap to compute.
const WIDE: f64 = 720.0;

pub struct Shot {
    pub id: u64,
    w: usize,
    h: usize,
    row: usize,
    px: Vec<u8>,
    at: Instant,
}

impl Shot {
    pub fn frame(&self) -> Frame<'_> {
        Frame {
            w: self.w,
            h: self.h,
            row: self.row,
            px: &self.px,
        }
    }

    /// The age of the image since it appeared on screen, in milliseconds.
    pub fn age(&self) -> f64 {
        self.at.elapsed().as_secs_f64() * 1000.0
    }
}

#[derive(Default)]
struct Shared {
    last: Mutex<Option<Arc<Shot>>>,
    new: Condvar,
}

define_class!(
    // A plain NSObject subclass, and its content is safe to use from any thread.
    #[unsafe(super(NSObject))]
    #[name = "JokiLens"]
    #[ivars = Arc<Shared>]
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
            let shared = self.ivars();
            let mut last = shared.last.lock().unwrap_or_else(|e| e.into_inner());
            let id = last.as_ref().map_or(1, |l| l.id + 1);
            *last = Some(Arc::new(Shot { id, w, h, row, px, at }));
            shared.new.notify_all();
        }
    }
);

impl Lens {
    fn new(shared: Arc<Shared>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(shared);
        unsafe { msg_send![super(this), init] }
    }
}

/// An eye that is currently open. It closes itself when released.
pub struct Eye {
    stream: Retained<SCStream>,
    shared: Arc<Shared>,
    _lens: Retained<Lens>,
}

/// ScreenCaptureKit objects may be used from any thread, but Rust does not know that.
struct Carry<T>(T);
unsafe impl<T> Send for Carry<T> {}

fn content() -> Result<Retained<SCShareableContent>, String> {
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
    let got = rx.recv_timeout(Duration::from_secs(4));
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
pub fn snap(area: CGRect, pid: i32, most: f64) -> Result<Retained<NSBitmapImageRep>, String> {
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
        let rep = unsafe { image.as_ref() }
            .map(|i| NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), i));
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
        let scale = match most > 0.0 {
            true => (most / w.max(h)).min(sharp),
            false => sharp,
        };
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

impl Eye {
    /// Watches this part of the screen, in screen coordinates.
    pub fn open(area: CGRect) -> Result<Self, String> {
        let all = content()?;
        let display = display_of(&all, &area).ok_or("there is no screen")?;
        let me = std::process::id() as i32;
        let own: Vec<_> = unsafe { all.applications() }
            .iter()
            .filter(|a| unsafe { a.processID() } == me)
            .collect();
        let shared = Arc::<Shared>::default();
        let lens = Lens::new(shared.clone());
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
            let scale = (WIDE / area.size.width).min(1.5);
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
            shared,
            _lens: lens,
        })
    }

    /// An image newer than `seen`, or `None` if the screen did not change for that long.
    pub fn next(&self, seen: u64, most: Duration) -> Option<Arc<Shot>> {
        let last = self.shared.last.lock().unwrap_or_else(|e| e.into_inner());
        let old = |l: &mut Option<Arc<Shot>>| l.as_ref().is_none_or(|s| s.id <= seen);
        let (last, _) = self
            .shared
            .new
            .wait_timeout_while(last, most, old)
            .unwrap_or_else(|e| e.into_inner());
        last.clone().filter(|s| s.id > seen)
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}

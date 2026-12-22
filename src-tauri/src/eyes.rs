//! Mata cepat: gambar layar langsung dari macOS, sampai 60 kali per detik, tanpa file dan tanpa
//! program lain. Gambarnya cuma lewat di memori, dan jendela Joki sendiri nggak ikut.

use block2::RcBlock;
use dispatch2::DispatchQueue;
use joki_core::reflex::Frame;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, DefinedClass};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamOutput,
    SCStreamOutputType,
};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Lebar gambar yang diambil. Cukup buat nemuin benda, dan ringan dihitung.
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

    /// Umur gambarnya, termasuk waktu yang habis di macOS sebelum sampai ke sini.
    pub fn age(&self) -> f64 {
        self.at.elapsed().as_secs_f64() * 1000.0 + 18.0
    }
}

#[derive(Default)]
struct Shared {
    last: Mutex<Option<Arc<Shot>>>,
    new: Condvar,
}

define_class!(
    // Turunan NSObject biasa, dan isinya aman dipakai dari thread mana pun.
    #[unsafe(super(NSObject))]
    #[name = "JokiLens"]
    #[ivars = Arc<Shared>]
    struct Lens;

    unsafe impl NSObjectProtocol for Lens {}

    unsafe impl SCStreamOutput for Lens {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _: &SCStream, buffer: &CMSampleBuffer, _: SCStreamOutputType) {
            // Gambar yang sama dengan sebelumnya dikirim tanpa isi.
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
                // Panjangnya persis yang dilaporkan buffernya, dan masih dikunci selama disalin.
                false => unsafe { std::slice::from_raw_parts(base, row * h) }.to_vec(),
            };
            unsafe { CVPixelBufferUnlockBaseAddress(&image, read) };
            if px.is_empty() {
                return;
            }
            let shared = self.ivars();
            let mut last = shared.last.lock().unwrap_or_else(|e| e.into_inner());
            let id = last.as_ref().map_or(1, |l| l.id + 1);
            *last = Some(Arc::new(Shot { id, w, h, row, px, at: Instant::now() }));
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

/// Mata yang lagi kebuka. Ditutup sendiri begitu dilepas.
pub struct Eye {
    stream: Retained<SCStream>,
    shared: Arc<Shared>,
    _lens: Retained<Lens>,
}

/// Objek ScreenCaptureKit boleh dipakai dari thread mana pun, tapi Rust nggak tahu itu.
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

impl Eye {
    /// Awasi bagian layar ini, dalam koordinat layar.
    pub fn open(area: CGRect) -> Result<Self, String> {
        let all = content()?;
        let mid = CGPoint {
            x: area.origin.x + area.size.width / 2.0,
            y: area.origin.y + area.size.height / 2.0,
        };
        let displays = unsafe { all.displays() };
        let frame = |d: &objc2_screen_capture_kit::SCDisplay| unsafe { d.frame() };
        let holds = |r: CGRect| {
            (r.origin.x..r.origin.x + r.size.width).contains(&mid.x)
                && (r.origin.y..r.origin.y + r.size.height).contains(&mid.y)
        };
        let display = displays
            .iter()
            .find(|d| holds(frame(d)))
            .or_else(|| displays.firstObject())
            .ok_or("there is no screen")?;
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
            let screen = frame(&display);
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

    /// Gambar yang lebih baru dari `seen`, atau `None` kalau layarnya nggak berubah selama itu.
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

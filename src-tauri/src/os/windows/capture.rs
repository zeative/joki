//! The live content of one window, straight from the part of Windows that puts all windows on the
//! screen. Whatever lies over the window is not in it.

use super::ready_for_com;
use super::screen::bounds;
use crate::os::photo::Photo;
use crate::os::{sound, Rect};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{factory, Interface};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind,
    GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// The graphics card, or the processor where there is none.
struct Card {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    shared: IDirect3DDevice,
}
// The device may be used from any thread, and its context is only used by one at a time.
unsafe impl Send for Card {}

fn card() -> windows::core::Result<Card> {
    ready_for_com();
    let make = |kind| {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }?;
        device.zip(context).ok_or(windows::core::Error::empty())
    };
    let (device, context) =
        make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
    let shared = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?) }?;
    Ok(Card {
        device,
        context,
        shared: shared.cast()?,
    })
}

/// Without permission Windows draws a yellow line around the window that is being watched. Apps like
/// this one get it without a question. Windows 10 does not have it yet.
fn without_a_line(session: &GraphicsCaptureSession) {
    static ASKED: OnceLock<()> = OnceLock::new();
    ASKED.get_or_init(|| {
        let ask = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless);
        let _ = ask.and_then(|a| a.join());
    });
    let _ = session.SetIsBorderRequired(false);
}

/// Closes the recording, whatever way it ends.
struct Session(GraphicsCaptureSession, Direct3D11CaptureFramePool);

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.0.Close();
        let _ = self.1.Close();
    }
}

/// Hands over every new picture of that window, with its place on the screen, the part of it that lies
/// in `area`, and the moment it appeared. Until `on` has had enough, `stop` is set, or the window is
/// gone. `false` if there never was one.
fn watch(
    window: HWND,
    area: impl Fn() -> Option<Rect>,
    stop: &AtomicBool,
    patience: Duration,
    mut on: impl FnMut(Photo, Rect, Instant) -> bool,
) -> windows::core::Result<bool> {
    let card = card()?;
    let item: GraphicsCaptureItem = unsafe {
        factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(window)
    }?;
    let mut size = item.Size()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&card.shared, FORMAT, 2, size)?;
    let session = pool.CreateCaptureSession(&item)?;
    let session = Session(session, pool);
    let (session, pool) = (&session.0, &session.1);
    let _ = session.SetIsCursorCaptureEnabled(false);
    without_a_line(session);
    // Otherwise the newest Windows sends no more than 60 per second, and those arrive unevenly.
    let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 10_000 });
    let (tx, rx) = channel();
    pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
        let _ = tx.send(());
        Ok(())
    }))?;
    session.StartCapture()?;
    let begun = Instant::now();
    let mut any = false;
    let mut staging: Option<(ID3D11Texture2D, u32, u32)> = None;
    while !stop.load(Ordering::Relaxed) {
        if rx.recv_timeout(Duration::from_millis(50)).is_err() {
            if !any && begun.elapsed() > patience || bounds(window).is_none() {
                break;
            }
            continue;
        }
        // Only the newest one counts.
        let mut newest = None;
        while let Ok(f) = pool.TryGetNextFrame() {
            newest = Some(f);
        }
        let Some(frame) = newest else { continue };
        let (now, place) = (frame.ContentSize()?, bounds(window));
        let at = Instant::now();
        let age = sound::now() - frame.SystemRelativeTime()?.Duration as f64 / 1e7;
        let at = at
            .checked_sub(Duration::from_secs_f64(age.clamp(0.0, 1.0)))
            .unwrap_or(at);
        let part = place.and_then(|p| Some((p, area()?.meet(&p)?)));
        if let Some((place, part)) = part {
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let source: ID3D11Texture2D = unsafe { access.GetInterface() }?;
            let most = |v: f64, most: i32| (v.round().max(0.0) as u32).min(most.max(0) as u32);
            let (left, top) = (
                most(part.x - place.x, now.Width),
                most(part.y - place.y, now.Height),
            );
            let right = most(part.right() - place.x, now.Width.min(size.Width));
            let bottom = most(part.bottom() - place.y, now.Height.min(size.Height));
            if right > left && bottom > top {
                let (w, h) = (right - left, bottom - top);
                let slot = staging.take().filter(|(_, a, b)| (*a, *b) == (w, h));
                let slot = match slot {
                    Some(s) => s,
                    None => (paper(&card.device, &source, w, h)?, w, h),
                };
                let cut = D3D11_BOX {
                    left,
                    top,
                    front: 0,
                    right,
                    bottom,
                    back: 1,
                };
                let photo = read(&card.context, &source, &slot.0, &cut)?;
                staging = Some(slot);
                any = true;
                let spot = [left, top, w, h].map(f64::from);
                let spot = Rect::new(place.x + spot[0], place.y + spot[1], spot[2], spot[3]);
                if photo.is_some_and(|p| !on(p, spot, at)) {
                    break;
                }
            }
        }
        drop(frame);
        if now != size && now.Width > 0 && now.Height > 0 {
            size = SizeInt32 { ..now };
            pool.Recreate(&card.shared, FORMAT, 2, size)?;
        }
    }
    Ok(any)
}

/// A picture that the processor can read.
fn paper(
    device: &ID3D11Device,
    like: &ID3D11Texture2D,
    w: u32,
    h: u32,
) -> windows::core::Result<ID3D11Texture2D> {
    let mut about = D3D11_TEXTURE2D_DESC::default();
    unsafe { like.GetDesc(&mut about) };
    let about = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
        ..about
    };
    let mut paper = None;
    unsafe { device.CreateTexture2D(&about, None, Some(&mut paper)) }?;
    paper.ok_or(windows::core::Error::empty())
}

fn read(
    context: &ID3D11DeviceContext,
    from: &ID3D11Texture2D,
    paper: &ID3D11Texture2D,
    cut: &D3D11_BOX,
) -> windows::core::Result<Option<Photo>> {
    let (w, h) = (
        (cut.right - cut.left) as usize,
        (cut.bottom - cut.top) as usize,
    );
    let mut there = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        context.CopySubresourceRegion(paper, 0, 0, 0, 0, from, 0, Some(cut));
        context.Map(paper, 0, D3D11_MAP_READ, 0, Some(&mut there))?;
        let row = there.RowPitch as usize;
        let raw = std::slice::from_raw_parts(there.pData.cast::<u8>(), row * (h - 1) + w * 4);
        let photo = Photo::new(w, h, row, raw);
        context.Unmap(paper, 0);
        Ok(photo)
    }
}

/// One picture of that window as it is now, and where it lies.
pub fn once(window: HWND) -> Option<(Photo, Rect)> {
    let mut got = None;
    let whole = || bounds(window);
    let never = AtomicBool::new(false);
    let done = watch(
        window,
        whole,
        &never,
        Duration::from_millis(700),
        |photo, spot, _| {
            got = Some((photo, spot));
            false
        },
    );
    if let Err(e) = done {
        crate::log::write(&format!("a picture of a window: {}", e.message()));
    }
    got
}

/// Keeps handing over this part of the screen as far as that window is in it, on a thread of its own.
/// Returns once the first picture is there, or with why there is none.
pub fn follow(
    window: HWND,
    area: Rect,
    stop: Arc<AtomicBool>,
    mut on: impl FnMut(Photo, Instant) + Send + 'static,
) -> Result<(), String> {
    const FIRST: Duration = Duration::from_millis(1500);
    let (tx, rx) = channel();
    let window = window.0 as isize;
    std::thread::spawn(move || {
        let _alert = super::about::Alert::new();
        let window = HWND(window as *mut _);
        let first = Mutex::new(Some(tx));
        let tell = |r: Result<(), String>| {
            if let Some(tx) = first.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = tx.send(r);
            }
        };
        let done = watch(
            window,
            || Some(area),
            &stop,
            FIRST,
            |photo, _, at| {
                on(photo, at);
                tell(Ok(()));
                true
            },
        );
        tell(Err(match done {
            Ok(_) => "that window sent no picture".into(),
            Err(e) => e.message(),
        }));
    });
    rx.recv_timeout(FIRST + Duration::from_secs(1))
        .unwrap_or_else(|_| Err("Windows did not answer".into()))
}

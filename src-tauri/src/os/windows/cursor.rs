//! Hides the real cursor while Joki draws its own. Windows can only do that by replacing the cursors of
//! the whole system, and keeps the replacements after the app that made them has crashed. So a second
//! Joki waits for the end of this one, and puts the user's own cursors back.

use super::quiet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use windows::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateCursor, SetSystemCursor, SystemParametersInfoW, SPI_SETCURSORS, SYSTEM_CURSOR_ID,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

const MARK: &str = "--cursor";
/// Every shape that Windows has: the arrow, the text cursor, busy, the cross, up, the four to resize
/// with, the one to move with, forbidden, the hand, and the arrow that is busy.
const SHAPES: &[u32] = &[
    32512, 32513, 32514, 32515, 32516, 32642, 32643, 32644, 32645, 32646, 32648, 32649, 32650,
];

static HIDDEN: AtomicBool = AtomicBool::new(false);

/// The user's own cursors, as they are set in Windows.
fn restore() {
    let quietly = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    let _ = unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, quietly) };
}

/// Joki was started to wait for the end of another Joki.
pub fn stand_in() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next()? != MARK {
        return None;
    }
    let pid = args.next()?.parse().ok()?;
    if let Ok(other) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        unsafe { WaitForSingleObject(other, INFINITE) };
    }
    restore();
    Some(0)
}

/// `false` if there is nobody to clean up after a crash.
fn guarded() -> bool {
    static START: Once = Once::new();
    static THERE: AtomicBool = AtomicBool::new(false);
    START.call_once(|| {
        let own = std::env::current_exe().and_then(|exe| {
            let mut c = quiet(exe);
            c.args([MARK, &std::process::id().to_string()]).spawn()
        });
        THERE.store(own.is_ok(), Ordering::Relaxed);
    });
    THERE.load(Ordering::Relaxed)
}

pub fn hide(on: bool) {
    if HIDDEN.swap(on, Ordering::SeqCst) == on {
        return;
    }
    if !on {
        return restore();
    }
    if !guarded() {
        return;
    }
    // One bit per point: nothing is kept out, and nothing is drawn.
    let (keep, draw) = ([0xffu8; 128], [0u8; 128]);
    for shape in SHAPES {
        unsafe {
            let empty = CreateCursor(
                None,
                0,
                0,
                32,
                32,
                keep.as_ptr().cast(),
                draw.as_ptr().cast(),
            );
            // Windows owns it from here on.
            if let Ok(empty) = empty {
                let _ = SetSystemCursor(empty.into(), SYSTEM_CURSOR_ID(*shape));
            }
        }
    }
}

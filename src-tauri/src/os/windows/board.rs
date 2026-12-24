//! Putting text on the clipboard. Borrowing it with all its forms is not there yet.

use super::wide;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;

pub use crate::os::absent::board::{clear, count, html, lend, read, text, write};

/// The clipboard, open for as long as this lives. Other programs hold it for short moments.
struct Open;

impl Open {
    fn new() -> Result<Self, String> {
        for _ in 0..40 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err("another program keeps the clipboard busy".into())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

/// Memory with these bytes that the clipboard can take over.
fn memory(data: &[u8]) -> windows::core::Result<HGLOBAL> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let to = GlobalLock(memory).cast::<u8>();
        if to.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
        // It reports an error when nobody holds it any more, which is exactly what is wanted.
        let _ = GlobalUnlock(memory);
        Ok(memory)
    }
}

/// Puts text on the user's clipboard.
pub fn copy(text: &str) -> Result<(), String> {
    let bytes: Vec<u8> = wide(text).into_iter().flat_map(u16::to_le_bytes).collect();
    let _open = Open::new()?;
    let put = || unsafe {
        EmptyClipboard()?;
        let kind = u32::from(CF_UNICODETEXT.0);
        SetClipboardData(kind, Some(HANDLE(memory(&bytes)?.0)))
    };
    put().map(drop).map_err(|e| e.message())
}

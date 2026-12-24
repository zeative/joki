//! The clipboard, with every form its content has.

use super::{narrow, wide};
use crate::os::Items;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::Graphics::Gdi::{GetEnhMetaFileBits, SetEnhMetaFileBits, HENHMETAFILE};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_DSPBITMAP, CF_DSPENHMETAFILE, CF_DSPMETAFILEPICT,
    CF_ENHMETAFILE, CF_METAFILEPICT, CF_OEMTEXT, CF_OWNERDISPLAY, CF_PALETTE, CF_TEXT,
    CF_UNICODETEXT, CLIPBOARD_FORMAT,
};
use windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow;

/// The clipboard, open for as long as this lives. Other programs hold it for short moments.
struct Open;

impl Open {
    fn new() -> Result<Self, String> {
        for _ in 0..40 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(Duration::from_millis(10));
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
        // Windows refuses an empty piece of memory.
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1))?;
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

fn put(kind: u32, data: &[u8]) -> windows::core::Result<()> {
    unsafe {
        let handle = match kind == u32::from(CF_ENHMETAFILE.0) {
            true => HANDLE(SetEnhMetaFileBits(data).0),
            false => HANDLE(memory(data)?.0),
        };
        SetClipboardData(kind, Some(handle)).map(drop)
    }
}

/// What the open clipboard has in that form.
fn get(kind: u32) -> Option<Vec<u8>> {
    unsafe {
        let handle = GetClipboardData(kind).ok()?;
        if kind == u32::from(CF_ENHMETAFILE.0) {
            let picture = HENHMETAFILE(handle.0);
            let mut data = vec![0; GetEnhMetaFileBits(picture, None) as usize];
            GetEnhMetaFileBits(picture, Some(&mut data));
            return Some(data);
        }
        let memory = HGLOBAL(handle.0);
        let from = GlobalLock(memory).cast::<u8>();
        if from.is_null() {
            return None;
        }
        let data = std::slice::from_raw_parts(from, GlobalSize(memory)).to_vec();
        let _ = GlobalUnlock(memory);
        Some(data)
    }
}

/// Forms with a number of their own are written as `#13`, the others with the name they registered.
fn name(kind: u32) -> String {
    let mut text = [0u16; 256];
    match unsafe { GetClipboardFormatNameW(kind, &mut text) } {
        0 => format!("#{kind}"),
        _ => narrow(&text),
    }
}

fn number(name: &str) -> u32 {
    if let Some(n) = name.strip_prefix('#').and_then(|n| n.parse().ok()) {
        return n;
    }
    let name = wide(name);
    unsafe { RegisterClipboardFormatW(PCWSTR(name.as_ptr())) }
}

/// Changes every time anyone puts something on the clipboard.
pub fn count() -> isize {
    unsafe { GetClipboardSequenceNumber() as isize }
}

pub fn clear() {
    if let Ok(_open) = Open::new() {
        let _ = unsafe { EmptyClipboard() };
    }
}

fn utf16(text: &str) -> Vec<u8> {
    // The usual new line of Windows. Notepad and others show nothing for the short one.
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    wide(&text).into_iter().flat_map(u16::to_le_bytes).collect()
}

pub fn text() -> Option<String> {
    let _open = Open::new().ok()?;
    let raw = get(CF_UNICODETEXT.0.into())?;
    let units = raw
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]));
    let units: Vec<u16> = units.take_while(|u| *u != 0).collect();
    Some(String::from_utf16_lossy(&units).replace("\r\n", "\n"))
}

/// Puts text on the user's clipboard.
pub fn copy(text: &str) -> Result<(), String> {
    let _open = Open::new()?;
    let put = || {
        unsafe { EmptyClipboard() }?;
        put(CF_UNICODETEXT.0.into(), &utf16(text))
    };
    put().map_err(|e| e.message())
}

/// The history of the clipboard and its copy in the cloud must not keep what follows.
fn keep_out_of_history() {
    for name in [
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
        "ExcludeClipboardContentFromMonitorProcessing",
    ] {
        let _ = put(number(name), &0u32.to_le_bytes());
    }
}

const HTML: &str = "HTML Format";

/// Windows wants to know at which bytes the page and the part that was copied begin and end.
fn wrap(html: &str) -> Vec<u8> {
    const OPEN: &str = "<html><body>\r\n<!--StartFragment-->";
    const CLOSE: &str = "<!--EndFragment-->\r\n</body></html>";
    let head = |a, b, c, d| {
        format!(
            "Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\n\
             EndFragment:{d:010}\r\n"
        )
    };
    let start = head(0, 0, 0, 0).len();
    let (from, to) = (start + OPEN.len(), start + OPEN.len() + html.len());
    let head = head(start, to + CLOSE.len(), from, to);
    format!("{head}{OPEN}{html}{CLOSE}\0").into_bytes()
}

fn unwrap(raw: &[u8]) -> Option<Vec<u8>> {
    let head = String::from_utf8_lossy(&raw[..raw.len().min(600)]).into_owned();
    let at = |name: &str| {
        let rest = head.split_once(name)?.1;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<usize>().ok()
    };
    let part = |from: &str, to: &str| raw.get(at(from)?..at(to)?).filter(|p| !p.is_empty());
    let whole = part("StartHTML:", "EndHTML:");
    whole
        .or_else(|| part("StartFragment:", "EndFragment:"))
        .map(<[u8]>::to_vec)
}

/// Puts text there for a moment, with its formatting if `html` is given.
pub fn lend(text: &str, html: Option<&str>, _app: bool) -> Result<(), String> {
    let _open = Open::new()?;
    let lend = || {
        unsafe { EmptyClipboard() }?;
        keep_out_of_history();
        if let Some(html) = html {
            put(number(HTML), &wrap(html))?;
        }
        put(CF_UNICODETEXT.0.into(), &utf16(text))
    };
    lend().map_err(|e| e.message())
}

/// The content with its formatting, if the app gave any.
pub fn html() -> Option<Vec<u8>> {
    let _open = Open::new().ok()?;
    unwrap(&get(number(HTML))?)
}

/// Everything that can be put back. What Windows makes by itself out of another form is left out, and
/// so are the forms that only mean something to the program that put them there.
pub fn read() -> Items {
    const MOST: Duration = Duration::from_millis(1500);
    let Ok(_open) = Open::new() else {
        return vec![];
    };
    // A program can wait with its content until someone asks. One that hangs never answers.
    let owner = unsafe { GetClipboardOwner() };
    let hangs = owner.is_ok_and(|w| unsafe { IsHungAppWindow(w) }.as_bool());
    let mut kinds: Vec<u32> = vec![];
    loop {
        match unsafe { EnumClipboardFormats(kinds.last().copied().unwrap_or(0)) } {
            0 => break,
            k => kinds.push(k),
        }
    }
    let place = |k: CLIPBOARD_FORMAT| kinds.iter().position(|n| *n == u32::from(k.0));
    let first = |a, b| place(b).is_none_or(|b| place(a).is_some_and(|a| a < b));
    let begun = Instant::now();
    let useful = |kind: u32| match CLIPBOARD_FORMAT(kind as u16) {
        CF_TEXT | CF_OEMTEXT => place(CF_UNICODETEXT).is_none(),
        // These are handles to something else than memory. Windows makes them again from the others.
        CF_BITMAP | CF_PALETTE | CF_METAFILEPICT | CF_OWNERDISPLAY | CF_DSPBITMAP
        | CF_DSPMETAFILEPICT | CF_DSPENHMETAFILE => false,
        // Windows makes each of these out of the other. The one that was really put there comes first.
        CF_DIB => first(CF_DIB, CF_DIBV5),
        CF_DIBV5 => first(CF_DIBV5, CF_DIB),
        _ => true,
    };
    let all = kinds.iter().filter(|k| useful(**k)).filter_map(|k| {
        let name = name(*k);
        // A link to a program that is offering it live, and the list of what that program offers.
        if hangs || begun.elapsed() > MOST || ["DataObject", "Ole Private Data"].contains(&&*name) {
            return None;
        }
        Some((name, get(*k)?))
    });
    let all: Vec<_> = all.collect();
    match all.is_empty() {
        true => vec![],
        false => vec![all],
    }
}

/// Puts back what `read` returned.
pub fn write(items: &Items) {
    let Ok(_open) = Open::new() else { return };
    let _ = unsafe { EmptyClipboard() };
    if items.is_empty() {
        return;
    }
    // The user already has it there.
    keep_out_of_history();
    for (name, data) in items.iter().flatten() {
        let _ = put(number(name), data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_wrapped_the_way_windows_wants() {
        let raw = wrap("<b>Halo é</b>");
        let text = String::from_utf8(raw.clone()).unwrap();
        let at = |name: &str| -> usize {
            let rest = text.split_once(name).unwrap().1;
            rest[..10].parse().unwrap()
        };
        let part = &raw[at("StartFragment:")..at("EndFragment:")];
        assert_eq!(part, "<b>Halo é</b>".as_bytes());
        let page = String::from_utf8(unwrap(&raw).unwrap()).unwrap();
        assert!(
            page.starts_with("<html>") && page.ends_with("</html>"),
            "{page}"
        );
        // Some programs write -1 when they do not know the page.
        let head = |a: usize, b: usize| {
            format!("Version:0.9\r\nStartHTML:-1\r\nEndHTML:-1\r\nStartFragment:{a:010}\r\nEndFragment:{b:010}\r\n")
        };
        let start = head(0, 0).len();
        let odd = head(start, start + 3) + "abc and more";
        assert_eq!(unwrap(odd.as_bytes()).as_deref(), Some(&b"abc"[..]));
    }

    /// The clipboard of this computer is used, and given back afterwards.
    #[test]
    fn every_form_comes_back() {
        let user = read();
        copy("punya user\nbaris dua").unwrap();
        assert_eq!(text().as_deref(), Some("punya user\nbaris dua"));
        // A picture of two pixels, next to text and an own form.
        let mut picture = vec![0u8; 40];
        picture[0] = 40;
        picture[4] = 2;
        picture[8] = 1;
        picture[12] = 1;
        picture[14] = 32;
        picture.extend([1, 2, 3, 255, 4, 5, 6, 255]);
        let mixed: Items = vec![vec![
            (format!("#{}", CF_UNICODETEXT.0), utf16("teks")),
            (format!("#{}", CF_DIB.0), picture.clone()),
            ("Joki Test".into(), vec![9, 8, 7]),
        ]];
        write(&mixed);
        let (before, kept) = (count(), read());
        lend("pinjaman", Some("<i>pinjaman</i>"), true).unwrap();
        assert_ne!(count(), before);
        assert_eq!(text().as_deref(), Some("pinjaman"));
        let lent = String::from_utf8(html().unwrap()).unwrap();
        assert!(lent.contains("<i>pinjaman</i>"), "{lent}");
        write(&kept);
        assert_eq!(text().as_deref(), Some("teks"));
        let back = read();
        let form = |name: &str| {
            let all = back.iter().flatten();
            all.into_iter()
                .find(|(n, _)| n == name)
                .map(|(_, d)| d.clone())
        };
        assert!(form("Joki Test").is_some_and(|d| d.starts_with(&[9, 8, 7])));
        assert!(form(&format!("#{}", CF_DIB.0)).is_some_and(|d| d.starts_with(&picture)));
        write(&user);
    }
}

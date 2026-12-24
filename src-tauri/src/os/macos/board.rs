//! The clipboard, with every form its content has.

use crate::os::Items;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeString};
use objc2_foundation::{NSArray, NSData, NSString};
use std::process::Command;

fn board() -> Retained<NSPasteboard> {
    NSPasteboard::generalPasteboard()
}

/// Changes every time anyone puts something on the clipboard.
pub fn count() -> isize {
    board().changeCount()
}

pub fn clear() {
    board().clearContents();
}

pub fn text() -> Option<String> {
    let t = board().stringForType(unsafe { NSPasteboardTypeString });
    t.map(|t| t.to_string())
}

/// Puts text on the user's clipboard.
pub fn copy(text: &str) -> Result<(), String> {
    let board = board();
    board.clearContents();
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    Ok(())
}

/// The same, for a moment: clipboard history apps are asked not to record it. `html` is the same
/// content with its formatting. `app`: it goes into an ordinary app, which understands other
/// formats than a web page does.
pub fn lend(text: &str, html: Option<&str>, app: bool) -> Result<(), String> {
    let board = board();
    copy(text)?;
    let put = |kind: &str, data: &[u8]| {
        board.setData_forType(Some(&NSData::with_bytes(data)), &NSString::from_str(kind));
    };
    if let Some(html) = html {
        // A browser only needs HTML. Mac apps usually prefer RTF.
        let rtf = app
            .then(|| convert(html.as_bytes(), "html", "rtf"))
            .flatten();
        put("public.html", html.as_bytes());
        if let Some(rtf) = rtf {
            put("public.rtf", &rtf);
        }
    }
    for mark in [
        "org.nspasteboard.TransientType",
        "org.nspasteboard.ConcealedType",
    ] {
        board.setString_forType(&NSString::from_str(""), &NSString::from_str(mark));
    }
    Ok(())
}

/// The content with its formatting, if the app gave any.
pub fn html() -> Option<Vec<u8>> {
    data("public.html").or_else(|| convert(&data("public.rtf")?, "rtf", "html"))
}

fn data(kind: &str) -> Option<Vec<u8>> {
    let data = board().dataForType(&NSString::from_str(kind))?;
    Some(data.to_vec()).filter(|d| !d.is_empty())
}

/// Converts between RTF and HTML using macOS's built-in tool.
fn convert(data: &[u8], from: &str, to: &str) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut child = Command::new("/usr/bin/textutil")
        .args(["-stdin", "-stdout", "-format", from, "-convert", to])
        .args(["-inputencoding", "UTF-8", "-encoding", "UTF-8"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut to = child.stdin.take()?;
    let data = data.to_vec();
    std::thread::spawn(move || to.write_all(&data));
    let out = child.wait_with_output().ok()?;
    Some(out.stdout).filter(|o| out.status.success() && !o.is_empty())
}

/// Everything, in all its original forms.
pub fn read() -> Items {
    let copy = |item: Retained<NSPasteboardItem>| {
        let kinds = item.types();
        let data = kinds
            .iter()
            .filter_map(|k| Some((k.to_string(), item.dataForType(&k)?.to_vec())));
        data.collect()
    };
    let items = board().pasteboardItems();
    items
        .map(|l| l.iter().map(copy).collect())
        .unwrap_or_default()
}

/// Puts back what `read` returned.
pub fn write(items: &Items) {
    let board = board();
    board.clearContents();
    let items: Vec<Retained<NSPasteboardItem>> = items
        .iter()
        .map(|kinds| {
            let item = NSPasteboardItem::new();
            for (kind, data) in kinds {
                item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
            }
            item
        })
        .collect();
    if !items.is_empty() {
        let items: Vec<_> = items
            .iter()
            .map(|i| ProtocolObject::from_ref(&**i))
            .collect();
        board.writeObjects(&NSArray::from_slice(&items));
    }
}

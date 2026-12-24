//! Putting text on the clipboard. Borrowing it with all its forms is not there yet.

use std::sync::mpsc::channel;
use std::time::Duration;

pub use crate::os::absent::board::{clear, count, html, lend, read, text, write};

/// Puts text on the user's clipboard.
pub fn copy(text: &str) -> Result<(), String> {
    use gtk::{gdk, glib, Clipboard};
    let text = text.to_string();
    let (tx, rx) = channel();
    // GTK keeps the content and hands it to other apps for as long as Joki runs, and it may only be
    // used on the main thread.
    glib::MainContext::default().invoke(move || {
        let board = Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        board.set_text(&text);
        board.store();
        let _ = tx.send(());
    });
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|_| "the clipboard did not answer".into())
}

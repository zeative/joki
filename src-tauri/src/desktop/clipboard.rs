//! The clipboard is borrowed briefly for pasting, then its content is given back to the user.

use crate::os::{about, board, Items};
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Kept {
    items: Items,
    /// The change count while the content still belonged to Joki.
    ours: isize,
    since: Instant,
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn kept() -> std::sync::MutexGuard<'static, Option<Kept>> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Puts back the content that was captured earlier. The user's clipboard content stays saved.
pub fn borrow_items(items: &Items) -> Result<(), String> {
    borrow("")?;
    board::write(items);
    take_over();
    Ok(())
}

/// Puts `text` on the clipboard. The user's content is saved first, also if a previous loan has
/// not been given back yet.
pub fn borrow(text: &str) -> Result<(), String> {
    borrow_rich(text, None, false)
}

/// Same, together with its formatting as HTML. `app`: it is meant for an ordinary app, not a page.
pub fn borrow_rich(text: &str, html: Option<&str>, app: bool) -> Result<(), String> {
    let mut kept = kept();
    let items = match kept.take() {
        Some(k) if k.ours == board::count() => k.items,
        _ => board::read(),
    };
    let lent = board::lend(text, html, app);
    *kept = Some(Kept {
        items,
        ours: board::count(),
        since: Instant::now(),
    });
    lent
}

/// The clipboard content was just replaced by another app on Joki's instruction, so it is still
/// treated as borrowed.
pub fn take_over() {
    if let Some(k) = kept().as_mut() {
        k.ours = board::count();
    }
}

/// Empties it, so that a late-processed paste adds nothing.
pub fn blank() {
    if let Some(k) = kept().as_mut() {
        board::clear();
        k.ours = board::count();
    }
}

pub fn give_back() {
    let Some(k) = kept().take() else { return };
    // The user copied something else in the meantime, so it must not be overwritten.
    if board::count() == k.ours {
        board::write(&k.items);
    }
}

/// It is not known whether the paste has been processed yet. A slow app can be a second late or
/// more, and if it is given back now, the user's clipboard content gets pasted instead.
pub fn give_back_later() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(4));
        let old = |k: &Kept| k.since.elapsed() >= Duration::from_secs(4);
        let due = kept().as_ref().is_some_and(old);
        if due {
            about::pool(give_back);
        }
    });
}

/// The user asks to paste their own clipboard content, so it must have been given back already.
pub fn ready_for_user() {
    let since = kept().as_ref().map(|k| k.since);
    if let Some(t) = since {
        std::thread::sleep(Duration::from_millis(1200).saturating_sub(t.elapsed()));
        give_back();
    }
}

//! The language Joki uses with the user. Technical terms stay English in both.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// `en`, or anything else means Indonesian.
pub fn speak(language: &str) {
    ENGLISH.store(language == "en", Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn t(id: &'static str, en: &'static str) -> &'static str {
    if is_english() {
        en
    } else {
        id
    }
}

/// `format!` in two languages.
#[macro_export]
macro_rules! tr {
    ($id:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::is_english() {
            format!($en $(, $arg)*)
        } else {
            format!($id $(, $arg)*)
        }
    };
}

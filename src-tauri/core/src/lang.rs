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

/// The language of what the user said, by its small words: those are never borrowed from the other
/// language, unlike "open", "meeting" or "deadline". Without any, it is the language of the app.
pub fn spoken(text: &str) -> &'static str {
    const ID: &[&str] = &[
        "yang", "di", "ke", "dari", "dan", "atau", "ini", "itu", "tadi", "dong", "ya", "nih",
        "sih", "deh", "aja", "buat", "bikin", "bikinin", "buatin", "tolong", "coba", "gue", "gua",
        "gw", "lu", "aku", "kamu", "saya", "sama", "terus", "trus", "lalu", "lagi", "mau", "bisa",
        "nggak", "enggak", "gak", "ga", "udah", "sudah", "belum", "kayak", "jadi", "kalo", "kalau",
        "pake", "pakai", "buka", "bukain", "cari", "cariin", "kasih", "ada", "semua", "untuk",
        "dengan", "biar", "supaya", "karena", "tutup", "kirim", "kirimin", "tulis", "tulisin",
        "hapus", "ganti", "rapihin", "rapiin", "balas", "bales", "cek", "lihat", "liat", "apa",
    ];
    const EN: &[&str] = &[
        "the", "a", "an", "to", "of", "in", "on", "and", "or", "it", "this", "that", "these",
        "those", "my", "me", "i", "you", "your", "please", "can", "with", "for", "is", "are", "do",
        "from", "at", "into", "all", "what", "which", "how", "when", "then", "them", "every",
    ];
    let said = crate::policy::words(text);
    let count = |list: &[&str]| said.iter().filter(|w| list.contains(&w.as_str())).count();
    match (count(ID), count(EN)) {
        (0, 0) if is_english() => "English",
        (id, en) if en > id => "English",
        _ => "Indonesian",
    }
}

#[cfg(test)]
mod tests {
    use super::spoken;

    #[test]
    fn borrowed_words_do_not_change_the_language() {
        for said in [
            "bikinin rekap invoice di spreadsheet",
            "open Chrome terus search resep rendang",
            "cancel meeting yang jam tiga dong",
            "reply email Rani, bilang meeting jadi jam tiga ya",
        ] {
            assert_eq!(spoken(said), "Indonesian", "{said}");
        }
        for said in [
            "Make a spreadsheet of these invoices, biggest first",
            "Add all of them to the guest list form in Chrome.",
            "Send \"aku sayang kamu\" to Rani, and then open the calendar for me",
            "Sort it into Photos and Documents, and name the photos bali 1",
        ] {
            assert_eq!(spoken(said), "English", "{said}");
        }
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

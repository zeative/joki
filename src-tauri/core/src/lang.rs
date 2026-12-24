//! The languages of Joki. The text in the code is Indonesian and English, and the English one is the key
//! to a table for every other language in `src/locales`, which the window uses too. Whatever is missing
//! there stays English. `node scripts/translate.mjs` fills the tables.

use serde::Deserialize;
use std::collections::HashMap;
use std::fmt::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, OnceLock};

/// One line of `src/languages.json`.
#[derive(Debug, Deserialize)]
pub struct Language {
    pub code: String,
    /// Its own name.
    pub name: String,
    pub english: String,
    /// With the country where most people speak it, for recognisers that need one.
    pub locale: String,
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code
    }
}

pub static LANGUAGES: LazyLock<Vec<Language>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../src/languages.json")).expect("languages.json")
});

macro_rules! tables {
    ($($code:literal)*) => {
        &[$(($code, include_str!(concat!("../../../src/locales/", $code, ".json")))),*]
    };
}
const TABLES: &[(&str, &str)] = tables!(
    "ar" "bn" "ca" "cs" "da" "de" "el" "es" "fa" "fi" "fil" "fr" "he" "hi" "hu" "it" "ja" "jv" "ko"
    "mr" "ms" "nb" "nl" "pl" "pt" "ro" "ru" "sv" "sw" "ta" "te" "th" "tr" "uk" "ur" "vi" "zh-Hans"
    "zh-Hant"
);

type Table = HashMap<String, String>;
/// Read when that language is first used.
static READ: [OnceLock<Table>; TABLES.len()] = [const { OnceLock::new() }; TABLES.len()];

const ENGLISH: usize = 0;
const INDONESIAN: usize = 1;
/// The place of the UI's language in `LANGUAGES`.
static NOW: AtomicUsize = AtomicUsize::new(INDONESIAN);

/// Changes the language of the UI. An unknown one means English.
pub fn speak(code: &str) {
    let at = LANGUAGES.iter().position(|l| l.code == code);
    NOW.store(at.unwrap_or(ENGLISH), Ordering::Relaxed);
}

/// The language of the UI.
pub fn language() -> &'static Language {
    &LANGUAGES[NOW.load(Ordering::Relaxed)]
}

/// The language with that tag: `pt-BR`, `de_AT`, `zh-Hant-HK`. `None` if Joki has no texts for it.
pub fn find(tag: &str) -> Option<&'static Language> {
    let tag = tag.replace('_', "-").to_lowercase();
    let (code, rest) = tag.split_once('-').unwrap_or((&tag, ""));
    let code = match code {
        "zh" if rest.contains("hant") || ["tw", "hk", "mo"].iter().any(|r| rest.ends_with(r)) => {
            "zh-Hant"
        }
        "zh" => "zh-Hans",
        // Names that older systems and some providers still use.
        "no" | "nn" => "nb",
        "tl" => "fil",
        "in" => "id",
        "iw" => "he",
        "jw" => "jv",
        c => c,
    };
    LANGUAGES.iter().find(|l| l.code == code)
}

fn translated(en: &str) -> Option<&'static str> {
    let code = &language().code;
    let at = TABLES.iter().position(|(c, _)| c == code)?;
    let table = READ[at].get_or_init(|| serde_json::from_str(TABLES[at].1).unwrap_or_default());
    table.get(en).map(String::as_str)
}

pub fn t(id: &'static str, en: &'static str) -> &'static str {
    match NOW.load(Ordering::Relaxed) {
        INDONESIAN => id,
        ENGLISH => en,
        _ => translated(en).unwrap_or(en),
    }
}

/// A text that is only looked up later. The script that collects the texts knows it by this name.
pub const fn text(id: &'static str, en: &'static str) -> (&'static str, &'static str) {
    (id, en)
}

/// `format!` in the language of the UI.
#[macro_export]
macro_rules! tr {
    ($id:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        match $crate::language().code.as_str() {
            "id" => format!($id $(, $arg)*),
            _ => $crate::fill($en, format_args!($en $(, $arg)*)),
        }
    };
}

/// Puts the values of a finished English sentence into its translation. `en` is the sentence with
/// `{name}` where the values go.
pub fn fill(en: &'static str, sentence: fmt::Arguments) -> String {
    let Some(text) = translated(en) else {
        return sentence.to_string();
    };
    let values = values(en, sentence);
    let Ok(values) = values else {
        return values.unwrap_err();
    };
    let mut out = String::new();
    for part in parts(text) {
        match part {
            Part::Text(t) => out += &t,
            Part::Value(name) => out += values.get(&name).map_or("", String::as_str),
        }
    }
    out
}

#[derive(Debug, PartialEq)]
enum Part {
    Text(String),
    /// Its name, or its number if it has none.
    Value(String),
}

/// The words and the places for values in a sentence.
fn parts(sentence: &str) -> Vec<Part> {
    let mut out = vec![];
    let mut text = String::new();
    let mut unnamed = 0;
    let mut rest = sentence.chars().peekable();
    while let Some(c) = rest.next() {
        if c != '{' && c != '}' || rest.next_if_eq(&c).is_some() {
            text.push(c);
            continue;
        }
        let inside: String = rest.by_ref().take_while(|c| *c != '}').collect();
        let mut name = inside.split(':').next().unwrap_or_default().to_string();
        if name.is_empty() {
            name = unnamed.to_string();
            unnamed += 1;
        }
        if !text.is_empty() {
            out.push(Part::Text(std::mem::take(&mut text)));
        }
        out.push(Part::Value(name));
    }
    if !text.is_empty() {
        out.push(Part::Text(text));
    }
    out
}

/// What a formatter writes, and where each piece ends. The words of the sentence always arrive as
/// pieces of their own, so a value that contains the same words is not mistaken for them.
#[derive(Default)]
struct Pieces {
    all: String,
    ends: Vec<usize>,
}

impl Write for Pieces {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.all += s;
        self.ends.push(self.all.len());
        Ok(())
    }
}

/// The values in a finished sentence, or the sentence itself if they cannot be told apart.
fn values(en: &str, sentence: fmt::Arguments) -> Result<HashMap<String, String>, String> {
    let mut p = Pieces::default();
    let _ = p.write_fmt(sentence);
    let mut found = HashMap::new();
    match p.split(0, &parts(en), &mut found) {
        true => Ok(found),
        false => Err(p.all),
    }
}

impl Pieces {
    fn split(&self, from: usize, parts: &[Part], out: &mut HashMap<String, String>) -> bool {
        match parts {
            [] => from == self.all.len(),
            [Part::Text(t), rest @ ..] => {
                let end = from + t.len();
                self.all[from..].starts_with(t.as_str())
                    && self.ends.contains(&end)
                    && self.split(end, rest, out)
            }
            [Part::Value(name), rest @ ..] => {
                let ends = std::iter::once(from).chain(self.ends.iter().copied());
                for end in ends.filter(|e| *e >= from) {
                    if self.split(end, rest, out) {
                        out.insert(name.clone(), self.all[from..end].into());
                        return true;
                    }
                }
                false
            }
        }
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
        (0, 0) if language().code != "id" => "English",
        (id, en) if en > id => "English",
        _ => "Indonesian",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_move_into_the_translated_sentence() {
        let (app, n) = ("Notes on YouTube", 1.5);
        let got = |en: &'static str, args: fmt::Arguments| {
            let v = values(en, args).unwrap();
            let mut v: Vec<_> = v.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
            v.sort();
            v.join("|")
        };
        let (site, dots, none) = ("YouTube", "a. b", "");
        assert_eq!(
            got(
                "Results for {app} on {site}.",
                format_args!("Results for {app} on {site}.")
            ),
            "app=Notes on YouTube|site=YouTube"
        );
        assert_eq!(
            got("{}. {n:.1}.", format_args!("{}. {n:.1}.", dots)),
            "0=a. b|n=1.5"
        );
        assert_eq!(
            got("{} is {}", format_args!("{} is {}", none, app)),
            "0=|1=Notes on YouTube"
        );
        assert_eq!(
            parts("{{x}} {a}"),
            [Part::Text("{x} ".into()), Part::Value("a".into())]
        );
    }

    #[test]
    fn every_language_has_its_tables() {
        let all: Vec<&str> = LANGUAGES[2..].iter().map(|l| l.code.as_str()).collect();
        assert_eq!(all, TABLES.iter().map(|t| t.0).collect::<Vec<_>>());
        for (code, table) in TABLES {
            assert!(serde_json::from_str::<Table>(table).is_ok(), "{code}");
        }
        assert_eq!(
            (LANGUAGES[0].code.as_str(), LANGUAGES[1].code.as_str()),
            ("en", "id")
        );
        for l in LANGUAGES.iter() {
            assert_eq!(find(&l.code), Some(l));
            assert_eq!(find(&l.locale), Some(l));
        }
        let code = |tag| find(tag).map(|l| l.code.as_str());
        assert_eq!(code("zh-Hant-HK"), Some("zh-Hant"));
        assert_eq!((code("de_AT"), code("tl")), (Some("de"), Some("fil")));
        assert_eq!(code("xx"), None);
    }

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

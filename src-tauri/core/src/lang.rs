//! The languages of Joki. The text in the code is Indonesian and English, and the English one is the key
//! to a table for every other language in `src/locales`, which the window uses too. Whatever is missing
//! there stays English. `node scripts/translate.mjs` fills the tables.

use crate::words;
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

/// The language of what the user said, as the model is told. If it is not certain, the model decides,
/// because it knows more languages than the tables do.
pub fn spoken(said: &str) -> String {
    match words::language_of(said, words::mine()) {
        Some(l) => l.english.clone(),
        None => format!(
            "the language that the user speaks in <goal>, or {} if you cannot tell",
            language().english
        ),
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

    /// What harmless buttons are called, in every language, must not sound like sending or deleting.
    #[test]
    fn everyday_buttons_are_no_risk() {
        use words::Kind::*;
        let risks = [
            Send, Delete, Share, Pay, Install, Uninstall, Reset, SignOut, ShutDown, Restart,
            Overwrite, Merge, Deploy, Deactivate, Authorize, Ask,
        ];
        let mut wrong = vec![];
        for (at, (code, table)) in TABLES.iter().enumerate() {
            let table: Table = serde_json::from_str(table).unwrap();
            for en in [
                "Settings",
                "History",
                "Search",
                "Back",
                "Close",
                "Theme",
                "Copy",
                "Skip",
                "Today",
                "Yesterday",
                "Color",
                "Language",
                "Speed",
                "Model",
                "Help",
                "Voice",
                "Large",
            ] {
                let Some(label) = table.get(en) else { continue };
                let own = words::Langs::of([LANGUAGES[at + 2].code.as_str(), "en"]);
                if words::shown(label, own, || own).any(&risks) {
                    wrong.push(format!("{code}: {en} is {label}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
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

    /// Requests with borrowed words and names in them, as people say them.
    #[rustfmt::skip]
    const REQUESTS: &[(&str, &str)] = &[
        ("ar", "افتح Chrome وابحث عن وصفة كبسة"),
        ("bn", "আমার জন্য Chrome খুলে একটা রেসিপি খোঁজো"),
        ("ca", "Obre el Chrome i busca una recepta de paella per a mi, si us plau"),
        ("cs", "Otevři Chrome a najdi mi prosím nějaký recept na svíčkovou"),
        ("da", "Åbn Chrome og find en opskrift til mig, tak, det skal ikke være svært"),
        ("de", "Bitte öffne Chrome und such mir ein Meeting-Tool, das nicht viel kostet"),
        ("el", "Άνοιξε το Chrome και βρες μου μια συνταγή"),
        ("en", "Open Chrome and find me a recipe for rendang, please"),
        ("es", "Abre Chrome y busca una receta de tortilla para mí, por favor"),
        ("fa", "کروم رو باز کن و برام یه دستور پخت پیدا کن"),
        ("fi", "Avaa Chrome ja etsi minulle joku hyvä resepti, se saa olla nopea"),
        ("fil", "Buksan mo ang Chrome at maghanap ka ng recipe ng adobo para sa akin"),
        ("fr", "Ouvre Chrome et cherche une recette de crêpes pour moi, s'il te plaît"),
        ("he", "תפתח את Chrome ותחפש לי מתכון"),
        ("hi", "Chrome खोलो और मेरे लिए एक रेसिपी ढूंढो, यह जल्दी है"),
        ("hu", "Nyisd meg a Chrome-ot és keress nekem egy jó receptet"),
        ("id", "bukain Chrome terus cariin resep rendang dong"),
        ("it", "Apri Chrome e cerca una ricetta per la carbonara, che non sia troppo lunga"),
        ("ja", "Chromeを開いてレシピを探して"),
        ("jv", "Tulung bukakna Chrome banjur golekna resep sing gampang kanggo aku, ya"),
        ("ko", "크롬 열어서 레시피 좀 찾아줘"),
        ("mr", "Chrome उघड आणि माझ्यासाठी एक रेसिपी शोध, ती सोपी आहे"),
        ("ms", "Tolong buka Chrome dan cari resipi rendang untuk saya, jangan yang susah sangat"),
        ("nb", "Åpne Chrome og finn en oppskrift til meg, den må ikke være vanskelig"),
        ("nl", "Open Chrome en zoek een recept voor mij, het moet niet te moeilijk zijn"),
        ("pl", "Otwórz Chrome i znajdź mi jakiś przepis na pierogi, proszę"),
        ("pt", "Abra o Chrome e procure uma receita de feijoada para mim, não muito difícil"),
        ("ro", "Deschide Chrome și caută-mi o rețetă de sarmale, te rog"),
        ("ru", "Открой Chrome и найди мне рецепт борща"),
        ("sv", "Öppna Chrome och hitta ett recept åt mig, det får inte vara svårt"),
        ("sw", "Fungua Chrome na unitafutie mapishi ya pilau kwa ajili yangu tafadhali"),
        ("ta", "Chrome திறந்து எனக்கு ஒரு செய்முறை தேடு"),
        ("te", "Chrome తెరిచి నాకు ఒక రెసిపీ వెతుకు"),
        ("th", "เปิด Chrome แล้วหาสูตรผัดไทยให้หน่อย"),
        ("tr", "Chrome'u aç ve bana güzel bir mercimek çorbası tarifi bul"),
        ("uk", "Відкрий Chrome і знайди мені рецепт вареників"),
        ("ur", "کروم کھولو اور میرے لیے ایک ترکیب ڈھونڈو"),
        ("vi", "Mở Chrome rồi tìm cho tôi một công thức nấu phở"),
        ("zh-Hans", "打开Chrome帮我找一个红烧肉的做法"),
        ("zh-Hant", "打開Chrome幫我找一個滷肉飯的做法"),
    ];

    #[test]
    fn every_language_is_recognised() {
        assert_eq!(REQUESTS.len(), LANGUAGES.len());
        let mut wrong = vec![];
        for (code, said) in REQUESTS {
            for mine in [vec!["en"], vec!["en", code], vec!["en", "id"]] {
                let got = words::language_of(said, words::Langs::of(mine.iter().copied()));
                let got = got.map_or("unsure", |l| l.code.as_str());
                // Languages that look alike may stay open, but are never mistaken for each other
                // when the user has the right one.
                let twin = matches!(*code, "da" | "nb" | "ms" | "jv") && !mine.contains(code);
                if got != *code && !twin {
                    wrong.push(format!("{code} with {mine:?} is {got}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The shortest requests have no small words at all.
    #[test]
    fn a_verb_is_enough() {
        let of = |said: &str| {
            words::language_of(said, words::Langs::of(["en"])).map(|l| l.code.as_str())
        };
        for (code, said) in [
            ("de", "Öffne Spotify"),
            ("fr", "ouvre Safari"),
            ("tr", "Spotify'ı aç"),
            ("pl", "otwórz Safari"),
            ("nl", "verwijder dat bestand"),
        ] {
            assert_eq!(of(said), Some(code), "{said}");
        }
        assert_eq!(of("Photoshop"), None);
    }

    #[test]
    fn the_model_decides_when_the_words_do_not() {
        assert_eq!(spoken("Photoshop"), spoken("12:30"));
        assert!(spoken("Photoshop").starts_with("the language that the user speaks"));
        // Georgian, which has no table.
        assert!(spoken("გახსენი Chrome").starts_with("the language that the user speaks"));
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

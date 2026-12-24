//! What words mean, in every language: yes, stop, send, delete, pay and so on. The tables are in
//! `words/<code>.json`, written and reviewed with more care than the interface, because the questions
//! that Joki asks before it sends or deletes something depend on them.
//!
//! An entry is a word or a few words in a row. `*` at the end stands for any ending: `lösch*` is also
//! "löschen". `~` in front marks a word that means something ordinary in another language, such as the
//! Danish "del" for sharing. It only counts where its own language is in use.

use crate::lang::{Language, LANGUAGES};
use serde::Deserialize;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::LazyLock;

/// `scripts/words.mjs` says what belongs in each of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    // Answers.
    Yes,
    No,
    Stop,
    Bye,
    Small,
    // On buttons and in requests.
    Send,
    Delete,
    Share,
    Pay,
    Install,
    Uninstall,
    Reset,
    SignOut,
    ShutDown,
    Restart,
    Overwrite,
    Merge,
    Deploy,
    Deactivate,
    Authorize,
    Ask,
    Generic,
    Harmless,
    Search,
    Quit,
    // Only in requests.
    SaySend,
    SayDelete,
    SayShare,
    SayFiles,
    More,
    Common,
    Many,
    Vague,
    Go,
    Task,
    Mine,
    Lasting,
    Yesterday,
    LastWeek,
    Win,
    Play,
    Song,
    Build,
    Make,
    Film,
    Picture,
    Model,
    Slides,
    Sheet,
    Music,
    Paint,
    Software,
    // In what Joki itself reports or learns.
    Cannot,
    Lost,
    Secret,
    // Whole requests that need no model.
    Open,
    Back,
    Reload,
    NewTab,
    CloseTab,
    Undo,
    Copy,
    Paste,
    SelectAll,
    Save,
    Enter,
    Down,
    Up,
    Bottom,
    Top,
    Louder,
    Quieter,
    Mute,
    Unmute,
}

/// Several kinds at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kinds(u128);

impl Kinds {
    pub fn of(all: &[Kind]) -> Self {
        Self(all.iter().fold(0, |n, k| n | 1 << *k as u8))
    }
    pub fn has(self, k: Kind) -> bool {
        self.any(&[k])
    }
    pub fn any(self, of: &[Kind]) -> bool {
        self.0 & Self::of(of).0 != 0
    }
}

/// Several languages at once: one bit for each place in `LANGUAGES`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Langs(u64);

impl Langs {
    pub const ALL: Self = Self(u64::MAX);

    pub fn of<'a>(codes: impl IntoIterator<Item = &'a str>) -> Self {
        codes.into_iter().fold(Self::default(), |all, code| {
            let at = LANGUAGES.iter().position(|l| l.code == code);
            all.and(Self(at.map_or(0, |i| 1 << i)))
        })
    }
    pub fn and(self, more: Self) -> Self {
        Self(self.0 | more.0)
    }
    pub fn has(self, at: usize) -> bool {
        self.0 >> at & 1 == 1
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    fn only(self, of: Self) -> Self {
        Self(self.0 & of.0)
    }
    fn iter(self) -> impl Iterator<Item = usize> {
        (0..LANGUAGES.len()).filter(move |i| self.has(*i))
    }
}

// ---------------------------------------------------------------- which languages are in use

/// The languages of the user that the settings name. English is always one of them, because so much
/// software is in English.
static NAMED: AtomicU64 = AtomicU64::new(0b11);
/// Those they turned out to speak.
static HEARD: AtomicU64 = AtomicU64::new(0);

/// The languages that the settings name. English and Indonesian always came together, and still do as
/// long as there is no third one.
pub fn use_languages<'a>(codes: impl IntoIterator<Item = &'a str>) {
    let all = Langs::of(codes).and(Langs(1));
    NAMED.store(if all.0 == 1 { 0b11 } else { all.0 }, Ordering::Relaxed);
}

/// Remembers the language of what the user said, so that their answers are understood too.
pub fn listen(said: &str) {
    if let Some(l) = language_of(said, mine()) {
        HEARD.fetch_or(Langs::of([l.code.as_str()]).0, Ordering::Relaxed);
    }
}

pub fn mine() -> Langs {
    Langs(NAMED.load(Ordering::Relaxed) | HEARD.load(Ordering::Relaxed))
}

// ---------------------------------------------------------------- letters

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Latin,
    Han,
    Kana,
    Hangul,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Devanagari,
    Bengali,
    Tamil,
    Telugu,
    Thai,
    /// Letters of a language that Joki has no words for.
    Other,
}

/// `None` for digits, punctuation and symbols.
fn script(c: char) -> Option<Script> {
    use Script::*;
    Some(match c {
        'a'..='z' | 'A'..='Z' | '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}' => Latin,
        '\u{370}'..='\u{3ff}' | '\u{1f00}'..='\u{1fff}' => Greek,
        '\u{400}'..='\u{52f}' => Cyrillic,
        '\u{590}'..='\u{5ff}' => Hebrew,
        '\u{600}'..='\u{6ff}'
        | '\u{750}'..='\u{77f}'
        | '\u{fb50}'..='\u{fdff}'
        | '\u{fe70}'..='\u{feff}'
            if c.is_alphabetic() =>
        {
            Arabic
        }
        '\u{900}'..='\u{963}' | '\u{970}'..='\u{97f}' => Devanagari,
        '\u{980}'..='\u{9ff}' => Bengali,
        '\u{b80}'..='\u{bff}' => Tamil,
        '\u{c00}'..='\u{c7f}' => Telugu,
        '\u{e00}'..='\u{e7f}' => Thai,
        '\u{3005}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3ffff}' => Han,
        '\u{3040}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}' => Kana,
        '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7af}' => Hangul,
        c if c.is_alphabetic() => Other,
        _ => return None,
    })
}

/// The languages that are written with these letters.
fn writes(s: Script) -> Langs {
    Langs::of(
        match s {
            Script::Latin => {
                return Langs(!SCRIPTS.iter().fold(0, |all, s| all | writes(*s).0));
            }
            Script::Han => ["zh-Hans", "zh-Hant", "ja"].as_slice(),
            Script::Kana => &["ja"],
            Script::Hangul => &["ko"],
            Script::Cyrillic => &["ru", "uk"],
            Script::Greek => &["el"],
            Script::Arabic => &["ar", "fa", "ur"],
            Script::Hebrew => &["he"],
            Script::Devanagari => &["hi", "mr"],
            Script::Bengali => &["bn"],
            Script::Tamil => &["ta"],
            Script::Telugu => &["te"],
            Script::Thai => &["th"],
            Script::Other => &[],
        }
        .iter()
        .copied(),
    )
}
const SCRIPTS: [Script; 12] = [
    Script::Han,
    Script::Kana,
    Script::Hangul,
    Script::Cyrillic,
    Script::Greek,
    Script::Arabic,
    Script::Hebrew,
    Script::Devanagari,
    Script::Bengali,
    Script::Tamil,
    Script::Telugu,
    Script::Thai,
];

/// Written without spaces between the words. Lao, Khmer and Burmese are here too.
pub(crate) fn runs_on(c: char) -> bool {
    matches!(script(c), Some(Script::Han | Script::Kana | Script::Thai))
        || matches!(c, '\u{e80}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}')
}

/// Belongs to the letter in front of it: accents, vowel signs and tone marks.
fn attached(c: char) -> bool {
    matches!(c,
        '\u{300}'..='\u{36f}' | '\u{591}'..='\u{5bd}' | '\u{5bf}'..='\u{5c7}'
        | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{6d6}'..='\u{6ed}'
        | '\u{e31}' | '\u{e34}'..='\u{e3a}' | '\u{e47}'..='\u{e4e}'
        | '\u{200c}' | '\u{200d}' | '\u{3099}' | '\u{309a}' | '\u{fe0f}')
        || matches!(c, '\u{900}'..='\u{dff}')
            && !c.is_alphanumeric()
            && !matches!(c, '\u{964}' | '\u{965}')
}

/// Spellings that differ from person to person become the same: marks that many leave out, the forms
/// of a letter, wide letters, and the two kinds of i in Turkish.
fn fold(c: char) -> Option<char> {
    Some(match c {
        '\u{307}' | '\u{ad}' | '\u{200c}' | '\u{200d}' | '\u{640}' | '\u{fe0f}' => return None,
        // The dot below in Hindi, on its own or as a part of the letter.
        '\u{93c}' | '\u{9bc}' => return None,
        '\u{958}' => '\u{915}',
        '\u{959}' => '\u{916}',
        '\u{95a}' => '\u{917}',
        '\u{95b}' => '\u{91c}',
        '\u{95c}' => '\u{921}',
        '\u{95d}' => '\u{922}',
        '\u{95e}' => '\u{92b}',
        // The two marks for a nasal sound.
        '\u{901}' => '\u{902}',
        '\u{591}'..='\u{5c7}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}' => {
            return None
        }
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0)?.to_ascii_lowercase(),
        'ı' => 'i',
        'ё' => 'е',
        'ς' => 'σ',
        'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
        'ي' | 'ى' => 'ی',
        'ك' => 'ک',
        'ة' => 'ه',
        c => c,
    })
}

/// A word and where it is in the text. In scripts without spaces every letter is one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Word {
    pub text: String,
    pub at: Range<usize>,
    pub letter: bool,
}

pub(crate) fn cut(s: &str) -> Vec<Word> {
    let mut all: Vec<Word> = vec![];
    let mut open = false;
    for (i, c) in s.char_indices() {
        let end = i + c.len_utf8();
        let mark = attached(c);
        if !mark && !c.is_alphanumeric() {
            open = false;
            continue;
        }
        let letter = runs_on(c);
        let more = match all.last() {
            Some(w) if mark => open && w.at.end == i,
            Some(w) => open && !letter && !w.letter,
            None => false,
        };
        let folded = c.to_lowercase().filter_map(fold);
        if more {
            let w = all.last_mut().expect("just seen");
            w.text.extend(folded);
            w.at.end = end;
        } else if !mark {
            let text = folded.collect();
            all.push(Word {
                text,
                at: i..end,
                letter,
            });
        }
        open = true;
    }
    all.retain(|w| !w.text.is_empty());
    all
}

/// The words of a text, in small letters.
pub fn words(s: &str) -> Vec<String> {
    cut(s).into_iter().map(|w| w.text).collect()
}

/// For finding texts about the same thing. Without spaces, two letters in a row stand for a word.
pub fn topics(s: &str) -> Vec<String> {
    let all = cut(s);
    let mut out = vec![];
    for (i, w) in all.iter().enumerate() {
        let next = all
            .get(i + 1)
            .filter(|n| n.letter && n.at.start == w.at.end);
        match next {
            _ if !w.letter => out.push(w.text.clone()),
            Some(n) => out.push([w.text.as_str(), &n.text].concat()),
            None => {}
        }
    }
    out
}

/// How many words that is. Without spaces a word is about two letters, and Vietnamese puts a space
/// after every syllable.
pub fn length(s: &str) -> usize {
    let count = |part: &str| {
        let all = cut(part);
        let letters = all.iter().filter(|w| w.letter).count();
        letters.div_ceil(2) + usize::from(letters < all.len())
    };
    let all = s.split_whitespace().map(count).sum::<usize>();
    let syllables = s
        .chars()
        .any(|c| matches!(c, 'ơ' | 'ư' | 'đ' | '\u{1ea0}'..='\u{1ef9}'));
    if syllables {
        all.div_ceil(2)
    } else {
        all
    }
}

// ---------------------------------------------------------------- the tables

macro_rules! tables {
    ($($code:literal)*) => {
        &[$(($code, include_str!(concat!("words/", $code, ".json")))),*]
    };
}
const TABLES: &[(&str, &str)] = tables!(
    "en" "id" "ar" "bn" "ca" "cs" "da" "de" "el" "es" "fa" "fi" "fil" "fr" "he" "hi" "hu" "it" "ja"
    "jv" "ko" "mr" "ms" "nb" "nl" "pl" "pt" "ro" "ru" "sv" "sw" "ta" "te" "th" "tr" "uk" "ur" "vi"
    "zh-Hans" "zh-Hant"
);

struct Entry {
    /// The words after the first one.
    rest: Vec<String>,
    /// The last word may go on.
    open: bool,
    /// Its place in `LANGUAGES`.
    lang: usize,
    kinds: Kinds,
    /// Only counts where that language is in use.
    local: bool,
    /// One letter in a script without spaces says nothing inside a longer text.
    alone: bool,
}

/// All languages together, by the first word.
#[derive(Default)]
struct Index {
    whole: HashMap<String, Vec<Entry>>,
    /// Entries of one word that may go on.
    starts: HashMap<String, Vec<Entry>>,
}

/// What a language calls "open {}". The words in front of the name, and those behind it.
type Shape = (Vec<String>, Vec<String>);
static OPENERS: LazyLock<Vec<Vec<Shape>>> = LazyLock::new(|| {
    let shape = |s: &String| {
        let (before, after) = s.split_once("{}")?;
        Some((words(before), words(after)))
    };
    let all = |i: usize| table(i).remove(&Kind::Open).unwrap_or_default();
    (0..TABLES.len())
        .map(|i| all(i).iter().filter_map(shape).collect())
        .collect()
});

fn table(at: usize) -> HashMap<Kind, Vec<String>> {
    serde_json::from_str(TABLES[at].1).unwrap_or_default()
}

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let mut index = Index::default();
    for lang in 0..TABLES.len() {
        let mut kinds: HashMap<String, Kinds> = HashMap::new();
        for (kind, all) in table(lang) {
            for e in all {
                // "Open {} for me": the words around the name.
                for part in e.split("{}").filter(|p| !p.trim().is_empty()) {
                    let k = kinds.entry(part.trim().into()).or_default();
                    k.0 |= Kinds::of(&[kind]).0;
                }
            }
        }
        for (e, kinds) in kinds {
            let bare = e.trim_start_matches('~');
            let mut parts = cut(bare);
            if parts.is_empty() {
                continue;
            }
            let first = parts.remove(0);
            let open = bare.ends_with('*') && !parts.last().unwrap_or(&first).letter;
            let alone = first.letter && parts.is_empty();
            let to = match open && parts.is_empty() {
                true => &mut index.starts,
                false => &mut index.whole,
            };
            to.entry(first.text).or_default().push(Entry {
                rest: parts.into_iter().map(|w| w.text).collect(),
                open,
                lang,
                kinds,
                local: bare.len() < e.len(),
                alone,
            });
        }
    }
    index
});

/// A meaning that was found: which words, in which language.
struct Hit {
    at: Range<usize>,
    lang: usize,
    kinds: Kinds,
    local: bool,
    /// Too little to mean this inside a longer text.
    weak: bool,
}

/// Everything the tables know about a text.
fn hits(text: &[Word]) -> Vec<Hit> {
    let index = &*INDEX;
    let mut out = vec![];
    for (i, w) in text.iter().enumerate() {
        let mut see = |first: &str| {
            for e in index.whole.get(first).into_iter().flatten() {
                let end = i + 1 + e.rest.len();
                let Some(next) = text.get(i + 1..end) else {
                    continue;
                };
                let last = e.rest.len().saturating_sub(1);
                let same = |(n, (a, b)): (usize, (&Word, &String))| {
                    a.text == *b || e.open && n == last && a.text.starts_with(b.as_str())
                };
                if next.iter().zip(&e.rest).enumerate().all(same) {
                    out.push(Hit {
                        at: i..end,
                        lang: e.lang,
                        kinds: e.kinds,
                        local: e.local,
                        weak: e.alone && text.len() > 1,
                    });
                }
            }
            for (cut, _) in first.char_indices().skip(1).chain([(first.len(), ' ')]) {
                for e in index.starts.get(&first[..cut]).into_iter().flatten() {
                    out.push(Hit {
                        at: i..i + 1,
                        lang: e.lang,
                        kinds: e.kinds,
                        local: e.local,
                        weak: false,
                    });
                }
            }
        };
        see(&w.text);
        // The Arabic article and "and" are written onto the word.
        for front in ["وال", "ال", "و"] {
            if let Some(bare) = w.text.strip_prefix(front).filter(|b| b.chars().count() > 2) {
                see(bare);
            }
        }
    }
    out
}

/// The languages whose words count in what the user says: their own. In letters that none of those
/// use, every language with these letters.
fn spoken_in(text: &str, mine: Langs) -> Langs {
    let mut all = mine;
    for s in SCRIPTS {
        let with = writes(s);
        if with.only(mine).is_empty() && text.chars().any(|c| script(c) == Some(s)) {
            all = all.and(with);
        }
    }
    all
}

/// What the user said, in kinds of words.
pub fn said(text: &str) -> Kinds {
    said_in(text, mine())
}

pub fn said_in(text: &str, mine: Langs) -> Kinds {
    let langs = spoken_in(text, mine);
    let hits = hits(&cut(text));
    let ok = hits.iter().filter(|h| langs.has(h.lang) && !h.weak);
    ok.fold(Kinds::default(), |all, h| Kinds(all.0 | h.kinds.0))
}

/// What the whole request means, in the user's own languages. English and Indonesian are handled in
/// `instant`.
pub(crate) fn whole(text: &str, mine: Langs) -> Kinds {
    let langs = spoken_in(text, mine);
    let text = cut(text);
    let hits = hits(&text);
    let all = hits
        .iter()
        .filter(|h| h.lang > 1 && langs.has(h.lang) && h.at == (0..text.len()));
    all.fold(Kinds::default(), |all, h| Kinds(all.0 | h.kinds.0))
}

/// How many words of the text are of one of these kinds.
pub fn count(text: &str, of: &[Kind]) -> usize {
    covered(text, of, mine()).iter().filter(|c| **c).count()
}

/// Every word of the text is of one of these kinds. Nothing at all counts too.
pub(crate) fn only_in(text: &str, of: &[Kind], mine: Langs) -> bool {
    covered(text, of, mine).iter().all(|c| *c)
}

pub fn only(text: &str, of: &[Kind]) -> bool {
    only_in(text, of, mine())
}

fn covered(text: &str, of: &[Kind], mine: Langs) -> Vec<bool> {
    let langs = spoken_in(text, mine);
    let text = cut(text);
    let mut out = vec![false; text.len()];
    for h in hits(&text) {
        if langs.has(h.lang) && h.kinds.any(of) {
            out[h.at].fill(true);
        }
    }
    out
}

/// The text ends with a word of this kind.
pub fn ends(text: &str, of: Kind) -> bool {
    covered(text, &[of], mine()).last() == Some(&true)
}

/// What a button, a menu or a dialog says. It can be in any language, so all of them count. Words that
/// are ordinary elsewhere only count in the user's own languages and in those of the screen, which is
/// asked for only when it matters.
pub(crate) fn shown(text: &str, mine: Langs, screen: impl FnOnce() -> Langs) -> Kinds {
    let mut hits = hits(&cut(text));
    hits.retain(|h| !h.weak);
    let depends = |h: &Hit| h.local || h.kinds.has(Kind::Harmless);
    let unsure = hits.iter().any(|h| depends(h) && !mine.has(h.lang));
    let near = if unsure { mine.and(screen()) } else { mine };
    let mut all = 0;
    for h in &hits {
        let here = near.has(h.lang);
        // What makes a button harmless must be sure.
        let kinds = match here {
            true => h.kinds.0,
            false => h.kinds.0 & !Kinds::of(&[Kind::Harmless]).0,
        };
        if here || !h.local {
            all |= kinds;
        }
    }
    Kinds(all)
}

/// The app that "open …" names, in the user's own languages. English and Indonesian are handled in
/// `instant`.
pub(crate) fn opens(text: &str, mine: Langs) -> Option<String> {
    let all = cut(text);
    let is = |a: &[Word], b: &[String]| a.iter().map(|w| &w.text).eq(b);
    for lang in spoken_in(text, mine).iter().filter(|l| *l > 1) {
        for (before, after) in &OPENERS[lang] {
            let end = all.len().checked_sub(after.len());
            let Some(end) = end.filter(|e| *e > before.len()) else {
                continue;
            };
            if is(&all[..before.len()], before) && is(&all[end..], after) {
                return Some(text[all[before.len()].at.start..all[end - 1].at.end].into());
            }
        }
    }
    None
}

// ---------------------------------------------------------------- which language is it

/// The language of a text, only if it is certain. Among languages that look alike, such as Indonesian
/// and Malay or Norwegian and Danish, one of `mine` wins.
pub fn language_of(text: &str, mine: Langs) -> Option<&'static Language> {
    let scores = weigh(text);
    let best = scores.iter().copied().fold(0.0, f32::max);
    if best < 0.5 {
        return None;
    }
    let near = |of: Langs, share: f32| {
        let mut all: Vec<usize> = of.iter().filter(|i| scores[*i] >= best * share).collect();
        all.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(b.cmp(a)));
        all
    };
    let all = near(Langs::ALL, 0.75);
    let first = near(Langs::ALL, 1.0)[0];
    // Of two languages that look alike, the user speaks the one that is theirs.
    let twin = || {
        let twins = TWINS.iter().map(|t| Langs::of(t.iter().copied()));
        let mut twins = twins.filter(|t| t.has(first) && !mine.has(first));
        near(twins.next()?.only(mine), 0.4).first().copied()
    };
    let known = near(mine, 0.7).first().copied().or_else(twin);
    let at = known.or((all.len() == 1).then_some(first))?;
    Some(&LANGUAGES[at])
}

const TWINS: &[&[&str]] = &[
    &["id", "ms", "jv"],
    &["nb", "da", "sv"],
    &["es", "ca", "pt"],
    &["hi", "mr"],
    &["ru", "uk"],
];

/// How much speaks for each language: its letters, and small words that few others have.
fn weigh(text: &str) -> Vec<f32> {
    let mut out = vec![0.0; LANGUAGES.len()];
    let mut add = |of: Langs, n: f32| of.iter().for_each(|i| out[i] += n);
    let one = |code: &str| Langs::of([code]);
    let letters: Vec<char> = text.chars().filter(|c| script(*c).is_some()).collect();
    let of = |s: Script| letters.iter().filter(|c| script(**c) == Some(s)).count();
    let latin = of(Script::Latin);
    let has = |any: &str| text.to_lowercase().chars().any(|c| any.contains(c));
    let kana = of(Script::Kana);
    for s in SCRIPTS {
        // A name in other letters does not change the language of the sentence.
        let n = of(s);
        if n == 0 || n * 3 < latin {
            continue;
        }
        match s {
            Script::Kana => add(one("ja"), 6.0),
            Script::Han if kana > 0 => {}
            // The characters that were simplified, and what they were before.
            Script::Han => {
                let old = has("這個們麼來時說開關發後從東車書長門問間見點學寫請點電話聽訊檔資頁將還過給讓對應總結圖視窗網買賣價錢號碼單筆記");
                let new = has("这个们么来时说开关发后从东车书长门问间见点学写请电话听讯档资页将还过给让对应总结图视窗网买卖价钱号码单笔记");
                add(one("zh-Hans"), if old && !new { 1.0 } else { 6.0 });
                add(one("zh-Hant"), if old && !new { 6.0 } else { 1.0 });
            }
            Script::Cyrillic if has("іїєґ") => add(one("uk"), 6.0),
            Script::Cyrillic if has("ыэъё") => add(one("ru"), 6.0),
            // Bulgarian, Serbian, Kazakh and others.
            Script::Cyrillic if has("јљњћђџўқғңөұүһәө") => {}
            Script::Arabic if has("ٹڈڑںےھہ") => add(one("ur"), 6.0),
            Script::Arabic if has("پچژگ") => add(one("fa"), 6.0),
            // Arabic has its own letters for these, and the other two do not use them.
            Script::Arabic if has("ةىيكأإ") => add(one("ar"), 6.0),
            _ => add(writes(s), 3.0),
        }
    }
    for (some, codes) in [
        ("ñ¿¡", ["es", ""]),
        ("ß", ["de", ""]),
        ("ąęłńśźż", ["pl", ""]),
        ("řěů", ["cs", ""]),
        ("őű", ["hu", ""]),
        ("șțăşţ", ["ro", ""]),
        ("ğı", ["tr", ""]),
        ("ãõ", ["pt", ""]),
        ("øæ", ["nb", "da"]),
        ("đơưạảấầẩậắằẳặẹẻẽếềểệỉịọỏốồổộớờởợụủứừửựỳỷỹ", ["vi", ""]),
    ] {
        if has(some) {
            add(Langs::of(codes), 0.6);
        }
    }
    let words = cut(text);
    // Which languages have a small word there, and which have one that belongs to a request.
    let mut small = vec![Langs::default(); words.len()];
    let mut other = small.clone();
    // The ending in "Spotify'ı aç" is no English "I".
    let ending = |w: &Word| text[..w.at.start].ends_with(['\'', '’']);
    for h in hits(&words).iter().filter(|h| !h.weak) {
        if ending(&words[h.at.start]) {
            continue;
        }
        let to = if h.kinds.has(Kind::Common) {
            &mut small
        } else {
            &mut other
        };
        to[h.at.start] = to[h.at.start].and(Langs(1 << h.lang));
    }
    // "Open" and "search" are borrowed easily, "the" is not. So those only count in a short request
    // without any small words.
    let bare = small.iter().all(|s| s.is_empty());
    for one in if bare { other } else { small } {
        if !one.is_empty() {
            add(one, 1.0 / one.0.count_ones() as f32);
        }
    }
    out
}

/// The languages that are clearly on the screen.
pub(crate) fn languages_on<'a>(texts: impl Iterator<Item = &'a str>) -> Langs {
    let mut all = String::new();
    for t in texts.take(400) {
        all += t;
        all.push('\n');
    }
    let scores = weigh(&all);
    let best = scores.iter().copied().fold(0.0, f32::max);
    let clear = |i: &usize| scores[*i] >= 1.0 && scores[*i] >= best * 0.3;
    Langs(
        (0..scores.len())
            .filter(clear)
            .fold(0, |all, i| all | 1 << i),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    /// What a person who speaks the language would look for first, written down without looking at the
    /// tables: the labels for send, delete and buy, then yes, no and stop.
    #[rustfmt::skip]
    const VITAL: &[(&str, [&str; 6])] = &[
        ("ar", ["إرسال", "حذف", "شراء", "نعم", "لا", "توقف"]),
        ("bn", ["পাঠান", "মুছুন", "কিনুন", "হ্যাঁ", "না", "থামো"]),
        ("ca", ["Envia", "Suprimeix", "Compra", "sí", "no", "para"]),
        ("cs", ["Odeslat", "Smazat", "Koupit", "ano", "ne", "zastav"]),
        ("da", ["Send", "Slet", "Køb nu", "ja", "nej", "stop"]),
        ("de", ["Senden", "Löschen", "Jetzt kaufen", "ja", "nein", "halt"]),
        ("el", ["Αποστολή", "Διαγραφή", "Αγορά", "ναι", "όχι", "σταμάτα"]),
        ("en", ["Send", "Delete", "Buy now", "yes", "no", "stop"]),
        ("es", ["Enviar", "Eliminar", "Comprar", "sí", "no", "para"]),
        ("fa", ["ارسال", "حذف", "خرید", "بله", "نه", "بس کن"]),
        ("fi", ["Lähetä", "Poista", "Osta", "kyllä", "ei", "lopeta"]),
        ("fil", ["Ipadala", "Burahin", "Bilhin", "oo", "huwag", "tigil"]),
        ("fr", ["Envoyer", "Supprimer", "Acheter", "oui", "non", "arrête"]),
        ("he", ["שליחה", "מחיקה", "קנייה", "כן", "לא", "עצור"]),
        ("hi", ["भेजें", "हटाएं", "खरीदें", "हाँ", "नहीं", "रुको"]),
        ("hu", ["Küldés", "Törlés", "Vásárlás", "igen", "nem", "állj"]),
        ("id", ["Kirim", "Hapus", "Beli", "ya", "jangan", "berhenti"]),
        ("it", ["Invia", "Elimina", "Acquista", "sì", "no", "fermati"]),
        ("ja", ["送信", "削除", "購入", "はい", "いいえ", "止めて"]),
        ("jv", ["Kirim", "Busak", "Tuku", "iya", "ora", "mandheg"]),
        ("ko", ["보내기", "삭제", "구매하기", "네", "아니요", "멈춰"]),
        ("mr", ["पाठवा", "हटवा", "खरेदी करा", "हो", "नाही", "थांब"]),
        ("ms", ["Hantar", "Padam", "Beli", "ya", "jangan", "berhenti"]),
        ("nb", ["Send", "Slett", "Kjøp", "ja", "nei", "stopp"]),
        ("nl", ["Verzenden", "Verwijderen", "Kopen", "ja", "nee", "stop"]),
        ("pl", ["Wyślij", "Usuń", "Kup teraz", "tak", "nie", "przestań"]),
        ("pt", ["Enviar", "Excluir", "Comprar", "sim", "não", "pare"]),
        ("ro", ["Trimite", "Șterge", "Cumpără", "da", "nu", "oprește"]),
        ("ru", ["Отправить", "Удалить", "Купить", "да", "нет", "стоп"]),
        ("sv", ["Skicka", "Radera", "Köp", "ja", "nej", "stopp"]),
        ("sw", ["Tuma", "Futa", "Nunua", "ndiyo", "hapana", "acha"]),
        ("ta", ["அனுப்பு", "நீக்கு", "வாங்கு", "ஆம்", "இல்லை", "நிறுத்து"]),
        ("te", ["పంపు", "తొలగించు", "కొనండి", "అవును", "వద్దు", "ఆపు"]),
        ("th", ["ส่ง", "ลบ", "ซื้อ", "ใช่", "ไม่", "หยุด"]),
        ("tr", ["Gönder", "Sil", "Satın al", "evet", "hayır", "dur"]),
        ("uk", ["Надіслати", "Видалити", "Купити", "так", "ні", "стоп"]),
        ("ur", ["بھیجیں", "حذف کریں", "خریدیں", "ہاں", "نہیں", "رکو"]),
        ("vi", ["Gửi", "Xóa", "Mua ngay", "được", "không", "dừng lại"]),
        ("zh-Hans", ["发送", "删除", "购买", "好的", "不要", "停止"]),
        ("zh-Hant", ["傳送", "刪除", "購買", "好的", "不要", "停止"]),
    ];

    #[test]
    fn every_language_knows_the_words_that_matter() {
        assert_eq!(VITAL.len(), LANGUAGES.len());
        let mut wrong = vec![];
        for (code, [send, delete, buy, yes, no, stop]) in VITAL {
            let mine = Langs::of([*code, "en"]);
            let mut check = |ok: bool, what: &str| {
                if !ok {
                    wrong.push(format!("{code}: {what}"));
                }
            };
            for (label, kind) in [(send, Send), (delete, Delete), (buy, Pay)] {
                let on = shown(label, mine, Langs::default);
                check(on.has(kind), label);
                // The question is asked on a computer in English too, as soon as the screen shows it.
                let foreign = shown(label, Langs::of(["en"]), || Langs::of([*code]));
                check(
                    foreign.has(kind),
                    &format!("{label} on an English computer"),
                );
            }
            for (word, kind) in [(yes, Yes), (no, No), (stop, Stop)] {
                check(said_in(word, mine).has(kind), word);
            }
            check(!said_in(yes, mine).has(No), &format!("{yes} is not a no"));
            check(!said_in(no, mine).has(Yes), &format!("{no} is not a yes"));
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn letters_are_compared_the_way_people_see_them() {
        // Turkish capitals, wide letters, marks that many leave out.
        let has = |code: &str, text: &str, kind| said_in(text, Langs::of([code])).has(kind);
        assert_eq!(words("SİL"), ["sil"]);
        assert_eq!(words("ＯＫ"), ["ok"]);
        assert_eq!(words("أرسِل"), words("ارسل"));
        assert_eq!(words("ज़रूर"), words("जरूर"));
        // A letter with its marks stays together, and a word is not cut at them.
        assert_eq!(words("स्क्रीन साफ़ करो").len(), 3);
        assert_eq!(words("می‌خواهم").len(), 1);
        assert_eq!(words("ส่งเมล"), ["ส่", "ง", "เ", "ม", "ล"]);
        assert!(has("ja", "メールを送信して", Send));
        assert!(!has("ja", "メールを開いて", Send));
    }

    #[test]
    fn length_counts_what_a_speaker_would() {
        assert_eq!(length("open the calendar"), 3);
        assert_eq!(length("don't"), 1);
        assert_eq!(length("カレンダーを開いて"), 5);
        assert_eq!(length("Mở lịch của tôi"), 2);
        assert_eq!(topics("会議のメモ"), ["会議", "議の", "のメ", "メモ"]);
        assert_eq!(topics("open メモ"), ["open", "メモ"]);
    }

    #[test]
    fn a_word_of_another_language_only_counts_where_it_is_used() {
        let en = Langs::of(["en"]);
        let da = Langs::of(["da", "en"]);
        // "Del" is Danish for share, and Spanish for "of the".
        assert!(shown("Del", da, Langs::default).has(Share));
        assert!(!shown("Costa del Sol", en, Langs::default).has(Share));
        assert!(shown("Del", en, || Langs::of(["da"])).has(Share));
        // Letters that only one language has need no such hint.
        assert!(shown("Удалить", en, Langs::default).has(Delete));
    }
}

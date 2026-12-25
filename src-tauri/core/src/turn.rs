//! When the user starts and stops speaking, and which text may still change. The reference is the
//! user's voice, not the text. The speech recognizer often revises itself.

use crate::instant::instant;
use crate::policy::{is_no, is_stop, is_yes};
use crate::voice::STILL;
use crate::words::{cut, ends, length, topics, Kind};
use std::collections::VecDeque;
use std::time::Duration;

/// The text usually catches up this long after the voice. Beyond this, revisions are no longer
/// trusted.
const CATCH_UP_MS: f64 = 700.0;
/// Text that has not changed for this long is not growing any more.
const STEADY_MS: f64 = 300.0;
/// A sound shorter than this is just a tap, so it does not extend the turn.
const BLIP_MS: f64 = 40.0;
/// A pause shorter than this is just the gap between words.
const PAUSE_MS: f64 = 300.0;
/// No words for this long means it turns out not to have been speech.
const NOTHING_MS: f64 = 2500.0;
const DOUBT_MS: f64 = 700.0;

#[derive(Default)]
pub struct Utterance {
    text: String,
    /// The leading part that the speech recognizer has already finalized.
    fixed: String,
    loud_ms: f64,
    quiet_ms: f64,
    steady_ms: f64,
    /// The last pause that turned out not to be the end of the sentence, before the next word was
    /// read.
    gap: Option<f64>,
    resumed: Option<f64>,
}

/// The user's habit of pausing. Some people think while talking, so do not cut them off too early.
#[derive(Default)]
pub struct Rhythm(VecDeque<f64>);

impl Rhythm {
    pub const fn new() -> Self {
        Self(VecDeque::new())
    }

    /// The user was silent for this long even though the sentence was not finished.
    pub fn note(&mut self, ms: f64) {
        self.0.push_back(ms);
        if self.0.len() > 12 {
            self.0.pop_front();
        }
    }

    /// How long to wait for silence, at least `base`. A single long pause is not necessarily a
    /// habit, so the second longest pause is used.
    pub fn patience(&self, base: Duration) -> Duration {
        let mut all: Vec<f64> = self.0.iter().copied().collect();
        all.sort_by(|a, b| b.total_cmp(a));
        let usual = all.get(1).or(all.first()).map_or(0.0, |ms| ms * 1.25);
        base.max(Duration::from_millis(usual.min(1600.0) as u64))
    }
}

impl Utterance {
    /// New sound came in. `voice` = how sure it is that this is a person speaking, 0 to 1.
    pub fn hear(&mut self, voice: f32, ms: f64) {
        self.steady_ms += ms;
        match voice > STILL {
            true => self.loud_ms += ms,
            false => self.loud_ms = 0.0,
        }
        if self.loud_ms < BLIP_MS {
            self.quiet_ms += ms;
            return;
        }
        if self.quiet_ms > PAUSE_MS && !self.text.is_empty() {
            self.gap = Some(self.quiet_ms);
        }
        self.quiet_ms = 0.0;
    }

    /// The latest text from the speech recognizer. `true` if the display needs to change.
    pub fn read(&mut self, text: &str) -> bool {
        let frozen = !self.text.is_empty() && self.quiet_ms > CATCH_UP_MS;
        !frozen && self.revise(text, 0.0)
    }

    /// The same from a recognizer that always reads the whole sentence again. On a slow computer its text
    /// comes long after the voice, and is still the right one. After a pause it is also complete, so it
    /// need not prove that it stays the same.
    pub fn read_late(&mut self, text: &str) -> bool {
        let steady = match self.quiet_ms > PAUSE_MS {
            true => STEADY_MS + 1.0,
            false => 0.0,
        };
        self.revise(text, steady)
    }

    fn revise(&mut self, text: &str, steady_ms: f64) -> bool {
        let text = tidy(text);
        if text.is_empty() {
            return false;
        }
        let text = self.with(&text);
        if text == self.text {
            return false;
        }
        self.text = text;
        self.steady_ms = steady_ms;
        // A new word after a pause, so the pause was indeed in the middle of a sentence.
        self.resumed = self.gap.take().or(self.resumed);
        true
    }

    /// The length of the mid-sentence pause that was just discovered.
    pub fn resumed(&mut self) -> Option<f64> {
        self.resumed.take()
    }

    fn with(&self, more: &str) -> String {
        [self.fixed.as_str(), more].join(" ").trim().to_string()
    }

    /// The official version of the part that just passed. This is the most accurate, so it replaces
    /// the provisional one. Empty means the provisional one is still used. `true` if the display
    /// needs to change.
    pub fn seal(&mut self, text: &str) -> bool {
        let text = tidy(text);
        let whole = match text.is_empty() {
            true => self.text.clone(),
            false => self.with(&text),
        };
        self.fixed.clone_from(&whole);
        let changed = whole != self.text;
        self.text = whole;
        changed
    }

    /// Currently pausing, for at least this long.
    pub fn paused(&self, ms: f64) -> bool {
        self.quiet_ms > ms
    }

    /// There is sound right now.
    pub fn talking(&self) -> bool {
        self.quiet_ms == 0.0
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The user has been silent for a long time. What is heard now is not their speech, so it need
    /// not be sent.
    pub fn quiet(&self) -> bool {
        self.quiet_ms > 600.0
    }

    /// `settle`: how long the silence lasts until the sentence is considered finished. `unsure`:
    /// this may be just Joki's own voice, so do not wait long if it turns out there are no words.
    pub fn over(&self, settle: Duration, unsure: bool) -> bool {
        let settle = settle.as_secs_f64() * 1000.0;
        if self.text.is_empty() {
            return self.quiet_ms > if unsure { DOUBT_MS } else { NOTHING_MS };
        }
        // Text that is still growing means the user is still speaking, just not heard clearly.
        let caught_up = self.steady_ms > STEADY_MS || self.quiet_ms > settle + CATCH_UP_MS;
        // In a noisy room silence never comes, so only the text is looked at.
        self.quiet_ms > settle && caught_up || self.steady_ms > settle + 1500.0
    }
}

/// Remove murmurs like "eee" and "hmm".
pub fn tidy(text: &str) -> String {
    let mumble = |w: &&str| {
        let w: String = w.chars().filter(|c| c.is_alphanumeric()).collect();
        let w = w.to_lowercase();
        let only = |l: &str| w.chars().all(|c| l.contains(c));
        w.len() >= 2 && (only("e") || only("m") || only("hm") || only("um") || only("uh"))
            || w == "ehm"
            || w == "emm"
    };
    let kept: Vec<&str> = text.split_whitespace().filter(|w| !mumble(w)).collect();
    kept.join(" ")
        .trim_end_matches([',', '-', '–', ' '])
        .to_string()
}

/// Split the answer into what is spoken and what is written on the screen. A long one is never read
/// aloud: reading is much faster than listening.
pub fn split(answer: &str) -> (String, Option<String>) {
    let answer = answer.trim();
    if length(answer) <= 14 && !answer.contains('\n') {
        return (answer.into(), None);
    }
    let end = answer
        .char_indices()
        .find(|(i, c)| {
            let after = answer[i + c.len_utf8()..].chars().next();
            matches!(c, '。' | '！' | '？' | '।' | '۔')
                || matches!(c, '.' | '!' | '?' | ':' | '؟' | '：')
                    && after.is_some_and(char::is_whitespace)
        })
        .map_or(0, |(i, c)| i + c.len_utf8());
    let first = answer[..end].trim();
    let said = match length(first) <= 9 && !first.contains('\n') {
        true => first.trim_end_matches([':', '：']),
        false => "",
    };
    (said.into(), Some(answer.into()))
}

/// The sentence is clearly unfinished, for example it stops at "terus" or "buka".
pub fn dangling(text: &str) -> bool {
    // A single word that is not a command is usually just the start of a sentence, for example
    // "Ada".
    let start = length(text) == 1 && instant(text).is_none() && !is_yes(text) && !is_no(text);
    start && !is_stop(text) || ends(text, Kind::More) || text.trim_end().ends_with([',', '、', '،'])
}

/// What is heard is only Joki's own voice. `during`: it was heard while or right after Joki spoke,
/// so even a short fragment is suspected.
pub fn mirrors(heard: &str, said: &str, during: bool) -> bool {
    let answer = heard;
    let (heard, said) = (topics(heard), topics(said));
    let known = |w: &String| said.iter().any(|s| alike(w, s));
    let same = heard.iter().filter(|w| known(w)).count();
    if heard.len() >= 4 && same * 10 >= heard.len() * 7 {
        return true;
    }
    // An answer like "lanjut" does use words from the question, so that is let through.
    if !during || heard.is_empty() || is_yes(answer) || is_no(answer) || is_stop(answer) {
        return false;
    }
    said.windows(heard.len())
        .any(|w| w.iter().zip(&heard).all(|(s, h)| alike(h, s)))
}

/// Remove Joki's own words in front of the user's interrupting speech. The microphone picks up
/// both.
pub fn strip_own(heard: &str, said: &str) -> String {
    let (all, said) = (cut(heard), cut(said));
    let mut own = 0;
    for s in 0..said.len() {
        let pairs = all.iter().zip(&said[s..]);
        // In half words: without spaces a word is about two letters.
        let (mut same, mut seen) = (0, 0);
        for (i, (h, w)) in pairs.enumerate() {
            let size = if h.letter { 1 } else { 2 };
            seen += size;
            if !alike(&h.text, &w.text) {
                continue;
            }
            same += size;
            // At most one in three words may be misheard.
            if same >= 4 && same * 3 >= seen * 2 {
                own = own.max(i + 1);
            }
        }
    }
    let end = own.checked_sub(1).map_or(0, |i| all[i].at.end);
    let rest = heard[end..].trim_start_matches(|c: char| end > 0 && c.is_ascii_punctuation());
    rest.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The user's interrupting speech, without Joki's words that were also heard. `None` if it contains
/// only Joki's voice. `sure`: the voice is certainly not from the speaker, so even a single word is
/// enough.
pub fn cuts_in(heard: &str, said: &str, sure: bool) -> Option<String> {
    let text = strip_own(heard, said);
    if text.is_empty() || mirrors(&text, said, true) {
        return None;
    }
    let short = is_stop(&text) || is_yes(&text) || is_no(&text);
    let need = if sure { 1 } else { 2 };
    (short || strange(&text, said) >= need).then_some(text)
}

/// How many words could not possibly be mishearings of Joki's speech. "WhatsApp" often becomes
/// "what's up", so the letters are matched, regardless of spaces.
fn strange(heard: &str, said: &str) -> usize {
    let said: Vec<char> = cut(said).iter().flat_map(|w| w.text.chars()).collect();
    let mut words: Vec<Vec<char>> = vec![];
    let mut letters = 0;
    for w in cut(heard) {
        // Without spaces, three letters are enough to recognise.
        letters = if w.letter { letters + 1 } else { 0 };
        match words.last_mut().filter(|_| letters % 3 != 1 && letters > 0) {
            Some(last) => last.extend(w.text.chars()),
            None => words.push(w.text.chars().collect()),
        }
    }
    // A word this short is everywhere, so it proves nothing.
    let own = |w: &&Vec<char>| w.len() < 3 || nearest(w, &said) * 3 <= w.len();
    words.iter().filter(|w| !own(w)).count()
}

/// The fewest letter differences between `word` and any fragment of `text`.
fn nearest(word: &[char], text: &[char]) -> usize {
    let mut row: Vec<usize> = vec![0; text.len() + 1];
    for (i, w) in word.iter().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, t) in text.iter().enumerate() {
            let swap = diagonal + usize::from(w != t);
            diagonal = row[j + 1];
            row[j + 1] = swap.min(row[j] + 1).min(diagonal + 1);
        }
    }
    row.into_iter().min().unwrap_or(word.len())
}

/// The same, or only misheard by one letter.
fn alike(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().min(b.len()) < 4 || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (a[start..].iter().rev(), b[start..].iter().rev());
    let end = ra.zip(rb).take_while(|(x, y)| x == y).count();
    a.len().max(b.len()) - start - end <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTLE: Duration = Duration::from_millis(600);

    fn hear(u: &mut Utterance, level: f32, ms: u32) {
        (0..ms / 10).for_each(|_| u.hear(level, 10.0));
    }

    #[test]
    fn revisions_after_the_user_stops_are_ignored() {
        let mut u = Utterance::default();
        hear(&mut u, 0.9, 1200);
        assert!(u.read("gambar"));
        hear(&mut u, 0.05, 300);
        assert!(u.read("Gambar grafik"), "teksnya masih nyusul");
        assert!(!u.over(SETTLE, false));
        hear(&mut u, 0.05, 450);
        assert!(!u.read("Gambar ga-grafik, dan musik"), "already locked");
        assert_eq!(u.text(), "Gambar grafik");
        assert!(u.over(SETTLE, false));
    }

    #[test]
    fn joki_never_interrupts_itself() {
        let said = "Oke, WhatsApp Web sudah kebuka di Safari. Mau gue kirim pesannya sekarang?";
        for own in [
            "oke what's up web sudah kebuka",
            "WhatsApp web sudah ke buka di safari mau",
            "sudah buka di Safary mau gua kirim pesan nya sekarang",
            "web",
            "mau gue kirim",
        ] {
            assert_eq!(cuts_in(own, said, false), None, "{own}");
        }
        for (heard, want) in [
            ("oke WhatsApp web stop", "stop"),
            (
                "oke WhatsApp web sudah tunggu dulu jangan",
                "tunggu dulu jangan",
            ),
            (
                "bukan yang itu, buka Telegram aja",
                "bukan yang itu, buka Telegram aja",
            ),
        ] {
            assert_eq!(
                cuts_in(heard, said, false).as_deref(),
                Some(want),
                "{heard}"
            );
        }
        assert_eq!(
            cuts_in("Telegram", said, false),
            None,
            "not enough evidence yet"
        );
        assert_eq!(cuts_in("Telegram", said, true).as_deref(), Some("Telegram"));
    }

    #[test]
    fn the_official_text_wins_and_the_rest_follows() {
        let mut u = Utterance::default();
        hear(&mut u, 0.9, 900);
        u.read("buka ti tri kod");
        hear(&mut u, 0.05, 400);
        assert!(u.seal("Buka T3 Code"));
        assert_eq!(u.text(), "Buka T3 Code");
        // It turns out to still continue.
        hear(&mut u, 0.9, 500);
        assert!(u.read("terus") && u.read("terus ketik halo"));
        assert_eq!(u.text(), "Buka T3 Code terus ketik halo");
        // This part is not finalized, so the provisional one is used.
        assert!(!u.seal(""));
        hear(&mut u, 0.9, 300);
        u.read("ya");
        assert_eq!(u.text(), "Buka T3 Code terus ketik halo ya");
    }

    #[test]
    fn patience_follows_the_way_the_user_talks() {
        let base = Duration::from_millis(700);
        let mut r = Rhythm::default();
        assert_eq!(r.patience(base), base);
        let mut u = Utterance::default();
        hear(&mut u, 0.9, 800);
        u.read("buka notes");
        hear(&mut u, 0.05, 900);
        // A knock on the table, not a word.
        hear(&mut u, 0.9, 60);
        assert_eq!(u.resumed(), None);
        hear(&mut u, 0.9, 300);
        u.read("buka notes terus tulis");
        r.note(u.resumed().unwrap());
        assert!(r.patience(base) > Duration::from_millis(1050));
        // Once zoning out for a long time is not a habit.
        r.note(2400.0);
        assert!(r.patience(base) < Duration::from_millis(1200));
        r.note(2400.0);
        assert_eq!(r.patience(base), Duration::from_millis(1600));
    }

    #[test]
    fn interrupting_keeps_only_the_users_words() {
        let said = "Safari udah kebuka, mau cari apa?";
        assert_eq!(
            strip_own("Safari udah kebuka tutup lagi aja", said),
            "tutup lagi aja"
        );
        assert_eq!(strip_own("udah terbuka mau cari", said), "");
        assert_eq!(
            strip_own("cari resep rendang di YouTube", said),
            "cari resep rendang di YouTube"
        );
        assert_eq!(strip_own("safari", said), "safari");
    }

    #[test]
    fn a_pause_is_not_the_end() {
        let mut u = Utterance::default();
        hear(&mut u, 0.9, 800);
        u.read("buka notes");
        hear(&mut u, 0.05, 400);
        assert!(!u.over(SETTLE, false));
        hear(&mut u, 0.9, 900);
        assert!(u.read("buka notes terus tulis belanja"));
        assert!(!u.over(SETTLE, false));
        hear(&mut u, 0.05, 700);
        assert!(u.over(SETTLE, false));
    }

    #[test]
    fn knocks_do_not_keep_it_open() {
        let mut u = Utterance::default();
        hear(&mut u, 0.9, 800);
        u.read("buka notes");
        for _ in 0..4 {
            hear(&mut u, 0.05, 180);
            hear(&mut u, 0.9, 20);
        }
        assert!(u.over(SETTLE, false));
    }

    #[test]
    fn a_noisy_room_still_ends() {
        let mut u = Utterance::default();
        hear(&mut u, 0.9, 1000);
        u.read("buka notes");
        hear(&mut u, 0.9, 2200);
        assert!(u.over(SETTLE, false));
    }

    #[test]
    fn silence_without_words_gives_up() {
        let mut u = Utterance::default();
        hear(&mut u, 0.9, 200);
        hear(&mut u, 0.05, 2000);
        assert!(!u.over(SETTLE, false));
        hear(&mut u, 0.05, 700);
        assert!(u.over(SETTLE, false));
        // Joki is frozen, so the decision is faster.
        let mut u = Utterance::default();
        hear(&mut u, 0.9, 200);
        hear(&mut u, 0.05, 800);
        assert!(u.over(SETTLE, true) && !u.over(SETTLE, false));
    }

    #[test]
    fn mumbling_is_removed() {
        assert_eq!(tidy("Gambar grafik, eee,"), "Gambar grafik");
        assert_eq!(tidy("Hmm, eee buka emm Notes."), "buka Notes.");
        assert_eq!(tidy("eee"), "");
        assert_eq!(tidy("hai, mau ke mana"), "hai, mau ke mana");
    }

    #[test]
    fn long_answers_are_written_not_spoken() {
        assert_eq!(split("Terkirim."), ("Terkirim.".into(), None));
        let long = "Ada tiga pilihan. Yang pertama paling murah tapi paling lama, yang kedua di tengah, dan yang ketiga paling cepat.";
        assert_eq!(split(long), ("Ada tiga pilihan.".into(), Some(long.into())));
        let list = "Ini daftarnya:\n- susu\n- roti";
        assert_eq!(split(list), ("Ini daftarnya".into(), Some(list.into())));
        let one = "Saat ini di Safari kamu lagi buka tab Ask AI di alfametri.kejaa.id yang isinya info pasar saham hari ini.";
        assert_eq!(split(one), (String::new(), Some(one.into())));
    }

    #[test]
    fn unfinished_sentences() {
        for t in [
            "buka",
            "Ada",
            "buka notes terus",
            "tulis ini di",
            "beli susu,",
        ] {
            assert!(dangling(t), "{t}");
        }
        for t in ["buka notes", "scroll ke bawah", "iya", "stop", "scroll"] {
            assert!(!dangling(t), "{t}");
        }
    }

    #[test]
    fn own_voice_is_recognized() {
        let said = "Aku mau kirim email ke Rani. Lanjut?";
        assert!(mirrors("aku mau kirim email ke", said, false));
        assert!(
            mirrors("mau kirim imel ke Rani", said, false),
            "one word misheard"
        );
        assert!(!mirrors("iya lanjut", said, true) && !mirrors("lanjut", said, true));
        assert!(!mirrors(
            "jangan kirim dulu, ganti jamnya jadi empat",
            said,
            true
        ));
        // A short fragment is only suspected while Joki is speaking.
        assert!(mirrors("mau kirim", said, true) && mirrors("email", said, true));
        assert!(!mirrors("mau kirim", said, false) && !mirrors("email", said, false));
        assert!(!mirrors("buka notes", said, true));
    }

    #[test]
    fn languages_without_spaces() {
        // A short answer is spoken, a long one is written.
        assert_eq!(split("送信しました。"), ("送信しました。".into(), None));
        let long = "結果です。一つ目は一番安いけれど時間がかかります。二つ目は少し高いですが、三日以内に届きます。";
        assert_eq!(split(long), ("結果です。".into(), Some(long.into())));
        // A whole request is not the start of a sentence.
        assert!(!dangling("カレンダーを開いて") && !dangling("打开日历应用"));
        let said = "サファリを開きました。何を検索しますか？";
        assert!(mirrors("サファリを開きました何を検索", said, false));
        assert!(!mirrors("明日の会議の資料をまとめて", said, false));
        assert_eq!(
            cuts_in("サファリを開きました違うメールを見せて", said, false).as_deref(),
            Some("違うメールを見せて")
        );
        assert_eq!(cuts_in("開きました", said, false), None);
    }
}

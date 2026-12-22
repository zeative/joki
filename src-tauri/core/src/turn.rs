//! Kapan user mulai dan selesai ngomong, dan teks mana yang masih boleh berubah.
//! Yang jadi patokan suara user-nya, bukan teksnya. Pengenal suara suka merevisi sendiri.

use crate::instant::instant;
use crate::policy::{is_no, is_stop, is_yes, words};
use std::time::Duration;

/// Teks biasanya nyusul sekian lama setelah suaranya. Lewat dari ini, revisi nggak dipercaya lagi.
const CATCH_UP_MS: f64 = 700.0;
/// Bunyi yang lebih pendek dari ini cuma ketukan, jadi nggak memperpanjang giliran.
const BLIP_MS: f64 = 40.0;
/// Nggak ada kata selama ini berarti ternyata bukan omongan.
const NOTHING_MS: f64 = 2500.0;

#[derive(Default)]
pub struct Utterance {
    text: String,
    noise: f32,
    loud_ms: f64,
    quiet_ms: f64,
    steady_ms: f64,
}

impl Utterance {
    /// Suara baru masuk. `level` nol kalau yang bunyi cuma speaker laptop.
    pub fn hear(&mut self, level: f32, ms: f64) {
        self.steady_ms += ms;
        if level > (self.noise * 2.5).max(0.008) {
            self.loud_ms += ms;
        } else {
            self.loud_ms = 0.0;
        }
        self.noise = if level < self.noise {
            level
        } else {
            self.noise + (level - self.noise) * 0.00003 * ms as f32
        };
        match self.loud_ms >= BLIP_MS {
            true => self.quiet_ms = 0.0,
            false => self.quiet_ms += ms,
        }
    }

    /// Teks terbaru dari pengenal suara. `true` kalau tampilannya perlu diganti.
    pub fn read(&mut self, text: &str) -> bool {
        let text = tidy(text);
        let frozen = !self.text.is_empty() && self.quiet_ms > CATCH_UP_MS;
        if text.is_empty() || text == self.text || frozen {
            return false;
        }
        self.text = text;
        self.steady_ms = 0.0;
        true
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// User sudah lama diam. Yang kedengeran sekarang bukan omongannya, jadi nggak usah dikirim.
    pub fn quiet(&self) -> bool {
        self.quiet_ms > 600.0
    }

    /// `settle`: berapa lama hening sampai kalimatnya dianggap selesai.
    pub fn over(&self, settle: Duration) -> bool {
        let settle = settle.as_secs_f64() * 1000.0;
        if self.text.is_empty() {
            return self.quiet_ms > NOTHING_MS;
        }
        // Teks yang masih nambah berarti user-nya masih ngomong, cuma nggak kedengeran jelas.
        let caught_up = self.steady_ms > 300.0 || self.quiet_ms > settle + CATCH_UP_MS;
        // Di ruangan bising hening nggak pernah datang, jadi teksnya saja yang dilihat.
        self.quiet_ms > settle && caught_up || self.steady_ms > settle + 1500.0
    }
}

/// Buang gumaman kayak "eee" dan "hmm".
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

/// Kalimatnya jelas belum selesai, misalnya berhenti di "terus" atau "buka".
pub fn dangling(text: &str) -> bool {
    const MORE: &[&str] = &[
        "terus", "trus", "lalu", "dan", "sama", "atau", "tapi", "di", "ke", "dari", "yang", "buat",
        "untuk", "dengan", "kalau", "kalo", "biar", "supaya", "karena", "pakai", "pake", "tolong",
        "coba", "buka", "bukain", "cari", "cariin", "ketik", "tulis", "klik", "kirim", "bikin",
        "ganti", "jadi", "namanya", "and", "then", "to", "the", "a", "of", "in", "on", "with",
        "for", "or", "but", "please", "open", "search", "type", "write", "click", "send",
    ];
    let w = words(text);
    // Satu kata yang bukan perintah biasanya baru awal kalimat, misalnya "Ada".
    let start = w.len() == 1 && instant(text).is_none() && !is_yes(text) && !is_no(text);
    start && !is_stop(text)
        || w.last().is_some_and(|l| MORE.contains(&l.as_str()))
        || text.trim_end().ends_with(',')
}

/// Yang kedengeran cuma suara Joki sendiri. `during`: kedengerannya waktu atau tepat setelah Joki
/// ngomong, jadi potongan pendek pun dicurigai.
pub fn mirrors(heard: &str, said: &str, during: bool) -> bool {
    let (heard, said) = (words(heard), words(said));
    let known = |w: &String| said.iter().any(|s| alike(w, s));
    let same = heard.iter().filter(|w| known(w)).count();
    if heard.len() >= 4 && same * 10 >= heard.len() * 7 {
        return true;
    }
    // Jawaban kayak "lanjut" memang memakai kata dari pertanyaannya, jadi itu dibiarkan lewat.
    let answer = heard.join(" ");
    if !during || heard.is_empty() || is_yes(&answer) || is_no(&answer) || is_stop(&answer) {
        return false;
    }
    said.windows(heard.len())
        .any(|w| w.iter().zip(&heard).all(|(s, h)| alike(h, s)))
}

/// Sama, atau cuma salah dengar satu huruf.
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
        hear(&mut u, 0.05, 1200);
        assert!(u.read("gambar"));
        hear(&mut u, 0.001, 300);
        assert!(u.read("Gambar grafik"), "teksnya masih nyusul");
        assert!(!u.over(SETTLE));
        hear(&mut u, 0.001, 450);
        assert!(!u.read("Gambar ga-grafik, dan musik"), "sudah dikunci");
        assert_eq!(u.text(), "Gambar grafik");
        assert!(u.over(SETTLE));
    }

    #[test]
    fn a_pause_is_not_the_end() {
        let mut u = Utterance::default();
        hear(&mut u, 0.05, 800);
        u.read("buka notes");
        hear(&mut u, 0.001, 400);
        assert!(!u.over(SETTLE));
        hear(&mut u, 0.05, 900);
        assert!(u.read("buka notes terus tulis belanja"));
        assert!(!u.over(SETTLE));
        hear(&mut u, 0.001, 700);
        assert!(u.over(SETTLE));
    }

    #[test]
    fn knocks_do_not_keep_it_open() {
        let mut u = Utterance::default();
        hear(&mut u, 0.05, 800);
        u.read("buka notes");
        for _ in 0..4 {
            hear(&mut u, 0.001, 180);
            hear(&mut u, 0.3, 20);
        }
        assert!(u.over(SETTLE));
    }

    #[test]
    fn a_noisy_room_still_ends() {
        let mut u = Utterance::default();
        hear(&mut u, 0.05, 1000);
        u.read("buka notes");
        hear(&mut u, 0.05, 2200);
        assert!(u.over(SETTLE));
    }

    #[test]
    fn silence_without_words_gives_up() {
        let mut u = Utterance::default();
        hear(&mut u, 0.05, 200);
        hear(&mut u, 0.001, 2000);
        assert!(!u.over(SETTLE));
        hear(&mut u, 0.001, 700);
        assert!(u.over(SETTLE));
    }

    #[test]
    fn mumbling_is_removed() {
        assert_eq!(tidy("Gambar grafik, eee,"), "Gambar grafik");
        assert_eq!(tidy("Hmm, eee buka emm Notes."), "buka Notes.");
        assert_eq!(tidy("eee"), "");
        assert_eq!(tidy("hai, mau ke mana"), "hai, mau ke mana");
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
            "salah dengar satu kata"
        );
        assert!(!mirrors("iya lanjut", said, true) && !mirrors("lanjut", said, true));
        assert!(!mirrors(
            "jangan kirim dulu, ganti jamnya jadi empat",
            said,
            true
        ));
        // Potongan pendek cuma dicurigai waktu Joki lagi ngomong.
        assert!(mirrors("mau kirim", said, true) && mirrors("email", said, true));
        assert!(!mirrors("mau kirim", said, false) && !mirrors("email", said, false));
        assert!(!mirrors("buka notes", said, true));
    }
}

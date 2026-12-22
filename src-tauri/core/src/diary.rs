//! Catatan kapan Joki ngomong apa. Suara dari mikrofon sering baru sempat diproses belakangan,
//! misalnya karena pengenal suaranya lama jawab. Jadi yang ditanya selalu "waktu suara ini masuk
//! mikrofon, Joki lagi ngomong apa?", bukan "Joki lagi ngomong nggak sekarang?".

use crate::turn::{cuts_in, mirrors};

/// Suaranya masih mantul di ruangan, atau speaker-nya telat, segini lama sesudah selesai.
const TAIL: f64 = 1.5;
/// Selama ini sesudahnya, kalimat yang sama persis masih dicurigai.
const FRESH: f64 = 6.0;
const KEEP: usize = 16;

#[derive(Debug, Default)]
pub struct Diary(Vec<Spoken>);

#[derive(Debug)]
struct Spoken {
    text: String,
    from: f64,
    /// Kosong kalau belum selesai.
    to: Option<f64>,
}

/// Semua waktu dalam detik, dari jam yang sama dengan jam rekamannya.
impl Diary {
    pub fn begin(&mut self, text: &str, now: f64) {
        self.0.push(Spoken {
            text: text.into(),
            from: now,
            to: None,
        });
        if self.0.len() > KEEP {
            self.0.remove(0);
        }
    }

    pub fn end(&mut self, now: f64) {
        for s in self.0.iter_mut().filter(|s| s.to.is_none()) {
            s.to = Some(now);
        }
    }

    fn near(&self, from: f64, to: f64, tail: f64) -> impl Iterator<Item = &Spoken> {
        let over = move |s: &&Spoken| s.from <= to && s.to.is_none_or(|e| e + tail >= from);
        self.0.iter().filter(over)
    }

    /// Joki kedengeran di mikrofon waktu itu, atau baru banget selesai.
    pub fn audible(&self, at: f64) -> bool {
        self.near(at, at, TAIL).next().is_some()
    }

    /// Suara Joki beneran lagi keluar dari speaker waktu itu.
    pub fn loud(&self, at: f64) -> bool {
        self.near(at, at, 0.35).next().is_some()
    }

    /// Omongan user di rekaman dari `from` sampai `to`, tanpa kata-kata Joki yang ikut kedengeran.
    /// `None` kalau isinya cuma suara Joki. `during`: mulainya barengan Joki ngomong. `sure`:
    /// suaranya jelas bukan dari speaker.
    pub fn users(
        &self,
        text: &str,
        from: f64,
        to: f64,
        during: bool,
        sure: bool,
    ) -> Option<String> {
        let own: Vec<&str> = self.near(from, to, TAIL).map(|s| s.text.as_str()).collect();
        if during && !own.is_empty() {
            return cuts_in(text, &own.join(" "), sure);
        }
        // User boleh ngulang kata-kata Joki, asal nggak barengan.
        let echo = self
            .near(from, to, FRESH)
            .any(|s| mirrors(text, &s.text, false));
        (!text.is_empty() && !echo).then(|| text.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORY: &str =
        "A racing horse from the northern village never won anything, but everybody loved him";
    const HEARD: &str = "For one anything, but everybody loved him.";

    #[test]
    fn a_slow_transcript_of_own_speech_is_still_own_speech() {
        let mut d = Diary::default();
        d.begin(STORY, 10.0);
        d.end(15.0);
        // Rekamannya dari detik 12 sampai 15, tapi teksnya baru datang setengah menit kemudian.
        assert!(d.audible(12.0));
        assert_eq!(d.users(HEARD, 12.0, 15.2, true, false), None);
        // Mulainya nggak ketahuan barengan pun tetap ketahuan dari isinya.
        assert_eq!(d.users(HEARD, 12.0, 15.2, false, false), None);
    }

    #[test]
    fn what_the_user_says_later_is_theirs() {
        let mut d = Diary::default();
        d.begin(STORY, 10.0);
        d.end(15.0);
        assert!(!d.audible(17.0));
        assert!(d.loud(15.2) && !d.loud(15.6) && d.audible(15.6));
        let said = "but everybody loved him, right";
        assert_eq!(
            d.users(said, 40.0, 42.0, false, false).as_deref(),
            Some(said)
        );
        assert_eq!(
            d.users("scroll ke bawah", 16.0, 17.0, true, false)
                .as_deref(),
            Some("scroll ke bawah")
        );
    }

    #[test]
    fn talking_over_joki_keeps_only_the_users_words() {
        let mut d = Diary::default();
        d.begin(STORY, 10.0);
        let got = d.users(
            "never won anything okay that is enough thank you",
            12.0,
            14.0,
            true,
            true,
        );
        let got = got.expect("user-nya kedengeran");
        assert!(got.contains("enough") && !got.contains("won"), "{got}");
    }

    #[test]
    fn two_sentences_in_a_row_are_both_remembered() {
        let mut d = Diary::default();
        d.begin("Oke, aku buka dulu editornya", 1.0);
        d.end(3.0);
        d.begin(STORY, 3.5);
        d.end(8.0);
        let heard = "aku buka dulu editornya a racing horse from the northern village";
        assert_eq!(d.users(heard, 1.2, 6.0, true, false), None);
    }
}

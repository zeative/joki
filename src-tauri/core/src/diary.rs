//! A record of when Joki said what. Audio from the microphone is often only processed later, for
//! example because the speech recognizer is slow to answer. So the question asked is always "when
//! this sound entered the microphone, what was Joki saying?", not "is Joki speaking right now?".

use crate::turn::{cuts_in, mirrors};

/// The sound still echoes in the room, or the speaker is late, this long after it finished.
const TAIL: f64 = 1.5;
/// For this long afterward, the exact same sentence is still suspected.
const FRESH: f64 = 6.0;
const KEEP: usize = 16;

#[derive(Debug, Default)]
pub struct Diary(Vec<Spoken>);

#[derive(Debug)]
struct Spoken {
    text: String,
    from: f64,
    /// Empty if not finished yet.
    to: Option<f64>,
}

/// All times are in seconds, from the same clock as the recording's clock.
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

    /// Joki was audible on the microphone at that time, or had just finished.
    pub fn audible(&self, at: f64) -> bool {
        self.near(at, at, TAIL).next().is_some()
    }

    /// Joki's voice was actually coming out of the speaker at that time.
    pub fn loud(&self, at: f64) -> bool {
        self.near(at, at, 0.35).next().is_some()
    }

    /// The user's speech in the recording from `from` to `to`, without Joki's words that were also
    /// heard. `None` if it contains only Joki's voice. `during`: it started while Joki was
    /// speaking. `sure`: the sound is clearly not from the speaker.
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
        // The user may repeat Joki's words, as long as it is not at the same time.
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
        // The recording is from second 12 to 15, but the text only arrives half a minute later.
        assert!(d.audible(12.0));
        assert_eq!(d.users(HEARD, 12.0, 15.2, true, false), None);
        // Even if the start is not known to overlap, it is still recognized from the content.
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

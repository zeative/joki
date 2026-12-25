//! What Joki listens with on systems without a recogniser of their own: open models that run on the
//! processor of this computer, through transcribe.cpp. Which one is best depends on the language, so only
//! the one for the user's language is downloaded.
//!
//! The error rates are those that transcribe.cpp publishes for FLEURS (words that are wrong, of 100).
//! Whisper is left out on purpose: it always works through 30 seconds of sound, so on an ordinary processor
//! a short command takes it many times as long.

/// A model that hears some languages.
#[derive(Debug, PartialEq)]
pub struct Model {
    pub name: &'static str,
    /// On huggingface.co, at one fixed state.
    repo: &'static str,
    state: &'static str,
    pub file: &'static str,
    pub bytes: u64,
    /// SHA-256 of the file.
    pub sum: &'static str,
    /// It can be told which words to expect.
    pub takes_words: bool,
    /// Our codes, as in `src/languages.json`.
    pub languages: &'static [&'static str],
}

impl Model {
    pub fn url(&self) -> String {
        let Self {
            repo, state, file, ..
        } = self;
        format!("https://huggingface.co/{repo}/resolve/{state}/{file}")
    }
}

pub const MODELS: &[Model] = &[
    // 2 to 10 wrong words. Apache License 2.0.
    Model {
        name: "Cohere Transcribe",
        repo: "handy-computer/cohere-transcribe-2.0-nano-gguf",
        state: "e964315c3683c5c767418452ccce0819f455ac11",
        file: "cohere-transcribe-2.0-nano-Q4_K_M.gguf",
        bytes: 334_728_224,
        sum: "96685bb54510d43e6cd7c729d02931a232466721cc4de3cec5d5d4f3438bcf81",
        takes_words: false,
        languages: &[
            "en", "fr", "de", "it", "es", "pt", "el", "nl", "pl", "zh", "ja", "ko", "vi", "ar",
        ],
    },
    // Indonesian and Thai 9, Hindi 13, Malay and Turkish 17. Apache License 2.0. The smaller file of this
    // one makes a quarter more mistakes in Indonesian and is not faster.
    Model {
        name: "Qwen3-ASR",
        repo: "handy-computer/Qwen3-ASR-0.6B-gguf",
        state: "7e7c69a577fa2725dfedbe34b5e999336e30a19b",
        file: "Qwen3-ASR-0.6B-Q6_K.gguf",
        bytes: 690_417_824,
        sum: "3b051f108f03c0c91bbe1a3b2c1ee15e3ed51e4caec2a48751b01f2a21441cc3",
        takes_words: true,
        languages: &["id", "ms", "th", "hi", "tr"],
    },
    // 6 to 16. CC BY 4.0, by NVIDIA.
    Model {
        name: "Parakeet",
        repo: "handy-computer/parakeet-ultra-gguf",
        state: "a1539be1b849ea7463b88343e5277b373d0c4ea9",
        file: "parakeet-ultra-Q4_K_M.gguf",
        bytes: 486_280_096,
        sum: "c69b7a5f9071a7afd8a1818ef7ae542c386c4b01ed0cac380c19a99947646bf9",
        takes_words: false,
        languages: &["ru", "uk", "cs", "da", "fi", "hu", "ro", "sv"],
    },
];

/// The model for a locale such as `id-ID`. `None`: none of them hears it well enough to be useful.
pub fn model_for(locale: &str) -> Option<&'static Model> {
    let code = locale.split(['-', '_']).next().unwrap_or_default();
    MODELS.iter().find(|m| m.languages.contains(&code))
}

/// Everything that can be heard here, as locales.
pub fn locales() -> Vec<String> {
    let all = MODELS.iter().flat_map(|m| m.languages);
    let each = all.flat_map(|code| match *code {
        "zh" => vec!["zh-CN".to_string(), "zh-TW".into()],
        code => crate::lang::find(code)
            .map(|l| l.locale.clone())
            .into_iter()
            .collect(),
    });
    each.collect()
}

/// Told which words to expect, a model that hears nothing sometimes just reads that list out.
pub fn parrots(text: &str, words: &[String]) -> bool {
    let plain = |s: &str| {
        let s = s.to_lowercase();
        let all = s.split(|c: char| !c.is_alphanumeric());
        all.filter(|w| !w.is_empty())
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let (said, list) = (plain(text), plain(&words.join(" ")));
    // "Google WhatsApp" is still something a person may say, three in the order of the list are not.
    said.len() >= 3 && list.windows(3).any(|w| said.starts_with(w))
}

/// Any sample rate to the 16,000 per second that the models want, by averaging what falls into each new
/// sample.
pub struct Slower {
    ratio: f64,
    /// Where the next sample begins, in old samples from the start of the next piece.
    at: f64,
    sum: f64,
}

impl Slower {
    pub const RATE: f64 = 16_000.0;

    pub fn new(rate: f64) -> Self {
        Self {
            ratio: rate / Self::RATE,
            at: 0.0,
            sum: 0.0,
        }
    }

    pub fn push(&mut self, piece: &[f32], out: &mut Vec<f32>) {
        // `at` says how much of the new sample is filled already.
        for s in piece {
            let mut rest = 1.0;
            while self.at + rest >= self.ratio {
                let part = self.ratio - self.at;
                out.push(((self.sum + f64::from(*s) * part) / self.ratio) as f32);
                rest -= part;
                (self.at, self.sum) = (0.0, 0.0);
            }
            self.at += rest;
            self.sum += f64::from(*s) * rest;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_one_model() {
        let id = model_for("id-ID").unwrap();
        assert_eq!((id.name, id.takes_words), ("Qwen3-ASR", true));
        assert_eq!(model_for("en-US").unwrap().name, "Cohere Transcribe");
        assert_eq!(model_for("zh-TW"), model_for("zh-CN"));
        assert!(model_for("bn-BD").is_none() && model_for("").is_none());
        let mut seen = std::collections::HashSet::new();
        for m in MODELS {
            assert!(m.sum.len() == 64 && m.bytes > 300_000_000 && m.url().ends_with(m.file));
            for l in m.languages {
                assert!(seen.insert(l), "{l} is heard by two");
                assert!(crate::lang::find(l).is_some(), "{l} is not one of ours");
            }
        }
        let all = locales();
        assert_eq!(all.len(), seen.len() + 1);
        assert!(all.contains(&"id-ID".into()) && all.contains(&"zh-TW".into()));
    }

    #[test]
    fn a_list_that_is_read_out_is_not_speech() {
        let words = ["Google Chrome", "YouTube", "WhatsApp", "email"].map(String::from);
        assert!(parrots("Google Chrome YouTube WhatsApp email", &words));
        assert!(parrots("YouTube, WhatsApp, email.", &words));
        assert!(!parrots("buka YouTube terus WhatsApp", &words));
        assert!(!parrots("Google Chrome", &words) && !parrots("", &words));
        assert!(!parrots("lanjut", &[]));
    }

    #[test]
    fn any_sample_rate_becomes_the_same_sound() {
        for rate in [16_000.0, 44_100.0, 48_000.0, 22_050.0] {
            let tone =
                |i: usize, r: f64| (i as f64 / r * 440.0 * std::f64::consts::TAU).sin() as f32;
            let sound: Vec<f32> = (0..rate as usize).map(|i| tone(i, rate)).collect();
            let (mut slower, mut out) = (Slower::new(rate), vec![]);
            // It arrives in pieces of any length.
            for piece in sound.chunks(377) {
                slower.push(piece, &mut out);
            }
            assert!(
                (out.len() as i64 - 16_000).abs() <= 1,
                "{rate}: {}",
                out.len()
            );
            // The same tone, give or take the half sample that averaging shifts it.
            let off = |shift: f64| {
                let wrong = out.iter().enumerate().map(|(i, s)| {
                    let want =
                        ((i as f64 + shift) / 16_000.0 * 440.0 * std::f64::consts::TAU).sin();
                    (f64::from(*s) - want).abs()
                });
                wrong.fold(0.0, f64::max)
            };
            let best = (0..=10)
                .map(|k| off(f64::from(k) / 10.0))
                .fold(9.0, f64::min);
            assert!(best < 0.05, "{rate}: {best}");
        }
    }
}

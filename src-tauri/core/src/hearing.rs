//! What Joki listens with on systems without a recogniser of their own: open models that run on the
//! processor of this computer, through transcribe.cpp. None of them comes with Joki, and none is fetched
//! by itself: the user sees what each one costs and how well it hears their language, and picks one.
//!
//! The error rates are those that transcribe.cpp publishes for FLEURS (words that are wrong, of 100; signs
//! for Chinese, Japanese, Korean and Thai). A model with more than 30 is not offered for that language.
//! Whisper turbo is left out: on an ordinary processor it takes ten seconds for the shortest command.

use serde::Serialize;

/// How long it takes to read a command of four or five seconds, on half of the cores of a usual processor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    /// Less than a second.
    Quick,
    /// Less than two.
    Fair,
    Slow,
}

/// A model that hears some languages.
#[derive(Debug, PartialEq)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    /// On huggingface.co, at one fixed state.
    repo: &'static str,
    state: &'static str,
    pub file: &'static str,
    pub bytes: u64,
    /// SHA-256 of the file.
    pub sum: &'static str,
    pub pace: Pace,
    /// It can be told which words to expect.
    pub takes_words: bool,
    /// Our codes, as in `src/languages.json`, and how many of 100 words are wrong.
    hears: &'static [(&'static str, u8)],
}

impl Model {
    /// Whisper always reads half a minute, however short the sentence is, and it invents words for noise
    /// unless it is told to stay silent.
    pub fn is_whisper(&self) -> bool {
        self.id.starts_with("whisper")
    }

    pub fn url(&self) -> String {
        let Self {
            repo, state, file, ..
        } = self;
        format!("https://huggingface.co/{repo}/resolve/{state}/{file}")
    }

    /// How many of 100 words it gets right in the language of that locale. `None`: too few.
    pub fn right(&self, locale: &str) -> Option<u8> {
        let code = locale.split(['-', '_']).next().unwrap_or_default();
        let found = self.hears.iter().find(|(l, _)| *l == code);
        found.map(|(_, wrong)| 100 - wrong)
    }
}

/// The smallest first.
#[rustfmt::skip]
pub const MODELS: &[Model] = &[
    // Apache License 2.0.
    Model {
        id: "whisper-base", name: "Whisper base",
        repo: "handy-computer/whisper-base-gguf", state: "42fcd2077de47c36d779309e0e91b76ec620f56d", file: "whisper-base-Q5_K_M.gguf",
        bytes: 63_786_048, sum: "8e0feb7bc35780353cf31821018e601bb7b7cff6c9a0e17ada5a5db23f4db867",
        pace: Pace::Quick, takes_words: true,
        hears: &[("en", 10), ("ca", 29), ("de", 20), ("es", 11), ("fr", 28), ("it", 17), ("ja", 25), ("ko", 13), ("pt", 14), ("ru", 23)],
    },
    // Apache License 2.0.
    Model {
        id: "whisper-small", name: "Whisper small",
        repo: "handy-computer/whisper-small-gguf", state: "4afdc7942ecf1997f359deae48a63506b062eac4", file: "whisper-small-Q5_K_M.gguf",
        bytes: 193_749_056, sum: "326cd00c3e7217c751667c7c1600eaf7e0de174e186ca2c16b4bf590251c3c3b",
        pace: Pace::Slow, takes_words: true,
        hears: &[("en", 7), ("id", 18), ("ca", 14), ("de", 10), ("es", 6), ("fi", 26), ("fil", 29), ("fr", 13), ("it", 8), ("ja", 13), ("ko", 8), ("ms", 21), ("nb", 26), ("nl", 18), ("pl", 17), ("pt", 8), ("ru", 12), ("sv", 23), ("th", 23), ("tr", 16), ("uk", 20), ("vi", 22), ("zh", 23)],
    },
    // Apache License 2.0.
    Model {
        id: "cohere-nano", name: "Cohere Transcribe nano",
        repo: "handy-computer/cohere-transcribe-2.0-nano-gguf", state: "e964315c3683c5c767418452ccce0819f455ac11", file: "cohere-transcribe-2.0-nano-Q4_K_M.gguf",
        bytes: 334_728_224, sum: "96685bb54510d43e6cd7c729d02931a232466721cc4de3cec5d5d4f3438bcf81",
        pace: Pace::Quick, takes_words: false,
        hears: &[("en", 4), ("ar", 10), ("de", 4), ("el", 8), ("es", 3), ("fr", 5), ("it", 2), ("ja", 5), ("ko", 5), ("nl", 5), ("pl", 6), ("pt", 4), ("vi", 7), ("zh", 10)],
    },
    // CC BY 4.0, by NVIDIA.
    Model {
        id: "parakeet", name: "Parakeet",
        repo: "handy-computer/parakeet-ultra-gguf", state: "a1539be1b849ea7463b88343e5277b373d0c4ea9", file: "parakeet-ultra-Q4_K_M.gguf",
        bytes: 486_280_096, sum: "c69b7a5f9071a7afd8a1818ef7ae542c386c4b01ed0cac380c19a99947646bf9",
        pace: Pace::Quick, takes_words: false,
        hears: &[("en", 4), ("cs", 11), ("da", 16), ("de", 5), ("es", 3), ("fi", 11), ("fr", 5), ("hu", 13), ("it", 2), ("nl", 7), ("pl", 6), ("pt", 4), ("ro", 10), ("ru", 6), ("sv", 13), ("uk", 6)],
    },
    // Apache License 2.0.
    Model {
        id: "qwen", name: "Qwen3-ASR 0.6B",
        repo: "handy-computer/Qwen3-ASR-0.6B-gguf", state: "7e7c69a577fa2725dfedbe34b5e999336e30a19b", file: "Qwen3-ASR-0.6B-Q6_K.gguf",
        bytes: 690_417_824, sum: "3b051f108f03c0c91bbe1a3b2c1ee15e3ed51e4caec2a48751b01f2a21441cc3",
        pace: Pace::Fair, takes_words: true,
        hears: &[("en", 4), ("id", 8), ("ar", 25), ("de", 7), ("es", 5), ("fr", 8), ("hi", 13), ("it", 5), ("ja", 9), ("ko", 6), ("ms", 17), ("nl", 14), ("pl", 25), ("pt", 7), ("ru", 10), ("th", 9), ("tr", 17), ("vi", 9), ("zh", 8)],
    },
    // Apache License 2.0.
    Model {
        id: "qwen-large", name: "Qwen3-ASR 1.7B",
        repo: "handy-computer/Qwen3-ASR-1.7B-gguf", state: "0e0a596e3959c3f3f2ab7d443a5b6f0f4a4bba6f", file: "Qwen3-ASR-1.7B-Q4_K_M.gguf",
        bytes: 1_319_830_496, sum: "b7afe3674f653fa84f712ed2440353c6e7cf7f93697fef76b05a26538b24844e",
        pace: Pace::Slow, takes_words: true,
        hears: &[("en", 3), ("id", 5), ("ar", 15), ("cs", 23), ("da", 21), ("de", 4), ("el", 29), ("es", 3), ("fa", 28), ("fi", 25), ("fil", 24), ("fr", 5), ("hi", 8), ("it", 3), ("ja", 5), ("ko", 5), ("ms", 10), ("nl", 7), ("pl", 12), ("pt", 4), ("ro", 20), ("ru", 6), ("sv", 20), ("th", 7), ("tr", 9), ("vi", 6), ("zh", 7)],
    },
    // Apache License 2.0.
    Model {
        id: "cohere", name: "Cohere Transcribe",
        repo: "handy-computer/cohere-transcribe-2.0-gguf", state: "c5ee570b152bafdede71a08da15a10526d889209", file: "cohere-transcribe-2.0-Q4_K_M.gguf",
        bytes: 1_404_711_296, sum: "27ce7f9d9a69bf00353e8d69a17a4a79f070fad993a3e836ab76514589da8890",
        pace: Pace::Fair, takes_words: false,
        hears: &[("en", 3), ("ar", 9), ("de", 3), ("el", 5), ("es", 3), ("fr", 4), ("it", 2), ("ja", 3), ("ko", 4), ("nl", 4), ("pl", 4), ("pt", 4), ("vi", 4), ("zh", 8)],
    },
];

pub fn model(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.id == id)
}

/// What can be chosen for a locale such as `id-ID`.
pub fn models_for(locale: &str) -> impl Iterator<Item = &'static Model> + '_ {
    MODELS.iter().filter(|m| m.right(locale).is_some())
}

/// Everything that can be heard here, as locales.
pub fn locales() -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for (code, _) in MODELS.iter().flat_map(|m| m.hears) {
        let these = match *code {
            "zh" => vec!["zh-CN".to_string(), "zh-TW".into()],
            code => crate::lang::find(code)
                .map(|l| l.locale.clone())
                .into_iter()
                .collect(),
        };
        for l in these {
            if !all.contains(&l) {
                all.push(l);
            }
        }
    }
    all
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
    fn there_is_something_to_choose() {
        let ids = |l: &str| models_for(l).map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(ids("id-ID"), ["whisper-small", "qwen", "qwen-large"]);
        assert_eq!(ids("en-US").len(), MODELS.len());
        assert_eq!(ids("ca"), ["whisper-base", "whisper-small"]);
        assert!(ids("bn-BD").is_empty() && ids("").is_empty());
        assert_eq!(model("qwen").unwrap().right("id-ID"), Some(92));
        assert_eq!(model("qwen").unwrap().right("ca-ES"), None);
        let mut last = 0;
        for m in MODELS {
            assert!(m.bytes > last, "{} is not in order", m.id);
            last = m.bytes;
            assert!(m.sum.len() == 64 && m.state.len() == 40 && m.url().ends_with(m.file));
            for (l, _) in m.hears {
                assert!(crate::lang::find(l).is_some(), "{l} is not one of ours");
            }
        }
        let all = locales();
        assert!(all.contains(&"id-ID".into()) && all.contains(&"zh-TW".into()));
        assert!(!all.contains(&"bn-BD".into()));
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

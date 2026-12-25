//! Joki's brain: actions, policy, provider protocol, and the agent loop. Deliberately free of macOS
//! code and networking so it can be tested anywhere.

mod agency;
mod agent;
pub mod aim;
mod apps;
mod audio;
pub mod cli;
pub mod cost;
mod diary;
mod dodge;
pub mod draw;
mod echo;
mod frame;
pub mod gesture;
pub mod hearing;
mod history;
mod instant;
mod lang;
pub mod lessons;
pub mod media;
pub mod paper;
mod picture;
mod policy;
pub mod recall;
mod recipe;
pub mod reflex;
mod repair;
mod script;
mod settings;
mod skills;
mod system;
pub mod table;
mod thread;
mod tongues;
mod turn;
mod types;
mod voice;
mod wire;
pub mod words;

pub use agency::{main_key, Agency, Film};
pub use agent::{
    is_heavy, look, run, Answer, Crew, Desk, Desktop, Effect, HeadStart, Memory, Model, Outcome,
    Place, Plan, Prompt, Slip, Ui, Unfinished, Wide,
};
pub use apps::{find_app, readable, similar};
pub use audio::{loudness, Recorder, Shrink};
pub use diary::Diary;
pub use echo::{Echo, Sound};
pub use frame::{span, spot, Frame};
pub use history::{Run, Step};
pub use instant::instant;
pub use lang::{fill, find as find_language, language, speak, t, Language, LANGUAGES};
pub use picture::{sightings, tag, Lull, Picture};
pub use policy::{
    is_bye, is_chatter, is_no, is_stop, is_yes, normalize_keys, Policy, Verdict, ALWAYS_BLOCKED,
};
pub use recipe::{plain, Book, NoBook, Recipe};
pub use script::{danger, openly, tongue, Danger, Tongue};
pub use settings::{Engine, Mode, Pace, Part, Settings, Wire, PROVIDERS};
pub use system::{app_id, for_others, run_on, system, System};
pub use thread::{Reply, Thread};
pub use tongues::{best_voice, built_in_locale, hears, speaks, Hears};
pub use turn::{cuts_in, dangling, mirrors, split, strip_own, tidy, Rhythm, Utterance};
pub use types::{
    Action, Around, Cancel, Element, Focus, Observation, Pointed, Press, Sight, Window,
};
pub use voice::{Gate, Hark, STILL};
pub use wire::{
    brain_request, brain_request_in, chat_request, chat_text, ear_request, models_request, next_voice, parse_actions,
    parse_models, parse_transcript, parse_voices, salvage, voice_data, voice_request,
    voices_request, Body, Live, LiveMessage, LiveText, Request, Stream,
};

/// The number of characters in all the text of a request. Images are not counted.
pub fn text_size(v: &serde_json::Value) -> usize {
    use serde_json::Value;
    match v {
        Value::String(s) if s.len() > 20_000 && !s.contains(' ') => 6000,
        Value::String(s) => s.len(),
        Value::Array(l) => l.iter().map(text_size).sum(),
        Value::Object(o) => o.iter().map(|(k, v)| k.len() + text_size(v)).sum(),
        _ => 1,
    }
}

/// The duration of a single-channel 16-bit WAV recording.
pub fn wav_seconds(wav: &[u8]) -> f64 {
    let rate = wav.get(24..28).and_then(|b| b.try_into().ok());
    let rate = rate.map_or(16_000, u32::from_le_bytes).max(1);
    wav.len().saturating_sub(44) as f64 / 2.0 / f64::from(rate)
}

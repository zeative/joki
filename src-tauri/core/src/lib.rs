//! Otak Joki: aksi, policy, protokol provider, dan agent loop.
//! Sengaja bebas dari kode macOS dan jaringan supaya bisa dites di mana saja.

mod agency;
mod agent;
pub mod aim;
mod apps;
mod audio;
pub mod cost;
mod diary;
mod dodge;
pub mod draw;
mod echo;
pub mod gesture;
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
pub mod table;
mod turn;
mod types;
mod voice;
mod wire;

pub use agency::{main_key, Agency, Film};
pub use agent::{
    is_heavy, look, run, Answer, Crew, Desk, Desktop, Effect, HeadStart, Memory, Model, Outcome,
    Plan, Prompt, Slip, Ui, Unfinished,
};
pub use apps::{find_app, readable, similar};
pub use audio::{loudness, Recorder, Shrink};
pub use diary::Diary;
pub use echo::{Echo, Sound};
pub use history::{Run, Step};
pub use instant::instant;
pub use lang::{is_english, speak, t};
pub use picture::{sightings, tag, Lull, Picture};
pub use policy::{
    is_bye, is_chatter, is_no, is_stop, is_yes, normalize_keys, Policy, Verdict, ALWAYS_BLOCKED,
};
pub use recipe::{plain, Book, NoBook, Recipe};
pub use script::{danger, openly, tongue, Danger, Tongue};
pub use settings::{Engine, Mode, Pace, Part, Settings, Wire, PROVIDERS};
pub use turn::{cuts_in, dangling, mirrors, split, strip_own, tidy, Rhythm, Utterance};
pub use types::{Action, Around, Cancel, Element, Focus, Observation, Pointed, Press, Window};
pub use voice::{Gate, Hark, STILL};
pub use wire::{
    brain_request, chat_request, chat_text, ear_request, models_request, parse_actions,
    parse_models, parse_transcript, parse_voices, salvage, voice_request, voices_request, Body,
    Live, LiveMessage, LiveText, Request, Stream,
};

/// Banyaknya huruf di semua teks sebuah permintaan. Gambar nggak ikut dihitung.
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

/// Lama rekaman WAV satu saluran 16 bit.
pub fn wav_seconds(wav: &[u8]) -> f64 {
    let rate = wav.get(24..28).and_then(|b| b.try_into().ok());
    let rate = rate.map_or(16_000, u32::from_le_bytes).max(1);
    wav.len().saturating_sub(44) as f64 / 2.0 / f64::from(rate)
}

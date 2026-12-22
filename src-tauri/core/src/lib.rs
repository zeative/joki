//! Otak Joki: aksi, policy, protokol provider, dan agent loop.
//! Sengaja bebas dari kode macOS dan jaringan supaya bisa dites di mana saja.

mod agent;
mod apps;
mod audio;
mod echo;
pub mod gesture;
mod history;
mod instant;
mod lang;
pub mod paper;
mod picture;
mod policy;
mod recipe;
mod repair;
mod script;
mod settings;
mod skills;
pub mod table;
mod turn;
mod types;
mod voice;
mod wire;

pub use agent::{
    is_heavy, look, run, Answer, Crew, Desk, Desktop, Effect, HeadStart, Memory, Model, Outcome,
    Plan, Prompt, Slip, Ui, Unfinished,
};
pub use apps::{find_app, readable, similar};
pub use audio::{loudness, Recorder, Shrink};
pub use echo::{Echo, Sound};
pub use history::{Run, Step};
pub use instant::instant;
pub use lang::{is_english, speak, t};
pub use picture::{tag, Picture};
pub use policy::{
    is_bye, is_chatter, is_no, is_stop, is_yes, normalize_keys, Policy, Verdict, ALWAYS_BLOCKED,
};
pub use recipe::{plain, Book, NoBook, Recipe};
pub use script::{danger, tongue, Danger, Tongue};
pub use settings::{Engine, Mode, Pace, Part, Settings, Wire, PROVIDERS};
pub use turn::{cuts_in, dangling, mirrors, split, strip_own, tidy, Rhythm, Utterance};
pub use types::{Action, Around, Cancel, Element, Focus, Observation, Pointed, Press, Window};
pub use voice::{Gate, Hark, STILL};
pub use wire::{
    brain_request, ear_request, models_request, parse_actions, parse_models, parse_transcript,
    parse_voices, salvage, voice_request, voices_request, Body, Live, LiveMessage, LiveText,
    Request, Stream,
};

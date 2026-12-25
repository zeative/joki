//! User settings and the list of providers. The API key is deliberately not here, it belongs in the
//! Keychain.

use crate::cli::Cli;
use crate::lang::{find, t};
use crate::policy::host;
use crate::system::{system as here, System};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Ear,
    Brain,
    Voice,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Part::Ear => "ear",
            Part::Brain => "brain",
            Part::Voice => "voice",
        }
    }
}

/// The format of the conversation with the server.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wire {
    /// Built into the system itself, without HTTP.
    System,
    /// Chat Completions.
    Chat,
    /// Ollama's native path. Those that imitate OpenAI cannot set the context length.
    Ollama,
    /// OpenAI Responses. The newest OpenAI models can only use tools through this.
    Responses,
    /// Anthropic Messages.
    Messages,
    /// OpenAI-format transcription.
    Transcribe,
    Deepgram,
    /// OpenAI-format speech.
    Speech,
    ElevenLabs,
    /// ElevenLabs transcription.
    Scribe,
    Piper,
    /// An app the user is already signed in to, without HTTP and without a key.
    Cli(Cli),
}

impl Wire {
    /// There is no server to send a key to.
    pub fn keyless(self) -> bool {
        matches!(self, Wire::System | Wire::Cli(_))
    }
}

pub struct Provider {
    /// The model can see images.
    pub vision: bool,
    pub part: Part,
    pub id: &'static str,
    pub name: &'static str,
    pub wire: Wire,
    pub base: &'static str,
    /// The address may be changed by the user: local servers and other providers.
    pub own_url: bool,
    pub needs_key: bool,
    pub model: &'static str,
    pub voice: &'static str,
}

const fn hosted(
    part: Part,
    id: &'static str,
    name: &'static str,
    wire: Wire,
    base: &'static str,
    model: &'static str,
    voice: &'static str,
) -> Provider {
    Provider {
        vision: true,
        part,
        id,
        name,
        wire,
        base,
        own_url: false,
        needs_key: true,
        model,
        voice,
    }
}

const fn own(
    part: Part,
    id: &'static str,
    name: &'static str,
    wire: Wire,
    base: &'static str,
) -> Provider {
    Provider {
        vision: true,
        part,
        id,
        name,
        wire,
        base,
        own_url: true,
        needs_key: false,
        model: "",
        voice: "",
    }
}

const fn system(part: Part) -> Provider {
    Provider {
        vision: true,
        part,
        id: "system",
        name: "System",
        wire: Wire::System,
        base: "",
        own_url: false,
        needs_key: false,
        model: "",
        voice: "",
    }
}

/// Needs no key: the user is already signed in there. The address is the path to the app, and is
/// usually left empty because Joki finds it.
const fn signed_in(cli: Cli) -> Provider {
    own(Part::Brain, cli.id(), cli.name(), Wire::Cli(cli), "")
}

/// A text-only model, but very fast.
const fn blind(p: Provider) -> Provider {
    Provider { vision: false, ..p }
}

const OPENAI: &str = "https://api.openai.com/v1";

pub const PROVIDERS: &[Provider] = &[
    system(Part::Ear),
    own(
        Part::Ear,
        "whisper",
        "Whisper",
        Wire::Transcribe,
        "http://localhost:8080/v1",
    ),
    hosted(
        Part::Ear,
        "deepgram",
        "Deepgram",
        Wire::Deepgram,
        "https://api.deepgram.com/v1",
        "nova-3",
        "",
    ),
    hosted(
        Part::Ear,
        "openai",
        "OpenAI",
        Wire::Transcribe,
        OPENAI,
        "gpt-transcribe",
        "",
    ),
    hosted(
        Part::Ear,
        "groq",
        "Groq",
        Wire::Transcribe,
        "https://api.groq.com/openai/v1",
        "whisper-large-v3-turbo",
        "",
    ),
    hosted(
        Part::Ear,
        "elevenlabs",
        "ElevenLabs",
        Wire::Scribe,
        "https://api.elevenlabs.io/v1",
        "scribe_v3_live",
        "",
    ),
    own(Part::Ear, "custom", "Provider lain", Wire::Transcribe, ""),
    signed_in(Cli::ClaudeCode),
    signed_in(Cli::Codex),
    signed_in(Cli::OpenCode),
    own(
        Part::Brain,
        "ollama",
        "Ollama",
        Wire::Ollama,
        "http://localhost:11434/v1",
    ),
    own(
        Part::Brain,
        "lmstudio",
        "LM Studio",
        Wire::Chat,
        "http://localhost:1234/v1",
    ),
    hosted(
        Part::Brain,
        "anthropic",
        "Claude",
        Wire::Messages,
        "https://api.anthropic.com/v1",
        "claude-opus-5-5",
        "",
    ),
    hosted(
        Part::Brain,
        "openai",
        "OpenAI",
        Wire::Responses,
        OPENAI,
        "gpt-6.1-terra",
        "",
    ),
    blind(hosted(
        Part::Brain,
        "cerebras",
        "Cerebras",
        Wire::Chat,
        "https://api.cerebras.ai/v1",
        "gpt-oss-120b",
        "",
    )),
    blind(hosted(
        Part::Brain,
        "groq",
        "Groq",
        Wire::Chat,
        "https://api.groq.com/openai/v1",
        "openai/gpt-oss-120b",
        "",
    )),
    hosted(
        Part::Brain,
        "gemini",
        "Gemini",
        Wire::Chat,
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "",
        "",
    ),
    hosted(
        Part::Brain,
        "openrouter",
        "OpenRouter",
        Wire::Chat,
        "https://openrouter.ai/api/v1",
        "",
        "",
    ),
    own(Part::Brain, "custom", "Provider lain", Wire::Chat, ""),
    system(Part::Voice),
    // Piper's default port 5000 conflicts with AirPlay Receiver on macOS.
    own(
        Part::Voice,
        "piper",
        "Piper",
        Wire::Piper,
        "http://localhost:5005",
    ),
    hosted(
        Part::Voice,
        "elevenlabs",
        "ElevenLabs",
        Wire::ElevenLabs,
        "https://api.elevenlabs.io/v1",
        "eleven_flash_v2_5",
        "JBFqnCBsd6RMkjVDRZzb",
    ),
    hosted(
        Part::Voice,
        "openai",
        "OpenAI",
        Wire::Speech,
        OPENAI,
        "gpt-4o-mini-tts",
        "alloy",
    ),
    own(Part::Voice, "custom", "Provider lain", Wire::Speech, ""),
];

/// What the user filled in for one provider. Empty means use the default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub url: String,
    pub model: String,
    pub voice: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub provider: String,
    pub options: BTreeMap<String, Options>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    Slow,
    Normal,
    Fast,
}

/// How often Joki asks for permission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Every action that changes something.
    Manual,
    /// Only serious ones, and those the user did not ask for.
    #[default]
    Auto,
    /// Never.
    Full,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub a: String,
    pub b: String,
    pub ink: String,
    pub pattern: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ear: Choice,
    pub brain: Choice,
    pub voice: Choice,
    /// The language of the interface, a code from `src/languages.json`.
    pub language: String,
    /// Install a new version by itself while Joki is idle.
    pub auto_update: bool,
    /// The language that is listened for: `id-ID`, `sk`, or `auto`.
    pub locale: String,
    pub speed: f32,
    /// Joki speaks. If not, the answer is only shown in the island.
    pub speak: bool,
    pub shortcut: String,
    /// Mute the microphone without closing the conversation.
    pub mute_shortcut: String,
    /// The microphone stays on after a task finishes, until the user is quiet for a while.
    pub stay: bool,
    pub mode: Mode,
    pub ask_send: bool,
    pub ask_delete: bool,
    pub ask_share: bool,
    pub blocked: Vec<String>,
    /// Zero means no limit.
    pub max_steps: usize,
    pub keep_history: bool,
    /// Evaluate every task that did not go smoothly, and save the lesson.
    pub learn: bool,

    pub look: Look,
    pub big_island: bool,
    /// Floats below the menu bar, not attached to the top edge of the screen.
    pub float_island: bool,
    pub pace: Pace,
    pub sounds: bool,
    /// Has gone through the first introduction.
    pub onboarded: bool,
    /// Fixes to old settings that have already been run.
    pub repaired: u32,
}

impl Default for Settings {
    fn default() -> Self {
        let choice = |p: &str| Choice {
            provider: p.into(),
            ..Default::default()
        };
        Self {
            // Where the system hears nothing, a model of Joki's own does.
            ear: choice("system"),
            brain: choice("anthropic"),
            voice: choice(match here().talks() {
                true => "system",
                false => "elevenlabs",
            }),
            language: "en".into(),
            auto_update: true,
            locale: "en-US".into(),
            speed: 1.0,
            speak: true,
            shortcut: here().shortcuts().0.into(),
            mute_shortcut: here().shortcuts().1.into(),
            stay: true,
            mode: Mode::Auto,
            ask_send: true,
            ask_delete: true,
            ask_share: true,
            blocked: vec![],
            max_steps: 0,
            keep_history: true,
            learn: true,

            look: Look {
                a: "#ffc93c".into(),
                b: "#2f5bff".into(),
                ink: "#000".into(),
                pattern: "garis".into(),
            },
            big_island: false,
            float_island: false,
            pace: Pace::Fast,
            sounds: true,
            onboarded: false,
            repaired: 0,
        }
    }
}

/// A provider that is ready to be called.
#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub vision: bool,
    pub id: &'static str,
    pub name: &'static str,
    pub wire: Wire,
    pub base: String,
    pub model: String,
    pub voice: String,
    pub needs_key: bool,
}

impl Engine {
    /// The audio is streamed directly, and the text appears while the user speaks.
    pub fn live(&self) -> bool {
        match self.wire {
            Wire::Deepgram => true,
            Wire::Scribe => self.model.contains("realtime") || self.model.contains("live"),
            _ => false,
        }
    }

    /// Its model points at a picture in pixels. The others count from 0 to 1000.
    pub fn counts_pixels(&self) -> bool {
        let own = matches!(self.wire, Wire::Messages | Wire::Responses)
            || matches!(self.wire, Wire::Cli(c) if c != Cli::OpenCode);
        let model = self.model.to_lowercase();
        own || ["claude", "gpt-", "sonnet", "opus", "haiku"].iter().any(|n| model.contains(n))
    }

    /// The whole task can be one conversation. Small models, and servers that count every word that is
    /// read, get each step on its own.
    pub fn remembers(&self) -> bool {
        match self.wire {
            Wire::Messages | Wire::Responses | Wire::Cli(_) => true,
            Wire::Chat => ["openrouter", "gemini"].contains(&self.id),
            _ => false,
        }
    }

    /// Can only call one tool per reply.
    pub fn one_call(&self) -> bool {
        self.id == "groq" && self.model.contains("gpt-oss")
            || ["ollama", "lmstudio"].contains(&self.id)
    }

    /// The key is stored per server address, so it cannot be sent to a new address.
    pub fn key_id(&self) -> String {
        let end = self.base.find("://").map_or(0, |i| i + 3);
        let len = self.base[end..].find('/').unwrap_or(self.base.len() - end);
        self.base[..end + len].to_lowercase()
    }
}

impl Settings {
    /// For somebody new: in the main language of the computer. `heard`: its languages.
    pub fn new(heard: &[String]) -> Self {
        let main = heard.first().and_then(|l| find(l));
        Self {
            language: main.map_or("en".into(), |l| l.code.clone()),
            ..Self::default()
        }
    }

    /// Fix settings from an old version, once only. `heard`: the languages used on this Mac, the
    /// main one first. `true` if anything changed.
    pub fn repair(&mut self, heard: &[String]) -> bool {
        let old = std::mem::replace(&mut self.repaired, 4);
        if old >= 4 {
            return false;
        }
        // The cursor is now instant from the start. One who deliberately chose slow stays slow.
        if self.pace == Pace::Normal {
            self.pace = Pace::Fast;
        }
        if old >= 3 {
            return true;
        }
        // It used to be limited to tens to hundreds of steps, so long tasks always got stuck
        // midway. Now there is no limit, unless the user sets one again.
        self.max_steps = 0;
        if old >= 1 {
            return true;
        }
        // Changing the display language used to also change the language that was listened for, so
        // speech in Indonesian was read as English.
        let local = |l: &String| {
            let l = l.to_lowercase();
            l.starts_with("id") || l.ends_with("-id") || l.ends_with("_id")
        };
        if self.language == "id" || heard.iter().any(local) {
            self.locale = "id-ID".into();
        } else if self.locale == "en-US" {
            let main = heard.first().and_then(|l| find(l));
            self.locale = main.map_or("auto".into(), |l| l.locale.clone());
        }
        // The one that was chosen before because it was the fastest now has a more accurate
        // replacement.
        if let Some(o) = self.ear.options.get_mut("elevenlabs") {
            if o.model == "scribe_v2_realtime" {
                o.model.clear();
            }
        }
        true
    }

    pub fn choice(&self, part: Part) -> &Choice {
        match part {
            Part::Ear => &self.ear,
            Part::Brain => &self.brain,
            Part::Voice => &self.voice,
        }
    }

    pub fn current(&self, part: Part) -> Result<Engine, String> {
        self.engine(part, &self.choice(part).provider)
    }

    pub fn engine(&self, part: Part, id: &str) -> Result<Engine, String> {
        let p = PROVIDERS
            .iter()
            .find(|p| p.part == part && p.id == id)
            .ok_or(t("Provider ini nggak dikenal.", "Unknown provider."))?;
        let o = self
            .choice(part)
            .options
            .get(id)
            .cloned()
            .unwrap_or_default();
        let or = |mine: String, default: &str| match mine.trim() {
            "" => default.to_string(),
            s => s.to_string(),
        };
        let base = if p.own_url {
            or(o.url, p.base)
        } else {
            p.base.into()
        };
        if !p.wire.keyless() {
            check_url(&base).map_err(|e| format!("{}: {e}", p.name))?;
        }
        Ok(Engine {
            vision: p.vision,
            id: p.id,
            name: p.name,
            wire: p.wire,
            base: base.trim_end_matches('/').into(),
            model: or(o.model, p.model),
            voice: or(
                o.voice,
                match p.wire {
                    // Elsewhere the voice that the user picked in the system is used.
                    Wire::System if here() != System::Mac => "",
                    Wire::System if part == Part::Voice => match self.language.as_str() {
                        "id" => "Damayanti",
                        "en" => "Samantha",
                        // The best one for that language.
                        _ => "",
                    },
                    _ => p.voice,
                },
            ),
            needs_key: p.needs_key,
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        for (part, choice) in [
            (Part::Ear, &self.ear),
            (Part::Brain, &self.brain),
            (Part::Voice, &self.voice),
        ] {
            for id in choice
                .options
                .iter()
                .filter(|(_, o)| !o.url.trim().is_empty())
            {
                self.engine(part, id.0)?;
            }
        }

        if !(0.5..=2.0).contains(&self.speed) {
            return Err(t(
                "Kecepatan ngomong di luar batas.",
                "Voice speed is out of range.",
            )
            .into());
        }
        Ok(())
    }
}

/// Must be https, except for a server on the user's own computer.
pub fn check_url(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err(t("server URL belum diisi.", "the server URL is missing.").into());
    }
    let Some(h) = host(url).filter(|_| !url.contains(['@', '?', '#', ' '])) else {
        return Err(t("server URL nggak valid.", "the server URL is not valid.").into());
    };
    let local = h == "localhost" || h == "127.0.0.1";
    if url.starts_with("https://") || (local && url.starts_with("http://")) {
        Ok(())
    } else {
        Err(here().own_computer().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        for u in [
            "https://a.id/v1",
            "http://localhost:11434/v1",
            "http://127.0.0.1:80",
        ] {
            assert!(check_url(u).is_ok(), "{u}");
        }
        for u in [
            "",
            "a.id",
            "http://a.id",
            "http://localhost:1@evil.com/v1",
            "http://localhost.evil.com",
            "https://a.id/?x=",
        ] {
            assert!(check_url(u).is_err(), "{u}");
        }
    }

    #[test]
    fn every_default_provider_resolves() {
        let s = Settings::default();
        for p in PROVIDERS.iter().filter(|p| p.id != "custom") {
            assert!(s.engine(p.part, p.id).is_ok(), "{}", p.id);
        }
        assert!(s.engine(Part::Brain, "custom").is_err());
        assert!(s.validate().is_ok());
    }

    #[test]
    fn keys_belong_to_a_server() {
        let mut s = Settings::default();
        let key = |s: &Settings, p, id| s.engine(p, id).unwrap().key_id();
        assert_eq!(key(&s, Part::Ear, "groq"), key(&s, Part::Brain, "groq"));
        for id in ["openai", "elevenlabs"] {
            assert_eq!(key(&s, Part::Ear, id), key(&s, Part::Voice, id));
        }
        let mut at = |url: &str| {
            s.brain.options.insert(
                "custom".into(),
                Options {
                    url: url.into(),
                    ..Default::default()
                },
            );
            key(&s, Part::Brain, "custom")
        };
        assert_eq!(at("https://satu.id/v1/"), "https://satu.id");
        assert_ne!(at("https://satu.id/v1"), at("https://dua.id/v1"));
    }

    #[test]
    fn hosted_address_cannot_be_overridden() {
        let mut s = Settings::default();
        s.brain.options.insert(
            "anthropic".into(),
            Options {
                url: "https://evil.com".into(),
                ..Default::default()
            },
        );
        assert_eq!(
            s.current(Part::Brain).unwrap().base,
            "https://api.anthropic.com/v1"
        );
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"max_steps": 9}"#).unwrap();
        assert_eq!((s.max_steps, s.brain.provider.as_str()), (9, "anthropic"));
    }
}

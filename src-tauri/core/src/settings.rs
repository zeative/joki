//! Pengaturan user dan daftar provider. API key sengaja nggak ada di sini, tempatnya di Keychain.

use crate::lang::t;
use crate::policy::host;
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

/// Format percakapan dengan server.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wire {
    /// Bawaan macOS, tanpa HTTP.
    System,
    /// Chat Completions.
    Chat,
    /// Jalur asli Ollama. Yang meniru OpenAI nggak bisa ngatur panjang konteksnya.
    Ollama,
    /// OpenAI Responses. Model OpenAI terbaru cuma bisa pakai tool lewat sini.
    Responses,
    /// Anthropic Messages.
    Messages,
    /// Transkripsi format OpenAI.
    Transcribe,
    Deepgram,
    /// Suara format OpenAI.
    Speech,
    ElevenLabs,
    /// Transkripsi ElevenLabs.
    Scribe,
    Piper,
}

pub struct Provider {
    /// Modelnya bisa lihat gambar.
    pub vision: bool,
    pub part: Part,
    pub id: &'static str,
    pub name: &'static str,
    pub wire: Wire,
    pub base: &'static str,
    /// Alamatnya boleh diganti user: server lokal dan provider lain.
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

const fn system(part: Part, voice: &'static str) -> Provider {
    Provider {
        vision: true,
        part,
        id: "system",
        name: "Bawaan macOS",
        wire: Wire::System,
        base: "",
        own_url: false,
        needs_key: false,
        model: "",
        voice,
    }
}

/// Model teks saja, tapi sangat cepat.
const fn blind(p: Provider) -> Provider {
    Provider { vision: false, ..p }
}

const OPENAI: &str = "https://api.openai.com/v1";

pub const PROVIDERS: &[Provider] = &[
    system(Part::Ear, ""),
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
    system(Part::Voice, "Damayanti"),
    // Port 5000 bawaan Piper bentrok dengan AirPlay Receiver di macOS.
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

/// Yang diisi user buat satu provider. Kosong berarti pakai bawaannya.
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

/// Seberapa sering Joki minta izin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Tiap aksi yang mengubah sesuatu.
    Manual,
    /// Cuma yang serius, dan yang nggak disuruh user.
    #[default]
    Auto,
    /// Nggak pernah.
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
    /// Bahasa Joki ke user: `id` atau `en`.
    pub language: String,
    /// Pasang versi baru sendiri waktu Joki lagi nganggur.
    pub auto_update: bool,
    /// `id-ID`, `en-US`, atau `auto` buat bahasa campur.
    pub locale: String,
    pub speed: f32,
    /// Joki ngomong. Kalau nggak, jawabannya cuma tampil di island.
    pub speak: bool,
    pub shortcut: String,
    /// Bisukan mikrofon tanpa menutup obrolannya.
    pub mute_shortcut: String,
    /// Mikrofon tetap nyala setelah tugas beres, sampai user diam agak lama.
    pub stay: bool,
    pub mode: Mode,
    pub ask_send: bool,
    pub ask_delete: bool,
    pub ask_share: bool,
    pub blocked: Vec<String>,
    /// Nol berarti tanpa batas.
    pub max_steps: usize,
    pub keep_history: bool,
    /// Evaluasi tiap tugas yang nggak mulus, dan simpan pelajarannya.
    pub learn: bool,

    pub look: Look,
    pub big_island: bool,
    /// Melayang di bawah menu bar, bukan nempel di pinggir atas layar.
    pub float_island: bool,
    pub pace: Pace,
    pub sounds: bool,
    /// Sudah lewat perkenalan pertama.
    pub onboarded: bool,
    /// Perbaikan setelan lama yang sudah dijalankan.
    pub repaired: u32,
}

impl Default for Settings {
    fn default() -> Self {
        let choice = |p: &str| Choice {
            provider: p.into(),
            ..Default::default()
        };
        Self {
            ear: choice("system"),
            brain: choice("anthropic"),
            voice: choice("system"),
            language: "en".into(),
            auto_update: true,
            locale: "en-US".into(),
            speed: 1.0,
            speak: true,
            shortcut: "Alt+Space".into(),
            mute_shortcut: "Alt+Shift+Space".into(),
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

/// Provider yang siap dipanggil.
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
    /// Suaranya dialirin langsung, teksnya muncul sambil user ngomong.
    pub fn live(&self) -> bool {
        match self.wire {
            Wire::Deepgram => true,
            Wire::Scribe => self.model.contains("realtime") || self.model.contains("live"),
            _ => false,
        }
    }

    /// Cuma bisa manggil satu tool per balasan.
    pub fn one_call(&self) -> bool {
        self.id == "groq" && self.model.contains("gpt-oss")
            || ["ollama", "lmstudio"].contains(&self.id)
    }

    /// Key disimpan per alamat server, jadi nggak mungkin ikut terkirim ke alamat baru.
    pub fn key_id(&self) -> String {
        let end = self.base.find("://").map_or(0, |i| i + 3);
        let len = self.base[end..].find('/').unwrap_or(self.base.len() - end);
        self.base[..end + len].to_lowercase()
    }
}

impl Settings {
    /// Betulkan setelan dari versi lama, sekali saja. `heard`: bahasa yang dipakai di Mac ini,
    /// yang utama di depan. `true` kalau ada yang berubah.
    pub fn repair(&mut self, heard: &[String]) -> bool {
        let old = std::mem::replace(&mut self.repaired, 4);
        if old >= 4 {
            return false;
        }
        // Kursornya sekarang instan dari awal. Yang sengaja memilih pelan tetap pelan.
        if self.pace == Pace::Normal {
            self.pace = Pace::Fast;
        }
        if old >= 3 {
            return true;
        }
        // Dulu dibatasi puluhan sampai ratusan langkah, jadi tugas panjang selalu mentok di tengah.
        // Sekarang tanpa batas, kecuali user memang mengisinya lagi.
        self.max_steps = 0;
        if old >= 1 {
            return true;
        }
        // Dulu ganti bahasa tampilan ikut ngganti bahasa yang didengerin, jadi omongan Indonesia
        // dibaca sebagai Inggris.
        let local = |l: &String| {
            let l = l.to_lowercase();
            l.starts_with("id") || l.ends_with("-id") || l.ends_with("_id")
        };
        if self.language == "id" || heard.iter().any(local) {
            self.locale = "id-ID".into();
        } else if self.locale == "en-US" && !heard.first().is_some_and(|l| l.starts_with("en")) {
            self.locale = "auto".into();
        }
        // Yang dulu dipilih karena paling cepat, sekarang ada gantinya yang lebih akurat.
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
        if p.wire != Wire::System {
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
                    Wire::System if part == Part::Voice && self.language == "en" => "Samantha",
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

/// Harus https, kecuali server di laptop sendiri.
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
        Err(t(
            "server URL harus https, kecuali yang di laptop sendiri.",
            "the server URL must use https unless it is on this Mac.",
        )
        .into())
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

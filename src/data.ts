import type { Options, Part, Pattern, Settings, State } from "./api";

export const PATTERNS: [Pattern, string][] = [
  ["garis", "Garis"],
  ["ban", "Ban"],
  ["belah", "Belah"],
  ["wajik", "Wajik"],
  ["selempang", "Selempang"],
];

/** `ink` = warna teks yang kebaca di atas `a`. */
export const COLORS = [
  { name: "Kuning biru", a: "#ffc93c", b: "#2f5bff", ink: "#000" },
  { name: "Pink marun", a: "#ff9ccb", b: "#a3153f", ink: "#000" },
  { name: "Putih hijau", a: "#ffffff", b: "#128a4b", ink: "#000" },
  { name: "Oranye ungu", a: "#ff8a3d", b: "#6b3fd4", ink: "#000" },
  { name: "Langit merah", a: "#9ad8ff", b: "#e0312a", ink: "#000" },
];

export const PARTS: { id: Part; name: string }[] = [
  { id: "ear", name: "Telinga" },
  { id: "brain", name: "Otak" },
  { id: "voice", name: "Suara" },
];

/** Alamat dan format tiap provider ada di `src-tauri/core/src/settings.rs`. */
export type Provider = {
  id: string;
  name: string;
  where: "laptop" | "internet";
  about: string;
  needsKey?: boolean;
  /** Alamat bawaan kalau boleh diganti. String kosong berarti wajib diisi. */
  url?: string;
  model?: string;
  /** Pilihan model kalau daftarnya nggak bisa diambil dari server. */
  models?: [id: string, name: string][];
  voice?: string;
  /** Model tercepat di provider ini. */
  fast?: { model: string; name: string };
  /** Teksnya muncul sambil user ngomong. */
  live?: boolean;
};

export const PROVIDERS: Record<Part, Provider[]> = {
  ear: [
    { id: "system", name: "Bawaan macOS", where: "laptop", live: true, about: "Langsung bisa dipakai. Kalau bahasanya belum didukung di laptop, suaranya diproses di server Apple." },
    { id: "whisper", name: "Whisper", where: "laptop", url: "http://localhost:8080/v1", about: "Jalan penuh di laptop. Nyalain dulu whisper-server dengan --inference-path /v1/audio/transcriptions." },
    { id: "deepgram", name: "Deepgram", where: "internet", needsKey: true, model: "nova-3", live: true, about: "Suara kamu dialirin langsung, teksnya muncul sambil kamu ngomong." },
    { id: "openai", name: "OpenAI", where: "internet", needsKey: true, model: "gpt-transcribe", about: "Pakai API key yang sama dengan Otak dan Suara OpenAI." },
    { id: "groq", name: "Groq", where: "internet", needsKey: true, model: "whisper-large-v3-turbo", about: "Whisper yang dijalankan di server Groq." },
    { id: "elevenlabs", name: "ElevenLabs", where: "internet", needsKey: true, live: true, model: "scribe_v2_realtime", fast: { model: "scribe_v2_realtime", name: "Scribe v2 Realtime" },
      models: [["scribe_v2_realtime", "Scribe v2 Realtime"], ["scribe_v3_live", "Scribe v3 Live"], ["scribe_v2", "Scribe v2, nunggu selesai ngomong"], ["scribe_v3", "Scribe v3, nunggu selesai ngomong"]], about: "Suara kamu dialirin langsung. API key-nya sama dengan Suara ElevenLabs." },
    { id: "custom", name: "Provider lain", where: "internet", url: "", about: "Server apa pun yang mendukung format transkripsi OpenAI." },
  ],
  brain: [
    { id: "ollama", name: "Ollama", where: "laptop", url: "http://localhost:11434/v1", about: "Pilih model yang bisa pakai tool. Lebih bagus lagi kalau bisa lihat gambar." },
    { id: "lmstudio", name: "LM Studio", where: "laptop", url: "http://localhost:1234/v1", about: "Nyalain server lokalnya dulu di LM Studio." },
    { id: "anthropic", name: "Claude", where: "internet", needsKey: true, model: "claude-opus-5-5", fast: { model: "claude-haiku-5-5", name: "Haiku 5.5" }, about: "Bikin API key di Claude Console, terus tempel di sini." },
    { id: "openai", name: "OpenAI", where: "internet", needsKey: true, model: "gpt-6.1-terra", fast: { model: "gpt-6-luna", name: "GPT-6 Luna" }, about: "Pakai API key dari OpenAI Platform." },
    { id: "cerebras", name: "Cerebras", where: "internet", needsKey: true, model: "gpt-oss-120b", about: "Mesin tercepat di daftar ini. Cuma baca teks layar, jadi nggak bisa lihat gambar." },
    { id: "groq", name: "Groq", where: "internet", needsKey: true, model: "openai/gpt-oss-120b", about: "Cepat, dan pakai API key yang sama dengan Telinga Groq. Nggak bisa lihat gambar." },
    { id: "gemini", name: "Gemini", where: "internet", needsKey: true, about: "Pakai API key dari Google AI Studio." },
    { id: "openrouter", name: "OpenRouter", where: "internet", needsKey: true, about: "Satu API key buat banyak model dari berbagai provider." },
    { id: "custom", name: "Provider lain", where: "internet", url: "", about: "Server apa pun yang mendukung format Chat Completions dan tool." },
  ],
  voice: [
    { id: "system", name: "Bawaan macOS", where: "laptop", voice: "Damayanti", about: "Pakai suara yang udah ada di laptop. Suara tambahan bisa di-download lewat System Settings." },
    { id: "piper", name: "Piper", where: "laptop", url: "http://localhost:5005", about: "Ringan dan jalan penuh di laptop. Nyalain server Piper-nya dulu di port 5005." },
    { id: "elevenlabs", name: "ElevenLabs", where: "internet", needsKey: true, voice: "JBFqnCBsd6RMkjVDRZzb", model: "eleven_flash_v2_5", fast: { model: "eleven_flash_v2_5", name: "Flash v2.5" }, about: "Pilih yang cepat atau yang natural, dan bisa pakai suara buatan kamu sendiri.",
      models: [["eleven_flash_v2_5", "Flash v2.5"], ["eleven_v4_turbo", "v4 Turbo, sama cepat dan lebih baru"], ["eleven_v4", "v4, ngutamain kualitas"], ["eleven_multilingual_v2", "Multilingual v2"]] },
    { id: "openai", name: "OpenAI", where: "internet", needsKey: true, model: "gpt-4o-mini-tts", voice: "alloy", about: "Pakai API key yang sama dengan Otak dan Telinga OpenAI." },
    { id: "custom", name: "Provider lain", where: "internet", url: "", about: "Server apa pun yang mendukung format suara OpenAI." },
  ],
};

export const EMPTY: Options = { url: "", model: "", voice: "" };
export const find = (part: Part, id: string) => PROVIDERS[part].find((p) => p.id === id) ?? PROVIDERS[part][0];
export const optionsOf = (s: Settings, part: Part, id: string) => ({ ...EMPTY, ...s[part].options[id] });

/** Yang masih kurang sebelum provider ini bisa dipakai. */
export function missing({ settings, keys }: State, part: Part, id: string): string | null {
  const p = find(part, id);
  const o = optionsOf(settings, part, id);
  if (p.url === "" && !o.url) return "Alamat belum diisi";
  if (p.needsKey && !keys.includes(`${part}.${id}`)) return "API key belum diisi";
  if (part === "brain" && !o.model && !p.model) return "Model belum dipilih";
  return null;
}

export const ACCESS = [
  { id: "accessibility", icon: "panah", need: true, name: "Accessibility", why: "Buat baca isi layar, klik, dan ngetik. Ini tangannya Joki." },
  { id: "microphone", icon: "mikrofon", need: true, name: "Mikrofon", why: "Buat denger perintah kamu. Cuma nyala waktu kamu panggil." },
  { id: "audio", icon: "speaker", need: false, name: "Suara laptop", why: "Biar musik dan video nggak dikira omongan kamu, dan kamu bisa nyela Joki. Butuh macOS 14.2." },
  { id: "speech", icon: "teks", need: false, name: "Speech Recognition", why: "Cuma perlu kalau Telinga pakai bawaan macOS." },
  { id: "screen", icon: "layar", need: false, name: "Screen Recording", why: "Buat motret jendela yang isinya nggak kebaca lewat Accessibility." },
] as const;

export const missingAccess = ({ access, settings }: State) =>
  ACCESS.filter((a) => !access[a.id] && a.id !== "screen" && a.id !== "audio" && (a.id !== "speech" || settings.ear.provider === "system"));

const KEYS: Record<string, string> = { Alt: "Option", Super: "Command", Control: "Control", Shift: "Shift" };
export const keysOf = (shortcut: string) => shortcut.split("+").map((k) => KEYS[k] ?? k.replace(/^(Key|Digit)/, ""));

export const seconds = (ms: number) => {
  const s = Math.round(ms / 1000);
  return s < 60 ? `${s} detik` : `${Math.floor(s / 60)} mnt ${s % 60} dtk`;
};
export const clock = (ms: number) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;

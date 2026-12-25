import { language, t } from "./i18n";
import { here, HERE, SYSTEM } from "./os";
import type { Options, Part, Pattern, Settings, State } from "./api";

export const PATTERNS: [Pattern, string][] = [
  ["garis", t("Garis", "Stripes")],
  ["ban", t("Ban", "Hoops")],
  ["belah", t("Belah", "Halves")],
  ["wajik", t("Wajik", "Diamond")],
  ["selempang", t("Selempang", "Sash")],
];

/** `ink` = the text colour that is readable on top of `a`. */
export const COLORS = [
  { name: t("Kuning biru", "Yellow and blue"), a: "#ffc93c", b: "#2f5bff", ink: "#000" },
  { name: t("Pink marun", "Pink and maroon"), a: "#ff9ccb", b: "#a3153f", ink: "#000" },
  { name: t("Putih hijau", "White and green"), a: "#ffffff", b: "#128a4b", ink: "#000" },
  { name: t("Oranye ungu", "Orange and purple"), a: "#ff8a3d", b: "#6b3fd4", ink: "#000" },
  { name: t("Biru langit merah", "Sky blue and red"), a: "#9ad8ff", b: "#e0312a", ink: "#000" },
];

export const PARTS: { id: Part; name: string }[] = [
  { id: "ear", name: t("Speech to text") },
  { id: "brain", name: t("AI model") },
  { id: "voice", name: t("Voice") },
];

/** The address and format of each provider are in `src-tauri/core/src/settings.rs`. */
export type Provider = {
  id: string;
  name: string;
  /** `login`: an app the user is signed in to, which needs no key. */
  where: "login" | "laptop" | "internet";
  /** What must be enabled first outside Joki. */
  about?: string;
  needsKey?: boolean;
  /** The default address if it may be changed. An empty string means it is required. */
  url?: string;
  model?: string;
  /** Model choices if the list cannot be fetched from the server. */
  models?: [id: string, name: string][];
  voice?: string;
  /** The fastest model at this provider. */
  fast?: { model: string; name: string };
  /** The text appears while the user speaks. */
  live?: boolean;
  /** The picture, if there is no logo with that id. */
  mark?: string;
};

/** What the system itself brings, if it brings anything. */
const VOICE: Provider[] = HERE.voice
  ? [{ id: "system", name: SYSTEM, where: "laptop", voice: here({ id: "Damayanti", en: "Samantha" }[language.code] ?? "", "", "") }]
  : [];
/** The Mac hears by itself. Elsewhere Joki brings a model that does. */
const EAR: Provider = { id: "system", name: here(SYSTEM, t("Offline"), t("Offline")), mark: here(undefined, "offline", "offline"), where: "laptop", live: true };

export const PROVIDERS: Record<Part, Provider[]> = {
  ear: [
    EAR,
    { id: "whisper", name: "Whisper", where: "laptop", url: "http://localhost:8080/v1", about: "whisper-server --inference-path /v1/audio/transcriptions" },
    { id: "deepgram", name: "Deepgram", where: "internet", needsKey: true, model: "nova-3", live: true },
    { id: "openai", name: "OpenAI", where: "internet", needsKey: true, model: "gpt-transcribe" },
    { id: "groq", name: "Groq", where: "internet", needsKey: true, model: "whisper-large-v3-turbo" },
    { id: "elevenlabs", name: "ElevenLabs", where: "internet", needsKey: true, live: true, model: "scribe_v3_live", fast: { model: "scribe_v3_live", name: "Scribe v3 Live" },
      models: [["scribe_v3_live", "Scribe v3 Live"], ["scribe_v2_realtime", "Scribe v2 Realtime"], ["scribe_v2", "Scribe v2"], ["scribe_v3", "Scribe v3"]] },
    { id: "custom", name: t("Custom"), where: "internet", url: "" },
  ],
  brain: [
    { id: "claude-code", name: "Claude Code", where: "login", model: "sonnet", fast: { model: "haiku", name: "Haiku" },
      models: [["sonnet", "Sonnet"], ["opus", "Opus"], ["haiku", "Haiku"], ["fable", "Fable"]] },
    { id: "codex", name: "Codex", where: "login" },
    { id: "opencode", name: "OpenCode", where: "login" },
    { id: "ollama", name: "Ollama", where: "laptop", url: "http://localhost:11434/v1" },
    { id: "lmstudio", name: "LM Studio", where: "laptop", url: "http://localhost:1234/v1", about: t("Nyalain local server di LM Studio", "Start the local server in LM Studio") },
    { id: "anthropic", name: "Claude", where: "internet", needsKey: true, model: "claude-opus-5-5", fast: { model: "claude-haiku-5-5", name: "Haiku 5.5" } },
    { id: "openai", name: "OpenAI", where: "internet", needsKey: true, model: "gpt-6.1-terra", fast: { model: "gpt-6-luna", name: "GPT-6 Luna" } },
    { id: "cerebras", name: "Cerebras", where: "internet", needsKey: true, model: "gpt-oss-120b" },
    { id: "groq", name: "Groq", where: "internet", needsKey: true, model: "openai/gpt-oss-120b" },
    { id: "gemini", name: "Gemini", where: "internet", needsKey: true },
    { id: "openrouter", name: "OpenRouter", where: "internet", needsKey: true },
    { id: "custom", name: t("Custom"), where: "internet", url: "" },
  ],
  voice: [
    ...VOICE,
    { id: "piper", name: "Piper", where: "laptop", url: "http://localhost:5005", about: t("Nyalain server Piper di port 5005", "Start the Piper server on port 5005") },
    { id: "elevenlabs", name: "ElevenLabs", where: "internet", needsKey: true, voice: "JBFqnCBsd6RMkjVDRZzb", model: "eleven_flash_v2_5", fast: { model: "eleven_flash_v2_5", name: "Flash v2.5" },
      models: [["eleven_flash_v2_5", "Flash v2.5"], ["eleven_v4_turbo", "v4 Turbo"], ["eleven_v4", "v4"], ["eleven_multilingual_v2", "Multilingual v2"]] },
    { id: "openai", name: "OpenAI", where: "internet", needsKey: true, model: "gpt-4o-mini-tts", voice: "alloy" },
    { id: "custom", name: t("Custom"), where: "internet", url: "" },
  ],
};

export const EMPTY: Options = { url: "", model: "", voice: "" };
export const find = (part: Part, id: string) => PROVIDERS[part].find((p) => p.id === id) ?? PROVIDERS[part][0];
export const optionsOf = (s: Settings, part: Part, id: string) => ({ ...EMPTY, ...s[part].options[id] });

/** What is still missing before this provider can be used. */
export function missing({ settings, keys, logins, hearing }: State, part: Part, id: string): string | null {
  const p = find(part, id);
  if (part === "ear" && id === "system" && hearing && !hearing.ready) return t("Belum di-download", "Not downloaded");
  if (p.where === "login") {
    const state = logins[id]?.state;
    if (state === "missing") return t("Belum ada", "Not installed");
    if (state === "signed_out") return t("Belum login", "Not signed in");
    return null;
  }
  const o = optionsOf(settings, part, id);
  if (p.url === "" && !o.url) return t("Server URL kosong", "Server URL is missing");
  if (p.needsKey && !keys.includes(`${part}.${id}`)) return t("API key kosong", "API key is missing");
  if (part === "brain" && !o.model && !p.model) return t("Model belum dipilih", "No model selected");
  return null;
}

export const ACCESS = [
  { id: "accessibility", icon: "cursor", need: true, name: t("Accessibility") },
  { id: "microphone", icon: "microphone", need: true, name: t("Microphone") },
  { id: "audio", icon: "speaker", need: false, name: t("System audio") },
  { id: "speech", icon: "text", need: false, name: t("Speech Recognition") },
  { id: "screen", icon: "screen", need: false, name: t("Screen Recording") },
] as const;

/** The permissions that this system has at all. */
export const accessHere = ({ access }: State) => ACCESS.filter((a) => access[a.id] !== null);

export const missingAccess = ({ access, settings }: State) =>
  ACCESS.filter((a) => access[a.id] === false && a.id !== "screen" && a.id !== "audio" && (a.id !== "speech" || settings.ear.provider === "system"));

const KEYS: Record<string, string> = here(
  { Alt: "Option", Super: "Command", Control: "Control", Shift: "Shift" },
  { Alt: "Alt", Super: "Win", Control: "Ctrl", Shift: "Shift" },
  { Alt: "Alt", Super: "Super", Control: "Ctrl", Shift: "Shift" },
);
export const keysOf = (shortcut: string) => shortcut.split("+").map((k) => KEYS[k] ?? k.replace(/^(Key|Digit)/, ""));

export const seconds = (ms: number) => {
  const s = Math.round(ms / 1000);
  return s < 60 ? `${s} ${t("detik", "sec")}` : `${Math.floor(s / 60)} ${t("mnt", "min")} ${s % 60} ${t("dtk", "sec")}`;
};
export const clock = (ms: number) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;

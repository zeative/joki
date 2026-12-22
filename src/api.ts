import type { Lang } from "./i18n";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** `ready`: obrolannya masih kebuka, Joki nunggu perintah berikutnya. */
export type Phase = "idle" | "ready" | "listening" | "working" | "confirm" | "ask" | "done" | "error";
/** `setup`: gagalnya karena pengaturan, bukan tugasnya. `note` waktu `working` berarti Joki lagi mikir. */
export type Status = { phase: Phase; text: string; note: string; setup: boolean };

export type Step = { at: number; kind: string; text: string; waited: number; answer: string };
export type Run = {
  id: number;
  goal: string;
  took: number;
  steps: Step[];
  outcome: "running" | "done" | "stopped" | "rejected" | "failed";
  result: string;
};

export type Part = "ear" | "brain" | "voice";
export type Options = { url: string; model: string; voice: string };
export type Choice = { provider: string; options: Record<string, Options> };
export type Pattern = "garis" | "ban" | "belah" | "wajik" | "selempang";
export type Look = { a: string; b: string; ink: string; pattern: Pattern };
export type Settings = Record<Part, Choice> & {
  language: Lang;
  auto_update: boolean;
  locale: string;
  speed: number;
  speak: boolean;
  shortcut: string;
  mute_shortcut: string;
  stay: boolean;
  mode: "manual" | "auto" | "full";
  ask_send: boolean;
  ask_delete: boolean;
  ask_share: boolean;
  blocked: string[];
  max_steps: number;
  keep_history: boolean;
  look: Look;
  big_island: boolean;
  float_island: boolean;
  pace: "slow" | "normal" | "fast";
  sounds: boolean;
  onboarded: boolean;
};
export type Access = Record<"accessibility" | "screen" | "microphone" | "speech" | "audio", boolean>;
/** `off`: lagi nggak ngobrol. */
export type Mic = "off" | "on" | "muted";
export type State = {
  settings: Settings;
  keys: string[];
  access: Access;
  runs: Run[];
  status: Status | null;
  mic: Mic;
  always_blocked: string[];
  version: string;
  macos: string;
  update: string | null;
};
export type Release = { version: string; date: string; id: string[]; en: string[] };

export type Backend = {
  call: <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
  on: <T>(event: string, handler: (payload: T) => void) => () => void;
};

let backend: Backend = {
  call: invoke,
  on: (event, handler) => {
    const off = listen<never>(event, (e) => handler(e.payload));
    return () => void off.then((f) => f());
  },
};

/** Prototipe di browser memakai backend tiruan. */
export const connect = (b: Backend) => {
  backend = b;
};
export const call: Backend["call"] = (command, args) => backend.call(command, args);
export const on: Backend["on"] = (event, handler) => backend.on(event, handler);

export const IDLE: Status = { phase: "idle", text: "", note: "", setup: false };

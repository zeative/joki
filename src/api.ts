import type { Lang } from "./i18n";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** `ready`: the conversation is still open, Joki is waiting for the next command. */
export type Phase = "idle" | "ready" | "listening" | "working" | "confirm" | "ask" | "done" | "error";
/** `setup`: the failure is due to settings, not the task. `note` while `working` means Joki is thinking. */
export type Status = { phase: Phase; text: string; note: string; setup: boolean };

export type Step = { at: number; kind: string; text: string; waited: number; answer: string; code?: string; out?: string };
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
  keep_history: boolean; learn: boolean;
  look: Look;
  big_island: boolean;
  float_island: boolean;
  pace: "slow" | "normal" | "fast";
  sounds: boolean;
  onboarded: boolean;
};
/** `null`: this system has no such permission. */
export type Access = Record<"accessibility" | "screen" | "microphone" | "speech" | "audio", boolean | null>;
/** An app the user is already signed in to, as found by `src-tauri/core/src/cli`. */
export type Login = { state: "missing" | "signed_out" | "signed_in"; path: string; own: boolean };
/** `off`: not in a conversation. */
export type Mic = "off" | "on" | "muted";
/** A speech model that hears the user's language. `right`: of 100 words. */
export type Offer = { id: string; name: string; bytes: number; right: number; pace: "quick" | "fair" | "slow"; ready: boolean };
/** `used` is empty until one has been downloaded. `coming`: the one on its way, and how many bytes have arrived. */
export type Weights = { offers: Offer[]; used: string; coming: [id: string, bytes: number] | null; problem: string };

export type State = {
  settings: Settings;
  keys: string[];
  /** Per provider. One that is not in here yet is still being looked for. */
  logins: Record<string, Login>;
  /** The speech models on this computer. `null` where the system has its own recogniser. */
  hearing: Weights | null;
  access: Access;
  runs: Run[];
  status: Status | null;
  mic: Mic;
  always_blocked: string[];
  version: string;
  /** The operating system, with its version. */
  system: string;
  /** What does not work in this session. */
  limits: string[];
  /** Where the API keys are kept. */
  vault: string;
  update: string | null;
};
export type Release = { version: string; date: string; id: string[]; en: string[] };

/** What Joki has learned. The shape comes from `src-tauri/core/src/lessons.rs`. */
export type Lesson = { id: number; place: string; text: string; from: string; taught: boolean; used: number; helped: number; hurt: number };

/** AI usage. The shape comes from `src-tauri/core/src/cost.rs`. */
export type Spend = { cost: number; saved: number; requests: number; failed: number; unpriced: number; guessed: number; fresh: number; cached: number; wrote: number; out: number; chars: number; secs: number; took: number };
export type Request = Omit<Spend, "cost" | "requests" | "failed" | "unpriced" | "guessed"> & { at: number; part: Part; provider: string; model: string; cost: number | null; wrote_long: number; failed: boolean; guess: boolean; task: number | null };
export type Report = {
  total: Spend;
  before: Spend;
  days: { slot: number; brain: number; ear: number; voice: number; requests: number; tokens: number }[];
  models: (Spend & { part: Part; provider: string; model: string })[];
  tasks: (Spend & { id: number })[];
  latest: Request[];
};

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

/** The browser prototype uses a fake backend. */
export const connect = (b: Backend) => {
  backend = b;
};
export const call: Backend["call"] = (command, args) => backend.call(command, args);
export const on: Backend["on"] = (event, handler) => backend.on(event, handler);

export const IDLE: Status = { phase: "idle", text: "", note: "", setup: false };

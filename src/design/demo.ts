import { t } from "../i18n";
import type { Access, Backend, Part, Run, Settings, State, Status, Step } from "../api";
import { COLORS, find } from "../data";

/** Mesin tiruan buat browser: perintahnya sama dengan `src-tauri/src/app.rs`, tapi nggak ada yang dikerjain. */

type Handler = (payload: never) => void;
const handlers = new Map<string, Set<Handler>>();
const emit = (event: string, payload: unknown) => handlers.get(event)?.forEach((h) => h(payload as never));

const COMMAND = "Balas email Rani, bilang meeting-nya jadi jam tiga";
export const REPLY = "Hai Rani, meeting-nya jadi jam tiga ya. Sampai nanti!";

const step = (at: number, kind: string, text: string, waited = 0, answer = ""): Step => ({ at: at * 1000, kind, text, waited: waited * 1000, answer });
const ago = (hours: number) => Date.now() - hours * 3_600_000;
const RUNS: Run[] = [
  { id: ago(0.3), goal: t("Rapihin folder Downloads, foto masuk ke Pictures", "Tidy Downloads, move photos to Pictures"), took: 52400, outcome: "done", result: "Udah rapi. 34 foto pindah ke Pictures.",
    steps: [step(2.1, "open", "Buka Finder"), step(5.8, "click", "Klik “Downloads” di Finder"), step(9.6, "click", "Klik “Kind” di Finder"), step(17.2, "key", "Tekan cmd+a di Finder"), step(20.4, "confirm", "Klik “Move to Pictures” di Finder", 8.6, "ya"), step(29.4, "click", "Klik “Move to Pictures” di Finder"), step(38.9, "wait", "Nunggu sebentar"), step(47.5, "scroll", "Scroll ke bawah")] },
  { id: ago(0.8), goal: t("Buka Spotify, puterin lagu yang santai", "Open Spotify and play something chill"), took: 14200, outcome: "done", result: "Lagi muter Kopi Sore.",
    steps: [step(1.8, "open", "Buka Spotify"), step(5.1, "click", "Klik “Search” di Spotify"), step(7.3, "type", "Ketik “santai” di Spotify"), step(11.6, "click", "Klik “Kopi Sore” di Spotify")] },
  { id: ago(26), goal: t("Cari tiket kereta ke Jogja buat Sabtu pagi", "Find a train to Jogja for Saturday morning"), took: 71800, outcome: "stopped", result: "Berhenti.",
    steps: [step(2.6, "open", "Buka https://www.google.com"), step(7.2, "type", "Ketik “tiket kereta Jogja Sabtu” di Safari"), step(13.9, "key", "Tekan return di Safari"), step(20.3, "click", "Klik “KAI Access” di Safari"), step(27.5, "ask", "Berangkat dari stasiun mana?", 9.2, "Pasar Senen"), step(41, "click", "Klik “Asal” di Safari"), step(46.6, "type", "Ketik “Pasar Senen” di Safari"), step(55, "click", "Klik “Cari” di Safari"), step(66.1, "scroll", "Scroll ke bawah")] },
  { id: ago(29.5), goal: t("Hapus semua email promo", "Delete every promo email"), took: 18900, outcome: "rejected", result: "Oke, nggak jadi.",
    steps: [step(2.2, "open", "Buka Mail"), step(6.7, "click", "Klik “Promotions” di Mail"), step(10.8, "key", "Tekan cmd+a di Mail"), step(14.1, "confirm", "Klik “Delete” di Mail", 4.6, "jangan")] },
];

const choice = (provider: string) => ({ provider, options: {} });
const settings: Settings = {
  ear: choice("system"), brain: choice("anthropic"), voice: choice("system"),
  language: localStorage.getItem("lang") === "id" ? "id" : "en", auto_update: true, locale: "en-US", speed: 1, speak: true, shortcut: "Alt+Space", mute_shortcut: "Alt+Shift+Space", stay: true,
  mode: "auto", ask_send: true, ask_delete: true, ask_share: true, blocked: ["WhatsApp"], max_steps: 40, keep_history: true,
  look: { a: COLORS[0].a, b: COLORS[0].b, ink: "#000", pattern: "garis" }, big_island: false, float_island: false, pace: "normal", sounds: true, onboarded: true,
};
let state: State = {
  settings,
  keys: ["brain.anthropic"],
  access: { accessibility: true, microphone: true, speech: true, screen: true, audio: true },
  runs: RUNS,
  status: null,
  mic: "off",
  always_blocked: ["Keychain dan Passwords", "1Password", "Bitwarden", "LastPass", "Dashlane", "KeePassXC", "Ledger, Trezor, dan Exodus", "BCA", "Mandiri", "BRI", "BNI", "PayPal dan Wise", "Coinbase dan Binance"],
  version: "0.1.31",
  macos: "15.2",
  update: null,
};

const show = (phase: Status["phase"], text = "", note = "", setup = false) => {
  state = { ...state, status: { phase, text, note, setup } };
  emit("status", state.status);
};

const mic = (now: State["mic"]) => {
  state = { ...state, mic: now };
  emit("mic", now);
};

let running: { stopped: boolean } | null = null;
let answer: ((yes: boolean) => void) | null = null;
let last = COMMAND;
/** Obrolannya masih kebuka setelah tugas beres. */
let talking = false;

/** Selesai lebih cepat kalau dihentikan. */
const wait = (ms: number, me: { stopped: boolean }) =>
  new Promise<void>((done) => {
    const end = performance.now() + ms;
    const timer = setInterval(() => {
      if (!me.stopped && performance.now() < end) return;
      clearInterval(timer);
      done();
    }, 40);
  });

async function hear(me: { stopped: boolean }) {
  show("listening");
  const words = COMMAND.split(" ");
  const level = setInterval(() => emit("level", 0.25 + Math.random() * 0.75), 110);
  await wait(500, me);
  for (let i = 0; i < words.length && !me.stopped; i++) {
    show("listening", words.slice(0, i + 1).join(" "));
    await wait(260, me);
  }
  clearInterval(level);
  emit("level", 0.05);
  await wait(900, me);
  return COMMAND;
}

async function start(goal?: string) {
  if (running) return;
  const me = (running = { stopped: false });
  const done = async (phase: Status["phase"], text: string) => {
    running = null;
    show(phase, text);
    if (!talking) return;
    if (phase === "done") await later(null, 1800);
    if (talking && !running) show("ready", text);
  };
  if (!goal) {
    talking = true;
    mic("on");
    goal = await hear(me);
  }
  if (me.stopped) return done("idle", "Berhenti.");
  last = goal;
  const begun = performance.now();
  const run: Run = { id: Date.now(), goal, took: 0, steps: [], outcome: "running", result: "" };
  const log = (change?: (r: Run) => void) => {
    run.took = performance.now() - begun;
    change?.(run);
    emit("run", structuredClone(run));
  };
  const end = (outcome: Run["outcome"], phase: Status["phase"], text: string) => {
    log((r) => { r.outcome = outcome; r.result = text; });
    if (state.settings.keep_history) state = { ...state, runs: [structuredClone(run), ...state.runs] };
    done(phase, text);
  };
  const act = (kind: string, text: string) => {
    log((r) => r.steps.push({ at: r.took, kind, text, waited: 0, answer: "" }));
    show("working", text);
  };
  log();
  show("working", goal);

  const mail = /email|rani/i.test(goal);
  const plan: [number, string, string][] = mail
    ? [[1300, "open", "Buka Mail"], [2100, "click", "Klik “Rani” di Mail"], [1500, "click", "Klik “Reply” di Mail"], [900, "type", `Ketik “${REPLY}” di Mail`]]
    : [[1500, "think", "Baca layar"]];
  for (const [ms, kind, text] of plan) {
    await wait(350, me);
    show("working", state.status!.text, `Mikir sambil lihat ${mail && kind !== "open" ? "Mail" : "Finder"}…`);
    await wait(ms, me);
    if (me.stopped) return end("stopped", "idle", "Berhenti.");
    act(kind, text);
  }
  await wait(2400, me);
  show("working", state.status!.text, "Mikir sambil lihat Mail…");
  await wait(900, me);
  if (me.stopped) return end("stopped", "idle", "Berhenti.");
  if (!mail) return end("done", "done", "Ini simulasi. Di Mac, perintahnya beneran dikerjain.");

  const what = "Klik “Kirim” di Mail";
  log((r) => r.steps.push({ at: r.took, kind: "confirm", text: what, waited: 0, answer: "" }));
  show("confirm", what, "ini bakal ngirim sesuatu");
  const asked = performance.now();
  const yes = await new Promise<boolean>((ok) => (answer = ok));
  answer = null;
  log((r) => { r.steps[r.steps.length - 1].waited = performance.now() - asked; r.steps[r.steps.length - 1].answer = yes ? "ya" : "jangan"; });
  if (me.stopped) return end("stopped", "idle", "Berhenti.");
  if (!yes) return end("rejected", "idle", "Oke, nggak jadi.");
  act("click", what);
  await wait(1100, me);
  end("done", "done", "Email ke Rani udah terkirim.");
}

const later = <T>(v: T, ms = 700) => new Promise<T>((ok) => setTimeout(() => ok(v), ms));

const commands: Record<string, (a: any) => unknown> = {
  get_state: () => state,
  get_access: () => state.access,
  save_settings: ({ settings }) => {
    state = { ...state, settings };
    emit("settings", settings);
  },
  set_key: ({ part, provider, key }: { part: Part; provider: string; key: string | null }) => {
    // Key terikat ke server, jadi dipakai bareng oleh semua bagian dari provider yang sama.
    const ids = provider === "custom" ? [`${part}.custom`] : ["ear", "brain", "voice"].map((p) => `${p}.${provider}`);
    state = { ...state, keys: [...state.keys.filter((k) => !ids.includes(k)), ...(key ? ids : [])] };
  },
  models: ({ part, provider }: { part: Part; provider: string }) => {
    if (provider === "anthropic") return later(["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]);
    throw `Nggak bisa nyambung ke ${find(part, provider).name}.`;
  },
  test_engine: ({ part }: { part: Part }) =>
    later({ ear: "Kedengeran: “halo joki”", brain: "Nyambung, dan modelnya bisa pakai tool.", voice: "Kedengeran, kan?" }[part], 1200),
  voices: () => later([["JBFqnCBsd6RMkjVDRZzb", "George"], ["sari", "Sari"], ["punyaku", "Suara aku sendiri"]]),
  system_voices: () => [["Damayanti", "id-ID"], ["Samantha", "en-US"], ["Daniel", "en-GB"]],
  delete_run: ({ id }) => { state = { ...state, runs: state.runs.filter((r) => r.id !== id) }; },
  clear_runs: () => { state = { ...state, runs: [] }; },
  request_access: ({ kind }) => { state = { ...state, access: { ...state.access, [kind]: true } as Access }; },
  run_text: ({ goal }) => void start(goal),
  retry: () => void start(last),
  toggle: () => {
    if (!running && !talking) return void start();
    talking = false;
    mic("off");
    if (running) return commands.stop({});
    show("idle");
  },
  app_icons: () => ({}),
  pause_shortcuts: () => undefined,
  toggle_mute: () => mic(state.mic === "muted" ? "on" : "muted"),
  copy_report: () => undefined,
  own_view: () => undefined,
  open_page: () => undefined,
  check_update: () => later(null, 900),
  install_update: () => later(undefined, 1500),
  releases: () => later([
    { version: "0.1.31", date: ago(1), id: ["Tiap aksi dicek hasilnya, dan omongan nggak kepotong"], en: ["Every action is checked, and you are not cut off mid-sentence"] },
    { version: "0.1.30", date: ago(2), id: ["Island jadi satu baris setinggi menu bar"], en: ["The island is one line, as tall as the menu bar"] },
    { version: "0.1.28", date: ago(26), id: ["Mode Manual, Auto, dan Full control", "Joki nggak dengerin suaranya sendiri lagi"], en: ["Manual, Auto and Full control modes", "Joki no longer hears its own voice"] },
  ].map((r) => ({ ...r, date: new Date(r.date).toISOString() })), 200),
  stop: () => {
    if (running) running.stopped = true;
    answer?.(false);
  },
  confirm: ({ yes }) => answer?.(yes),
  open_app: () => document.querySelector(".frame")?.scrollIntoView({ behavior: "smooth" }),
};

export const demo: Backend = {
  call: async (command, args = {}) => {
    const f = commands[command];
    if (!f) throw new Error(`Perintah ${command} belum ada di demo`);
    return (await f(args)) as never;
  },
  on: (event, handler) => {
    const set = handlers.get(event) ?? new Set();
    handlers.set(event, set.add(handler as Handler));
    return () => void set.delete(handler as Handler);
  },
};

/** Lihat app seperti baru pertama dibuka. */
export function startOver(first: boolean) {
  const all = !first;
  state = {
    ...state,
    keys: first ? [] : ["brain.anthropic"],
    access: { accessibility: all, microphone: all, speech: all, screen: all, audio: all },
    runs: first ? [] : RUNS,
    settings: { ...state.settings, onboarded: !first },
  };
  emit("settings", state.settings);
}

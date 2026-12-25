import { language, LANGUAGES, t } from "../i18n";
import type { Access, Backend, Lesson, Part, Report, Run, Spend, Settings, State, Status, Step, Weights } from "../api";
import { COLORS, find } from "../data";
import { HERE } from "../os";

/** A fake engine for the browser: the commands are the same as in `src-tauri/src/app.rs`, but nothing is actually done. */

type Handler = (payload: never) => void;
const handlers = new Map<string, Set<Handler>>();
const emit = (event: string, payload: unknown) => handlers.get(event)?.forEach((h) => h(payload as never));

const COMMAND = "Balas email Rani, bilang meeting-nya jadi jam tiga";
export const REPLY = "Hai Rani, meeting-nya jadi jam tiga ya. Sampai nanti!";

const step = (at: number, kind: string, text: string, waited = 0, answer = ""): Step => ({ at: at * 1000, kind, text, waited: waited * 1000, answer });
/** What the user said stays the way it was said, whatever the language of the UI. */
const said = (id: string, en: string) => (language.code === "id" ? id : en);
const ago = (hours: number) => Date.now() - hours * 3_600_000;
const RUNS: Run[] = [
  { id: ago(0.3), goal: said("Rapihin folder Downloads, foto masuk ke Pictures", "Tidy Downloads, move photos to Pictures"), took: 52400, outcome: "done", result: "Udah rapi. 34 foto pindah ke Pictures.",
    steps: [step(2.1, "open", "Buka Finder"), step(5.8, "click", "Klik “Downloads” di Finder"), step(9.6, "click", "Klik “Kind” di Finder"), step(17.2, "key", "Tekan cmd+a di Finder"), step(20.4, "confirm", "Klik “Move to Pictures” di Finder", 8.6, "ya"), step(29.4, "click", "Klik “Move to Pictures” di Finder"), step(38.9, "wait", "Nunggu sebentar"), step(47.5, "scroll", "Scroll ke bawah")] },
  { id: ago(0.8), goal: said("Buka Spotify, puterin lagu yang santai", "Open Spotify and play something chill"), took: 14200, outcome: "done", result: "Lagi muter Kopi Sore.",
    steps: [step(1.8, "open", "Buka Spotify"), step(5.1, "click", "Klik “Search” di Spotify"), step(7.3, "type", "Ketik “santai” di Spotify"), step(11.6, "click", "Klik “Kopi Sore” di Spotify")] },
  { id: ago(26), goal: said("Cari tiket kereta ke Jogja buat Sabtu pagi", "Find a train to Jogja for Saturday morning"), took: 71800, outcome: "stopped", result: "Berhenti.",
    steps: [step(2.6, "open", "Buka https://www.google.com"), step(7.2, "type", "Ketik “tiket kereta Jogja Sabtu” di Safari"), step(13.9, "key", "Tekan return di Safari"), step(20.3, "click", "Klik “KAI Access” di Safari"), step(27.5, "ask", "Berangkat dari stasiun mana?", 9.2, "Pasar Senen"), step(41, "click", "Klik “Asal” di Safari"), step(46.6, "type", "Ketik “Pasar Senen” di Safari"), step(55, "click", "Klik “Cari” di Safari"), step(66.1, "scroll", "Scroll ke bawah")] },
  { id: ago(29.5), goal: said("Hapus semua email promo", "Delete every promo email"), took: 18900, outcome: "rejected", result: "Oke, nggak jadi.",
    steps: [step(2.2, "open", "Buka Mail"), step(6.7, "click", "Klik “Promotions” di Mail"), step(10.8, "key", "Tekan cmd+a di Mail"), step(14.1, "confirm", "Klik “Delete” di Mail", 4.6, "jangan")] },
];

const LOGINS: State["logins"] = {
  "claude-code": { state: "signed_in", path: "/opt/homebrew/bin/claude", own: true },
  codex: { state: "signed_in", path: "/opt/homebrew/bin/codex", own: true },
  opencode: { state: "signed_in", path: "/opt/homebrew/bin/opencode", own: true },
};

const choice = (provider: string) => ({ provider, options: {} });
const settings: Settings = {
  ear: choice("system"), brain: choice("claude-code"), voice: choice("system"),
  language: language.code, auto_update: true, locale: "en-US", speed: 1, speak: true, shortcut: "Alt+Space", mute_shortcut: "Alt+Shift+Space", stay: true,
  mode: "auto", ask_send: true, ask_delete: true, ask_share: true, blocked: ["WhatsApp"], max_steps: 0, keep_history: true, learn: true,
  look: { a: COLORS[0].a, b: COLORS[0].b, ink: "#000", pattern: "garis" }, big_island: false, float_island: false, pace: "normal", sounds: true, onboarded: true,
};
let state: State = {
  settings,
  keys: ["brain.anthropic"],
  logins: LOGINS,
  hearing: HERE.os === "macos" ? null : {
    offers: [
      { id: "whisper-small", name: "Whisper small", bytes: 193_749_056, right: 82, pace: "slow", ready: false },
      { id: "qwen", name: "Qwen3-ASR 0.6B", bytes: 690_417_824, right: 92, pace: "quick", ready: false },
      { id: "qwen-large", name: "Qwen3-ASR 1.7B", bytes: 1_319_830_496, right: 95, pace: "fair", ready: false },
    ],
    used: "", coming: null, problem: "",
  },
  access: { accessibility: true, microphone: true, speech: true, screen: true, audio: true },
  runs: RUNS,
  status: null,
  mic: "off",
  always_blocked: ["Keychain dan Passwords", "1Password", "Bitwarden", "LastPass", "Dashlane", "KeePassXC", "Ledger, Trezor, dan Exodus", "BCA", "Mandiri", "BRI", "BNI", "PayPal dan Wise", "Coinbase dan Binance"],
  version: "0.1.31",
  system: "macOS 15.2", limits: [], vault: "Keychain",
  update: null,
};

const lesson = (id: number, place: string, text: string, from: string, used: number, taught = false): Lesson => ({ id, place, text, from, taught, used, helped: used, hurt: 0 });
let lessons: Lesson[] = [
  lesson(6, "@me", t("Kerja bareng Dimas (dev) dan Rina (konten).", "Works with Dimas (dev) and Rina (content)."), t("Kirim update ke tim", "Send the team an update"), 8),
  lesson(7, "@me", t("File klien selalu di Documents/Klien, satu folder per nama.", "Client files live in Documents/Clients, one folder per name."), t("Rapihin invoice", "Tidy the invoices"), 3),
  lesson(1, "CapCut", t("Potong klip pas di ketukan musik dari watch_file, jangan dikira-kira dari gambar timeline.", "Cut on the beats that watch_file reports, never by eye from the timeline."), t("Editin video liburan, kasih musik sama teks", "Edit the holiday video with music and text"), 5),
  lesson(2, "CapCut", t("Tutup dulu tips kuning di kiri atas, dia nutupin tombol Import.", "Close the yellow tip at the top left first, it covers the Import button."), t("Editin video liburan, kasih musik sama teks", "Edit the holiday video with music and text"), 9),
  lesson(3, "Archery World Tour", t("Anginnya kebaca di pojok kanan atas. Geser bidikan 12 ke kiri tiap angin 1.0.", "The wind is shown at the top right. Aim 12 further left for every 1.0 of wind."), t("Main panahan, menangin babak ini", "Play archery and win this round"), 3),
  lesson(4, "docs.google.com", t("Judul bab pakai Heading 2, bukan huruf tebal.", "Chapter titles use Heading 2, not bold text."), "", 2, true),
  lesson(5, "*", t("Selesai export, tonton file-nya dulu sebelum bilang beres.", "After an export, watch the file before calling it done."), t("Bikin video promo 15 detik", "Make a 15 second promo"), 0),
];

/** Fixed fake usage, so the display can be compared. */
const usage = (count: number): Report => {
  const n = count === 1 ? 24 : count;
  const wave = (i: number) => Math.max(0, Math.sin(i * 1.7) + Math.sin(i * 0.6) + 0.7) * (count === 1 ? 0.09 : 0.62);
  const zero: Spend = { cost: 0, saved: 0, requests: 0, failed: 0, unpriced: 0, guessed: 0, fresh: 0, cached: 0, wrote: 0, out: 0, chars: 0, secs: 0, took: 0 };
  const today = Math.floor((Date.now() - new Date().getTimezoneOffset() * 60_000) / 86_400_000);
  const days = Array.from({ length: n }, (_, i) => ({ slot: count === 1 ? today * 24 + i : today - n + 1 + i, brain: wave(i), ear: wave(i) * 0.06, voice: wave(i + 2) * 0.05, requests: Math.round(wave(i) * 70), tokens: Math.round(wave(i) * 900_000) }));
  const brain = days.reduce((a, d) => a + d.brain, 0), ear = days.reduce((a, d) => a + d.ear, 0), voice = days.reduce((a, d) => a + d.voice, 0);
  const models: Report["models"] = [
    { ...zero, part: "brain", provider: "anthropic", model: "claude-opus-5-6", cost: brain * 0.9, saved: brain * 2.1, requests: 214, failed: 2, fresh: 310_000, cached: 4_900_000, wrote: 120_000, out: 96_000 },
    { ...zero, part: "brain", provider: "cerebras", model: "gpt-oss-120b", cost: brain * 0.1, requests: 41, fresh: 260_000, out: 12_000, guessed: 1 },
    { ...zero, part: "ear", provider: "elevenlabs", model: "scribe_v3_live", cost: ear, requests: 96, secs: 2_840 },
    { ...zero, part: "voice", provider: "elevenlabs", model: "eleven_v4_turbo", cost: voice, requests: 88, chars: 5_100 },
    { ...zero, part: "brain", provider: "custom", model: "model-ku", requests: 3, unpriced: 3, fresh: 9_000, out: 400 },
  ];
  const total = models.reduce((a, m) => ({ ...a, cost: a.cost + m.cost, saved: a.saved + m.saved, requests: a.requests + m.requests, failed: a.failed + m.failed, unpriced: a.unpriced + m.unpriced, guessed: a.guessed + m.guessed, fresh: a.fresh + m.fresh, cached: a.cached + m.cached, wrote: a.wrote + m.wrote, out: a.out + m.out }), zero);
  const latest: Report["latest"] = Array.from({ length: 9 }, (_, i) => {
    const m = models[[0, 0, 2, 0, 3, 0, 1, 0, 2][i]];
    return { at: Date.now() - i * 47_000, part: m.part, provider: m.provider, model: m.model, cost: i === 5 ? null : m.cost / m.requests, saved: 0, fresh: 1_400, cached: 21_000, wrote: 0, wrote_long: 0, out: 320, chars: 58, secs: 7.4, took: m.part === "ear" ? 0 : 2_300 + i * 310, failed: i === 5, guess: i === 6, task: null };
  });
  return { total, before: { ...zero, cost: total.cost * 0.7, requests: 190 }, days, models, tasks: RUNS.slice(0, 3).map((r, i) => ({ ...zero, id: r.id, cost: 0.41 / (i + 1), requests: 31 - i * 9 })), latest };
};

const show = (phase: Status["phase"], text = "", note = "", setup = false) => {
  state = { ...state, status: { phase, text, note, setup } };
  emit("status", state.status);
};

/** Sample code that is running, called from the console when checking the display. */
const shell = async (ask = false) => {
  const code = "networksetup -getairportpower en0\nipconfig getsummary en0 | grep -E 'SSID|Security|LinkStatus'\nping -c 5 1.1.1.1 | tail -3";
  mic("on");
  show(ask ? "confirm" : "working", "Cek kondisi wifi", ask ? "kodenya pakai internet" : "");
  emit("code", code);
  if (ask) return;
  const lines = ["Wi-Fi Power (en0): On", "  LinkStatusActive : TRUE", "  SSID : Rumah Zaa 5G", "  Security : WPA3 Personal", "5 packets transmitted, 5 packets received, 0.0% packet loss", "round-trip min/avg/max/stddev = 8.214/11.902/19.330/3.871 ms"];
  for (let i = 1; i <= lines.length; i++) {
    await new Promise((r) => setTimeout(r, 350));
    emit("output", lines.slice(0, i).join("\n"));
  }
};
(window as unknown as { shell: typeof shell }).shell = shell;

const mic = (now: State["mic"]) => {
  state = { ...state, mic: now };
  emit("mic", now);
};

let running: { stopped: boolean } | null = null;
let answer: ((yes: boolean) => void) | null = null;
let last = COMMAND;
/** The conversation is still open after the task finishes. */
let talking = false;

/** Finishes sooner if stopped. */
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
  usage: ({ days }: { days: number }) => usage(days),
      clear_usage: () => {},
  dress_icon: () => {},
  lessons: () => lessons,
  teach: ({ id, place, text }: { id: number; place: string; text: string }) => {
    lessons = id ? lessons.map((l) => (l.id === id ? { ...l, text, taught: true } : l)) : [{ id: Date.now(), place: place.trim() || "*", text, from: "", taught: true, used: 0, helped: 0, hurt: 0 }, ...lessons];
    emit("lessons", lessons);
  },
  forget: ({ id }: { id: number }) => {
    lessons = lessons.filter((l) => l.id !== id);
    emit("lessons", lessons);
  },
  get_access: () => state.access,
  find_logins: () => later(undefined, 300),
  fetch_hearing: ({ id }: { id: string }) => {
    const change = (patch: Partial<Weights>) => { state = { ...state, hearing: { ...state.hearing!, ...patch } }; emit("hearing", state.hearing); };
    const { bytes } = state.hearing!.offers.find((o) => o.id === id)!;
    change({ coming: [id, 0] });
    const step = () => {
      const { coming, offers } = state.hearing!;
      if (!coming) return;
      if (coming[1] >= bytes) return change({ coming: null, used: id, offers: offers.map((o) => (o.id === id ? { ...o, ready: true } : o)) });
      change({ coming: [id, coming[1] + bytes / 24] });
      setTimeout(step, 200);
    };
    step();
  },
  use_hearing: ({ id }: { id: string }) => { state = { ...state, hearing: { ...state.hearing!, used: id } }; },
  stop_fetching: () => { state = { ...state, hearing: { ...state.hearing!, coming: null } }; },
  drop_hearing: ({ id }: { id: string }) => {
    const { offers, used } = state.hearing!;
    state = { ...state, hearing: { ...state.hearing!, used: used === id ? "" : used, offers: offers.map((o) => (o.id === id ? { ...o, ready: false } : o)) } };
  },
  sign_in: ({ provider }: { provider: string }) => { state = { ...state, logins: { ...state.logins, [provider]: { state: "signed_in", path: provider, own: true } } }; },
  save_settings: ({ settings }) => {
    state = { ...state, settings };
    emit("settings", settings);
  },
  set_key: ({ part, provider, key }: { part: Part; provider: string; key: string | null }) => {
    // The key is tied to the server, so it is shared by all parts of the same provider.
    const ids = provider === "custom" ? [`${part}.custom`] : ["ear", "brain", "voice"].map((p) => `${p}.${provider}`);
    state = { ...state, keys: [...state.keys.filter((k) => !ids.includes(k)), ...(key ? ids : [])] };
  },
  models: ({ part, provider }: { part: Part; provider: string }) => {
    if (provider === "claude-code") return later(["sonnet", "opus", "haiku", "fable"]);
    if (provider === "codex") return later(["gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-luna"]);
    if (provider === "anthropic") return later(["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]);
    throw `Nggak bisa nyambung ke ${find(part, provider).name}.`;
  },
  test_engine: ({ part }: { part: Part }) =>
    later({ ear: "Kedengeran: “halo joki”", brain: "Nyambung, dan modelnya bisa pakai tool.", voice: "Kedengeran, kan?" }[part], 1200),
  voices: () => later([["JBFqnCBsd6RMkjVDRZzb", "George"], ["sari", "Sari"], ["punyaku", "Suara aku sendiri"]]),
  system_voices: () => [["Damayanti", "id-ID"], ["Samantha", "en-US"], ["Daniel", "en-GB"], ["Anna", "de-DE"], ["Kyoko", "ja-JP"]],
  // The Mac does not listen for all of them, the others hear more than Joki has texts for.
  ear_languages: ({ provider }: { provider: string }) =>
    provider === "system" ? { auto: false, locales: LANGUAGES.map((l) => l.locale).filter((l) => !/^(bn|fa|fil|jv|sw|ta|ur)/.test(l)) } : { auto: true, locales: [...LANGUAGES.map((l) => l.locale), "sk", "bg", "hr"] },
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

/** See the app as if it were opened for the first time. */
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

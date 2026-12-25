import { t } from "./i18n";
import { useEffect, useState, type FormEvent } from "react";
import { call, type Mic, type Part, type Pattern, type Run, type Status } from "./api";
import type { Joki, Page } from "./App";
import { accessHere, clock, keysOf, missing, missingAccess, PATTERNS } from "./data";
import { Icon, type IconName } from "./icons";
import { Logo } from "./Logo";
import { here, HERE } from "./os";
import { ARROW } from "./Overlay";
import { Mark, Silk, Weave } from "./parts";

/** The icon is taken from an app that is installed here, through its id. */
const ON_MAC: [goal: string, app: string][] = [
  [t("Buka Notes, bikin catatan belanja", "Open Notes and start a shopping list"), "com.apple.Notes"],
  [t("Cari resep rendang di YouTube", "Search rendang recipe on YouTube"), "youtube"],
  [t("Rapihin tab browser yang dobel", "Close duplicate browser tabs"), "browser"],
  [t("Volume jadi 30", "Volume to 30"), "com.apple.systempreferences"],
  [t("Ringkas email terbaru buatku", "Summarize my latest email"), "com.apple.mail"],
  [t("Bikin acara makan siang besok jam 12", "Add lunch tomorrow at noon"), "com.apple.iCal"],
  [t("Tambah pengingat bayar listrik", "Remind me to pay the electricity bill"), "com.apple.reminders"],
  [t("Cari file PDF yang baru di-download", "Find the PDF I just downloaded"), "com.apple.finder"],
];
const ON_PC: typeof ON_MAC = [
  here(
    ["", ""],
    [t("Buka Notepad, bikin catatan belanja", "Open Notepad and start a shopping list"), "com.apple.textedit"],
    [t("Buka text editor, bikin catatan belanja", "Open the text editor and start a shopping list"), "com.apple.textedit"],
  ),
  [t("Cari resep rendang di YouTube", "Search rendang recipe on YouTube"), "youtube"],
  [t("Rapihin tab browser yang dobel", "Close duplicate browser tabs"), "browser"],
  [t("Volume jadi 30", "Volume to 30"), ""],
  [t("Ringkas email terbaru buatku", "Summarize my latest email"), ""],
  [t("Cari file PDF yang baru di-download", "Find the PDF I just downloaded"), ""],
];
const READY = here(ON_MAC, ON_PC, ON_PC);
const patternOf = (n: number): Pattern => PATTERNS[Math.abs(n) % PATTERNS.length][0];

type Props = { joki: Joki; status: Status; mic: Mic; live?: Run; goTo: (p: Page, run?: number) => void };

export function Home({ joki, status, mic, live, goTo }: Props) {
  const { state } = joki;
  const brain = missing(state, "brain", state.settings.brain.provider);
  const access = missingAccess(state);
  // Where the system has no recogniser or voice of its own, those have to be chosen too.
  const own = { ear: state.hearing === null, voice: HERE.voice };
  const lacks = (["ear", "voice"] as const).filter((p) => !own[p] && missing(state, p, state.settings[p].provider));
  return (
    <div className="home">
      <Voice {...{ joki, status, mic, live, goTo }} />
      <Typing joki={joki} />
      {brain || access.length || lacks.length ? (
        <Setup joki={joki} goTo={goTo} />
      ) : (
        <Ready joki={joki} />
      )}
      <Recent joki={joki} goTo={goTo} />
    </div>
  );
}

/** The voice card. Its contents follow Joki's state, so what is being worked on is visible here. */
function Voice({ joki, status: { phase, text, note, setup }, mic, live, goTo }: Props) {
  const running = live?.outcome === "running";
  const { look } = joki.state.settings;
  const keys = keysOf(joki.state.settings.shortcut).join(" ");
  const act = (label: string, command: string, args?: Record<string, unknown>, quiet = false) => (
    <button className={quiet ? "pill quiet" : "pill"} onClick={() => call(command, args)}>{label}</button>
  );
  const muted = mic === "muted";
  const mute = mic !== "off" && act(muted ? t("Unmute") : t("Mute"), "toggle_mute", undefined, true);
  const open = {
    title: text || (muted ? t("Mic mati", "Mic is off") : t("Dengerin…", "Listening…")),
    about: "",
    buttons: <>{act(t("Selesai", "Done"), "toggle")}{mute}</>,
  };
  const view = {
    idle: {
      title: t("Ngomong", "Talk"),
      about: keys,
      buttons: act(t("Mulai", "Start"), "toggle"),
    },
    listening: open,
    ready: open,
    working: { title: running ? live.goal : text, about: note ? <span className="think">{note}</span> : text, buttons: <>{act(t("Stop"), "stop")}{mute}</> },
    confirm: {
      title: `${text}?`,
      about: `${note[0]?.toUpperCase() ?? ""}${note.slice(1)}`,
      buttons: <>{act(t("Ya", "Yes"), "confirm", { yes: true })}{act(t("Jangan", "No"), "confirm", { yes: false }, true)}</>,
    },
    ask: { title: text, about: "", buttons: <>{act(t("Stop"), "stop")}{mute}</> },
    done: { title: text || t("Beres", "Done"), about: "", buttons: act(t("Mulai", "Start"), "toggle") },
    error: {
      title: text,
      about: note,
      buttons: setup ? <button className="pill" onClick={() => goTo("models")}>{t("Buka Models", "Open Models")}</button> : act(t("Ulangi", "Retry"), "retry"),
    },
  }[phase];
  return (
    <section className="hero satin-b" data-phase={phase}>
      <div className="words">
        <h2>{view.title}</h2>
        <p role="status">{view.about}</p>
        <div className="buttons">{view.buttons}</div>
      </div>
      <div className="art" aria-hidden><Mark look={{ ...look, a: look.a === "#ffffff" ? look.b : look.a, b: "#fff" }} size={130} /></div>
      {running && <div className="hem"><Weave run={live} room={20_000} /></div>}
    </section>
  );
}

function Typing({ joki }: { joki: Joki }) {
  const [goal, setGoal] = useState("");
  const send = (e: FormEvent) => {
    e.preventDefault();
    if (goal.trim()) void call("run_text", { goal: goal.trim() });
    setGoal("");
  };
  return (
    <section className="hero satin-a">
      <form className="words" onSubmit={send}>
        <h2><label htmlFor="goal">{t("Ketik", "Type")}</label></h2>
        <input id="goal" placeholder={t("Mau disuruh apa?", "What should I do?")} value={goal} onChange={(e) => setGoal(e.target.value)} autoComplete="off" />
        <div className="buttons"><button className="pill" disabled={!goal.trim()}>{t("Kerjain", "Run")}</button></div>
      </form>
      <div className="art" aria-hidden>
        <svg width="128" height="196" viewBox="-2 -2 18 26"><path d={ARROW} fill={joki.state.settings.look.b} stroke="#fff" strokeWidth="1.6" strokeLinejoin="round" /></svg>
      </div>
    </section>
  );
}

/** Frequently used commands first, the rest are examples. */
function Ready({ joki }: { joki: Joki }) {
  const [turn, setTurn] = useState(0);
  const [icons, setIcons] = useState<Record<string, string>>({});
  useEffect(() => void call<Record<string, string>>("app_icons", { ids: READY.map(([, app]) => app) }).then(setIcons), []);
  const { look } = joki.state.settings;
  const times = new Map<string, number>();
  joki.state.runs.filter((r) => r.outcome === "done").forEach((r) => times.set(r.goal, (times.get(r.goal) ?? 0) + 1));
  const often = [...times].filter(([, n]) => n > 1).sort((a, b) => b[1] - a[1]).slice(0, 3).map(([goal]): [string, string] => [goal, ""]);
  const rest = READY.filter(([goal]) => !often.some(([g]) => g === goal));
  const shown = [...often, ...rest.map((_, i) => rest[(i + turn * 3) % rest.length])].slice(0, 6);
  return (
    <section className="panel ready">
      <header><h2>{t("Tinggal klik", "Quick actions")}</h2><button className="link" onClick={() => setTurn(turn + 1)}>{t("Ganti", "Change")}</button></header>
      <ul>
        {shown.map(([goal, app], i) => (
          <li key={goal}>
            <button onClick={() => call("run_text", { goal })} aria-label={t(`Suruh: ${goal}`, `Run: ${goal}`)}>
              {app === "youtube" ? (
                <span className="tile"><Logo id="youtube" size={28} /></span>
              ) : icons[app] ? (
                <img src={icons[app]} width={48} height={48} alt="" />
              ) : (
                <Silk look={{ ...look, pattern: patternOf(i + turn * 3) }} size={48} />
              )}
              <strong>{goal}</strong>
              <Icon name="play" size={18} />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Setup({ joki: { state }, goTo }: { joki: Joki; goTo: Props["goTo"] }) {
  const has = (part: Part) => !missing(state, part, state.settings[part].provider);
  type Row = { done: boolean; icon: IconName; title: string; page: Page };
  const rows: Row[] = [{ done: has("brain"), icon: "models", title: t("Pasang AI model", "Add an AI model"), page: "models" }];
  if (state.hearing) rows.push({ done: has("ear"), icon: "text", title: t("Pasang speech to text", "Add speech to text"), page: "models" });
  if (!HERE.voice) rows.push({ done: has("voice"), icon: "speaker", title: t("Pasang suara", "Add a voice"), page: "models" });
  if (accessHere(state).length)
    rows.push({ done: !missingAccess(state).length, icon: "permissions", title: t("Kasih permission", "Grant permissions"), page: "permissions" });
  return (
    <section className="panel ready">
      <header><h2>{t("Siapin dulu", "Get set up")}</h2></header>
      <ul>
        {rows.map((r) => (
          <li key={r.title} data-done={r.done || undefined}>
            <button onClick={() => goTo(r.page)}>
              <span className="patch"><Icon name={r.icon} /></span>
              <strong>{r.title}</strong>
              {r.done ? <small>{t("Beres", "Done")}</small> : <Icon name="play" size={18} />}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Recent({ joki, goTo }: { joki: Joki; goTo: Props["goTo"] }) {
  const { runs } = joki.state;
  return (
    <section className="recent">
      <header>
        <h2>{t("Terakhir", "Recent")}</h2>
        {runs.length > 0 && <button className="link" onClick={() => goTo("history")}>{t("Semua", "See all")}</button>}
      </header>
      {runs.length ? (
        <ul>
          {runs.slice(0, 12).map((run) => (
            <li key={run.id}>
              <button onClick={() => goTo("history", run.id)}>
                <span className="cover"><Weave run={run} /><time>{clock(run.took)}</time></span>
                <strong>{run.goal}</strong>
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="panel none">{t("Belum ada task", "No tasks yet")}</p>
      )}
    </section>
  );
}

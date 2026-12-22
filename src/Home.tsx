import { useState, type FormEvent } from "react";
import { call, type Mic, type Pattern, type Run, type Status } from "./api";
import type { Joki, Page } from "./App";
import { clock, keysOf, missing, missingAccess, PATTERNS } from "./data";
import { Icon } from "./icons";
import { ARROW } from "./Overlay";
import { Mark, Silk, Weave } from "./parts";

const READY: [goal: string, where: string][] = [
  ["Buka Notes, bikin catatan belanja", "Notes"],
  ["Cari resep rendang di YouTube", "YouTube"],
  ["Rapihin tab browser yang dobel", "Browser"],
  ["Volume jadi 30", "Laptop kamu"],
  ["Ringkas email terbaru buatku", "Mail"],
  ["Bikin acara makan siang besok jam 12", "Calendar"],
  ["Nyalain mode gelap", "System Settings"],
  ["Cari file PDF yang baru di-download", "Finder"],
];
const patternOf = (n: number): Pattern => PATTERNS[Math.abs(n) % PATTERNS.length][0];

type Props = { joki: Joki; status: Status; mic: Mic; live?: Run; goTo: (p: Page, run?: number) => void };

export function Home({ joki, status, mic, live, goTo }: Props) {
  const { state } = joki;
  const brain = missing(state, "brain", state.settings.brain.provider);
  const access = missingAccess(state);
  return (
    <div className="home">
      <Voice {...{ joki, status, mic, live, goTo }} />
      <Typing joki={joki} />
      {brain || access.length ? (
        <Setup brain={brain} access={access.map((a) => a.name)} goTo={goTo} />
      ) : (
        <Ready joki={joki} />
      )}
      <Recent joki={joki} goTo={goTo} />
    </div>
  );
}

/** Kartu suara. Isinya ikut keadaan Joki, jadi yang lagi dikerjain kelihatan di sini. */
function Voice({ joki, status: { phase, text, note, setup }, mic, live, goTo }: Props) {
  const running = live?.outcome === "running";
  const { look } = joki.state.settings;
  const keys = keysOf(joki.state.settings.shortcut).join(" ");
  const act = (label: string, command: string, args?: Record<string, unknown>, quiet = false) => (
    <button className={quiet ? "pill quiet" : "pill"} onClick={() => call(command, args)}>{label}</button>
  );
  const muted = mic === "muted";
  const mute = mic !== "off" && act(muted ? "Nyalakan mikrofon" : "Bisukan", "toggle_mute", undefined, true);
  const open = {
    title: text || (muted ? "Mikrofonnya lagi dimatiin" : "Ngomong aja, aku dengerin"),
    about: muted ? "Obrolannya masih kebuka. Nyalain lagi kapan aja." : "Bilang “udahan” kalau mau kututup.",
    buttons: <>{act("Selesai", "toggle")}{mute}</>,
  };
  const view = {
    idle: {
      title: "Suruh pakai suara",
      about: `Tekan ${keys} dari app mana pun. Cukup sekali.`,
      buttons: act("Mulai ngomong", "toggle"),
    },
    listening: open,
    ready: open,
    working: { title: running ? live.goal : text, about: note ? <span className="think">{note}</span> : text, buttons: <>{act("Stop", "stop")}{mute}</> },
    confirm: {
      title: `${text}?`,
      about: `Aku berhenti dulu, soalnya ${note}.`,
      buttons: <>{act("Ya, lanjut", "confirm", { yes: true })}{act("Jangan", "confirm", { yes: false }, true)}</>,
    },
    done: { title: text || "Beres", about: "Ada lagi?", buttons: act("Mulai ngomong", "toggle") },
    error: {
      title: text,
      about: note,
      buttons: setup ? <button className="pill" onClick={() => goTo("mesin")}>Buka Mesin</button> : act("Ulangi", "retry"),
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
        <h2><label htmlFor="goal">Suruh pakai ketikan</label></h2>
        <input id="goal" placeholder="Mau disuruh apa?" value={goal} onChange={(e) => setGoal(e.target.value)} autoComplete="off" />
        <div className="buttons"><button className="pill" disabled={!goal.trim()}>Kerjain</button></div>
      </form>
      <div className="art" aria-hidden>
        <svg width="128" height="196" viewBox="-2 -2 18 26"><path d={ARROW} fill={joki.state.settings.look.b} stroke="#fff" strokeWidth="1.6" strokeLinejoin="round" /></svg>
      </div>
    </section>
  );
}

/** Perintah yang sering dipakai dulu, sisanya contoh. */
function Ready({ joki }: { joki: Joki }) {
  const [turn, setTurn] = useState(0);
  const { look } = joki.state.settings;
  const times = new Map<string, number>();
  joki.state.runs.filter((r) => r.outcome === "done").forEach((r) => times.set(r.goal, (times.get(r.goal) ?? 0) + 1));
  const often = [...times].filter(([, n]) => n > 1).sort((a, b) => b[1] - a[1]).slice(0, 3);
  const mine = often.map(([goal, n]): [string, string] => [goal, `Udah ${n} kali`]);
  const rest = READY.filter(([goal]) => !times.has(goal) || times.get(goal) === 1);
  const shown = [...mine, ...rest.map((_, i) => rest[(i + turn * 3) % rest.length])].slice(0, 6);
  return (
    <section className="panel ready">
      <header><h2>Tinggal klik</h2><button className="link" onClick={() => setTurn(turn + 1)}>Contoh lain</button></header>
      <ul>
        {shown.map(([goal, where], i) => (
          <li key={goal}>
            <button onClick={() => call("run_text", { goal })} aria-label={`Suruh: ${goal}`}>
              <Silk look={{ ...look, pattern: patternOf(i + turn * 3) }} size={48} />
              <span><strong>{goal}</strong><small>{where}</small></span>
              <Icon name="putar" size={18} />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Setup({ brain, access, goTo }: { brain: string | null; access: string[]; goTo: Props["goTo"] }) {
  const rows = [
    { done: !brain, icon: "mesin", title: "Pasang otaknya", about: brain ? `${brain}. Bisa Claude, OpenAI, Gemini, atau model lokal.` : "Udah kepasang", page: "mesin" },
    { done: !access.length, icon: "izin", title: "Kasih izin", about: access.length ? `Yang belum: ${access.join(", ")}` : "Udah lengkap", page: "izin" },
  ] as const;
  return (
    <section className="panel ready">
      <header><h2>Sedikit lagi siap</h2></header>
      <ul>
        {rows.map((r) => (
          <li key={r.page} data-done={r.done || undefined}>
            <button onClick={() => goTo(r.page)}>
              <span className="patch"><Icon name={r.icon} /></span>
              <span><strong>{r.title}</strong><small>{r.about}</small></span>
              {r.done ? <small>Beres</small> : <Icon name="putar" size={18} />}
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
        <h2>Terakhir dikerjain</h2>
        {runs.length > 0 && <button className="link" onClick={() => goTo("riwayat")}>Lihat semua</button>}
      </header>
      {runs.length ? (
        <ul>
          {runs.slice(0, 12).map((run) => (
            <li key={run.id}>
              <button onClick={() => goTo("riwayat", run.id)}>
                <span className="cover"><Weave run={run} /><time>{clock(run.took)}</time></span>
                <strong>{run.goal}</strong>
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="panel none">Belum ada. Tiap tugas yang beres ditenun jadi kain sendiri, terus muncul di sini.</p>
      )}
    </section>
  );
}

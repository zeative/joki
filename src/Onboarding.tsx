import { useEffect, useRef, useState } from "react";
import { call, type Access, type Status } from "./api";
import type { Joki } from "./App";
import { ACCESS, COLORS, find, keysOf, missing, missingAccess, PATTERNS, PROVIDERS } from "./data";
import { Detail } from "./Engine";
import { Icon } from "./icons";
import { Jersey, Mark, Silk } from "./parts";

const STEPS = [
  ["seragam", "Seragam"],
  ["izin", "Izin"],
  ["otak", "Otak"],
  ["coba", "Coba"],
] as const;
const WORDS = {
  seragam: ["Hai, aku Joki. Pilihin seragamku, dong.", "Aku ngerjain kerjaan di laptop kamu, disuruh lewat suara. Baju ini yang bakal kamu lihat tiap aku kerja."],
  izin: ["Kasih aku tangan dan telinga", "macOS bakal nanya satu-satu, dan semuanya bisa kamu cabut kapan aja."],
  otak: ["Pasang otaknya", "Ini yang baca layar dan mutusin langkahnya. Nanti bisa diganti kapan aja."],
  coba: ["Coba suruh aku sesuatu", "Cukup panggil sekali. Aku terus dengerin sampai kamu bilang “udahan”."],
};

type Props = { joki: Joki; status: Status; problem: string; onAccess: (a: Access) => void };

export function Onboarding({ joki, status, problem, onAccess }: Props) {
  const { state, save } = joki;
  const { settings } = state;
  const { look } = settings;
  const [at, setAt] = useState(0);
  const step = STEPS[at][0];
  const [title, about] = WORDS[step];
  const heading = useRef<HTMLHeadingElement>(null);

  // Izin dikasih di System Settings, jadi statusnya dipantau dari sini.
  useEffect(() => {
    if (step !== "izin") return;
    const t = setInterval(() => void call<Access>("get_access").then(onAccess), 1000);
    return () => clearInterval(t);
  }, [step, onAccess]);
  useEffect(() => heading.current?.focus(), [at]);

  const unfinished = (step === "izin" && missingAccess(state).length > 0)
    || (step === "otak" && !!missing(state, "brain", settings.brain.provider));
  const next = () => (at < STEPS.length - 1 ? setAt(at + 1) : void save({ onboarded: true }));

  return (
    <div className="deck intro">
      <header data-tauri-drag-region>
        <span className="logo"><Mark look={look} size={28} /></span>
        <strong>Joki</strong>
        <ol>
          {STEPS.map(([id, name], i) => (
            <li key={id} data-done={i < at || undefined} aria-current={i === at ? "step" : undefined}>{name}</li>
          ))}
        </ol>
      </header>
      <main key={step}>
        <div className="say">
          <h1 ref={heading} tabIndex={-1}>{title}</h1>
          <p>{about}</p>
        </div>
        {step === "seragam" && (
          <>
            <div className="rack panel">
              {COLORS.map(({ name, ...c }) => (
                <button key={name} aria-label={name} aria-pressed={c.a === look.a} onClick={() => save({ look: { ...look, ...c } })}>
                  <Jersey look={{ ...c, pattern: look.pattern }} />
                </button>
              ))}
            </div>
            <div className="cuts" role="group" aria-label="Pola">
              {PATTERNS.map(([pattern, name]) => (
                <button key={pattern} aria-pressed={pattern === look.pattern} onClick={() => save({ look: { ...look, pattern } })}>
                  <Silk look={{ ...look, pattern }} size={40} />{name}
                </button>
              ))}
            </div>
          </>
        )}
        {step === "izin" && (
          <ul className="grants">
            {ACCESS.map(({ id, name, why, icon, need }) => {
              const on = state.access[id];
              return (
                <li key={id} className={on ? "satin-b" : "panel"} data-need={need || undefined}>
                  <span className="patch"><Icon name={icon} /></span>
                  <h2>{name}</h2>
                  <p>{why}</p>
                  {on ? <strong>Aktif</strong> : <button className={need ? "pill" : "pill quiet"} onClick={() => call("request_access", { kind: id })}>Izinkan</button>}
                </li>
              );
            })}
          </ul>
        )}
        {step === "otak" && (
          <div className="engine panel">
            <nav aria-label="Pilihan otak">
              {PROVIDERS.brain.map((p) => (
                <button key={p.id} aria-pressed={p.id === settings.brain.provider} onClick={() => save({ brain: { ...settings.brain, provider: p.id } })}>
                  {p.name}<small>{p.where === "laptop" ? "Di laptop" : ""}</small>
                </button>
              ))}
            </nav>
            <Detail key={settings.brain.provider} joki={joki} part="brain" p={find("brain", settings.brain.provider)} />
          </div>
        )}
        {step === "coba" && <Try keys={keysOf(settings.shortcut)} status={status} />}
      </main>
      <footer>
        {problem && <p className="lack" role="alert">{problem}</p>}
        {step === "izin" && !state.access.screen && !problem && <p>Screen Recording baru kebaca setelah Joki dibuka ulang. Boleh lanjut dulu.</p>}
        {at > 0 && <button className="pill quiet" onClick={() => setAt(at - 1)}>Balik</button>}
        <button className={unfinished ? "pill quiet" : "pill"} onClick={next}>
          {step === "coba" ? "Mulai pakai Joki" : unfinished ? "Lewati dulu" : "Lanjut"}
        </button>
      </footer>
    </div>
  );
}

function Try({ keys, status: { phase, text, note } }: { keys: string[]; status: Status }) {
  const said = {
    idle: "Tekan sekarang, terus bilang “Buka Notes”.",
    ready: `${text} Sekarang bilang yang lain, nggak usah pencet lagi.`,
    listening: text ? `“${text}”` : "Aku dengerin…",
    working: text,
    confirm: `${text}? Jawab di island, di atas layar.`,
    done: text,
    error: `${text} ${note}`,
  }[phase];
  return (
    <>
      <div className="try satin-b" data-phase={phase}>
        <div className="combo">{keys.map((k) => <kbd key={k}>{k}</kbd>)}</div>
        <p role="status">{said}</p>
      </div>
      <ul className="tips">
        <li className="panel"><h2>Berhenti kapan aja</h2><p>Bilang “stop” atau tekan Esc dua kali.</p></li>
        <li className="panel"><h2>Boleh nyela</h2><p>Ngomong aja waktu aku lagi ngomong, aku langsung diam.</p></li>
        <li className="panel"><h2>Aku nanya dulu</h2><p>Sebelum ngirim, ngehapus, atau bayar.</p></li>
      </ul>
    </>
  );
}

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
const TITLE = {
  seragam: "Pilih seragamku",
  izin: "Kasih izin",
  otak: "Pasang otak",
  coba: "Coba sekarang",
};

type Props = { joki: Joki; status: Status; problem: string; onAccess: (a: Access) => void };

export function Onboarding({ joki, status, problem, onAccess }: Props) {
  const { state, save } = joki;
  const { settings } = state;
  const { look } = settings;
  const [at, setAt] = useState(0);
  const step = STEPS[at][0];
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
        <h1 ref={heading} tabIndex={-1}>{TITLE[step]}</h1>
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
            {ACCESS.map(({ id, name, icon, need }) => {
              const on = state.access[id];
              return (
                <li key={id} className={on ? "satin-b" : "panel"} data-need={need || undefined}>
                  <span className="patch"><Icon name={icon} /></span>
                  <h2>{name}</h2>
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
        {at > 0 && <button className="pill quiet" onClick={() => setAt(at - 1)}>Balik</button>}
        <button className={unfinished ? "pill quiet" : "pill"} onClick={next}>
          {step === "coba" ? "Mulai" : unfinished ? "Lewati dulu" : "Lanjut"}
        </button>
      </footer>
    </div>
  );
}

function Try({ keys, status: { phase, text, note } }: { keys: string[]; status: Status }) {
  const said = {
    idle: "Tekan, terus bilang “Buka Notes”",
    ready: text || "Dengerin…",
    listening: text ? `“${text}”` : "Dengerin…",
    working: text,
    confirm: `${text}?`,
    done: text,
    error: `${text} ${note}`,
  }[phase];
  return (
      <div className="try satin-b" data-phase={phase}>
        <div className="combo">{keys.map((k) => <kbd key={k}>{k}</kbd>)}</div>
        <p role="status">{said}</p>
      </div>
  );
}

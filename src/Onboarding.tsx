import { t } from "./i18n";
import { useEffect, useRef, useState } from "react";
import { call, type Access, type Status } from "./api";
import type { Joki } from "./App";
import { accessHere, COLORS, find, keysOf, missing, missingAccess, PATTERNS, PROVIDERS } from "./data";
import { Detail, standing, useLogins } from "./Engine";
import { Icon } from "./icons";
import { Logo } from "./Logo";
import { here } from "./os";
import { AppIcon, Jersey, Silk } from "./parts";
import { Language } from "./Rules";

const STEPS = [
  ["theme", t("Theme")],
  ["permissions", t("Permissions")],
  ["brain", t("AI model")],
  ["ear", t("Speech to text")],
  ["try", t("Coba", "Try it")],
] as const;
const TITLE = {
  theme: t("Pilih seragam", "Pick a uniform"),
  permissions: t("Kasih permission", "Grant permissions"),
  brain: t("Pasang AI model", "Add an AI model"),
  ear: t("Pasang speech to text", "Add speech to text"),
  try: t("Coba sekarang", "Try it now"),
};

type Props = { joki: Joki; status: Status; problem: string; onAccess: (a: Access) => void };

export function Onboarding({ joki, status, problem, onAccess }: Props) {
  const { state, save } = joki;
  const { settings } = state;
  const { look } = settings;
  const [at, setAt] = useState(0);
  // Only what there is something to do for on this system.
  const steps = STEPS.filter(([id]) => (id !== "permissions" || accessHere(state).length > 0) && (id !== "ear" || state.hearing !== null));
  const step = steps[at][0];
  const heading = useRef<HTMLHeadingElement>(null);
  useLogins();

  // Permissions are granted in System Settings, so the status is monitored from here.
  useEffect(() => {
    if (step !== "permissions") return;
    const t = setInterval(() => void call<Access>("get_access").then(onAccess), 1000);
    return () => clearInterval(t);
  }, [step, onAccess]);
  useEffect(() => heading.current?.focus(), [at]);

  const unfinished = (step === "permissions" && missingAccess(state).length > 0)
    || ((step === "brain" || step === "ear") && !!missing(state, step, settings[step].provider));
  const next = () => (at < steps.length - 1 ? setAt(at + 1) : void save({ onboarded: true }));

  return (
    <div className="deck intro">
      <header data-tauri-drag-region>
        <AppIcon look={look} size={44} />
        <strong>Joki</strong>
        <Language joki={joki} />
        <ol>
          {steps.map(([id, name], i) => (
            <li key={id} data-done={i < at || undefined} aria-current={i === at ? "step" : undefined}>{name}</li>
          ))}
        </ol>
      </header>
      <main key={step}>
        <h1 ref={heading} tabIndex={-1}>{TITLE[step]}</h1>
        {step === "theme" && (
          <>
            <div className="rack panel">
              {COLORS.map(({ name, ...c }) => (
                <button key={name} aria-label={name} aria-pressed={c.a === look.a} onClick={() => save({ look: { ...look, ...c } })}>
                  <Jersey look={{ ...c, pattern: look.pattern }} />
                </button>
              ))}
            </div>
            <div className="cuts" role="group" aria-label={t("Pola", "Pattern")}>
              {PATTERNS.map(([pattern, name]) => (
                <button key={pattern} aria-pressed={pattern === look.pattern} onClick={() => save({ look: { ...look, pattern } })}>
                  <Silk look={{ ...look, pattern }} size={40} />{name}
                </button>
              ))}
            </div>
          </>
        )}
        {step === "permissions" && (
          <ul className="grants">
            {accessHere(state).map(({ id, name, icon, need }) => {
              const on = state.access[id];
              return (
                <li key={id} className={on ? "satin-b" : "panel"} data-need={need || undefined}>
                  <span className="patch"><Icon name={icon} /></span>
                  <h2>{name}</h2>
                  {on ? <strong>{t("Aktif", "On")}</strong> : <button className={need ? "pill" : "pill quiet"} onClick={() => call("request_access", { kind: id })}>{t("Izinkan", "Allow")}</button>}
                </li>
              );
            })}
          </ul>
        )}
        {(step === "brain" || step === "ear") && (
          <div className="engine panel">
            <nav aria-label={step === "brain" ? t("AI model") : t("Speech to text")}>
              {PROVIDERS[step].map((p) => (
                <button key={p.id} aria-pressed={p.id === settings[step].provider} onClick={() => save({ [step]: { ...settings[step], provider: p.id } })}>
                  <Logo id={p.mark ?? p.id} /><span>{p.name}</span><small>{p.where === "laptop" ? t("Local") : p.where === "login" ? standing(state, step, p) : ""}</small>
                </button>
              ))}
            </nav>
            <Detail key={step + settings[step].provider} joki={joki} part={step} p={find(step, settings[step].provider)} />
          </div>
        )}
        {step === "try" && <Try keys={keysOf(settings.shortcut)} status={status} />}
      </main>
      <footer>
        {step === "permissions" && state.limits.map((l) => <p key={l} className="lack">{l}</p>)}
        {problem && <p className="lack" role="alert">{problem}</p>}
        {at > 0 && <button className="pill quiet" onClick={() => setAt(at - 1)}>{t("Balik", "Back")}</button>}
        <button className={unfinished ? "pill quiet" : "pill"} onClick={next}>
          {step === "try" ? t("Mulai", "Start") : unfinished ? t("Skip") : t("Lanjut", "Next")}
        </button>
      </footer>
    </div>
  );
}

function Try({ keys, status: { phase, text, note } }: { keys: string[]; status: Status }) {
  const said = {
    idle: here(
      t("Tekan, terus bilang “Buka Notes”", "Press it, then say “Open Notes”"),
      t("Tekan, terus bilang “Buka Notepad”", "Press it, then say “Open Notepad”"),
      t("Tekan, terus bilang “Buka Files”", "Press it, then say “Open Files”"),
    ),
    ready: text || t("Dengerin…", "Listening…"),
    listening: text ? t(`“${text}”`, `“${text}”`) : t("Dengerin…", "Listening…"),
    working: text,
    confirm: t(`${text}?`, `${text}?`),
    ask: text,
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

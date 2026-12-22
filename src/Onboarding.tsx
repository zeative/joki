import { useEffect, useRef, useState } from "react";
import { call, type Access, type Status } from "./api";
import type { Joki } from "./App";
import { Colors, Patterns } from "./Appearance";
import { ACCESS, find, keysOf, missing, missingAccess, PROVIDERS } from "./data";
import { Detail } from "./Engine";
import { Mark } from "./parts";

const STEPS = ["seragam", "izin", "otak", "coba"] as const;

type Props = { joki: Joki; status: Status; problem: string; onAccess: (a: Access) => void };

export function Onboarding({ joki, status, problem, onAccess }: Props) {
  const { state, save } = joki;
  const { settings } = state;
  const [at, setAt] = useState(0);
  const step = STEPS[at];
  const lacking = missingAccess(state);
  const brain = missing(state, "brain", settings.brain.provider);
  const heading = useRef<HTMLHeadingElement>(null);

  // Izin dikasih di System Settings, jadi statusnya dipantau dari sini.
  useEffect(() => {
    if (step !== "izin") return;
    const t = setInterval(() => void call<Access>("get_access").then(onAccess), 1000);
    return () => clearInterval(t);
  }, [step, onAccess]);
  useEffect(() => heading.current?.focus(), [at]);

  const title = {
    seragam: "Hai, aku Joki. Pilihin seragamku, dong.",
    izin: "Kasih aku mata, telinga, dan tangan",
    otak: "Pasang otaknya",
    coba: "Coba suruh aku sesuatu",
  }[step];
  const unfinished = (step === "izin" && lacking.length > 0) || (step === "otak" && !!brain);
  const next = () => (at < STEPS.length - 1 ? setAt(at + 1) : void save({ onboarded: true }));

  return (
    <div className="onboarding">
      <div className="poster satin-a" data-tauri-drag-region>
        <Mark look={settings.look} size={230} />
        <div className="hem">
          <div className="weave">
            {STEPS.map((s, i) => (
              <i key={s} style={{ flexGrow: i <= at ? 1 : 0 }} />
            ))}
            <span style={{ flexGrow: STEPS.length - at - 1 }} />
          </div>
        </div>
      </div>
      <div className="sheet">
        <div className="content" key={step}>
          <h1 ref={heading} tabIndex={-1}>{title}</h1>
          {step === "seragam" && (
            <>
              <p>Aku ngerjain kerjaan di laptop kamu, disuruh lewat suara. Seragam ini yang bakal kamu lihat tiap aku kerja.</p>
              <Colors look={settings.look} onChange={(look) => save({ look })} />
              <Patterns look={settings.look} onChange={(look) => save({ look })} />
            </>
          )}
          {step === "izin" && (
            <>
              <p>macOS bakal nanya satu-satu. Semuanya bisa dicabut kapan aja lewat System Settings.</p>
              <ul className="grants">
                {ACCESS.map(({ id, name, why }) => (
                  <li key={id} data-done={state.access[id] || undefined}>
                    <div><h2>{name}</h2><p>{why}</p></div>
                    {state.access[id] ? <strong>Aktif</strong> : <button onClick={() => call("request_access", { kind: id })}>Izinkan</button>}
                  </li>
                ))}
              </ul>
              {!state.access.screen && <p className="soft">Screen Recording baru kebaca setelah Joki dibuka ulang, jadi boleh lanjut dulu.</p>}
            </>
          )}
          {step === "otak" && (
            <>
              <p>Otak yang baca layar dan mutusin langkahnya. Nanti bisa diganti kapan aja.</p>
              <label className="choose">Provider
                <select value={settings.brain.provider} onChange={(e) => save({ brain: { ...settings.brain, provider: e.target.value } })}>
                  {PROVIDERS.brain.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                </select>
              </label>
              <Detail key={settings.brain.provider} joki={joki} part="brain" p={find("brain", settings.brain.provider)} />
            </>
          )}
          {step === "coba" && <Try keys={keysOf(settings.shortcut)} status={status} />}
        </div>
        {problem && <p className="lack" role="alert">{problem}</p>}
        <div className="actions">
          <button className={unfinished ? undefined : "solid"} onClick={next}>
            {step === "coba" ? "Mulai pakai Joki" : unfinished ? "Lewati dulu" : "Lanjut"}
          </button>
          {at > 0 && <button onClick={() => setAt(at - 1)}>Balik</button>}
        </div>
      </div>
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
      <div className="combo">{keys.map((k) => <kbd key={k}>{k}</kbd>)}</div>
      <p className="said" role="status">{said}</p>
      <ul className="brakes">
        <li>Cukup panggil sekali. Aku terus dengerin sampai kamu bilang “udahan”.</li>
        <li>Mau tugasnya dihentikan? Bilang “stop” atau tekan Esc dua kali.</li>
        <li>Sebelum ngirim, ngehapus, atau bayar, aku selalu nanya dulu.</li>
      </ul>
    </>
  );
}

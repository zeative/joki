import { useEffect, useState } from "react";
import { IDLE, type Look, type Settings, type Status } from "../../src/api";
import { attachedTo, Island } from "../../src/Island";
import { Icon } from "../../src/icons";
import { ARROW } from "../../src/Overlay";
import { Pick } from "../../src/parts";
import { t } from "./i18n";

type Mode = Settings["mode"];
/** A small job, to feel what each mode asks. Nothing is really done. */
const JOB = [
  { text: t("Klik “Rani” di Mail", "Click “Rani” in Mail") },
  { text: t("Ketik “Jadi jam tiga ya” di Mail", "Type “Let’s make it three” in Mail") },
  { text: t("Klik “Send” di Mail", "Click “Send” in Mail"), serious: t("ini bakal ngirim sesuatu", "this will send something") },
];
const ASKS: Record<Mode, string> = {
  manual: t("Nanya sebelum tiap klik dan ketikan.", "Asks before every click and keystroke."),
  auto: t("Nanya sebelum hal serius yang nggak kamu minta, dan selalu sebelum bayar.", "Asks before anything serious you did not ask for, and always before paying."),
  full: t("Nggak pernah nanya, termasuk waktu bayar.", "Never asks, not even before paying."),
};
const nothing = () => {};

export function Reins({ look }: { look: Look }) {
  const [mode, setMode] = useState<Mode>("auto");
  const [step, setStep] = useState(JOB.length - 1);
  const [over, setOver] = useState<Status>();
  const now = JOB[step];
  const asks = !!now && (mode === "manual" || (mode === "auto" && !!now.serious));

  useEffect(() => {
    if (over || asks) return;
    const next = setTimeout(() => (step < JOB.length - 1 ? setStep(step + 1) : setOver({ ...IDLE, phase: "done", text: t("Udah terkirim.", "Sent.") })), 1300);
    return () => clearTimeout(next);
  }, [asks, over, step]);

  const again = () => {
    setOver(undefined);
    setStep(0);
  };
  const answer = (yes: boolean) => {
    if (!yes) setOver({ ...IDLE, phase: "ready", text: t("Oke, nggak jadi.", "Okay, I won’t.") });
    else if (step < JOB.length - 1) setStep(step + 1);
    else setOver({ ...IDLE, phase: "done", text: t("Udah terkirim.", "Sent.") });
  };
  const status = over ?? { ...IDLE, phase: asks ? "confirm" as const : "working" as const, text: now.text, note: asks ? now.serious ?? "" : "" };
  const stop = () => setOver({ ...IDLE, phase: "ready", text: t("Berhenti.", "Stopped.") });

  return (
    <section className="band blue reins">
      <Island big look={look} shape={attachedTo(0, 34)} status={status} onAnswer={answer} onTalk={again} onRetry={again} onOpen={nothing} onStop={stop} />
      <div className="wide">
        <div className="gears" data-mode={mode}>
          <h2>{t("Kendalinya tetap di kamu.", "You hold the reins.")}</h2>
          <div className="modes" data-mode={mode}>
            <Pick label="Mode" options={[["manual", "Manual"], ["auto", "Auto"], ["full", "Full control"]]} value={mode} onChange={(m) => { setMode(m); again(); }} />
          </div>
          <p role="status">{ASKS[mode]}</p>
        </div>
        <ul className="rules">
          <li><span><kbd>Esc</kbd><kbd>Esc</kbd></span>{t("atau bilang “stop”, langsung berhenti", "or say “stop”, and it stops")}</li>
          <li><span><svg width="26" height="38" viewBox="-2 -2 18 26" aria-hidden><path d={ARROW} fill="var(--b)" stroke="#fff" strokeWidth="1.8" strokeLinejoin="round" /></svg></span>{t("Gerakin mouse, Joki nunggu", "Move the mouse and Joki waits")}</li>
          <li><span className="dots" aria-hidden><i /><i /><i /><i /><i /></span>{t("Kolom password nggak pernah dibaca atau diisi", "Password fields are never read or filled")}</li>
          <li><span><Icon name="block" size={30} /></span>{/* Exactly what `ALWAYS_BLOCKED` in `policy.rs` covers. */ t("Password manager, BCA, Mandiri, BRI, dan BNI nggak disentuh. Yang lain tinggal ditambah.", "Password managers, crypto wallets and PayPal are off limits. Add your own bank.")}</li>
          <li><span><Icon name="permissions" size={30} /></span>{t("API key disimpan di keychain, cuma dikirim ke provider-nya", "API keys stay in your keychain and only go to their provider")}</li>
        </ul>
      </div>
    </section>
  );
}

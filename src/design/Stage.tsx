import { useEffect, useState, type CSSProperties } from "react";
import { attachedTo, FLOATING, Island } from "../Island";
import { ARROW } from "../Overlay";
import { useIsland } from "../useIsland";
import { REPLY } from "./demo";

/** A fake screen: the Mail app being worked on by Joki, with the real island on top. */
export function Stage({ notch }: { notch: boolean }) {
  const island = useIsland();
  const { status, look } = island;
  const { phase, text } = status;
  const [typed, setTyped] = useState(0);
  const writing = phase === "working" && text.startsWith("Ketik");

  useEffect(() => {
    if (phase === "listening") setTyped(0);
    if (!writing) return;
    const t = setInterval(() => setTyped((n) => n + 1), 45);
    return () => clearInterval(t);
  }, [phase, writing]);

  const sent = phase === "done" && text.includes("terkirim");
  const cursor = phase === "confirm" || text.includes("Kirim") ? "send" : text.includes("Rani") && !writing ? "mail" : "text";
  return (
    <div className={`stage ${notch ? "" : "plain"}`} style={{ "--a": look.a, "--b": look.b } as CSSProperties}>
      <div className="menubar" aria-hidden><b>Mail</b><span>File</span><span>Edit</span><span className="clock">Sel 14.52</span></div>
      <div className="mail" aria-hidden>
        <div className="bar"><i /><i /><i /></div>
        <div className="inbox">
          <p className="open"><b>Rani</b>Meeting besok jam berapa?</p>
          <p><b>Bagas</b>Revisi logo v3</p>
          <p><b>Tokopedia</b>Pesanan kamu dikirim</p>
        </div>
        <div className="compose">
          <p className="to">Ke Rani</p>
          <p className="reply">{REPLY.slice(0, typed)}{writing && <span className="caret" />}</p>
          <span className={`send ${phase === "confirm" ? "marked" : ""}`}>{sent ? "Terkirim" : "Kirim"}</span>
        </div>
        {(phase === "working" || phase === "confirm") && (
          <span className={`cursor at-${cursor}`}><svg width="22" height="30" viewBox="-2 -2 18 25"><path d={ARROW} fill={look.b} stroke="#fff" strokeWidth="2" strokeLinejoin="round" /></svg></span>
        )}
      </div>
      <Island {...island} shape={island.floating ? FLOATING : attachedTo(notch ? 168 : 0, notch ? 34 : 24)} />
    </div>
  );
}

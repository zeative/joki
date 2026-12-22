import { useEffect, useState, type CSSProperties } from "react";
import { attachedTo, FLOATING, Island } from "../Island";
import { Mark } from "../parts";
import { useIsland } from "../useIsland";
import { REPLY } from "./demo";

/** Layar tiruan: app Mail yang lagi dikerjain Joki, dengan island asli di atasnya. */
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
          <span className={`cursor at-${cursor}`}><Mark look={look} size={52} /></span>
        )}
      </div>
      <Island {...island} shape={island.floating ? FLOATING : attachedTo(notch ? 168 : 0, notch ? 34 : 24)} />
    </div>
  );
}

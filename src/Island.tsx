import { t } from "./i18n";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { Look, Mic, Phase, Status } from "./api";
import { clock } from "./data";
import { Silk } from "./parts";

const WIDTH: Record<Phase, number> = { idle: 0, ready: 340, listening: 400, working: 372, confirm: 412, ask: 412, done: 320, error: 372 };
const TITLE: Record<Phase, string> = {
  idle: "Joki",
  ready: t("Dengerin", "Listening"),
  listening: t("Dengerin", "Listening"),
  working: t("Lagi dikerjain", "Working"),
  confirm: t("Lanjut?", "Go ahead?"),
  ask: t("Joki nanya", "Joki asks"),
  done: t("Beres", "Done"),
  error: t("Berhenti", "Stopped"),
};
const GLYPH: Partial<Record<Phase, string>> = {
  ready: "M4 4l8 8M12 4l-8 8",
  ask: "M5.8 6a2.2 2.2 0 1 1 3.4 1.9c-.8.5-1.2.9-1.2 1.8M8 12.4v.1",
  confirm: "M5.8 6a2.2 2.2 0 1 1 3.4 1.9c-.8.5-1.2.9-1.2 1.8M8 12.4v.1",
  done: "M3.5 8.5l3 3 6-7",
  error: "M8 3.5v5.5M8 12.2v.1",
};

const MIC = "M8 2.5a2 2 0 0 1 2 2v3a2 2 0 0 1-4 0v-3a2 2 0 0 1 2-2ZM4 7.5a4 4 0 0 0 8 0M8 11.5v2";

/** `attached`: nempel di pinggir atas layar, membungkus `notch` kalau ada. Ukurannya dalam piksel CSS. */
export type Shape = { attached: boolean; notch: number; bar: number };
export const FLOATING: Shape = { attached: false, notch: 0, bar: 40 };
/** Di layar tanpa notch, island-nya jadi notch-nya sendiri. */
export const attachedTo = (notch: number, menuBar: number): Shape => ({ attached: true, notch, bar: Math.max(menuBar, 30) });

export type IslandProps = {
  status: Status;
  look: Look;
  shape: Shape;
  big?: boolean;
  previous?: string;
  /** Yang lagi diomongin user selama Joki kerja. */
  heard?: string;
  elapsed: number;
  mic?: Mic;
  onMute?: () => void;
  onTalk: () => void;
  onStop: () => void;
  onRetry: () => void;
  onOpen: () => void;
  onAnswer: (yes: boolean) => void;
  onSize?: (width: number, height: number) => void;
};

export function Island(p: IslandProps) {
  const { look, shape, onSize } = p;
  const { phase, text, note, setup } = p.status;
  const muted = p.mic === "muted";
  const body = useRef<HTMLDivElement>(null);
  const [inner, setInner] = useState(0);
  const scale = p.big ? 1.18 : 1;
  // Tanpa isi, island-nya mengecil jadi pil.
  const bare = phase === "idle" || (phase === "ready" && !text);
  const width = Math.max((bare ? 0 : WIDTH[phase]) * scale, shape.notch + (shape.attached && !shape.notch ? 112 : 84));
  const height = shape.bar + (bare ? 0 : inner);

  useEffect(() => {
    const el = body.current!;
    const ro = new ResizeObserver(() => setInner(el.offsetHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useEffect(() => onSize?.(width, height), [onSize, width, height]);

  const content: Record<Phase, ReactNode> = {
    idle: null,
    ready: text ? <p className="now long">{text}</p> : null,
    listening: <p className="heard">{text || <span className="soft">{muted ? t("Mic mati", "Mic is off") : t("Dengerin…", "Listening…")}</span>}</p>,
    working: (
      <div className="split">
        <div>
          {p.previous && <p className="soft short">{p.previous}</p>}
          <p className="now short">{text}</p>
          {p.heard ? <p className="soft short">{t("Kamu", "You")}: “{p.heard}”</p> : note && <p className="think">{note}</p>}
        </div>
        <button onClick={p.onStop}>Stop</button>
      </div>
    ),
    confirm: (
      <>
        <p className="now long">{text}?</p>
        {note && <p className="soft">{note[0].toUpperCase() + note.slice(1)}</p>}
        <div className="answers">
          <button className="go" onClick={() => p.onAnswer(true)}>{t("Ya", "Yes")}</button>
          <button onClick={() => p.onAnswer(false)}>{t("Jangan", "No")}</button>
        </div>
      </>
    ),
    ask: <p className="now long">{text}</p>,
    done: <p className="now long">{text}</p>,
    error: (
      <div className="split">
        <div>
          <p className="now long">{text}</p>
          {note && <p className="soft">{note}</p>}
        </div>
        {setup ? (
          <button className="go" onClick={p.onOpen}>{t("Buka Joki", "Open Joki")}</button>
        ) : (
          <button className="go" onClick={p.onRetry}>{t("Ulangi", "Retry")}</button>
        )}
      </div>
    ),
  };

  const style = {
    "--w": `${width}px`,
    "--bar": `${shape.bar}px`,
    "--body": `${bare ? 0 : inner}px`,
    "--scale": scale,
    "--a": look.a,
    "--b": look.b,
    "--ink": look.ink,
  } as CSSProperties;

  return (
    <section className={`island ${shape.attached ? "attached" : "floating"}`} data-phase={phase} data-bare={bare || undefined} data-muted={muted || undefined} data-thinking={(phase === "working" && !!note) || undefined} style={style} aria-label="Joki">
      <div className="ears">
        <button className="talk" onClick={p.onTalk} aria-label={phase === "listening" || phase === "ready" ? t("Selesai", "End conversation") : t("Ngomong ke Joki", "Talk to Joki")}>
          <Silk look={look} phase={phase} />
        </button>
        <span className="title" role="status">{TITLE[phase]}</span>
        <div className="tools">
          {phase === "working" && <span className="time">{clock(p.elapsed)}</span>}
          {p.mic && p.mic !== "off" && phase !== "confirm" && (
            <button className="talk mic" onClick={p.onMute} aria-pressed={muted} aria-label={muted ? "Unmute mic" : "Mute mic"}>
              <svg className="glyph" viewBox="0 0 16 16" aria-hidden><path d={MIC} />{muted && <path className="slash" d="M3 2.5l10 11" />}</svg>
            </button>
          )}
          {phase === "ready" ? (
            <button className="talk" onClick={p.onTalk} aria-label={t("Selesai", "End conversation")}>
              <svg className="glyph" viewBox="0 0 16 16" aria-hidden><path d={GLYPH.ready} /></svg>
            </button>
          ) : phase === "idle" ? (
            <button className="talk" onClick={p.onOpen} aria-label={t("Buka Joki", "Open Joki")}>
              <svg className="glyph" viewBox="0 0 16 16" aria-hidden><path d="M2.5 5h5M11.5 5h2M2.5 11h2M8.5 11h5M9.5 3.2v3.6M6.5 9.2v3.6" /></svg>
            </button>
          ) : GLYPH[phase] && (
            <svg className="glyph" viewBox="0 0 16 16" aria-hidden><path d={GLYPH[phase]} /></svg>
          )}
        </div>
      </div>
      <div className="clip">
        <div ref={body} className="body">
          <div className="fresh" key={phase}>{content[phase]}</div>
        </div>
      </div>
    </section>
  );
}

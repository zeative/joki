import { t } from "./i18n";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import type { Look, Mic, Phase, Status } from "./api";
import { Silk } from "./parts";
import type { Shell } from "./useIsland";

/** The maximum width of the text, before it wraps to a new line. */
const TEXT = 240;
/** While code runs, the island widens immediately. */
const CODE = 372;
/** The widest row when the text is below the notch. */
const UNDER = 300;
const EDGE = 12;
const ICON = 18;
const GAP = 10;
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
const GLYPH = {
  error: "M12.6 8a4.6 4.6 0 1 1-1.5-3.4M11.4 2.4v2.4H9",
  ask: "M5.8 6a2.2 2.2 0 1 1 3.4 1.9c-.8.5-1.2.9-1.2 1.8M8 12.4v.1",
  done: "M3.5 8.5l3 3 6-7",
};
const CLOSE = "M4 4l8 8M12 4l-8 8";
const TUNE = "M2.5 5h5M11.5 5h2M2.5 11h2M8.5 11h5M9.5 3.2v3.6M6.5 9.2v3.6";

const MIC = "M8 2.5a2 2 0 0 1 2 2v3a2 2 0 0 1-4 0v-3a2 2 0 0 1 2-2ZM4 7.5a4 4 0 0 0 8 0M8 11.5v2";

/** `attached`: attached to the top edge of the screen, wrapping `notch` if there is one. Sizes are in CSS pixels. */
export type Shape = { attached: boolean; notch: number; bar: number };
export const FLOATING: Shape = { attached: false, notch: 0, bar: 34 };
/** On a screen without a notch, the island becomes its own notch. */
export const attachedTo = (notch: number, menuBar: number): Shape => ({ attached: true, notch, bar: Math.max(menuBar, 30) });

export type IslandProps = {
  status: Status;
  look: Look;
  shape: Shape;
  big?: boolean;
  /** What the user is saying while Joki works. */
  heard?: string;
  mic?: Mic;
  part?: [number, number];
  shell?: Shell;
  onMute?: () => void;
  onTalk: () => void;
  onStop: () => void;
  onRetry: () => void;
  onOpen: () => void;
  onAnswer: (yes: boolean) => void;
  onSize?: (width: number, height: number) => void;
};

/** The original command, and its output, which keeps growing. */
function Terminal({ shell }: { shell: Shell }) {
  const out = shell.out.replace(/\x1b\[[0-9;]*[A-Za-z]/g, "").replace(/[^\n]*\r(?!\n)/g, "").trimEnd().split("\n").slice(-5).join("\n");
  return (
    <div className="terminal" data-over={shell.over || undefined}>
      <pre className="code">{shell.code.trim()}</pre>
      {out && <pre className="out">{out}</pre>}
    </div>
  );
}

export function Island(p: IslandProps) {
  const { look, shape, onSize } = p;
  const { phase, text, note, setup } = p.status;
  const muted = p.mic === "muted";
  const body = useRef<HTMLDivElement>(null);
  const [inner, setInner] = useState({ w: 0, h: 0 });
  const scale = p.big ? 1.18 : 1;
  // There is no text yet, so a small pill is enough: the sound is already visible from its line.
  const bare = phase === "idle" || (!text && (phase === "ready" || phase === "listening"));
  // Without a notch, everything fits in one row as tall as the menu bar.
  const row = !shape.notch;
  const mic = !!p.mic && p.mic !== "off" && phase !== "confirm";
  const icon = phase !== "confirm" && !(phase === "error" && setup);
  const tools = Number(mic) + Number(icon);
  const side = EDGE + tools * ICON + Math.max(0, tools - 1) * GAP;
  const lead = EDGE + ICON + GAP;
  const pill = row ? lead + side : shape.notch + 2 * (Math.max(side, EDGE + ICON) + 6);
  // While speaking, the width grows in steps so it does not jitter with every word.
  const wide = phase === "listening" ? Math.ceil(inner.w / 48) * 48 : inner.w;
  const width = bare ? pill : Math.max(pill, row ? lead + wide + (tools ? GAP : 0) + side : wide);
  // More than one line. The difference covers the bottom gap that also widens when it is tall.
  const tall = !bare && (!row || inner.h > shape.bar + 8);
  const height = bare ? shape.bar : row ? Math.max(shape.bar, inner.h) : shape.bar + inner.h;

  useEffect(() => {
    const el = body.current!;
    const ro = new ResizeObserver(() => setInner({ w: el.offsetWidth, h: el.offsetHeight }));
    ro.observe(el, { box: "border-box" });
    return () => ro.disconnect();
  }, []);
  useEffect(() => onSize?.(width, height), [onSize, width, height]);

  const open = <button className="go" onClick={p.onOpen}>{t("Buka Joki", "Open Joki")}</button>;
  const shell = phase === "working" || phase === "confirm" ? p.shell : undefined;
  const part = p.part && <span className="part">{p.part[0]}/{p.part[1]}</span>;
  const content: Record<Phase, ReactNode> = {
    idle: null,
    ready: text && <p className="long">{text}</p>,
    listening: <div className="tail"><p>{text}</p></div>,
    // One line: what you are saying, what is being thought about, or what is being worked on.
    working: (
      <>
        {p.heard ? <p className="soft line">{t(`“${p.heard}”`, `“${p.heard}”`)}</p> : <p className="line">{part}{note ? <span className="think">{note}</span> : text}</p>}
        {shell && <Terminal shell={shell} />}
      </>
    ),
    confirm: (
      <>
        <p className="long">{t(`${text}?`, `${text}?`)}</p>
        {note && <p className="soft">{note[0].toUpperCase() + note.slice(1)}</p>}
        {shell && <Terminal shell={shell} />}
        <div className="answers">
          <button className="go" onClick={() => p.onAnswer(true)}>{t("Ya", "Yes")}</button>
          <button onClick={() => p.onAnswer(false)}>{t("Jangan", "No")}</button>
        </div>
      </>
    ),
    ask: <p className="long">{text}</p>,
    done: <p className="long">{text}</p>,
    error: (
      <>
        <p className="long">{text}</p>
        {note && <p className="soft">{note}</p>}
        {setup && <div className="answers">{open}</div>}
      </>
    ),
  };
  const glyph = (d: string) => <svg className="glyph" viewBox="0 0 16 16" aria-hidden><path d={d} /></svg>;
  const button = (label: string, act: () => void, d: string) => <button className="talk" onClick={act} aria-label={label}>{glyph(d)}</button>;
  const corner = {
    idle: () => button(t("Buka Joki", "Open Joki"), p.onOpen, TUNE),
    ready: () => button(t("Selesai", "End conversation"), p.onTalk, CLOSE),
    listening: () => button(t("Selesai", "End conversation"), p.onTalk, CLOSE),
    working: () => <button className="talk halt" onClick={p.onStop} aria-label={t("Stop")}><i /></button>,
    error: () => button(t("Ulangi", "Retry"), p.onRetry, GLYPH.error),
    confirm: () => null,
    ask: () => glyph(GLYPH.ask),
    done: () => glyph(GLYPH.done),
  }[phase];

  const style = {
    "--w": `${width}px`,
    "--bar": `${shape.bar}px`,
    "--h": `${height}px`,
    "--lead": `${row ? lead : 0}px`,
    "--col": `${(shell ? CODE : row ? TEXT : UNDER) * scale}px`,
    "--scale": scale,
    "--a": look.a,
    "--b": look.b,
    "--ink": look.ink,
  } as CSSProperties;

  return (
    <section
      className={`island ${shape.attached ? "attached" : "floating"} ${row ? "row" : "under"}`}
      data-phase={phase}
      data-bare={bare || undefined}
      data-tall={tall || undefined}
      data-muted={muted || undefined}
      data-thinking={(phase === "working" && !!note) || undefined}
      style={style}
      aria-label="Joki"
    >
      <span className="title" role="status">{TITLE[phase]}</span>
      <div className="clip">
        <div ref={body} className="body">
          <div className="fresh" key={phase}>{content[phase]}</div>
        </div>
      </div>
      <button className="talk face" onClick={p.onTalk} aria-label={phase === "listening" || phase === "ready" ? t("Selesai", "End conversation") : t("Ngomong ke Joki", "Talk to Joki")}>
        <Silk look={look} phase={phase} size={18} />
      </button>
      <div className="tools">
        {mic && (
          <button className="talk mic" onClick={p.onMute} aria-pressed={muted} aria-label={muted ? t("Unmute mic") : t("Mute mic")}>
            <svg className="glyph" viewBox="0 0 16 16" aria-hidden><path d={MIC} />{muted && <path className="slash" d="M3 2.5l10 11" />}</svg>
          </button>
        )}
        {icon && corner()}
      </div>
    </section>
  );
}

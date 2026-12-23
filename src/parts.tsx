import { useEffect, useId, useRef, useState, type CSSProperties, type InputHTMLAttributes, type ReactNode } from "react";
import satin from "./fabric/satin-c.webp";
import type { Look, Phase, Run } from "./api";
import { fabric, paint } from "./icon";

/** The jockey uniform. The line follows your voice while listening and gallops while working. */
export function Silk({ look, phase = "idle", size = 20 }: { look: Look; phase?: Phase; size?: number }) {
  const style = { "--a": look.a, "--b": look.b, "--size": `${size}px` } as CSSProperties;
  return (
    <span className={`silk ${look.pattern}`} data-phase={phase} style={style} aria-hidden>
      <i /><i /><i /><i /><i />
    </span>
  );
}

export const DOME = "M-27 0C-28 -22 -16 -35 1 -35S28 -22 27 0Z";
export const POINTER =
  "M30 26V88.5C30 91.2 33.2 92.5 35.1 90.6L46.6 79.4L54.4 97.2C55 98.7 56.8 99.4 58.3 98.7L66.2 95.2C67.7 94.5 68.4 92.8 67.7 91.3L60.1 73.9H76.2C78.9 73.9 80.2 70.7 78.3 68.8Z";
export const STRIPES = "M-18 .9C-19 -15 -12 -29 1 -35C-6 -27 -8 -14 -7 .9ZM8 .9C9 -14 7 -27 1 -35C14 -29 20 -15 18 .9Z";
export const PEAK = "M27 3.5H-24C-36 3.5 -45 6.5 -50.5 12C-52.6 14.2 -51 17.6 -48 17C-36 14.6 -22 13.5 27 13.5C29.8 13.5 31 11.6 31 8.5S29.8 3.5 27 3.5Z";
const TILT = "translate(40 33) rotate(-24) scale(.88)";

/** The logo: a cursor wearing a jockey cap. The source is in `assets/logo.svg`. */
export function Mark({ look, size = 28 }: { look: Look; size?: number }) {
  const id = useId();
  return (
    <svg className="mark" width={(size * 94) / 106} height={size} viewBox="-9 -5 94 106" aria-hidden>
      <mask id={id} maskUnits="userSpaceOnUse" x="0" y="0" width="110" height="110">
        <rect width="110" height="110" fill="#fff" />
        <g transform={TILT} fill="#000" stroke="#000" strokeWidth="9" strokeLinejoin="round">
          <path d={DOME} />
          <path d="M27 -1H-24C-36 3.5 -45 6.5 -50.5 12C-52.6 14.2 -51 17.6 -48 17C-36 14.6 -22 13.5 27 13.5C29.8 13.5 31 11.6 31 8.5S29.8 -1 27 -1Z" />
        </g>
      </mask>
      <path
        mask={`url(#${id})`}
        fill="currentColor"
        d={POINTER}
      />
      <g transform={TILT} fill={look.b}>
        <path d={DOME} />
        <path fill={look.a} d={STRIPES} />
        <circle cx="1" cy="-37" r="4.6" />
        <path d={PEAK} />
      </g>
    </svg>
  );
}

/** The app's own icon, with the uniform colour currently in use. */
export function AppIcon({ look, size }: { look: Look; size: number }) {
  const box = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let live = true;
    void fabric().then((img) => {
      const at = box.current;
      if (!live || !at) return;
      const sharp = Math.round(size * (window.devicePixelRatio || 1));
      at.width = at.height = sharp;
      at.getContext("2d")!.drawImage(paint(sharp, look, img, 0), 0, 0);
    });
    return () => { live = false; };
  }, [look.a, look.b, size]);
  return <canvas ref={box} className="appicon" style={{ width: size, height: size }} aria-hidden />;
}

const SHIRT = "M70 12C78 29 122 29 130 12L175 32C186 37 191 46 189 57L181 95C179 102 173 105 166 103L150 98V194C150 200 145 205 139 205H61C55 205 50 200 50 194V98L34 103C27 105 21 102 19 95L11 57C9 46 14 37 25 32Z";
const BODY: Record<Look["pattern"], ReactNode> = {
  garis: <path d="M68 0H90V210H68ZM110 0H132V210H110Z" />,
  ban: <path d="M50 58H150V96H50ZM50 134H150V172H50Z" />,
  belah: <path d="M100 0H150V210H100Z" />,
  wajik: <path d="M100 66L146 118L100 170L54 118Z" />,
  selempang: <path d="M50 28L74 12L150 150V206H138L50 66Z" />,
};

/** A jockey outfit of satin fabric, hung on a hanger. */
export function Jersey({ look }: { look: Look }) {
  const id = useId();
  const plain = look.pattern === "garis" || look.pattern === "ban";
  return (
    <svg className="jersey" viewBox="0 -34 200 244" aria-hidden>
      <path className="hook" d="M100 4V-8C112 -12 112 -28 99 -28C91 -28 88 -22 89 -17" />
      <clipPath id={id}><path d={SHIRT} /></clipPath>
      <g clipPath={`url(#${id})`} style={{ isolation: "isolate" }}>
        <path fill={look.a} d="M0 0H200V210H0Z" />
        <g fill={look.b}>
          {BODY[look.pattern]}
          {plain && <path d="M0 0H50V210H0ZM150 0H200V210H150Z" />}
          {look.pattern === "belah" && <path d="M0 0H50V210H0Z" />}
        </g>
        {look.pattern === "belah" && <path fill={look.a} d="M150 0H200V210H150Z" />}
        <image href={satin} width="200" height="210" preserveAspectRatio="xMidYMid slice" style={{ mixBlendMode: "hard-light" }} />
        <path className="seam" d="M50 24V205M150 24V205M56 198H144M14 78L45 90M186 78L155 90" />
      </g>
      <path className="collar" stroke={look.b} d="M70 12C78 29 122 29 130 12" />
    </svg>
  );
}

type Stripe = { size: number; wait: boolean; step: number };

/** Each line is as wide as its time: coloured = Joki working, empty = Joki stopped waiting for you. */
export function stripes(run: Run, took = run.took): Stripe[] {
  const out: Stripe[] = [];
  let t = 0;
  run.steps.forEach((s, step) => {
    out.push({ size: Math.max(0, s.at - t), wait: false, step });
    t = Math.max(t, s.at);
    const asks = s.kind === "confirm" || s.kind === "ask";
    const still = run.outcome === "running" && step === run.steps.length - 1 && !s.answer;
    const waited = asks ? (still ? took - s.at : s.waited) : 0;
    if (waited > 0) {
      out.push({ size: waited, wait: true, step });
      t += waited;
    }
  });
  if (took > t) out.push({ size: took - t, wait: false, step: run.steps.length });
  return out;
}

export function Weave(p: { run: Run; room?: number; on?: number; onHover?: (step?: number) => void }) {
  // A running task keeps being woven until it finishes.
  const [now, setNow] = useState(p.run.took);
  const live = p.run.outcome === "running";
  useEffect(() => {
    if (!live) return;
    const begun = performance.now() - p.run.took;
    const t = setInterval(() => setNow(performance.now() - begun), 100);
    return () => clearInterval(t);
  }, [live, p.run]);
  const took = live ? Math.max(now, p.run.took) : p.run.took;
  let color = 0;
  return (
    <div className="weave" data-on={p.on !== undefined || undefined} aria-hidden onPointerLeave={() => p.onHover?.()}>
      {stripes(p.run, took).map((s, i) => (
        <i
          key={i}
          className={s.wait ? "wait" : color++ % 2 ? "a" : "b"}
          data-on={s.step === p.on || undefined}
          style={{ flexGrow: s.size }}
          onPointerEnter={() => p.onHover?.(s.step)}
        />
      ))}
      {!!p.room && <span style={{ flexGrow: Math.max(p.room - took, took * 0.15) }} />}
    </div>
  );
}

export function Pick<T extends string>(p: { label: string; options: [T, string][]; value: T; onChange: (v: T) => void }) {
  return (
    <div className="pick" role="group" aria-label={p.label}>
      {p.options.map(([id, name]) => (
        <button key={id} type="button" aria-pressed={id === p.value} onClick={() => p.onChange(id)}>{name}</button>
      ))}
    </div>
  );
}

/** A field that is only saved after typing has finished. */
export function Field({ value, onCommit, ...rest }: { value: string; onCommit: (v: string) => void } & Omit<InputHTMLAttributes<HTMLInputElement>, "value">) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => draft !== value && onCommit(draft);
  return (
    <input
      {...rest}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && commit()}
    />
  );
}

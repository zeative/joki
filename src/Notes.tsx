import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent, type ReactNode } from "react";
import { call, on, type Status } from "./api";
import { t } from "./i18n";
import { useIsland } from "./useIsland";

/** x, y, lebar, tinggi. */
export type Spot = [number, number, number, number];
type Size = { w: number; h: number };
type Point = { x: number; y: number };
export type NoteData = {
  key: number;
  text: string;
  title: string;
  place: string;
  keep: boolean;
  near?: Spot | null;
  window?: Spot | null;
  choices: string[];
};
type Item = NoteData & { task: number; at?: Point; size?: Size; going?: boolean };
type Mark = { key: number; label: string; spot: Spot | null };
export type NoteEvent = ({ kind: "note" } & NoteData) | { kind: "mark"; key: number; label: string; spot: Spot } | { kind: "erase" };

const GAP = 14;
const EDGE = 16;
/** Menu bar dan island di atas, Dock di bawah. */
const TOP = 46;
const BOTTOM = 84;
const MARK_MS = 20_000;

const clash = (a: Spot, b: Spot, pad = 0) =>
  a[0] < b[0] + b[2] + pad && b[0] < a[0] + a[2] + pad && a[1] < b[1] + b[3] + pad && b[1] < a[1] + a[3] + pad;
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));

/** Tempat yang nggak nutupin yang lagi dibahas, dan nggak numpuk catatan lain. */
export function settle(n: Pick<NoteData, "near" | "window" | "place">, { w, h }: Size, taken: Spot[], screen: Size): Point {
  const right = screen.w - w - EDGE;
  const bottom = screen.h - h - BOTTOM;
  const corner: Record<string, Point> = {
    "top-left": { x: EDGE, y: TOP },
    "top-right": { x: right, y: TOP },
    "bottom-left": { x: EDGE, y: bottom },
    "bottom-right": { x: right, y: bottom },
    center: { x: (screen.w - w) / 2, y: (screen.h - h) / 2 },
  };
  const spots: Point[] = [];
  if (corner[n.place]) spots.push(corner[n.place]);
  if (n.near) {
    const [x, y, nw, nh] = n.near;
    const middle = clamp(y + nh / 2 - h / 2, TOP, bottom);
    const centre = clamp(x + nw / 2 - w / 2, EDGE, right);
    spots.push({ x: x + nw + GAP, y: middle }, { x: x - w - GAP, y: middle }, { x: centre, y: y + nh + GAP }, { x: centre, y: y - h - GAP });
  }
  if (n.window) {
    const [x, y, ww, wh] = n.window;
    const top = clamp(y + 56, TOP, bottom);
    spots.push({ x: x + ww + GAP, y: top }, { x: x - w - GAP, y: top }, { x: x + ww - w - 20, y: top }, { x: x + ww - w - 20, y: y + wh - h - 20 });
  }
  spots.push(corner["top-right"], corner["bottom-right"], corner["top-left"], corner["bottom-left"]);
  // Masih penuh juga: susun ke bawah dari pojok kanan atas.
  for (let y = TOP; y < bottom; y += 40) spots.push({ x: right, y });
  const avoid = n.near ? [...taken, n.near] : taken;
  const fits = (p: Point) =>
    p.x >= EDGE - 1 && p.x <= right + 1 && p.y >= TOP - 1 && p.y <= bottom + 1 && !avoid.some((s) => clash([p.x, p.y, w, h], s, 6));
  return spots.find(fits) ?? { x: right, y: TOP };
}

/** **tebal** di dalam satu baris. */
const inline = (s: string): ReactNode => s.split(/\*\*(.+?)\*\*/g).map((p, i) => (i % 2 ? <b key={i}>{p}</b> : <Fragment key={i}>{p}</Fragment>));

/** Cuma paragraf dan daftar. Catatan bukan dokumen. */
export function Prose({ text }: { text: string }) {
  const out: ReactNode[] = [];
  let list: { ordered: boolean; items: string[] } | undefined;
  const close = () => {
    if (!list) return;
    const items = list.items.map((s, i) => <li key={i}>{inline(s)}</li>);
    out.push(list.ordered ? <ol key={out.length}>{items}</ol> : <ul key={out.length}>{items}</ul>);
    list = undefined;
  };
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    const item = /^(?:([-*•])|\d+[.)])\s+(.*)$/.exec(line);
    if (item) {
      const ordered = !item[1];
      if (list && list.ordered !== ordered) close();
      list ??= { ordered, items: [] };
      list.items.push(item[2]);
      continue;
    }
    close();
    if (line) out.push(<p key={out.length}>{inline(line.replace(/^#+\s*/, ""))}</p>);
  }
  close();
  return <>{out}</>;
}

/** Lingkaran digambar tangan: sedikit lewat dari satu putaran, dan ujungnya nggak ketemu pas. */
function ring([x, y, w, h]: Spot) {
  const [cx, cy, rx, ry] = [x + w / 2, y + h / 2, w / 2 + 11, h / 2 + 9];
  const pts = Array.from({ length: 46 }, (_, i) => {
    const k = i / 45;
    const a = -1.9 + k * 6.75;
    const r = 1.05 - k * 0.07 + Math.sin(k * 9) * 0.012;
    return [cx + Math.cos(a) * rx * r, cy + Math.sin(a) * ry * r];
  });
  return `M${pts.map((p) => p.map((v) => v.toFixed(1)).join(" ")).join("L")}`;
}

/** Yang panjang, misalnya sebaris teks, digarisbawahi. */
function under([x, y, w, h]: Spot) {
  const b = y + h + 4;
  return `M${x - 3} ${b + 1}Q${x + w * 0.3} ${b - 3} ${x + w * 0.55} ${b}T${x + w + 4} ${b - 1}`;
}

const BIN = "M4 4l8 8M12 4l-8 8";
const COPY = "M6 6h7v7H6zM10 6V3H3v7h3";

function Paper({ item, taken, onPlace, onMove, onClose }: {
  item: Item;
  taken: Spot[];
  onPlace: (at: Point, size: Size) => void;
  onMove: (at: Point, done: boolean) => void;
  onClose: () => void;
}) {
  const el = useRef<HTMLElement>(null);
  const grip = useRef<Point | null>(null);
  const [copied, setCopied] = useState(false);
  useLayoutEffect(() => {
    const { offsetWidth: w, offsetHeight: h } = el.current!;
    if (!item.at) onPlace(settle(item, { w, h }, taken, { w: innerWidth, h: innerHeight }), { w, h });
  });
  const drag = (e: PointerEvent) => {
    if (!item.at || (e.target as HTMLElement).closest("button")) return;
    grip.current = { x: e.clientX - item.at.x, y: e.clientY - item.at.y };
    el.current!.setPointerCapture(e.pointerId);
  };
  const move = (e: PointerEvent, done: boolean) => {
    if (!grip.current || !item.size) return;
    const x = clamp(e.clientX - grip.current.x, 0, innerWidth - item.size.w);
    const y = clamp(e.clientY - grip.current.y, 26, innerHeight - item.size.h);
    if (done) grip.current = null;
    onMove({ x, y }, done);
  };
  const style = { left: item.at?.x ?? 0, top: item.at?.y ?? 0, visibility: item.at ? undefined : "hidden" } as CSSProperties;
  return (
    <article
      ref={el}
      className="paper"
      data-going={item.going || undefined}
      style={style}
      onPointerDown={drag}
      onPointerMove={(e) => move(e, false)}
      onPointerUp={(e) => move(e, true)}
      onPointerCancel={(e) => move(e, true)}
    >
      <div className="words">
        {item.title && <h2>{item.title}</h2>}
        {item.text && <Prose text={item.text} />}
        {item.choices.length > 0 && (
          <div className="choices">
            {item.choices.map((c, i) => (
              <button key={i} onClick={() => void call("answer", { text: c })}><i>{String.fromCharCode(65 + i)}</i>{c}</button>
            ))}
          </div>
        )}
      </div>
      <div className="corner">
        {item.text && (
          <button
            aria-label={copied ? t("Tersalin", "Copied") : t("Salin", "Copy")}
            onClick={() => {
              void call("copy_note", { text: item.text });
              setCopied(true);
              setTimeout(() => setCopied(false), 1200);
            }}
          >
            <svg viewBox="0 0 16 16" aria-hidden><path d={copied ? "M3.5 8.5l3 3 6-7" : COPY} /></svg>
          </button>
        )}
        <button aria-label={t("Tutup", "Close")} onClick={onClose}><svg viewBox="0 0 16 16" aria-hidden><path d={BIN} /></svg></button>
      </div>
    </article>
  );
}

function Circle({ mark: { label, spot } }: { mark: Mark }) {
  if (!spot) return null;
  const [x, y, w, h] = spot;
  const flat = w / Math.max(h, 1) > 7 && h < 40;
  const d = flat ? under(spot) : ring(spot);
  const beside = x + w + 20 + label.length * 8 + 30 < innerWidth;
  const at = beside ? { left: x + w + 20, top: y + h / 2, translate: "0 -50%" } : { left: x + w / 2, top: y + h + 18, translate: "-50% 0" };
  return (
    <>
      <svg className="ring" aria-hidden><path d={d} pathLength={1} /><path d={d} pathLength={1} /></svg>
      {label && <span className="flag" style={at}>{label}</span>}
    </>
  );
}

/** Jendela selayar penuh buat catatan dan tanda. Tembus klik kecuali di atas catatannya. */
export function Notes() {
  const { look } = useIsland();
  const [items, setItems] = useState<Item[]>([]);
  const [marks, setMarks] = useState<Mark[]>([]);
  const [held, setHeld] = useState(false);
  const task = useRef(0);
  const busy = useRef(false);

  const drop = useCallback((gone: (n: Item) => boolean) => {
    setItems((all) => (all.some((n) => gone(n) && !n.going) ? all.map((n) => (gone(n) ? { ...n, going: true } : n)) : all));
    setTimeout(() => setItems((all) => (all.some((n) => n.going) ? all.filter((n) => !n.going) : all)), 160);
  }, []);

  useEffect(() => {
    const offs = [
      on<NoteEvent>("note", (e) => {
        if (e.kind === "erase") {
          setMarks([]);
          return drop(() => true);
        }
        if (e.kind === "mark") {
          setMarks((all) => [...all.slice(-3), e]);
          setTimeout(() => setMarks((all) => all.filter((m) => m.key !== e.key)), MARK_MS);
          return;
        }
        const now = task.current;
        // Jawaban baru menggantikan yang lama, kecuali yang memang disimpan user.
        setItems((all) => [...all.filter((n) => n.key !== e.key && (n.keep || n.task === now)).slice(-4), { ...e, task: now }]);
      }),
      on<{ key: number; spot: Spot | null }[]>("marks", (now) => {
        const at = new Map(now.map((m) => [m.key, m.spot]));
        setMarks((all) => all.map((m) => (at.has(m.key) ? { ...m, spot: at.get(m.key)! } : m)));
      }),
      on<number>("answered", (key) => drop((n) => n.key === key)),
      on<Status>("status", ({ phase }) => {
        const working = ["working", "confirm", "ask"].includes(phase);
        // Tugas baru. Tanda dari yang lama sudah nggak nyambung.
        if (working && !busy.current) {
          task.current++;
          setMarks([]);
        }
        busy.current = working;
      }),
    ];
    return () => offs.forEach((off) => off());
  }, [drop]);

  // Kasih tahu di mana saja kliknya harus ditangkap. Selama digeser, di mana-mana.
  const spots: Spot[] = items.flatMap((n) => (n.at && n.size && !n.going ? [[n.at.x, n.at.y, n.size.w, n.size.h] as Spot] : []));
  const all = JSON.stringify(held ? [[0, 0, innerWidth, innerHeight]] : [...spots, ...marks.map(() => [0, 0, 0, 0])]);
  useEffect(() => void call("hold_notes", { spots: JSON.parse(all) }), [all]);

  const change = (key: number, to: Partial<Item>) => setItems((all) => all.map((n) => (n.key === key ? { ...n, ...to } : n)));
  return (
    <div className="notes" style={{ "--a": look.a, "--b": look.b, "--ink": look.ink } as CSSProperties}>
      {marks.map((m) => <Circle key={m.key} mark={m} />)}
      {items.map((n) => (
        <Paper
          key={n.key}
          item={n}
          taken={items.flatMap((o) => (o !== n && o.at && o.size ? [[o.at.x, o.at.y, o.size.w, o.size.h] as Spot] : []))}
          onPlace={(at, size) => change(n.key, { at, size })}
          onMove={(at, done) => {
            setHeld(!done);
            change(n.key, { at, keep: true });
          }}
          onClose={() => drop((o) => o.key === n.key)}
        />
      ))}
    </div>
  );
}

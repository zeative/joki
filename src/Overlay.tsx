import { useEffect, useRef } from "react";
import { on, type Status } from "./api";
import { DOME, PEAK, POINTER, STRIPES } from "./parts";
import { useIsland } from "./useIsland";

type Spot = { x: number; y: number };
type Box = Spot & { w: number; h: number };
type Show =
  | ({ kind: "target" } & Box)
  | ({ kind: "click" } & Spot)
  | { kind: "scroll"; dx: number; dy: number }
  | { kind: "say"; text: string };

const RIBBON_MS = 620;
const STRIPE = 16;
const TILT = (-24 * Math.PI) / 180;
/** Besarnya kursor Joki. Panahnya sekitar 46 piksel. */
const SCALE = 0.64;
/** Ujung panah di gambar logo. */
const TIP = { x: 30, y: 26 };

/** Lapisan tembus klik di atas semua app: kursor Joki, pitanya, dan tanda di tiap aksinya. */
export function Overlay() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { look, status } = useIsland();
  const thinking = status.phase === "working" && !!status.note;
  const now = useRef({ look, phase: status.phase, thinking });
  now.current = { look, phase: status.phase, thinking };

  useEffect(() => {
    const el = canvas.current!;
    const g = el.getContext("2d")!;
    const dome = new Path2D(DOME);
    const peak = new Path2D(PEAK);
    const stripes = new Path2D(STRIPES);
    const pointer = new Path2D(POINTER);
    const button = new Path2D();
    button.arc(1, -37, 4.6, 0, 7);
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

    let origin: Spot = { x: 0, y: 0 };
    let goal: Spot | undefined;
    let at: Spot | undefined;
    let born = 0;
    let lean = 0;
    let trail: (Spot & { t: number; d: number })[] = [];
    let box: (Box & { t: number }) | undefined;
    let taps: (Spot & { t: number })[] = [];
    let wheel: { dx: number; dy: number; t: number } | undefined;
    let bubble: { text: string; t: number } | undefined;
    let frame = 0;

    const size = () => {
      const k = devicePixelRatio;
      el.width = innerWidth * k;
      el.height = innerHeight * k;
      g.setTransform(k, 0, 0, k, 0, 0);
    };
    const reset = () => {
      frame = born = 0;
      trail = [];
      taps = [];
      at = goal = box = wheel = bubble = undefined;
    };

    const draw = (t: number) => {
      const { look, phase, thinking } = now.current;
      g.clearRect(0, 0, innerWidth, innerHeight);
      if (phase !== "working" && phase !== "confirm") return reset();
      if (goal) {
        born ||= t;
        const from = at ?? goal;
        at = calm ? goal : { x: from.x + (goal.x - from.x) * 0.5, y: from.y + (goal.y - from.y) * 0.5 };
        const last = trail[trail.length - 1];
        const moved = last ? Math.hypot(at.x - last.x, at.y - last.y) : 0;
        if (!last || moved > 1) trail.push({ ...at, t, d: (last?.d ?? 0) + moved });
        trail = trail.filter((p) => t - p.t < RIBBON_MS);
        lean += (Math.max(-0.4, Math.min(0.4, (at.x - from.x) * 0.018)) - lean) * 0.18;
        if (!calm) ribbon(t);
      }
      if (box && (phase === "confirm" || t - box.t < 900)) outline(t, box);
      taps = taps.filter((p) => t - p.t < 520);
      taps.forEach((p) => ripple(t, p));
      if (at) {
        if (wheel && t - wheel.t < 700) arrows(t, at, wheel);
        rider(t, at);
        if (bubble && t - bubble.t < 1500) say(t, at, bubble);
        else if (thinking) ponder(t, at);
      }
      frame = requestAnimationFrame(draw);

      function ribbon(t: number) {
        for (let i = 1; i < trail.length; i++) {
          const [p, q] = [trail[i - 1], trail[i]];
          const life = 1 - (t - q.t) / RIBBON_MS;
          g.globalAlpha = Math.min(1, life * 1.7);
          g.lineWidth = 2 + 13 * life;
          g.strokeStyle = Math.floor(q.d / STRIPE) % 2 ? look.a : look.b;
          g.beginPath();
          g.moveTo(p.x + 14, p.y + 20);
          g.lineTo(q.x + 14, q.y + 20);
          g.stroke();
        }
        g.globalAlpha = 1;
      }

      function outline(t: number, b: Box & { t: number }) {
        const grow = Math.min(1, (t - b.t) / 180);
        const pad = 5 + (1 - grow) * 14;
        const edge = (color: string, width: number, dash: number[], offset = 0) => {
          g.strokeStyle = color;
          g.lineWidth = width;
          g.setLineDash(dash);
          g.lineDashOffset = offset;
          g.beginPath();
          g.roundRect(b.x - pad, b.y - pad, b.w + pad * 2, b.h + pad * 2, 9);
          g.stroke();
        };
        g.globalAlpha = grow;
        edge("#fff", 7, []);
        edge(look.b, 4, []);
        edge(look.a, 4, [12, 12], calm ? 0 : t / 40);
        g.setLineDash([]);
        g.globalAlpha = 1;
      }

      /** Klik: dua cincin warna seragam yang melebar. */
      function ripple(t: number, p: Spot & { t: number }) {
        [look.b, look.a].forEach((color, i) => {
          const life = Math.min(1, Math.max(0, (t - p.t - i * 70) / 420));
          g.globalAlpha = 1 - life;
          g.strokeStyle = color;
          g.lineWidth = 7 * (1 - life) + 1;
          g.beginPath();
          g.arc(p.x, p.y, 6 + life * 34, 0, 7);
          g.stroke();
        });
        g.globalAlpha = 1;
      }

      /** Scroll: tiga panah kecil yang jalan ke arah gulirannya. */
      function arrows(t: number, p: Spot, w: { dx: number; dy: number; t: number }) {
        const turn = w.dy > 0 ? Math.PI : w.dy < 0 ? 0 : w.dx > 0 ? Math.PI / 2 : -Math.PI / 2;
        g.save();
        g.translate(p.x - 26, p.y + 22);
        g.rotate(turn);
        g.lineWidth = 5;
        g.lineCap = g.lineJoin = "round";
        for (let i = 0; i < 3; i++) {
          const y = 12 - (((t - w.t) / 260 + i / 3) % 1) * 30;
          for (const [color, width] of [["#fff", 9], [i % 2 ? look.a : look.b, 5]] as const) {
            g.globalAlpha = Math.min(1, (700 - (t - w.t)) / 200);
            g.strokeStyle = color;
            g.lineWidth = width;
            g.beginPath();
            g.moveTo(-7, y + 6);
            g.lineTo(0, y);
            g.lineTo(7, y + 6);
            g.stroke();
          }
        }
        g.restore();
      }

      function rider(t: number, p: Spot) {
        const pop = calm ? 1 : Math.min(1, (t - born) / 220);
        const tap = taps.length ? Math.max(0, 1 - (t - taps[taps.length - 1].t) / 160) : 0;
        const k = SCALE * (0.4 + 0.6 * pop) * (1 - tap * 0.14);
        g.save();
        g.globalAlpha = pop;
        g.translate(p.x, p.y);
        g.rotate(lean * 0.5);
        g.scale(k, k);
        g.translate(-TIP.x, -TIP.y);
        g.lineJoin = "round";
        g.strokeStyle = "#fff";
        g.lineWidth = 9;
        g.stroke(pointer);
        const hat = (paint: () => void) => {
          g.save();
          g.translate(40, 33);
          g.rotate(TILT + lean);
          g.scale(0.88, 0.88);
          paint();
          g.restore();
        };
        hat(() => [dome, peak, button].forEach((s) => g.stroke(s)));
        g.fillStyle = "#000";
        g.fill(pointer);
        hat(() => {
          // Celah putih supaya topinya kepisah dari panahnya.
          g.lineWidth = 6;
          g.stroke(peak);
          g.fillStyle = look.b;
          [dome, button].forEach((s) => g.fill(s));
          g.fillStyle = look.a;
          g.fill(stripes);
          g.fillStyle = look.b;
          g.fill(peak);
        });
        g.restore();
      }

      /** Lagi mikir: lima garis seragam berderap di samping kursor. */
      function ponder(t: number, p: Spot) {
        const left = p.x + 118 > innerWidth ? p.x - 78 : p.x + 50;
        const top = Math.min(p.y + 26, innerHeight - 42);
        g.fillStyle = "#000";
        g.strokeStyle = "#fff";
        g.lineWidth = 3;
        g.beginPath();
        g.roundRect(left, top, 64, 34, 17);
        g.stroke();
        g.fill();
        for (let i = 0; i < 5; i++) {
          const h = calm ? 10 : 7 + 11 * Math.abs(Math.sin(t / 190 - i * 0.62));
          g.fillStyle = i % 2 ? look.b : look.a;
          g.beginPath();
          g.roundRect(left + 14 + i * 7.6, top + 17 - h / 2, 5, h, 2);
          g.fill();
        }
      }

      /** Shortcut atau teks yang lagi diketik, di samping kursor. */
      function say(t: number, p: Spot, b: { text: string; t: number }) {
        const life = t - b.t;
        g.save();
        g.globalAlpha = Math.min(1, life / 90, (1500 - life) / 220);
        g.font = '600 17px "Gabarito Variable", system-ui, sans-serif';
        const text = b.text.length > 34 ? `${b.text.slice(0, 33)}…` : b.text;
        const w = g.measureText(text).width + 24;
        const left = p.x + 50 + w > innerWidth ? p.x - w - 14 : p.x + 50;
        const top = Math.min(p.y + 26, innerHeight - 42);
        g.fillStyle = "#000";
        g.strokeStyle = "#fff";
        g.lineWidth = 3;
        g.beginPath();
        g.roundRect(left, top, w, 34, 17);
        g.stroke();
        g.fill();
        g.fillStyle = "#fff";
        g.textBaseline = "middle";
        g.fillText(text, left + 12, top + 18);
        g.restore();
      }
    };

    const wake = () => {
      if (!frame) frame = requestAnimationFrame(draw);
    };
    const local = <T extends Spot>(p: T): T => ({ ...p, x: p.x - origin.x, y: p.y - origin.y });
    size();
    addEventListener("resize", size);
    const offs = [
      on<Spot>("origin", (o) => {
        // Pindah monitor: mulai lagi dari posisi baru, jangan meluncur dari layar lama.
        if (o.x !== origin.x || o.y !== origin.y) {
          at = undefined;
          trail = [];
        }
        origin = o;
      }),
      on<Spot>("cursor", (p) => {
        goal = local(p);
        wake();
      }),
      on<Show>("show", (s) => {
        const t = performance.now();
        if (s.kind === "target") box = { ...local(s), t };
        if (s.kind === "click") taps.push({ ...local(s), t });
        if (s.kind === "scroll") wheel = { ...s, t };
        if (s.kind === "say") bubble = { text: s.text.replace(/\s+/g, " "), t };
        wake();
      }),
      on<Status>("status", wake),
    ];
    return () => {
      removeEventListener("resize", size);
      cancelAnimationFrame(frame);
      offs.forEach((off) => off());
    };
  }, []);

  return <canvas ref={canvas} className="overlay" />;
}

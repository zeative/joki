import { useEffect, useRef } from "react";
import { on, type Status } from "./api";
import { useIsland } from "./useIsland";

type Spot = { x: number; y: number };
type Box = Spot & { w: number; h: number };
type Show =
  | ({ kind: "target" } & Box)
  | ({ kind: "click" } & Spot)
  | { kind: "scroll"; dx: number; dy: number }
  | { kind: "say"; text: string };

/** Panah biasa, sedikit lebih besar dari kursor macOS. Ujungnya di 0,0. */
export const ARROW = "M0 0V18.6L4.5 14.5L7.5 21.4L10.7 20L7.7 13.2H13.6Z";
const SCALE = 1.2;

/** Lapisan tembus klik di atas semua app: kursor Joki, dan tanda kecil di tiap aksinya. */
export function Overlay() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { look, status } = useIsland();
  const thinking = status.phase === "working" && !!status.note;
  const now = useRef({ look, phase: status.phase, thinking });
  now.current = { look, phase: status.phase, thinking };

  useEffect(() => {
    const el = canvas.current!;
    const g = el.getContext("2d")!;
    const arrow = new Path2D(ARROW);
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;

    let origin: Spot = { x: 0, y: 0 };
    let goal: Spot | undefined;
    let at: Spot | undefined;
    let born = 0;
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
      taps = [];
      at = goal = box = wheel = bubble = undefined;
    };

    const draw = (t: number) => {
      const { look, phase, thinking } = now.current;
      g.clearRect(0, 0, innerWidth, innerHeight);
      if (phase !== "working" && phase !== "confirm" && phase !== "ask") return reset();
      if (goal) {
        born ||= t;
        const from = at ?? goal;
        at = calm ? goal : { x: from.x + (goal.x - from.x) * 0.65, y: from.y + (goal.y - from.y) * 0.65 };
      }
      if (box && phase === "confirm") outline(t, box);
      taps = taps.filter((p) => t - p.t < 300);
      taps.forEach((p) => ripple(t, p));
      if (at) {
        if (wheel && t - wheel.t < 500) arrows(t, at, wheel);
        pointer(t, at);
        if (bubble && t - bubble.t < 1200) say(t, at, bubble);
        else if (thinking) ponder(t, at);
      }
      frame = requestAnimationFrame(draw);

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

      /** Klik: satu cincin kecil. */
      function ripple(t: number, p: Spot & { t: number }) {
        const life = Math.min(1, (t - p.t) / 300);
        g.globalAlpha = 1 - life;
        for (const [color, width] of [["#fff", 4], [look.b, 2]] as const) {
          g.strokeStyle = color;
          g.lineWidth = width;
          g.beginPath();
          g.arc(p.x, p.y, 5 + life * 13, 0, 7);
          g.stroke();
        }
        g.globalAlpha = 1;
      }

      /** Scroll: dua panah kecil yang jalan ke arah gulirannya. */
      function arrows(t: number, p: Spot, w: { dx: number; dy: number; t: number }) {
        const turn = w.dy > 0 ? Math.PI : w.dy < 0 ? 0 : w.dx > 0 ? Math.PI / 2 : -Math.PI / 2;
        g.save();
        g.translate(p.x - 12, p.y + 12);
        g.rotate(turn);
        g.lineCap = g.lineJoin = "round";
        g.globalAlpha = Math.min(1, (500 - (t - w.t)) / 150);
        for (let i = 0; i < 2; i++) {
          const y = 6 - (((t - w.t) / 240 + i / 2) % 1) * 14;
          for (const [color, width] of [["#fff", 5], [look.b, 2.5]] as const) {
            g.strokeStyle = color;
            g.lineWidth = width;
            g.beginPath();
            g.moveTo(-4, y + 3.5);
            g.lineTo(0, y);
            g.lineTo(4, y + 3.5);
            g.stroke();
          }
        }
        g.restore();
      }

      function pointer(t: number, p: Spot) {
        const pop = calm ? 1 : Math.min(1, (t - born) / 120);
        const tap = taps.length ? Math.max(0, 1 - (t - taps[taps.length - 1].t) / 120) : 0;
        g.save();
        g.globalAlpha = pop;
        g.translate(p.x, p.y);
        g.scale(SCALE * (1 - tap * 0.12), SCALE * (1 - tap * 0.12));
        g.lineJoin = "round";
        g.shadowColor = "rgba(0, 0, 0, 0.35)";
        g.shadowBlur = 5 * devicePixelRatio;
        g.shadowOffsetY = devicePixelRatio;
        g.strokeStyle = "#fff";
        g.lineWidth = 3;
        g.stroke(arrow);
        g.shadowColor = "transparent";
        g.fillStyle = look.b;
        g.fill(arrow);
        g.restore();
      }

      /** Kotak kecil di samping kursor, digeser kalau mentok pinggir layar. */
      function tag(p: Spot, width: number) {
        const left = p.x + 24 + width > innerWidth ? p.x - width - 8 : p.x + 24;
        const top = Math.min(p.y + 18, innerHeight - 28);
        g.fillStyle = "#000";
        g.beginPath();
        g.roundRect(left, top, width, 22, 11);
        g.fill();
        return { left, middle: top + 11 };
      }

      /** Lagi mikir: tiga garis seragam kecil. */
      function ponder(t: number, p: Spot) {
        const { left, middle } = tag(p, 34);
        for (let i = 0; i < 3; i++) {
          const h = calm ? 7 : 4 + 7 * Math.abs(Math.sin(t / 190 - i * 0.7));
          g.fillStyle = i % 2 ? look.b : look.a;
          g.beginPath();
          g.roundRect(left + 9.5 + i * 6, middle - h / 2, 3, h, 1.5);
          g.fill();
        }
      }

      /** Shortcut atau teks yang lagi diketik. */
      function say(t: number, p: Spot, b: { text: string; t: number }) {
        const life = t - b.t;
        g.save();
        g.globalAlpha = Math.min(1, life / 60, (1200 - life) / 180);
        g.font = '600 13px "Gabarito Variable", system-ui, sans-serif';
        const text = b.text.length > 34 ? `${b.text.slice(0, 33)}…` : b.text;
        const { left, middle } = tag(p, g.measureText(text).width + 18);
        g.fillStyle = "#fff";
        g.textBaseline = "middle";
        g.fillText(text, left + 9, middle + 0.5);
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

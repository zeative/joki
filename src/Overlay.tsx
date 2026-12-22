import { useEffect, useRef } from "react";
import { on, type Status } from "./api";
import { DOME, PEAK, STRIPES } from "./parts";
import { useIsland } from "./useIsland";

type Spot = { x: number; y: number };
type Box = Spot & { w: number; h: number };

const RIBBON_MS = 520;
const STRIPE = 15;
const TILT = (-24 * Math.PI) / 180;

/** Lapisan tembus klik di atas semua app: topi di kursor, pita di belakangnya, dan tanda di targetnya. */
export function Overlay() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { look, status } = useIsland();
  const now = useRef({ look, phase: status.phase });
  now.current = { look, phase: status.phase };

  useEffect(() => {
    const el = canvas.current!;
    const g = el.getContext("2d")!;
    const shapes = { dome: new Path2D(DOME), peak: new Path2D(PEAK), stripes: new Path2D(STRIPES), button: new Path2D() };
    shapes.button.arc(1, -37, 4.6, 0, 7);
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
    let goal: Spot | undefined;
    let at: Spot | undefined;
    let lean = 0;
    let trail: (Spot & { t: number; d: number })[] = [];
    let box: Box | undefined;
    let boxAt = 0;
    let frame = 0;

    const size = () => {
      const k = devicePixelRatio;
      el.width = innerWidth * k;
      el.height = innerHeight * k;
      g.scale(k, k);
    };

    const draw = (t: number) => {
      const { look, phase } = now.current;
      g.clearRect(0, 0, innerWidth, innerHeight);
      const active = phase === "working" || phase === "confirm";
      if (!active) {
        frame = 0;
        trail = [];
        at = goal = box = undefined;
        return;
      }
      if (goal) {
        const from = at ?? goal;
        at = calm ? goal : { x: from.x + (goal.x - from.x) * 0.55, y: from.y + (goal.y - from.y) * 0.55 };
        const last = trail[trail.length - 1];
        const moved = last ? Math.hypot(at.x - last.x, at.y - last.y) : 0;
        if (!last || moved > 1) trail.push({ ...at, t, d: (last?.d ?? 0) + moved });
        trail = trail.filter((p) => t - p.t < RIBBON_MS);
        lean += (Math.max(-0.5, Math.min(0.5, (at.x - from.x) * 0.02)) - lean) * 0.2;
        if (!calm) ribbon(t);
      }
      if (box && (phase === "confirm" || t - boxAt < 900)) mark(t, box);
      if (at) hat(at);
      frame = requestAnimationFrame(draw);

      function ribbon(t: number) {
        g.lineCap = "butt";
        for (let i = 1; i < trail.length; i++) {
          const [p, q] = [trail[i - 1], trail[i]];
          const life = 1 - (t - q.t) / RIBBON_MS;
          g.globalAlpha = Math.min(1, life * 1.6);
          g.lineWidth = 2 + 9 * life;
          g.strokeStyle = Math.floor(q.d / STRIPE) % 2 ? look.a : look.b;
          g.beginPath();
          g.moveTo(p.x + 6, p.y + 9);
          g.lineTo(q.x + 6, q.y + 9);
          g.stroke();
        }
        g.globalAlpha = 1;
      }

      function mark(t: number, b: Box) {
        const grow = Math.min(1, (t - boxAt) / 180);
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
        const run = calm ? 0 : t / 40;
        g.globalAlpha = grow;
        edge("#fff", 7, []);
        edge(look.b, 4, []);
        edge(look.a, 4, [12, 12], run);
        g.setLineDash([]);
        g.globalAlpha = 1;
      }

      function hat(p: Spot) {
        g.save();
        g.translate(p.x + 3, p.y + 1);
        g.rotate(TILT + lean);
        g.scale(0.46, 0.46);
        // Pinggiran putih supaya kelihatan di latar apa pun.
        g.strokeStyle = "#fff";
        g.lineWidth = 7;
        g.lineJoin = "round";
        for (const s of [shapes.dome, shapes.peak, shapes.button]) g.stroke(s);
        g.fillStyle = look.b;
        for (const s of [shapes.dome, shapes.button]) g.fill(s);
        g.fillStyle = look.a;
        g.fill(shapes.stripes);
        g.fillStyle = look.b;
        g.fill(shapes.peak);
        g.restore();
      }
    };

    const wake = () => {
      if (!frame) frame = requestAnimationFrame(draw);
    };
    size();
    addEventListener("resize", size);
    const offs = [
      on<Spot>("cursor", (p) => {
        goal = p;
        wake();
      }),
      on<Box | null>("target", (b) => {
        box = b ?? undefined;
        boxAt = performance.now();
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

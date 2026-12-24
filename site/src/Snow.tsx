import { useEffect, useRef } from "react";
import { calm } from "./Film";

type Flake = { x: number; y: number; size: number; fall: number; sway: number };
type Ledge = { left: number; top: number; snow: Float32Array };
/** Width of one column of lying snow. */
const COLUMN = 4;
const DEEP = 15;

/** Someone in the film says "Let it snow", and it also snows here. It stays on top of the Mac and of the cloth. */
export function Snow({ falling }: { falling: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const el = canvas.current!, g = el.getContext("2d")!;
    if (!falling || calm()) return;
    const { width, height, left, top } = el.getBoundingClientRect();
    const k = Math.min(2, devicePixelRatio);
    [el.width, el.height] = [width * k, height * k];
    // Snow slides off round corners.
    const ledges: Ledge[] = [[".glass", 13], [".loom", 0]].map(([name, corner]) => {
      const box = el.parentElement!.querySelector(name as string)!.getBoundingClientRect();
      return { left: box.left - left + Number(corner), top: box.top - top, snow: new Float32Array(Math.ceil((box.width - 2 * Number(corner)) / COLUMN) + 1) };
    });
    // It falls around the words, not through them.
    const words = el.parentElement!.querySelector(".say")!.getBoundingClientRect();
    const beside = ({ x, y }: Flake) => {
      const away = Math.hypot(Math.max(words.left - left - x, x - words.right + left, 0), Math.max(words.top - top - y, y - words.bottom + top, 0));
      return Math.min(1, away / 70);
    };
    const fresh = (): Flake => {
      const size = 0.9 + Math.random() ** 2 * 2.1;
      return { x: Math.random() * width, y: -8 - Math.random() * height, size, fall: 26 + size * 24, sway: Math.random() * 7 };
    };
    const flakes = Array.from({ length: Math.round(Math.min(150, width / 9)) }, fresh);
    const land = (flake: Flake) => ledges.find((l) => {
      const column = Math.round((flake.x - l.left) / COLUMN);
      if (column < 0 || column >= l.snow.length || flake.y < l.top - l.snow[column] || flake.y > l.top + 14) return false;
      for (let i = column - 6; i <= column + 6; i++) {
        if (l.snow[i] === undefined) continue;
        const most = Math.min(DEEP, 2 + Math.min(i, l.snow.length - 1 - i) * 1.6);
        l.snow[i] = Math.min(most, l.snow[i] + flake.size * 0.8 * Math.exp(-((i - column) ** 2) / 12) * (1 - l.snow[i] / DEEP));
      }
      return true;
    });
    let frame = 0, before = performance.now();
    const draw = (now: number) => {
      const passed = Math.min(0.05, (now - before) / 1000);
      before = now;
      frame = requestAnimationFrame(draw);
      if (el.getBoundingClientRect().bottom < 0) return;
      g.setTransform(k, 0, 0, k, 0, 0);
      g.clearRect(0, 0, width, height);
      g.fillStyle = "#fff";
      for (const flake of flakes) {
        flake.y += flake.fall * passed;
        flake.x += Math.sin(now / 900 + flake.sway) * 9 * passed;
        if (land(flake) || flake.y > height) Object.assign(flake, fresh(), { y: -8 });
        g.globalAlpha = (0.45 + flake.size * 0.17) * beside(flake);
        g.beginPath();
        g.arc(flake.x, flake.y, flake.size, 0, 7);
        g.fill();
      }
      g.globalAlpha = 0.96;
      for (const { left, top, snow } of ledges) {
        g.beginPath();
        g.moveTo(left, top + 2);
        snow.forEach((deep, i) => g.lineTo(left + i * COLUMN, top + (deep > 0.4 ? -deep : 2)));
        g.lineTo(left + (snow.length - 1) * COLUMN, top + 2);
        g.fill();
      }
    };
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
  }, [falling]);
  return <canvas className="snow" ref={canvas} data-falling={falling || undefined} aria-hidden />;
}

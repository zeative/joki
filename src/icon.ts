import satin from "./fabric/satin-a.webp";
import type { Look } from "./api";

/** The Joki icon: a cursor wearing a jockey cap on satin fabric, with stitched edges. This one
 * image is used inside the app, in the Dock, and in the app file (`npm run icon`), so it cannot
 * drift apart. */

const DOME = new Path2D("M-27 0C-28 -22 -16 -35 1 -35S28 -22 27 0Z");
const STRIPES = new Path2D("M-18 .9C-19 -15 -12 -29 1 -35C-6 -27 -8 -14 -7 .9ZM8 .9C9 -14 7 -27 1 -35C14 -29 20 -15 18 .9Z");
const PEAK = new Path2D("M27 3.5H-24C-36 3.5 -45 6.5 -50.5 12C-52.6 14.2 -51 17.6 -48 17C-36 14.6 -22 13.5 27 13.5C29.8 13.5 31 11.6 31 8.5S29.8 3.5 27 3.5Z");
const UNDER = new Path2D("M27 -1H-24C-36 3.5 -45 6.5 -50.5 12C-52.6 14.2 -51 17.6 -48 17C-36 14.6 -22 13.5 27 13.5C29.8 13.5 31 11.6 31 8.5S29.8 -1 27 -1Z");
const POINTER = new Path2D("M30 26V88.5C30 91.2 33.2 92.5 35.1 90.6L46.6 79.4L54.4 97.2C55 98.7 56.8 99.4 58.3 98.7L66.2 95.2C67.7 94.5 68.4 92.8 67.7 91.3L60.1 73.9H76.2C78.9 73.9 80.2 70.7 78.3 68.8Z");

const rgb = (hex: string) => {
  const h = hex.replace("#", "");
  const full = h.length === 3 ? [...h].map((c) => c + c).join("") : h;
  return [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16));
};
const light = (hex: string) => {
  const [r, g, b] = rgb(hex);
  return (r * 0.3 + g * 0.59 + b * 0.11) / 255;
};
const dark = (hex: string, k: number) => `rgb(${rgb(hex).map((c) => Math.round(c * k)).join(" ")})`;

let cloth: Promise<HTMLImageElement> | undefined;
export const fabric = () =>
  (cloth ??= new Promise((done, fail) => {
    const img = new Image();
    img.onload = () => done(img);
    img.onerror = fail;
    img.src = satin;
  }));

/** Draws the icon at `size`. `margin`: the empty space at its edge, out of 1024, following the macOS icon grid. */
export function paint(size: number, look: Look, img: HTMLImageElement, margin = 100): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const c = canvas.getContext("2d")!;
  // All sizes below are calculated on a 1024 grid with an 824 tile in the middle.
  const grow = (1024 - 2 * margin) / 824;
  c.scale(size / 1024, size / 1024);
  c.translate(margin - 100 * grow, margin - 100 * grow);
  c.scale(grow, grow);

  const tile = new Path2D();
  tile.roundRect(100, 100, 824, 824, 186);
  c.save();
  c.clip(tile);
  c.fillStyle = look.b;
  c.fillRect(100, 100, 824, 824);
  c.globalCompositeOperation = "hard-light";
  const cover = Math.max(824 / img.width, 824 / img.height);
  c.drawImage(img, 100 + (824 - img.width * cover) / 2, 100 + (824 - img.height * cover) / 2, img.width * cover, img.height * cover);
  c.globalCompositeOperation = "source-over";
  const glow = c.createRadialGradient(330, 200, 0, 330, 200, 420);
  glow.addColorStop(0, "rgb(255 255 255 / 0.22)");
  glow.addColorStop(1, "rgb(255 255 255 / 0)");
  c.fillStyle = glow;
  c.fillRect(100, 100, 824, 824);
  const fall = c.createLinearGradient(0, 540, 0, 924);
  fall.addColorStop(0, "rgb(0 0 0 / 0)");
  fall.addColorStop(1, "rgb(0 0 0 / 0.24)");
  c.fillStyle = fall;
  c.fillRect(100, 100, 824, 824);
  // The thickness of the edge: light at the top, dark at the bottom.
  const rim = c.createLinearGradient(0, 100, 0, 924);
  rim.addColorStop(0, "rgb(255 255 255 / 0.55)");
  rim.addColorStop(0.3, "rgb(255 255 255 / 0.08)");
  rim.addColorStop(1, "rgb(0 0 0 / 0.35)");
  c.strokeStyle = rim;
  c.lineWidth = 7;
  c.stroke(tile);
  c.restore();

  // The stitching disappears at small sizes, and only makes it messy.
  if (size >= 60) {
    const seam = new Path2D();
    seam.roundRect(136, 136, 752, 752, 152);
    c.save();
    c.strokeStyle = "rgb(255 255 255 / 0.46)";
    c.lineWidth = 7;
    c.lineCap = "round";
    c.setLineDash([30, 21]);
    c.stroke(seam);
    c.restore();
  }

  const shade = (x: CanvasRenderingContext2D, blur: number, down: number, alpha: number) => {
    x.shadowColor = `rgb(0 6 30 / ${alpha})`;
    x.shadowBlur = (blur * size) / 1024;
    x.shadowOffsetY = (down * size) / 1024;
  };
  const place = (x: CanvasRenderingContext2D) => {
    x.setTransform(c.getTransform());
    x.translate(234, 184);
    x.scale(6.3, 6.3);
  };
  const tilt = (x: CanvasRenderingContext2D) => {
    x.translate(40, 33);
    x.rotate((-24 * Math.PI) / 180);
    x.scale(0.88, 0.88);
  };

  // The cursor is drawn separately, so the gap under the cap is truly cut through to the fabric.
  const layer = document.createElement("canvas");
  layer.width = layer.height = size;
  const p = layer.getContext("2d")!;
  place(p);
  const white = p.createLinearGradient(30, 26, 62, 98);
  white.addColorStop(0, "#fff");
  white.addColorStop(1, "#d3d9ea");
  p.fillStyle = white;
  p.fill(POINTER);
  p.globalCompositeOperation = "destination-out";
  tilt(p);
  p.lineWidth = 7;
  p.lineJoin = "round";
  for (const part of [DOME, UNDER]) {
    p.fill(part);
    p.stroke(part);
  }
  c.save();
  c.setTransform(1, 0, 0, 1, 0, 0);
  shade(c, 34, 16, 0.42);
  c.drawImage(layer, 0, 0);
  c.restore();

  c.save();
  place(c);
  tilt(c);
  const cap = look.a;
  const stripe = light(cap) > 0.86 ? dark(look.b, 0.8) : "#fff";
  const button = new Path2D();
  button.arc(1, -37, 4.8, 0, Math.PI * 2);
  c.save();
  shade(c, 34, 16, 0.42);
  c.fillStyle = cap;
  // Drawn as one piece, so the shadow does not fall onto the cap itself.
  const whole = new Path2D();
  [button, DOME, PEAK].forEach((x) => whole.addPath(x));
  c.fill(whole);
  c.restore();
  c.fillStyle = stripe;
  c.fill(STRIPES);
  const round = c.createLinearGradient(-27, 0, 27, 0);
  for (const [at, color] of [[0, "0 0 0 / 0.3"], [0.22, "255 255 255 / 0.28"], [0.45, "255 255 255 / 0.03"], [0.62, "255 255 255 / 0.2"], [1, "0 0 0 / 0.32"]] as const) round.addColorStop(at, `rgb(${color})`);
  c.fillStyle = round;
  c.fill(DOME);
  c.fillStyle = cap;
  c.fill(PEAK);
  const brim = c.createLinearGradient(0, 3, 0, 17);
  brim.addColorStop(0, "rgb(255 255 255 / 0.36)");
  brim.addColorStop(0.5, "rgb(255 255 255 / 0)");
  brim.addColorStop(1, "rgb(0 0 0 / 0.26)");
  c.fillStyle = brim;
  c.fill(PEAK);
  c.fillStyle = "rgb(255 255 255 / 0.5)";
  c.beginPath();
  c.arc(-0.2, -38.6, 1.5, 0, Math.PI * 2);
  c.fill();
  c.restore();
  return canvas;
}

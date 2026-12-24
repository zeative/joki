// Prepares what Joki made for the page, without changing it.
import { execFileSync } from "node:child_process";
import { gzipSync } from "node:zlib";

/**
 * An STL file repeats every corner for every triangle. Here each corner is written once, in steps of 1/200 mm, so
 * the same part is about ten times smaller. Read by `src/Part.tsx`: counts, size of a step, corners, triangles.
 */
export function mesh(stl) {
  const count = stl.readUInt32LE(80);
  if (stl.length !== 84 + count * 50) throw new Error("not a binary STL file");
  const step = 1 / 200, seen = new Map(), corners = [], triangles = [];
  let last = [0, 0, 0];
  for (let i = 0; i < count; i++) for (let k = 0; k < 3; k++) {
    const at = [0, 1, 2].map((c) => Math.round(stl.readFloatLE(84 + i * 50 + 12 + k * 12 + c * 4) / step));
    const key = at.join();
    // 0 is a new corner, anything else counts back from the newest one.
    triangles.push(seen.has(key) ? seen.size - seen.get(key) : 0);
    if (!seen.has(key)) {
      seen.set(key, seen.size);
      // Neighbours are close together, so the way from the last corner is a small number.
      corners.push(...at.map((v, c) => v - last[c]));
      last = at;
    }
  }
  if (seen.size > 65535 || corners.some((v) => Math.abs(v) > 32767)) throw new Error("the part is too big for this format");
  const head = Buffer.alloc(12);
  head.writeUInt32LE(seen.size, 0);
  head.writeUInt32LE(count, 4);
  head.writeFloatLE(step, 8);
  return gzipSync(Buffer.concat([head, Buffer.from(Int16Array.from(corners).buffer), Buffer.from(Uint16Array.from(triangles).buffer)]), { level: 9 });
}

/**
 * Not every computer has the font of the logo. As before every print, the letters become outlines: they are traced
 * from the picture that Joki saved next to it. `name`: the corner of the picture they are in, as [x, y, width, height].
 */
export function outline(svg, picture, name) {
  const [x0, y0, w, h] = name;
  const size = Number(execFileSync(process.env.FFPROBE ?? "ffprobe", ["-v", "error", "-show_entries", "stream=width", "-of", "csv=p=0", picture], { encoding: "utf8" }));
  const scale = Number(svg.match(/viewBox="\S+ \S+ (\S+)/)[1]) / size;
  const px = execFileSync(process.env.FFMPEG ?? "ffmpeg", ["-v", "error", "-i", picture, "-vf", `crop=${name.map((v) => Math.round(v / scale)).map((_, i, a) => a[(i + 2) % 4]).join(":")},format=gray`, "-f", "rawvideo", "-"], { maxBuffer: 2 ** 28 });
  const [cols, rows] = [w, h].map((v) => Math.round(v / scale));
  const middle = (255 + Math.min(...px)) / 2;
  const value = (x, y) => px[y * cols + x] - middle;
  // Walk along the edge between ink and paper, cell by cell.
  const next = new Map();
  const cross = (ax, ay, bx, by) => { const a = value(ax, ay), t = a / (a - value(bx, by)); return [ax + (bx - ax) * t, ay + (by - ay) * t]; };
  for (let y = 0; y < rows - 1; y++) for (let x = 0; x < cols - 1; x++) {
    const ring = [[x, y], [x + 1, y], [x + 1, y + 1], [x, y + 1]];
    const ins = [], outs = [];
    ring.forEach((p, i) => {
      const q = ring[(i + 1) % 4], a = value(...p) < 0, b = value(...q) < 0;
      if (a !== b) (a ? outs : ins).push(cross(...p, ...q));
    });
    ins.forEach((p, i) => next.set(p.map((v) => v.toFixed(3)).join(), outs[i]));
  }
  const loops = [];
  while (next.size) {
    const loop = [];
    let [key] = next.keys();
    for (let to; (to = next.get(key)); key = to.map((v) => v.toFixed(3)).join()) { next.delete(key); loop.push(to); }
    if (loop.length > 8) loops.push(loop);
  }
  /** Leaves out every corner that a straight line does not miss. */
  const thin = (line) => {
    if (line.length < 3) return line;
    const [a, b] = [line[0], line.at(-1)], long = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
    let far = 0, at = 0;
    for (let i = 1; i < line.length - 1; i++) {
      const [x, y] = line[i];
      const off = long < 1.01 ? Math.hypot(x - a[0], y - a[1]) : Math.abs((b[0] - a[0]) * (a[1] - y) - (a[0] - x) * (b[1] - a[1])) / long;
      if (off > far) [far, at] = [off, i];
    }
    return far < 0.12 ? [a, b] : [...thin(line.slice(0, at + 1)).slice(0, -1), ...thin(line.slice(at))];
  };
  const d = loops.map((loop) => `M${thin([...loop, loop[0]]).slice(0, -1).map(([x, y]) => `${(x0 + (x + 0.5) * scale).toFixed(1)} ${(y0 + (y + 0.5) * scale).toFixed(1)}`).join("L")}Z`).join("");
  return svg
    .replace(/<text([^>]*)>[\s\S]*?<\/text>/, (_, about) => `<path id="${about.match(/id="([^"]+)/)?.[1] ?? "name"}" fill="${about.match(/fill="([^"]+)/)?.[1]}" d="${d}"/>`)
    // The page has ids of its own.
    .replace(/ id="/g, ' data-part="');
}

/**
 * Where each note stands on the sheet, and when it sounds. MuseScore writes both into the MusicXML file it exports.
 * `late`: how many seconds the recording waits before the first note.
 */
export function score(xml, late) {
  const page = Number(xml.match(/<page-width>([\d.]+)/)[1]), scale = 1700 / page;
  const [left, top] = ["left", "top"].map((side) => Number(xml.match(new RegExp(`<${side}-margin>([\\d.]+)`))[1]));
  const number = (text, tag) => Number(text.match(new RegExp(`<${tag}>(-?[\\d.]+)`))?.[1]);
  const tempo = Number(xml.match(/<sound tempo="([\d.]+)/)[1]);
  const lines = [], notes = [];
  let divisions = 1, beat = 0, x = 0, bottom = top;
  for (const [, width, inside] of xml.matchAll(/<measure number="\d+" width="([\d.]+)">([\s\S]*?)<\/measure>/g)) {
    if (/<system-layout>/.test(inside)) {
      const staves = 80 + number(inside, "staff-distance");
      const y = bottom + (number(inside, "top-system-distance") || number(inside, "system-distance"));
      bottom = y + staves;
      x = left + number(inside.match(/<system-margins>[\s\S]*?<\/system-margins>/)[0], "left-margin");
      lines.push({ box: [left - 10, y - 72, page - 2 * left + 20, staves + 108].map((v) => Math.round(v * scale)) });
    }
    divisions = number(inside, "divisions") || divisions;
    let at = 0, longest = 0;
    for (const [, tag, about, body] of inside.matchAll(/<(note|backup|forward)([^>]*)>([\s\S]*?)<\/\1>/g)) {
      const lasts = (number(body, "duration") || 0) / divisions;
      if (tag === "backup") { at -= lasts; continue; }
      if (tag === "note" && !/<rest/.test(body) && !/<chord/.test(body)) notes.push([late + ((beat + at) * 60) / tempo, lines.length - 1, x + Number(about.match(/default-x="([\d.]+)/)[1])]);
      if (!/<chord/.test(body)) at += lasts;
      longest = Math.max(longest, at);
    }
    beat += longest;
    x += Number(width);
  }
  const beats = new Map();
  for (const [time, line, at] of notes) {
    const key = time.toFixed(3), [bx, , bw] = lines[line].box;
    // A head is 13 units wide. The dye reaches to its end when the note sounds.
    beats.set(key, [Number(key), line, Math.round(Math.max(beats.get(key)?.[2] ?? 0, (((at + 15) * scale - bx) / bw) * 100) * 100) / 100]);
  }
  return { lines, beats: [...beats.values()].sort((a, b) => a[0] - b[0]) };
}

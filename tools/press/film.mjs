// Cuts the recordings of the public runs. The order and the times are in `cuts.json`.
//   FFMPEG=/path/to/ffmpeg node tools/press/film.mjs <folder with the cards> <folder with the evidence> <out>
// An `.mp4` is the launch film: cards from the press kit with the recordings between them, over the jingle
// that Joki wrote in one of those runs. A `.webp` is the silent loop at the top of the README.
import { execFileSync } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import CUTS from "./cuts.json" with { type: "json" };

const [cards, evidence, out] = process.argv.slice(2);
const ffmpeg = (...args) => execFileSync(process.env.FFMPEG ?? "ffmpeg", ["-nostdin", "-v", "error", "-y", ...args], { stdio: "inherit" });
const work = mkdtempSync(join(tmpdir(), "joki-film-"));
const encode = ["-r", "30", "-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p"];
const ratio = CUTS.screen[0] / CUTS.screen[1];

/** One piece of a recording, `high` pixels high, inside the hole of a frame of `size`. */
function piece(c, i, frame, [w, h], high) {
  const file = join(work, `${i}.mp4`), seconds = (c.to - c.from) / c.speed, wide = Math.round((high * ratio) / 2) * 2;
  ffmpeg("-ss", `${c.from}`, "-t", `${c.to - c.from}`, "-i", join(evidence, c.film, "screen.mp4"), "-loop", "1", "-framerate", "30", "-i", join(cards, frame),
    "-filter_complex", `[0]setpts=(PTS-STARTPTS)/${c.speed},fps=30,scale=${wide}:${high}:flags=lanczos,pad=${w}:${h}:(ow-iw)/2:(oh-ih)/2[v];[1]scale=${w}:${h}[f];[v][f]overlay=shortest=1,setsar=1`,
    "-t", `${seconds}`, ...encode, file);
  return { file, seconds };
}

/** A card with a slow push in, calculated on the double-size picture so that it does not shake. */
function card(c, i) {
  const file = join(work, `${i}.mp4`), n = Math.round(c.seconds * 30);
  const push = `zoompan=z='1+0.03*on/${n}':x='(iw-iw/zoom)/2':y='(ih-ih/zoom)/2':d=${n}:s=1920x1080:fps=30,setsar=1`;
  ffmpeg("-i", join(cards, `${c.card}.png`), "-vf", push, "-frames:v", `${n}`, ...encode, file);
  return { file, seconds: c.seconds };
}

if (out.endsWith(".webp")) {
  const high = Math.round(1024 / ratio), size = [1100, high + 76];
  const parts = CUTS.demo.map((c, i) => piece(c, i, "frame.png", size, high));
  // The corners outside the stitched frame stay see-through, so it sits well on a light and a dark page.
  const graph = `${parts.map((_, i) => `[${i}]`).join("")}concat=n=${parts.length},fps=12[v];[${parts.length}]scale=${size[0]}:${size[1]},format=rgba,alphaextract[hole];color=white:s=1024x${high},format=gray[full];[hole][full]overlay=38:38:shortest=0,trim=end_frame=1,loop=-1:1[mask];[v][mask]alphamerge=shortest=1,scale=960:-2:flags=lanczos`;
  ffmpeg(...parts.flatMap((p) => ["-i", p.file]), "-i", join(cards, "frame.png"), "-filter_complex", graph, "-c:v", "libwebp_anim", "-quality", "58", "-compression_level", "5", "-loop", "0", out);
  console.log(out);
} else {
  const FADE = 0.3;
  const parts = CUTS.parts.map((c, i) => (c.card ? card(c, i) : piece(c, i, "film-frame.png", [1920, 1080], 960)));
  let graph = "", last = "[0]", at = 0;
  parts.slice(1).forEach((_, i) => {
    at += parts[i].seconds - FADE;
    const name = i === parts.length - 2 ? "[picture]" : `[x${i}]`;
    graph += `${last}[${i + 1}]xfade=transition=fade:duration=${FADE}:offset=${at.toFixed(3)}${name};`;
    last = name;
  });
  const total = at + parts.at(-1).seconds;
  const { run, file, loop } = CUTS.music;
  graph += `[${parts.length}]aresample=48000,atrim=0:${loop},asetpts=PTS-STARTPTS,aloop=loop=-1:size=${Math.round(loop * 48000)},atrim=0:${total.toFixed(2)},loudnorm=I=-17:TP=-1.5,afade=t=out:st=${(total - 1.6).toFixed(2)}:d=1.6[sound]`;
  ffmpeg(...parts.flatMap((p) => ["-i", p.file]), "-i", join(evidence, run, file), "-filter_complex", graph, "-map", "[picture]", "-map", "[sound]", ...encode, "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", out);
  console.log(out, `${total.toFixed(1)} s`);
}

// Turns the evidence of one real run (`scripts/showcase.sh`) into an entry of `site/runs.json` and the
// films of the page.
//
//   FFMPEG=/path/to/ffmpeg FFPROBE=/path/to/ffprobe node site/tools/run.mjs <id> <folder> [speed] [evidence url]
//
// The folder holds `joki.log`, `times.txt`, `sentence.txt`, `final.png`, and `screen.mp4` (a recording) or
// `film.mp4` (stills, one per frame). `speed` is how much faster than real the film plays, and the page
// says so. The other sentences are written by hand in `runs.json` and survive when the script runs again.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const site = fileURLToPath(new URL("..", import.meta.url));
const [id, folder, speed = "3", evidence] = process.argv.slice(2);
if (!id || !folder) throw new Error("usage: run.mjs <id> <folder> [speed] [evidence url]");

/** The app writes every step in the user's language. These pairs are the `tr!` texts of `types.rs`. */
const WORDS = [
  [/^Double-click (“.*”|an unnamed button) in (.+)$/, "Klik dua kali $1 di $2"],
  [/^Right-click (“.*”|an unnamed button) in (.+)$/, "Klik kanan $1 di $2"],
  [/^Click a spot in (.+)$/, "Klik satu titik di $1"],
  [/^Click (“.*”|an unnamed button) in (.+)$/, "Klik $1 di $2"],
  [/^Type (“.*”) in (.+)$/s, "Ketik $1 di $2"],
  [/^Press (.+) (\d+) times in (.+)$/, "Tekan $1 $2 kali di $3"],
  [/^Press (.+) in (.+)$/, "Tekan $1 di $2"],
  [/^Choose (.+) in (.+)$/, "Pilih menu $1 di $2"],
  [/^Drag something in (.+)$/, "Geser sesuatu di $1"],
  [/^Find (“.*”) in (.+)$/, "Cari $1 di $2"],
  [/^Set (“.*”) to (.+)$/, "Ubah $1 jadi $2"],
  [/^Set the value to (.+)$/, "Ubah nilainya jadi $1"],
  [/^Switch to (.+)$/, "Pindah ke $1"],
  [/^Open (.+)$/, "Buka $1"],
  [/^Read the document$/, "Baca dokumennya"],
  [/^Read the table$/, "Baca tabelnya"],
  [/^Read cells (.+)$/, "Baca sel $1"],
  [/^Read (.+)$/, "Baca isi $1"],
  [/^Wait for (“.*”)$/, "Nunggu $1 muncul"],
  [/^Wait a moment$/, "Nunggu sebentar"],
  [/^Look at the screen$/, "Lihat layar"],
  [/^Scroll down$/, "Scroll ke bawah"],
  [/^Scroll up$/, "Scroll ke atas"],
  [/^Note: (.+)$/, "Catatan: $1"],
];
const inIndonesian = (text) => {
  for (const [en, to] of WORDS) if (en.test(text)) return text.replace(en, to).replace("an unnamed button", "tombol tanpa nama");
  return text;
};

const file = join(site, "runs.json");
const all = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : [];
const old = all.find((r) => r.id === id);
/** The model names the code it writes itself. Those names are translated by hand in `runs.json`, and kept. */
const byHand = new Map(old?.steps.map(([, en, to]) => [en, to]));

const log = readFileSync(join(folder, "joki.log"), "utf8");
const steps = [...log.matchAll(/^ *([\d.]+) s {2}\w+: (.+)$/gm)].map(([, at, text]) => [Math.round(at * 1000), text, inIndonesian(text) === text ? (byHand.get(text) ?? text) : inIndonesian(text)]);
const end = log.match(/^(?:RESULT|HASIL) .*\| (\d+) \w+ \| (\d+) \w+ \| (\d+) \w+ \| \$([\d.]+)/m);
if (!end) throw new Error("the log has no RESULT line");
const took = end[2] * 1000;
if (+end[1] !== steps.length) console.warn(`the log counts ${end[1]} steps, but ${steps.length} are written`);

const ffmpeg = process.env.FFMPEG ?? "ffmpeg";
const run = (...args) => execFileSync(ffmpeg, ["-v", "error", "-y", ...args], { stdio: ["ignore", "inherit", "inherit"] });
const about = (what, path) => execFileSync(process.env.FFPROBE ?? "ffprobe", ["-v", "error", "-select_streams", "v", "-show_entries", what, "-of", "csv=p=0", path], { encoding: "utf8" }).trim();
const out = (ext) => join(site, "media", `${id}.${ext}`);

// When the film began, seen from the clock of the log.
const times = Object.fromEntries([...readFileSync(join(folder, "times.txt"), "utf8").matchAll(/^(.+?) (\d{9,}[\d.]*)/gm)].map(([, what, at]) => [what, at * 1000]));
const recorded = existsSync(join(folder, "screen.mp4"));
const film = join(folder, recorded ? "screen.mp4" : "film.mp4");
const stills = Object.keys(times).filter((k) => k.startsWith("still"));
const from = Math.round(times[recorded ? "film" : "still 1"] - times.joki);
const lasts = about("format=duration", film) * 1000;
/** How much of the run the film covers. It may go on for a while after the run is over. */
const covers = Math.min(recorded ? lasts : times[stills.at(-1)] - times["still 1"] + 4000, took - from + 1500);
const pace = covers / speed / (recorded ? covers : lasts);
const cut = recorded ? ["-t", String(covers / 1000)] : [];
const look = `setpts=${pace}*(PTS-STARTPTS),fps=${recorded ? 15 : 5},scale='min(1280,iw)':-2`;
// A key frame every two seconds, so that a click on a thread jumps there at once.
const gap = ["-g", recorded ? "30" : "10"];
run(...cut, "-i", film, "-an", "-vf", look, "-c:v", "libvpx-vp9", "-crf", "38", "-b:v", "0", ...gap, "-row-mt", "1", "-pix_fmt", "yuv420p", out("webm"));
run(...cut, "-i", film, "-an", "-vf", look, "-c:v", "libx264", "-preset", "veryslow", "-tune", "animation", "-crf", "28", ...gap, "-pix_fmt", "yuv420p", "-movflags", "+faststart", out("mp4"));
// The still is the finished work, in full sharpness.
run("-i", join(folder, "final.png"), "-quality", "84", out("webp"));
const length = Number(about("format=duration", out("mp4")));
const [w, h] = about("stream=width,height", out("mp4")).split(",").map(Number);
for (const ext of ["webm", "mp4", "webp"]) console.log(`${id}.${ext}`, Math.round(statSync(out(ext)).size / 1024), "KB");

const entry = {
  id,
  say: { en: readFileSync(join(folder, "sentence.txt"), "utf8").trim(), id: old?.say.id ?? "" },
  result: old?.result ?? { en: "", id: "" },
  model: old?.model ?? "Claude Sonnet 5.6",
  evidence: evidence ?? old?.evidence ?? "",
  took,
  cost: Number(end[4]),
  film: { width: w, height: h, length, from, to: Math.round(from + covers) },
  steps,
};
const next = old ? all.map((r) => (r === old ? entry : r)) : [...all, entry];
// One step per line, so that a change can be read.
writeFileSync(file, JSON.stringify(next, null, 2).replace(/\[\n\s+(\d+),\n\s+("(?:[^"\\]|\\.)*"),\n\s+("(?:[^"\\]|\\.)*")\n\s+\]/g, "[$1, $2, $3]") + "\n");
console.log(id, steps.length, "steps", took, "ms");

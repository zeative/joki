// Turns the evidence of real runs into entries of `site/runs.json` and the media of the page.
//
//   FFMPEG=/path/to/ffmpeg FFPROBE=/path/to/ffprobe node site/tools/run.mjs <folder> <evidence url> <id>...
//
// `<folder>/<id>` holds what `scripts/showcase.sh` leaves behind: `joki.log`, `sentence.txt`, `screen.mp4`, and
// the things that were made. A new take of the same task: run it again. What is written by hand in `runs.json`
// stays: the Indonesian texts, `app`, `title`, `result`, `moods`, `crop`, `start`, `still`, `rate`, and how each thing is shown (`made`).
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { inIndonesian } from "./words.mjs";
import { mesh, outline, score } from "./made.mjs";

const site = fileURLToPath(new URL("..", import.meta.url));
const [folder, evidence, ...ids] = process.argv.slice(2);
if (!ids.length) throw new Error("usage: run.mjs <folder> <evidence url> <id>...");

const FFMPEG = process.env.FFMPEG ?? "ffmpeg";
const run = (...args) => execFileSync(FFMPEG, ["-v", "error", "-y", ...args], { stdio: ["ignore", "inherit", "inherit"] });
/** How much every picture of a film differs from the one before, `fps` times per second. */
const changes = (path, crop, w, h, fps) => {
  const all = execFileSync(FFMPEG, ["-v", "error", "-i", path, "-vf", `crop=${crop},scale=${w}:${h},fps=${fps},format=gray`, "-f", "rawvideo", "-"], { maxBuffer: 2 ** 30 });
  const count = Math.floor(all.length / (w * h));
  return Array.from({ length: count }, (_, i) => {
    let sum = 0;
    if (i) for (let k = i * w * h; k < (i + 1) * w * h; k++) sum += Math.abs(all[k] - all[k - w * h]);
    return sum / (w * h);
  });
};
const about = (what, path) => execFileSync(process.env.FFPROBE ?? "ffprobe", ["-v", "error", "-select_streams", "v", "-show_entries", what, "-of", "csv=p=0", path], { encoding: "utf8" }).trim();
const median = (list) => [...list].sort((a, b) => a - b)[list.length >> 1] ?? 0;

/** The recorder and the app both need a moment to start. The island shows every step, so the film and the log fit where it changes. */
function lagOf(film, at) {
  const change = changes(film, "iw*0.225:ih*0.029:iw*0.3875:2", 160, 14, 10);
  const fits = (lag) => at.reduce((sum, ms) => sum + Math.min(12, Math.max(0, ...change.slice(Math.round((ms / 1000 + lag) * 10) - 1, Math.round((ms / 1000 + lag) * 10) + 3))), 0);
  const lags = Array.from({ length: 80 }, (_, i) => (i - 20) / 10);
  const best = Math.max(...lags.map(fits));
  const all = lags.filter((lag) => fits(lag) > best * 0.9);
  if (best / at.length < 6) console.warn("  the film and the log do not fit well");
  return median(all);
}

/** Fast through the waiting, slow where something happens. A list of [second of the film, how much faster than real]. */
function paceOf(film, crop, from, to, spoken, fast) {
  const change = changes(film, crop, 160, 90, 2);
  const speeds = [];
  for (let i = Math.floor(from * 2); i < Math.ceil(to * 2); i++) {
    const usual = median(change.slice(Math.max(0, i - 8), i + 9));
    speeds.push(usual > 4 ? 3.5 : change.slice(Math.max(0, i - 5), i + 1).some((c) => c > 0.3 && c > usual * 3) ? 2.5 : usual > 0.3 ? fast * 0.7 : fast);
  }
  // A new sentence needs time to be read.
  for (const s of spoken) for (let i = 0; i < 5; i++) { const k = Math.round((s - from) * 2) + i; if (k >= 0 && k < speeds.length) speeds[k] = Math.min(speeds[k], 4); }
  // The finished work stays a moment.
  for (let i = speeds.length - 6; i < speeds.length; i++) speeds[i] = Math.min(speeds[i], 2.5);
  const cuts = [];
  speeds.forEach((speed, i) => { if (speed !== cuts.at(-1)?.[1]) cuts.push([from + i / 2, speed]); });
  return cuts;
}

const file = join(site, "runs.json");
const all = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : [];

for (const id of ids) {
  const from = join(folder, id);
  const out = (name) => join(site, "media", name);
  const old = all.find((r) => r.id === id) ?? { id };
  console.log(id);

  /** The model names the code it writes itself. Those names are translated by hand in `runs.json`, and kept. */
  const byHand = new Map(old.steps?.map(([, en, to]) => [en, to]));
  const spokenBefore = [old.say ?? []].flat();
  const translate = (en) => {
    const to = inIndonesian(en) ?? byHand.get(en);
    if (!to) console.warn(`  needs Indonesian: ${en}`);
    return to ?? en;
  };

  const log = readFileSync(join(from, "joki.log"), "utf8");
  const lines = [...log.matchAll(/^ *([\d.]+) s {2}(\w+): (.+)$/gm)].map(([, at, kind, text]) => ({ at: Math.round(at * 1000), kind, text: text.replace(/ (\*\*|- ).*$/, "").trim() }));
  const [, answer, count, seconds, , dollars] = log.match(/^RESULT \w+: (.*) \| (\d+) \w+ \| (\d+) \w+ \| (\d+) \w+ \| \$([\d.]+)/m) ?? [];
  if (!answer) throw new Error("the log has no RESULT line");
  const said = lines.filter((l) => l.kind === "said");
  const steps = lines.filter((l) => l.kind !== "said" && l.kind !== "answer").map(({ at, text }) => [at, text, translate(text)]);
  if (+count !== steps.length) throw new Error(`the log counts ${count} steps, but ${steps.length} are written`);
  // Between two sentences Joki waits for its user, and the cloth has a gap.
  lines.filter((l) => l.kind === "answer").forEach(({ at, text }) => {
    const next = said.find((s) => s.at > at);
    if (next) steps.push([at, text, byHand.get(text) ?? (console.warn(`  needs Indonesian: ${text}`), text), next.at - at]);
  });
  steps.sort((a, b) => a[0] - b[0]);

  const entry = {
    id,
    app: old.app ?? "",
    title: old.title ?? { en: "", id: "" },
    say: said.map(({ at, text }, i) => ({ at, en: text, id: spokenBefore[i]?.id ?? "" })),
    result: old.result ?? { en: "", id: "" },
    model: old.model ?? "Claude Sonnet 5.6",
    evidence,
    took: seconds * 1000,
    cost: +dollars,
    ...(old.moods && { moods: old.moods }),
    steps,
    ...(old.made && { made: old.made }),
  };

  const film = join(from, "screen.mp4");
  const { film: was = {}, made } = old;
  const lag = lagOf(film, steps.filter(([, , , waited]) => !waited).map(([at]) => at));
  console.log(`  the film runs ${lag} s behind the log`);
  if (was !== null) {
    const [width, height] = about("stream=width,height", film).split(",").map(Number);
    const crop = was.crop ?? `${width}:${height}:0:0`;
    const [cw, ch, cx, cy] = crop.split(":").map(Number);
    // The waiting before the first step is not worth watching.
    const begins = Math.max(0, (was.start ?? steps[0][0] / 1000 - 0.5) + lag), ends = Math.min(Number(about("format=duration", film)) - 0.1, entry.took / 1000 + lag + 0.5);
    // The menu bar has a clock and the island, so it always changes.
    const cuts = paceOf(film, `${cw}:${Math.round(ch * 0.82)}:${cx}:${cy + Math.round(height * 0.035)}`, begins, ends, said.slice(1).map((s) => s.at / 1000 + lag), ends - begins > 200 ? 20 : 8);
    let second = 0;
    const clock = cuts.map(([at, speed], i) => { const here = [at, second, speed]; second += ((cuts[i + 1]?.[0] ?? ends) - at) / speed; return here; });
    const formula = clock.slice(1).reduce((before, [at, start, speed]) => `if(lt(T,${at}),${before},${start}+(T-${at})/${speed})`, `(T-${clock[0][0]})/${clock[0][2]}`);
    const size = Math.min(1280, was.rate ? 1184 : cw);
    // Falling snow is hard to keep small. With a `rate`, in kbit/s, the noise is taken out and the film keeps to it.
    const look = `trim=${begins}:${ends},setpts='(${formula})/TB',fps=${was.rate ? 20 : 24},crop=${crop},${was.rate ? "hqdn3d=3:2:9:9," : ""}scale=${size}:-2:flags=lanczos`;
    const encode = (name, codec, quality, more = 1) => {
      // A key frame every two seconds or so, so that a click on a thread jumps there at once.
      const how = ["-i", film, "-an", "-vf", look, "-c:v", ...codec, "-g", "48", "-pix_fmt", "yuv420p"];
      if (!was.rate) return run(...how, ...quality, out(name));
      const notes = join(mkdtempSync(join(tmpdir(), "joki-film-")), "pass"), rate = ["-b:v", `${Math.round(was.rate * more)}k`];
      run(...how, ...rate, "-pass", "1", "-passlogfile", notes, "-f", "null", "/dev/null");
      run(...how, ...rate, "-pass", "2", "-passlogfile", notes, "-movflags", "+faststart", out(name));
    };
    encode(`${id}.webm`, ["libaom-av1", "-cpu-used", "5", "-row-mt", "1", "-tiles", "2x2"], ["-crf", "38", "-b:v", "0"]);
    encode(`${id}.mp4`, ["libx264", "-preset", "slower"], ["-crf", "28", "-movflags", "+faststart"], 1.3);
    const still = was.still ?? ends - 0.5 - lag;
    run("-ss", String(still + lag), "-i", film, "-frames:v", "1", "-vf", `crop=${crop}`, "-quality", "82", out(`${id}.webp`));
    const [w, h] = about("stream=width,height", out(`${id}.mp4`)).split(",").map(Number);
    const length = Number(about("format=duration", out(`${id}.mp4`)));
    const ms = (s) => Math.round((s - lag) * 1000);
    entry.film = {
      width: w, height: h, length, crop, still,
      ...(was.rate && { rate: was.rate }), ...(was.start && { start: was.start }),
      cuts: [...clock.map(([at, start]) => [ms(at), Math.round(start * 1000) / 1000]), [ms(ends), Math.round(second * 1000) / 1000]],
    };
    for (const ext of ["webm", "mp4", "webp"]) console.log(`  ${id}.${ext}`, Math.round(statSync(out(`${id}.${ext}`)).size / 1024), "KB");
    console.log(`  ${Math.round(length)} s of film`);
  } else entry.film = null;

  if (made) {
    if (made.file) copyFileSync(join(from, made.from), out(made.file));
    // Pictures of the finished work: the state after each click, straight from the recording.
    made.shots?.forEach(({ at }, i) => run("-ss", String(at + lag), "-i", film, "-frames:v", "1", "-vf", `crop=${made.crop}`, "-quality", "80", out(`${id}-${i}.webp`)));
    if (made.kind === "logo") writeFileSync(out("logo.svg"), outline(readFileSync(join(from, "logo.svg"), "utf8"), join(from, "logo.png"), made.name));
    if (made.kind === "part") {
      writeFileSync(out(`${id}.mesh`), mesh(readFileSync(join(from, made.from))));
      run("-i", join(from, made.picture), "-quality", "80", out(`${id}.webp`));
    }
    if (made.kind === "music") {
      entry.made = { ...made, ...score(readFileSync(join(from, "jingle.musicxml"), "utf8"), made.late) };
      entry.made.lines.forEach(({ box: [x, y, w, h] }, i) => run("-i", join(from, "jingle-1.png"), "-vf", `crop=${w}:${h}:${x}:${y}`, "-lossless", "1", out(`${id}-${i}.webp`)));
      copyFileSync(join(from, "jingle.mp3"), out("jingle.mp3"));
    }
    if (made.kind === "picture") run("-i", join(from, made.picture), "-quality", "80", out(`${id}-made.webp`));
  }
  const i = all.findIndex((r) => r.id === id);
  if (i < 0) all.push(entry);
  else all[i] = entry;
}

// Lists of numbers and one step per line, so that a change can be read.
const flat = (_, inside) => `[${inside.trim().replace(/\s*\n\s*/g, " ")}]`;
writeFileSync(file, JSON.stringify(all, null, 2).replace(/\[\n((?:\s+(?:-?[\d.]+|"(?:[^"\\]|\\.)*"),?\n)+)\s*\]/g, flat) + "\n");

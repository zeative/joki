import type { Run } from "../../src/api";
import data from "../runs.json";
import { t } from "./i18n";

/**
 * The real runs shown on the page, all from `site/runs.json`. `site/tools/run.mjs` writes an entry from the log
 * and the recording of a run.
 */
type Words = { en: string; id: string };
type Box = [x: number, y: number, width: number, height: number];
export type Mood = "night" | "snow";
type Made = { width: number; height: number; alt: Words; file: string } & (
  | { kind: "picture" }
  /** An app: one picture after each click, and where to click next. */
  | { kind: "app"; shots: { click: string; spot: Box }[] }
  /** A vector file. `show`: the part that is picked at first. */
  | { kind: "logo"; show: string }
  /** Sheet music: its lines, and how far each of them has sounded at which second. */
  | { kind: "music"; length: number; lines: { box: Box }[]; beats: [second: number, line: number, percent: number][] }
  /** An STL file. Everything above `raised`, in mm, gets the second colour. */
  | { kind: "part"; raised: number }
);
type Entry = {
  id: string;
  /** The program, and what was made in it. */
  app: string;
  title: Words;
  /** What the user said. A conversation has several sentences, each with the moment it was said, in ms. */
  say: (Words & { at: number })[];
  /** What was checked afterwards. */
  result: Words;
  model: string;
  evidence: string;
  took: number;
  cost: number;
  /**
   * The recording. It runs fast through the waiting, so its seconds and the time of the run are tied together at a
   * few points. `null`: the recording shows nothing, because the test Mac cannot draw that window.
   */
  film: { width: number; height: number; length: number; cuts: [ms: number, second: number][] } | null;
  /** When it turns night in the scene, and when it starts to snow. The page follows. */
  moods?: [at: number, mood: Mood][];
  /** `waited`: how long Joki then waited for the next sentence. */
  steps: [at: number, en: string, id: string, waited?: number][];
  made: Made;
};

const media = import.meta.glob<string>("../media/*", { eager: true, query: "?url", import: "default" });
const curly = (s: string) => s.replace(/(\w)'(\w)/g, "$1’$2");
const pick = (w: Words) => t(curly(w.id), curly(w.en));
export const file = (name: string) => {
  const url = media[`../media/${name}`];
  if (!url) throw new Error(`site/media/${name} is missing`);
  return url;
};

export const RUNS = (data as unknown as Entry[]).map((r) => ({
  ...r,
  title: pick(r.title),
  said: r.say.map((w) => ({ at: w.at, text: pick(w) })),
  result: pick(r.result),
  made: { ...r.made, alt: pick(r.made.alt) },
  film: r.film && { ...r.film, still: file(`${r.id}.webp`), sources: [['video/webm; codecs="av01.0.05M.08"', file(`${r.id}.webm`)], ["video/mp4", file(`${r.id}.mp4`)]] },
  /** Waiting for the next sentence is not a step. */
  count: r.steps.filter(([, , , waited]) => !waited).length,
  steps: r.steps.map(([at, en, id, waited = 0]) => ({ at, text: pick({ en, id }), waited })),
}));
export type Shown = (typeof RUNS)[number];
export type Thing<K extends Made["kind"]> = Shown["made"] & { kind: K };

/** The same run in the shape the app weaves its cloth from. */
export const asRun = (r: Shown): Run => ({
  id: 0, goal: r.said[0].text, took: r.took, outcome: "done", result: r.result,
  // The app leaves a thread out while it waits for its user.
  steps: r.steps.map((s) => ({ ...s, kind: s.waited ? "ask" : "", answer: "" })),
});
/** The thread at this moment. After the last step it is the result. */
export const threadAt = (r: Shown, ms: number) => {
  const i = r.steps.findIndex((s) => s.at + s.waited >= ms);
  return i < 0 ? r.steps.length : i;
};
/** The step that Joki shows on its island at this moment. Before the first one it is still thinking: -1. */
export const stepAt = (r: Shown, ms: number) => r.steps.findLastIndex((s) => s.at <= ms);
export const textOf = (r: Shown, step: number) => r.steps[step]?.text ?? r.result;
export const dollars = (cost: number) => `$${cost.toFixed(2)}`;

type Cuts = NonNullable<Entry["film"]>["cuts"];
const between = (cuts: Cuts, value: number, from: 0 | 1) => {
  const i = Math.min(cuts.length - 1, Math.max(1, cuts.findIndex((c) => c[from] >= value) >>> 0));
  const [a, b] = [cuts[i - 1], cuts[i]], to = from ? 0 : 1;
  return a[to] + Math.min(1, Math.max(0, (value - a[from]) / (b[from] - a[from]))) * (b[to] - a[to]);
};
export const secondAt = (cuts: Cuts, ms: number) => between(cuts, ms, 0);
export const msAt = (cuts: Cuts, second: number) => between(cuts, second, 1);
/** How much faster than real the film runs at this second. */
export const speedAt = (cuts: Cuts, second: number) => {
  const i = Math.max(1, cuts.findIndex((c) => c[1] > second) >>> 0);
  const [a, b] = [cuts[Math.min(i, cuts.length - 1) - 1], cuts[Math.min(i, cuts.length - 1)]];
  return Math.round((b[0] - a[0]) / (b[1] - a[1]) / 100) / 10;
};

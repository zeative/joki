import type { Run } from "../../src/api";
import data from "../runs.json";
import { isEnglish } from "./i18n";

/**
 * The real runs shown on the page, all from `site/runs.json`. The first one opens the page, the rest
 * are the proof. `site/tools/run.mjs` writes an entry from the log and the recording of a run.
 */
type Words = { en: string; id: string };
type Entry = {
  id: string;
  /** What the user said, and what can be checked afterwards. */
  say: Words;
  result: Words;
  model: string;
  evidence: string;
  took: number;
  cost: number;
  /** `from` and `to`: the moment of the run on the first and the last frame, in ms. `length` in seconds. */
  film: { width: number; height: number; length: number; from: number; to: number };
  steps: [at: number, en: string, id: string][];
};

const media = import.meta.glob<string>("../media/*", { eager: true, query: "?url", import: "default" });
const pick = (w: Words) => (isEnglish ? w.en : w.id).replace(/(\w)'(\w)/g, "$1’$2");

export const RUNS = (data as unknown as Entry[]).map((r) => ({
  ...r,
  say: pick(r.say),
  result: pick(r.result),
  still: media[`../media/${r.id}.webp`],
  films: [["video/webm", media[`../media/${r.id}.webm`]], ["video/mp4", media[`../media/${r.id}.mp4`]]] as const,
  steps: r.steps.map(([at, en, id]) => ({ at, text: isEnglish ? en : id })),
}));
export type Shown = (typeof RUNS)[number];

/** The same run in the shape the app weaves its cloth from. */
export const asRun = (r: Shown): Run => ({
  id: 0, goal: r.say, took: r.took, outcome: "done", result: r.result,
  steps: r.steps.map((s) => ({ ...s, kind: "", waited: 0, answer: "" })),
});
/** The thread at this moment. After the last step it is the result. */
export const threadAt = (r: Shown, ms: number) => {
  const i = r.steps.findIndex((s) => s.at >= ms);
  return i < 0 ? r.steps.length : i;
};
export const textOf = (r: Shown, thread: number) => r.steps[thread]?.text ?? r.result;
export const costOf = (r: Shown) => `$${r.cost.toFixed(2)}`;
export const speedOf = ({ film }: Shown) => Math.max(1, Math.round((film.to - film.from) / 1000 / film.length));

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
  /** What the user said. A conversation has several sentences, each with the moment it was said, in ms. */
  say: Words | (Words & { at: number })[];
  /** What can be checked afterwards. */
  result: Words;
  model: string;
  evidence: string;
  took: number;
  cost: number;
  /** `from` and `to`: the moment of the run on the first and the last frame, in ms. `length` in seconds. */
  film: { width: number; height: number; length: number; from: number; to: number };
  /** `waited`: how long Joki then waited for the next sentence. */
  steps: [at: number, en: string, id: string, waited?: number][];
  /** What came out of it, shown next to the film. All files are in `site/media`. */
  made?: {
    picture: string;
    width: number;
    height: number;
    alt: Words;
    /** Sheet music and documents lie on white paper. */
    paper?: boolean;
    /** An STL file: the part can be turned, and the picture is only its stand-in. */
    part?: string;
    /** The original file, for people who want to check it. */
    file?: string;
  };
};

const media = import.meta.glob<string>("../media/*", { eager: true, query: "?url", import: "default" });
const pick = (w: Words) => (isEnglish ? w.en : w.id).replace(/(\w)'(\w)/g, "$1’$2");

const file = (name?: string) => {
  if (name && !media[`../media/${name}`]) throw new Error(`site/media/${name} is missing`);
  return name && media[`../media/${name}`];
};

export const RUNS = (data as unknown as Entry[]).map((r) => ({
  ...r,
  said: (Array.isArray(r.say) ? r.say : [{ ...r.say, at: 0 }]).map((w) => ({ at: w.at, text: pick(w) })),
  result: pick(r.result),
  made: r.made && { ...r.made, picture: file(r.made.picture)!, alt: pick(r.made.alt), part: file(r.made.part), file: file(r.made.file), name: r.made.file },
  still: media[`../media/${r.id}.webp`],
  films: [["video/webm", media[`../media/${r.id}.webm`]], ["video/mp4", media[`../media/${r.id}.mp4`]]] as const,
  /** Waiting for the next sentence is not a step. */
  count: r.steps.filter(([, , , waited]) => !waited).length,
  steps: r.steps.map(([at, en, id, waited = 0]) => ({ at, text: pick({ en, id }), waited })),
}));
export type Shown = (typeof RUNS)[number];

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
export const textOf = (r: Shown, thread: number) => r.steps[thread]?.text ?? r.result;
export const costOf = (r: Shown) => `$${r.cost.toFixed(2)}`;
export const speedOf = ({ film }: Shown) => Math.max(1, Math.round((film.to - film.from) / 1000 / film.length));

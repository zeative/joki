// Turns the evidence of the public runs into the threads of `runs.json`:
//   node tools/press/runs.mjs <folder with one folder of evidence per task>
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const from = process.argv[2];
/** What was measured by the checks in `scripts/showcase.sh`, in words. */
const SHOWN = {
  scene: ["The shop, in Blender", "458 objects, 25 lights, snow"],
  app: ["The order app, in Swift", "Built, opened and tried out"],
  logo: ["The logo, in Inkscape", "A real vector file"],
  jingle: ["The jingle, in MuseScore", "8 bars, 105 notes, swing"],
  coaster: ["The coaster, in FreeCAD", "90 mm, closed, ready to print"],
};
const runs = {};
for (const [name, [title, result]] of Object.entries(SHOWN)) {
  const log = readFileSync(join(from, name, "joki.log"), "utf8");
  const [, count, seconds, cost] = log.match(/^RESULT done.*\| (\d+) steps \| (\d+) s \| \d+ requests \| \$([\d.]+)/m);
  const steps = [...log.matchAll(/^ +([\d.]+) s {2}(?!plan|ask|permission|said|answer)(\w+):/gm)].map((m) => ({ at: Math.round(m[1] * 1000), kind: m[2] }));
  runs[name] = { title, result, count: +count, took: seconds * 1000, cost: `$${(+cost).toFixed(2)}`, steps };
  console.log(name, count, "steps,", steps.length, "threads,", seconds, "s,", runs[name].cost);
}
const compact = (json) => json.replace(/\{\n\s+"at": (\d+),\n\s+"kind": "(\w+)"\n\s+\}/g, '{ "at": $1, "kind": "$2" }');
writeFileSync(new URL("runs.json", import.meta.url), compact(JSON.stringify(runs, null, 1)) + "\n");

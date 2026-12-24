// Finds every text of the app and of the page: `t("id", "en")` in TypeScript and Rust, `tr!("id", "en", …)`,
// and `text("id", "en")` for what Rust looks up later. The English text is the key of the tables.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { posix } from "node:path";
import { fileURLToPath } from "node:url";
import { translator } from "../src/translate.ts";

const root = fileURLToPath(new URL("..", import.meta.url));

const files = (dir, kind) =>
  readdirSync(root + dir).flatMap((name) => {
    const path = `${dir}/${name}`;
    return statSync(root + path).isDirectory() ? files(path, kind) : kind.test(name) ? [path] : [];
  });

const ESCAPES = { n: "\n", t: "\t", r: "\r", 0: "\0" };

/** The string literal that starts at `at`: its text, and where it ends. In a template the values become `{0}`, `{1}`. */
function literal(code, at) {
  const quote = code[at];
  if (quote !== '"' && quote !== "`") return;
  let text = "";
  let values = 0;
  for (let i = at + 1; i < code.length; i++) {
    const c = code[i];
    if (c === quote) return { text, end: i + 1 };
    if (c === "\\") {
      const next = code[++i];
      const wide = /^u(?:\{(\w+)\}|(\w{4}))/.exec(code.slice(i, i + 10));
      if (next === "\n") while (/\s/.test(code[i + 1])) i++;
      else if (wide) (text += String.fromCodePoint(parseInt(wide[1] ?? wide[2], 16))), (i += wide[0].length - 1);
      else text += ESCAPES[next] ?? next;
    } else if (quote === "`" && c === "$" && code[i + 1] === "{") {
      for (let deep = 0; ; i++) {
        if (code[i] === "{") deep++;
        else if (code[i] === "}" && --deep === 0) break;
      }
      text += `{${values++}}`;
    } else text += c;
  }
}

/** The texts in one file: `{ id, en }`. */
export function textsIn(path) {
  const code = readFileSync(root + path, "utf8").split("\n#[cfg(test)]\nmod tests")[0];
  const skip = (i) => i + /^\s*/.exec(code.slice(i, i + 400))[0].length;
  const found = [];
  for (const call of code.matchAll(/(?<![\w.:])(?:t|text|tr!)\(/g)) {
    const id = literal(code, skip(call.index + call[0].length));
    if (!id) continue;
    const comma = skip(id.end);
    const more = skip(comma + 1);
    const en = code[comma] === "," && code[more] !== ")" ? literal(code, more) : undefined;
    if (code[comma] === "," && code[more] !== ")" && !en) throw new Error(`${path}: the English text beside ${JSON.stringify(id.text)} must be written out`);
    found.push({ id: id.text, en: (en ?? id).text });
  }
  // The page keeps some of its texts in pairs.
  for (const pair of code.matchAll(/\{ en: (?=")/g)) {
    const en = literal(code, pair.index + pair[0].length);
    const id = literal(code, en.end + ", id: ".length);
    if (id) found.push({ id: id.text, en: en.text });
  }
  return found;
}

/** Every text once, by its English version: `Map(en → { id, where })`. */
export function gather(paths) {
  const all = new Map();
  for (const path of paths) {
    for (const { id, en } of textsIn(path)) {
      const known = all.get(en) ?? { id, where: path };
      all.set(en, known);
    }
  }
  return all;
}

export const APP = () => gather([...files("src", /\.tsx?$/), ...files("src-tauri/src", /\.rs$/), ...files("src-tauri/core/src", /\.rs$/), "src-tauri/build.rs"].filter((f) => !/\/design\/|selftest|practice/.test(f)));

/** The page, with what was said and done in the runs that it shows. Steps that the app has a text for are left out. */
export function SITE() {
  // The picture for sharing only exists in English and Indonesian.
  const all = gather(files("site/src", /\.tsx?$/).filter((f) => !f.endsWith("share.tsx")));
  const app = translator(Object.fromEntries([...APP().keys()].map((en) => [en, "known"])));
  const add = (en, id) => {
    const curly = en.replace(/(\w)'(\w)/g, "$1’$2");
    if (app(curly) !== "known" && !all.has(curly)) all.set(curly, { id, where: "site/runs.json" });
  };
  const look = (part) => {
    if (part && typeof part.en === "string") add(part.en, part.id);
    else if (Array.isArray(part) && typeof part[1] === "string" && typeof part[2] === "string") add(part[1], part[2]);
    else if (part && typeof part === "object") Object.values(part).forEach(look);
  };
  read("site/runs.json").forEach(look);
  return all;
}

/** The text with a name or a number for every value: `{}` becomes `{0}`, and `{n:.1}` becomes `{n}`. */
export function plain(text) {
  let count = 0;
  return text.replace(/\{(\w*)[^}]*\}/g, (_, name) => `{${name || count++}}`);
}

/** The places for values in a text, sorted. */
export const places = (text) => [...plain(text).matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
/** The files that a file needs, itself included. */
export function reach(path, known = new Set()) {
  if (known.has(path)) return known;
  known.add(path);
  for (const [, to] of readFileSync(root + path, "utf8").matchAll(/from "(\.[^"]+)"/g)) {
    const base = posix.join(posix.dirname(path), to);
    const file = [base, `${base}.ts`, `${base}.tsx`].find((f) => /\.tsx?$/.test(f) && existsSync(root + f));
    if (file) reach(file, known);
  }
  return known;
}

export const read = (path) => JSON.parse(readFileSync(root + path, "utf8"));
export { root };

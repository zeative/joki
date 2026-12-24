// Finds every text of the app and of the page: `t("id", "en")` in TypeScript and Rust, `tr!("id", "en", …)`,
// and `text("id", "en")` and `missing("id", "en")` for what Rust looks up later. The English text is the key of the tables.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { fileURLToPath } from "node:url";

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
  for (const call of code.matchAll(/(?<![\w.:])(?:t|text|tr!|missing)\(/g)) {
    const id = literal(code, skip(call.index + call[0].length));
    if (!id) continue;
    const comma = skip(id.end);
    const more = skip(comma + 1);
    const en = code[comma] === "," && code[more] !== ")" ? literal(code, more) : undefined;
    if (code[comma] === "," && code[more] !== ")" && !en) throw new Error(`${path}: the English text beside ${JSON.stringify(id.text)} must be written out`);
    found.push({ id: id.text, en: (en ?? id).text });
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

export const APP = () => gather([...files("src", /\.tsx?$/), ...files("src-tauri/src", /\.rs$/), ...files("src-tauri/core/src", /\.rs$/)].filter((f) => !/\/design\/|selftest|practice/.test(f)));
export const SITE = () => gather(files("site/src", /\.tsx?$/));

/** The text with a name or a number for every value: `{}` becomes `{0}`, and `{n:.1}` becomes `{n}`. */
export function plain(text) {
  let count = 0;
  return text.replace(/\{(\w*)[^}]*\}/g, (_, name) => `{${name || count++}}`);
}

/** The places for values in a text, sorted. */
export const places = (text) => [...plain(text).matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
export const read = (path) => JSON.parse(readFileSync(root + path, "utf8"));
export { root };

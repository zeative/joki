// What the page says in one language: its own texts, and those of the parts of the app that it shows.
import { existsSync } from "node:fs";
import { gather, reach, read, root, SITE } from "../scripts/texts.mjs";

const page = SITE();
const shown = gather([...reach("site/src/main.tsx")].filter((f) => f.startsWith("src/")));

export function textsOf(lang) {
  // These two are written in the code.
  if (["en", "id"].includes(lang)) return {};
  const load = (path) => (existsSync(root + path) ? read(path) : {});
  const [app, own] = [load(`src/locales/${lang}.json`), load(`site/locales/${lang}.json`)];
  // The steps of the runs are said with the texts of the engine: “Open {name}”.
  const engine = Object.keys(app).filter((en) => /\{(?!\d)/.test(en));
  const keys = [...shown.keys(), ...engine].filter((en) => en in app);
  // Written here, because not every browser knows how every language lists things.
  const list = (names) => ({ [names.join(" and ")]: new Intl.ListFormat(lang, { type: "conjunction" }).format(names) });
  return { ...list(["Windows", "Linux"]), ...Object.fromEntries(keys.map((en) => [en, app[en]])), ...Object.fromEntries([...page.keys()].filter((en) => en in own).map((en) => [en, own[en]])) };
}
/** Beside the page in its HTML. */
export const inside = (texts) => (Object.keys(texts).length ? `<script type="application/json" id="texts">${JSON.stringify(texts).replaceAll("<", "\\u003c")}</script>` : "");

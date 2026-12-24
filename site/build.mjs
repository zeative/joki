// Builds the page to `site/dist`: the browser files, then the finished HTML of each language.
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { build } from "vite";
import { read } from "../scripts/texts.mjs";
import { inside, textsOf } from "./texts.mjs";

const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const configFile = here("vite.config.ts");
const server = here("../node_modules/.cache/joki-site");

await build({ configFile });
await build({ configFile, logLevel: "warn", build: { ssr: here("src/server.tsx"), outDir: server } });

// The app draws its icon on a canvas, and prepares the shapes as soon as it is loaded.
globalThis.Path2D ??= class {};
/** The components read their language once, when they are loaded. So each language loads its own copy. */
const speak = (lang, texts) => {
  globalThis.pageLang = lang;
  globalThis.pageTexts = texts;
  return import(`${server}/server.js?${lang}`);
};

const font = readdirSync(here("dist/assets")).find((f) => /^gabarito-latin-wght.*woff2$/.test(f));
/** The scripts that this font does not have. `src/style.css` gives them the font of the system. */
const FOREIGN = /^(vi|ru|uk|el|ar|fa|ur|he|hi|mr|bn|ta|te|th|ja|ko|zh)/;
const empty = readFileSync(here("dist/index.html"), "utf8");
function finish(html, path, page, { lang = "en", rtl, head, texts = {} } = {}) {
  html = html.replace('<html lang="en">', `<html lang="${lang}"${rtl ? ' dir="rtl"' : ""}>`);
  if (head) html = html.replace(/<!--head-->[\s\S]*<!--\/head-->/, () => head);
  html = html.replace(/<!--\/?head-->\s*/g, "");
  if (!FOREIGN.test(lang)) html = html.replace("</title>", `</title>\n    <link rel="preload" href="/assets/${font}" as="font" type="font/woff2" crossorigin>`);
  html = html.replace("<!--page-->", () => page).replace("</body>", () => `${inside(texts)}</body>`);
  mkdirSync(here(`dist${path}`).replace(/[^/]*$/, ""), { recursive: true });
  writeFileSync(here(`dist${path}`), html);
}

const languages = read("src/languages.json");
let site;
for (const { code, rtl } of languages) {
  const texts = ["en", "id"].includes(code) ? {} : textsOf(code);
  site = await speak(code, texts);
  finish(empty, `${site.pathOf(code)}index.html`, site.page(), { lang: code, rtl, head: site.head(code, false, texts), texts });
}
const en = await speak("en");
finish(readFileSync(here("dist/404.html"), "utf8"), "/404.html", en.missing());
rmSync(server, { recursive: true });

const SITE = "https://joki.kejaa.id";
writeFileSync(here("dist/sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${languages.map((l) => `  <url><loc>${SITE}${site.pathOf(l.code)}</loc></url>`).join("\n")}
</urlset>
`);

if (en.drafts.length && !process.env.DRAFT) throw new Error(`these runs are stand-ins and must not be published: ${en.drafts.join(", ")}`);

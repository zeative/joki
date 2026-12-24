// Builds the page to `site/dist`: the browser files, then the finished HTML of each language.
import { readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { build } from "vite";

const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const configFile = here("vite.config.ts");
const server = here("../node_modules/.cache/joki-site");

await build({ configFile });
await build({ configFile, logLevel: "warn", build: { ssr: here("src/server.tsx"), outDir: server } });

// The app draws its icon on a canvas, and prepares the shapes as soon as it is loaded.
globalThis.Path2D ??= class {};
/** The components read their language once, when they are loaded. So each language loads its own copy. */
const speak = (lang) => {
  globalThis.pageLang = lang;
  return import(`${server}/server.js?${lang}`);
};

const font = readdirSync(here("dist/assets")).find((f) => /^gabarito-latin-wght.*woff2$/.test(f));
const finish = (file, page) => {
  const html = readFileSync(here(`dist/${file}`), "utf8")
    .replace("</title>", `</title>\n    <link rel="preload" href="/assets/${font}" as="font" type="font/woff2" crossorigin>`)
    .replace("<!--page-->", () => page);
  writeFileSync(here(`dist/${file}`), html);
};
const en = await speak("en");
finish("index.html", en.page());
finish("404.html", en.missing());
const id = await speak("id");
finish("id/index.html", id.page());
rmSync(server, { recursive: true });

const SITE = "https://joki.kejaa.id";
const both = `<xhtml:link rel="alternate" hreflang="en" href="${SITE}/"/><xhtml:link rel="alternate" hreflang="id" href="${SITE}/id/"/>`;
writeFileSync(here("dist/sitemap.xml"), `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
  <url><loc>${SITE}/</loc>${both}</url>
  <url><loc>${SITE}/id/</loc>${both}</url>
</urlset>
`);

if (en.drafts.length && !process.env.DRAFT) throw new Error(`these runs are stand-ins and must not be published: ${en.drafts.join(", ")}`);

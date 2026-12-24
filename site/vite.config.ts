import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import LANGUAGES from "../src/languages.json";
import { head } from "./src/head";
import { langOf } from "./src/languages";
import { inside, textsOf } from "./texts.mjs";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

/** The page is made of the app's own components. Only their language comes from the page. */
const pageLanguage: Plugin = {
  name: "page-language",
  enforce: "pre",
  resolveId: (source, from) => (source === "./i18n" && from?.startsWith(here("../src/")) ? here("src/i18n.ts") : null),
};

const pageHead: Plugin = {
  name: "page-head",
  transformIndexHtml: {
    order: "pre",
    // In development every language is made on request. `build.mjs` writes them all, one after the other.
    handler(html, { path, originalUrl = path }) {
      const lang = langOf(originalUrl);
      const texts = textsOf(lang);
      const rtl = LANGUAGES.some((l) => l.code === lang && "rtl" in l);
      return html
        .replace('<html lang="en">', `<html lang="${lang}"${rtl ? ' dir="rtl"' : ""}>`)
        .replace("<!--head-->", () => `<!--head-->\n    ${head(lang, path.startsWith("/404"), texts)}\n    <!--/head-->`)
        .replace("</body>", () => `${inside(texts)}</body>`);
    },
  },
};

export default defineConfig(({ isSsrBuild }) => ({
  root: here("."),
  plugins: [pageLanguage, pageHead, react()],
  clearScreen: false,
  server: { fs: { allow: [here("..")] } },
  build: {
    outDir: here("dist"),
    emptyOutDir: true,
    copyPublicDir: !isSsrBuild,
    rollupOptions: isSsrBuild ? {} : { input: [here("index.html"), here("404.html")] },
  },
}));

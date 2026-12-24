import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import { head } from "./src/head";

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
    handler: (html, { path }) => html.replace("<!--head-->", head(path.startsWith("/id/") ? "id" : "en", path.startsWith("/404"))),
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
    rollupOptions: isSsrBuild ? {} : { input: [here("index.html"), here("id/index.html"), here("404.html")] },
  },
}));

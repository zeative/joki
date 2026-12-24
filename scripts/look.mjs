// Photographs every page of the app in some languages, from the browser prototype, and says which labels are
// cut off or wrap although the English ones do not.
//   CHROME=/path/to/chrome node scripts/look.mjs de,ar,ja <folder>
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer } from "vite";
import { read, root } from "./texts.mjs";

const [which = "all", folder = "look"] = process.argv.slice(2);
const languages = read("src/languages.json").map((l) => l.code);
const wanted = which === "all" ? languages : which.split(",");
const bin = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const PORT = 8183;

/** Runs in the page: what a reader would see cut off or on two lines. */
const inspect = `(() => {
  const out = [];
  const pen = document.createElement("canvas").getContext("2d");
  const seen = (el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== "hidden"; };
  for (const el of document.querySelectorAll(".frame *, .stage .island *")) {
    const own = [...el.childNodes].filter((n) => n.nodeType === 3 && n.textContent.trim());
    // What the user said is cut on purpose.
    if (!own.length || !seen(el) || el.closest("svg, option, optgroup, .recent, .lane")) continue;
    const text = own.map((n) => n.textContent.trim()).join(" ");
    const range = document.createRange();
    range.selectNodeContents(own[0]);
    const lines = new Set([...range.getClientRects()].map((r) => Math.round(r.top / 4))).size;
    const label = el.closest("button, summary, h1, h2, h3, th, dt, kbd, .checks label, .pick, nav") && !el.closest(".lane, .ready, .recent, .hero, .lesson");
    const box = el.getBoundingClientRect();
    const [t] = [...range.getClientRects()];
    let cut = el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).overflow !== "visible" && el.clientWidth > 0;
    for (let up = el.parentElement; up && !cut; up = up.parentElement) {
      if (getComputedStyle(up).overflowX === "visible") continue;
      const r = up.getBoundingClientRect();
      cut = t && (t.left < r.left - 1 || t.right > r.right + 1);
      break;
    }
    if (cut) out.push(["cut", text]);
    else if (label && lines > 1) out.push(["wraps", text]);
  }
  for (const el of document.querySelectorAll(".frame input[placeholder]")) {
    const style = getComputedStyle(el);
    pen.font = style.font;
    const room = el.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    if (seen(el) && !el.value && pen.measureText(el.placeholder).width > room + 1) out.push(["cut", el.placeholder]);
  }
  return out;
})()`;

const vite = await createServer({ root, server: { port: PORT, strictPort: true }, logLevel: "error" });
await vite.listen();
const profile = mkdtempSync(join(tmpdir(), "joki-look-"));
const chrome = spawn(bin, ["--headless", "--no-sandbox", "--hide-scrollbars", "--remote-debugging-port=9338", `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync(folder, { recursive: true });
let bad = 0;
try {
  let tab;
  for (let i = 0; i < 100 && !tab; i++) {
    tab = await fetch("http://127.0.0.1:9338/json").then((r) => r.json()).then((l) => l.find((t) => t.type === "page"), () => undefined);
    if (!tab) await pause(100);
  }
  const ws = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let n = 0;
  const wait = {};
  ws.onmessage = (e) => { const m = JSON.parse(e.data); wait[m.id]?.(m.result ?? {}); };
  const cdp = (method, params = {}) => new Promise((r) => { wait[++n] = r; ws.send(JSON.stringify({ id: n, method, params })); });
  const run = async (expression) => {
    const r = await cdp("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result?.value;
  };
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1080, height: 1330, deviceScaleFactor: 1, mobile: false });
  const usual = new Map();
  const shoot = async (lang, name, clip) => {
    await run("document.fonts.ready.then(() => 1)");
    await pause(350);
    const { data } = await cdp("Page.captureScreenshot", { format: "webp", quality: 82, clip: { x: 0, y: 0, width: 1080, height: 800, scale: 1, ...clip } });
    writeFileSync(join(folder, `${lang}-${name}.webp`), Buffer.from(data, "base64"));
    const found = await run(inspect);
    if (lang === "en") return usual.set(name, new Set(found.map(([what, text]) => what + text)));
    const fine = usual.get(name).size;
    const mine = found.filter(([what, text]) => !usual.get(name).has(what + text));
    if (mine.length > fine) {
      bad += mine.length;
      console.log(`${lang} ${name}: ${mine.map(([what, text]) => `${what} “${text.slice(0, 60)}”`).join(", ")}`);
    }
  };
  const open = async (lang) => {
    await cdp("Page.navigate", { url: `http://localhost:${PORT}/design.html` });
    await pause(300);
    await run(`localStorage.setItem("lang", ${JSON.stringify(lang)})`);
    await cdp("Page.reload");
    for (let i = 0; i < 100 && !(await run(`document.documentElement?.lang === ${JSON.stringify(lang)} && !!document.querySelector(".rail")`)); i++) await pause(100);
  };
  const click = (selector, at = 0) => run(`document.querySelectorAll(${JSON.stringify(selector)})[${at}]?.click()`);
  for (const lang of ["en", ...wanted.filter((l) => l !== "en")]) {
    await open(lang);
    const pages = ["home", "history", "learn", "usage", "models", "settings", "theme", "permissions", "about"];
    for (const [i, name] of pages.entries()) {
      await click(".rail button", i);
      await pause(120);
      await shoot(lang, name);
      if (name === "models") {
        for (const [part, of] of [["voice", 2], ["ear", 0]]) {
          await click(".lineup button", of);
          await shoot(lang, `models-${part}`);
        }
        await click(".detail .chosen");
        await shoot(lang, "models-ear-open");
        await run(`document.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }))`);
      }
      if (name === "settings") {
        await run(`document.querySelector(".deck main").scrollTo(0, 9999)`);
        await shoot(lang, "settings-below");
      }
      if (name === "home") {
        const island = { y: 800, height: 530 };
        await click(".controls .solid");
        await pause(2600);
        await shoot(lang, "island-hears", island);
        for (let i = 0; i < 80 && !(await run(`!!document.querySelector(".stage .answers")`)); i++) await pause(200);
        await shoot(lang, "island-asks", island);
      }
    }
    await click(".controls .pick button", 1);
    await pause(300);
    for (const step of ["theme", "permissions", "brain", "ear", "try"]) {
      await shoot(lang, `start-${step}`);
      await click(".intro footer .pill:last-child");
      await pause(200);
    }
  }
  ws.close();
} finally {
  chrome.kill();
  await vite.close();
  await pause(300);
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
console.log(bad ? `${bad} labels to look at` : "every label fits");

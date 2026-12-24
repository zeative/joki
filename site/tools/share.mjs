// Photographs the picture that is shown when the page is shared, in both languages.
//   CHROME=/path/to/chrome node site/tools/share.mjs
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const bin = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const vite = await createServer({ configFile: here("../vite.config.ts"), server: { port: 8182 }, logLevel: "error" });
await vite.listen();
const profile = mkdtempSync(join(tmpdir(), "joki-share-"));
const chrome = spawn(bin, ["--headless", "--no-sandbox", "--hide-scrollbars", "--remote-debugging-port=9337", `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
try {
  let tab;
  for (let i = 0; i < 80 && !tab; i++) {
    tab = await fetch("http://127.0.0.1:9337/json").then((r) => r.json()).then((l) => l.find((t) => t.type === "page"), () => undefined);
    if (!tab) await pause(100);
  }
  const ws = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let n = 0;
  const wait = {};
  ws.onmessage = (e) => { const m = JSON.parse(e.data); wait[m.id]?.(m.result); };
  const cdp = (method, params = {}) => new Promise((r) => { wait[++n] = r; ws.send(JSON.stringify({ id: n, method, params })); });
  const run = async (expression) => (await cdp("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true })).result?.value;
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1200, height: 630, deviceScaleFactor: 1, mobile: false });
  for (const lang of ["en", "id"]) {
    await cdp("Page.navigate", { url: `http://localhost:8182/share.html?lang=${lang}` });
    for (let i = 0; i < 100 && !(await run("!!document.querySelector('.share') && document.readyState === 'complete'")); i++) await pause(100);
    await run("document.fonts.ready.then(() => Promise.all([...document.images].map((i) => i.decode()))).then(() => 1)");
    await pause(500);
    const { data } = await cdp("Page.captureScreenshot", { format: "png" });
    writeFileSync(here(`../public/og-${lang}.png`), Buffer.from(data, "base64"));
  }
  ws.close();
} finally {
  chrome.kill();
  await vite.close();
  await pause(300);
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}

// Photographs the press kit: node tools/press/render.mjs <folder> [part of a name] [png|webp]
//   CHROME=/path/to/chrome node tools/press/render.mjs /tmp/press gallery
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer } from "vite";

const [out = "press", only = "", format = "png"] = process.argv.slice(2);
const bin = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
mkdirSync(out, { recursive: true });
const vite = await createServer({ server: { port: 8181 }, logLevel: "error" });
await vite.listen();
const profile = mkdtempSync(join(tmpdir(), "joki-press-"));
const chrome = spawn(bin, ["--headless", "--no-sandbox", "--hide-scrollbars", "--remote-debugging-port=9336", `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
try {
  let tab;
  for (let i = 0; i < 80 && !tab; i++) {
    tab = await fetch("http://127.0.0.1:9336/json").then((r) => r.json()).then((l) => l.find((t) => t.type === "page"), () => undefined);
    if (!tab) await pause(100);
  }
  const ws = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let n = 0;
  const wait = {};
  ws.onmessage = (e) => { const m = JSON.parse(e.data); wait[m.id]?.(m.result); };
  const cdp = (method, params = {}) => new Promise((r) => { wait[++n] = r; ws.send(JSON.stringify({ id: n, method, params })); });
  const run = async (expression) => (await cdp("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true })).result?.value;
  const open = async (query) => {
    await cdp("Page.navigate", { url: `http://localhost:8181/tools/press/index.html${query}` });
    for (let i = 0; i < 100 && !(await run("!!document.querySelector('.sheet, .swatch') && document.readyState === 'complete'")); i++) await pause(100);
    await run("document.fonts.ready.then(() => Promise.all([...document.images].map((i) => i.decode().catch(() => {})))).then(() => 1)");
    // The window opens its page and draws its icon after the first paint.
    await pause(900);
  };
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1400, height: 900, deviceScaleFactor: 2, mobile: false });
  await cdp("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
  await open("");
  for (const name of (await run("window.sheets")).filter((s) => s.includes(only))) {
    await open(`?sheet=${name}`);
    const [width, height] = await run("(() => { const b = document.querySelector('.sheet, .swatch').getBoundingClientRect(); return [b.width, b.height]; })()");
    const { data } = await cdp("Page.captureScreenshot", { format, quality: format === "webp" ? 88 : undefined, clip: { x: 0, y: 0, width, height, scale: 1 }, captureBeyondViewport: true });
    writeFileSync(join(out, `${name}.${format}`), Buffer.from(data, "base64"));
    console.log(`${name}.${format} ${width}x${height}`);
  }
} finally {
  chrome.kill();
  await vite.close();
  rmSync(profile, { recursive: true, force: true });
}
process.exit(0);

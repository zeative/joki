// Generate the app's icon file from the same image that is used inside the app (`src/icon.ts`).
//   CHROME=/path/to/chrome npm run icon
import { execFileSync, spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import { createServer } from "vite";

const bin = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const vite = await createServer({ server: { port: 8179 }, logLevel: "error" });
await vite.listen();
const chrome = spawn(bin, ["--headless", "--no-sandbox", "--remote-debugging-port=9335", "--user-data-dir=/tmp/joki-icon", "about:blank"], { stdio: "ignore" });
try {
  let tab;
  for (let i = 0; i < 80 && !tab; i++) {
    tab = await fetch("http://127.0.0.1:9335/json").then((r) => r.json()).then((l) => l.find((t) => t.type === "page"), () => undefined);
    if (!tab) await new Promise((r) => setTimeout(r, 100));
  }
  const ws = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let n = 0;
  const wait = {};
  ws.onmessage = (e) => { const m = JSON.parse(e.data); wait[m.id]?.(m.result); };
  const cdp = (method, params = {}) => new Promise((r) => { wait[++n] = r; ws.send(JSON.stringify({ id: n, method, params })); });
  await cdp("Page.navigate", { url: "http://localhost:8179/design.html" });
  await new Promise((r) => setTimeout(r, 2500));
  const draw = async (size) => {
    const code = `import("/src/icon.ts").then(async (m) => m.paint(${size}, { a: "#ffc93c", b: "#2f5bff", ink: "#000", pattern: "garis" }, await m.fabric()).toDataURL("image/png"))`;
    const got = await cdp("Runtime.evaluate", { expression: code, awaitPromise: true, returnByValue: true });
    if (!got.result?.value) throw new Error(JSON.stringify(got).slice(0, 600));
    return Buffer.from(got.result.value.split(",")[1], "base64");
  };
  writeFileSync("assets/icon.png", await draw(1024));
  // Small sizes are drawn directly rather than scaled down, so that the seams do not turn into
  // specks.
  for (const [name, size] of [["32x32", 32], ["128x128", 128], ["128x128@2x", 256], ["icon", 512]]) writeFileSync(`src-tauri/icons/${name}.png`, await draw(size));
  if (process.argv[2]) for (const s of [16, 32, 64, 128]) writeFileSync(`${process.argv[2]}/${s}.png`, await draw(s));
} finally {
  chrome.kill();
  await vite.close();
}
execFileSync("npx", ["tauri", "icon", "assets/icon.png", "-o", "/tmp/joki-icons"], { stdio: "inherit" });
for (const f of ["icon.icns", "icon.ico"]) execFileSync("cp", [`/tmp/joki-icons/${f}`, `src-tauri/icons/${f}`]);
process.exit(0);

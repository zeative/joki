import "@fontsource-variable/gabarito";
import { useEffect, type CSSProperties, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "../../src/App";
import { connect, IDLE, type Look, type Run, type Status } from "../../src/api";
import { COLORS } from "../../src/data";
import { demo } from "../../src/design/demo";
import { attachedTo, Island } from "../../src/Island";
import LANGUAGES from "../../src/languages.json";
import { Logo } from "../../src/Logo";
import { ARROW } from "../../src/Overlay";
import { Jersey, Mark, Weave } from "../../src/parts";
import "../../src/style.css";
import CUTS from "./cuts.json";
import app from "./media/app.webp";
import coaster from "./media/coaster.webp";
import day from "./media/day.webp";
import jingle from "./media/jingle.webp";
import logo from "./media/logo.webp";
import night from "./media/night.webp";
import scene from "./media/scene.webp";
import snow from "./media/snow.webp";
import RUNS from "./runs.json";
import "./press.css";

/**
 * Every picture of Joki that is shown outside the app, drawn with the app's own components, so that
 * they follow its design. `node tools/press/render.mjs` photographs them.
 *
 * The runs are real: `runs.json` holds the time of each step from the logs of the end-to-end tests,
 * and `media/` holds what those runs made.
 */

connect(demo);
document.documentElement.classList.add("press");

type Name = keyof typeof RUNS;
const NAMES = Object.keys(RUNS) as Name[];
/** The size of the screen that was recorded. */
const SCREEN = CUTS.screen;
const LOOK: Look = { ...COLORS[0], pattern: "garis" };
const CAP: Look = { ...LOOK, a: LOOK.b, b: LOOK.a };
const dye = (look: Look) => ({ "--a": look.a, "--b": look.b, "--ink": look.ink }) as CSSProperties;

const GALLERY: [number, number] = [1270, 760];
const FILM: [number, number] = [1920, 1080];

const RIVAL = "The open source Skydive alternative";
/** What was said in Blender, word for word. */
const SAID = [
  "Build a tiny coffee shop on a street corner in Blender, with a sign that says Kopi Joki, a striped awning and two little tables outside. Make it cute.",
  "Now make it night and turn the lights on.",
  "Let it snow.",
  "Fly the camera slowly around it and play it.",
];
/** Everything that was made for the coffee shop, and the program Joki worked in. */
const MADE = [
  [snow, "The shop", "Blender"],
  [logo, "The logo", "Inkscape"],
  [coaster, "The coaster", "FreeCAD"],
  [jingle, "The jingle", "MuseScore"],
  [app, "The order app", "Swift"],
] as const;
const BRAINS = ["claude-code", "codex", "opencode", "anthropic", "openai", "gemini", "cerebras", "groq", "openrouter", "ollama", "lmstudio"];

const facts = (name: Name) => [`${RUNS[name].count} steps`, `${RUNS[name].took / 1000} seconds`, RUNS[name].cost];
const minutes = Math.round(NAMES.reduce((sum, n) => sum + RUNS[n].took, 0) / 60_000);
const cost = NAMES.reduce((sum, n) => sum + Number(RUNS[n].cost.slice(1)), 0).toFixed(2);

/** A sheet of satin with stitched edges. */
function Sheet(p: { size: [number, number]; cloth?: "blue" | "gold" | "night"; name: string; hole?: number; children: ReactNode }) {
  const [width, height] = p.size;
  // See-through where a recording goes, `hole` high.
  const high = p.hole ?? 0, wide = (high * SCREEN[0]) / SCREEN[1];
  const rect = `<svg xmlns='http://www.w3.org/2000/svg'><rect x='${(width - wide) / 2}' y='${(height - high) / 2}' width='${wide}' height='${high}' rx='14'/></svg>`;
  const mask = high ? `linear-gradient(#000 0 0) exclude, url("data:image/svg+xml,${encodeURIComponent(rect)}") 0 0 / 100% 100%` : undefined;
  return <main dir="ltr" className={`sheet ${p.cloth ?? "blue"} ${p.name}`} style={{ ...dye(LOOK), width, height, mask }}>{p.children}</main>;
}

/** A real run as cloth: one thread per step, as wide as the time it took. */
function Cloth({ name }: { name: Name }) {
  const { title: goal, took, steps } = RUNS[name];
  const run: Run = { id: 1, goal, took, outcome: "done", result: "", steps: steps.map((s) => ({ ...s, text: "", waited: 0, answer: "" })) };
  return <div className="cover cloth"><Weave run={run} /></div>;
}

/** The real window, opened on one of its pages. */
function Window({ page }: { page?: string }) {
  useEffect(() => {
    if (!page) return;
    const timer = setInterval(() => {
      const button = [...document.querySelectorAll<HTMLButtonElement>(".rail button")].find((b) => b.textContent?.trim() === page);
      if (!button) return;
      button.click();
      clearInterval(timer);
    }, 50);
    return () => clearInterval(timer);
  }, [page]);
  return <div className="window" dir={document.documentElement.dir}><div className="lights" aria-hidden><i /><i /><i /></div><App /></div>;
}

const nothing = () => {};
const Pill = ({ status }: { status: Partial<Status> }) => (
  <Island status={{ ...IDLE, ...status }} look={LOOK} shape={attachedTo(0, 34)} mic="on" onTalk={nothing} onStop={nothing} onRetry={nothing} onOpen={nothing} onAnswer={nothing} />
);
const Screen = ({ src }: { src: string }) => <div className="screen"><img src={src} alt="" /></div>;
const Lockup = ({ size }: { size: number }) => <div className="lockup" style={{ fontSize: size }}><Mark look={CAP} size={size * 1.3} />Joki</div>;
const Brains = () => <ul className="brains">{BRAINS.map((id) => <li key={id}><Logo id={id} size={34} /></li>)}</ul>;
const Made = () => <ul>{MADE.map(([src, what, where]) => <li key={what}><img src={src} alt="" /><p><b>{what}</b>{where}</p></li>)}</ul>;
const Dots = () => <span className="dots" aria-hidden><i /><i /><i /><i /><i /><i /></span>;
const Cursor = ({ size }: { size: number }) => (
  <svg className="arrow" width={size} height={(size * 26) / 18} viewBox="-2 -2 18 26" aria-hidden>
    <path d={ARROW} fill={LOOK.b} stroke="#fff" strokeWidth="1.8" strokeLinejoin="round" />
  </svg>
);

/** The names stay in the language of their speakers. The sheet itself is opened in Arabic, see `index.html`. */
const Languages = () => (
  <>
    <div className="say"><h1>Speak your<br />language.</h1><ul className="tongues">{LANGUAGES.map((l) => <li key={l.code} lang={l.code}>{l.name}</li>)}</ul></div>
    <Window />
  </>
);

const Reins = () => (
  <>
    <Pill status={{ phase: "confirm", text: "Click “Send” in Mail", note: "this will send something" }} />
    <h1>You hold the reins.</h1>
    <ul className="rules">
      <li><kbd>Esc</kbd><kbd>Esc</kbd><span>stops it</span></li>
      <li><Cursor size={44} /><span>Move the mouse and Joki waits</span></li>
      <li><Dots /><span>Passwords are never read</span></li>
    </ul>
    <div className="gears"><i>Manual</i><i data-on>Auto</i><i>Full control</i></div>
  </>
);

const Hangers = () => (
  <div className="hangers">
    {COLORS.map((c, i) => {
      const look: Look = { a: c.a, b: c.b, ink: c.ink, pattern: (["garis", "wajik", "selempang", "ban", "belah"] as const)[i] };
      return <span key={c.a} style={dye(look)}><Jersey look={look} /></span>;
    })}
  </div>
);

/** The scene after each sentence, side by side. */
const Scenes = () => (
  <>
    {([[day, "Build a tiny coffee shop on a street corner."], [night, "Now make it night and turn the lights on."], [snow, "Let it snow."]] as const).map(([src, said]) => (
      <figure key={src}><img src={src} alt="" /><figcaption className="paper">“{said}”</figcaption></figure>
    ))}
  </>
);

const Proof = () => (
  <ul>
    {NAMES.map((name) => (
      <li key={name}>
        <Cloth name={name} />
        <h2>{RUNS[name].title}</h2>
        <p>{RUNS[name].result}</p>
        <p className="cost">{facts(name).join(", ")}</p>
      </li>
    ))}
  </ul>
);

const frame = Math.round((1024 * SCREEN[1]) / SCREEN[0]);

const SHEETS: Record<string, () => ReactNode> = {
  banner: () => (
    <Sheet name="banner" size={[1280, 520]}>
      <div className="say"><Lockup size={92} /><h1>Talk. Joki does the clicking.</h1><p>{RIVAL}</p></div>
      <Screen src={scene} />
    </Sheet>
  ),
  social: () => (
    <Sheet name="social" size={[1280, 640]}>
      <div className="say"><Lockup size={104} /><h1>Talk. Joki does<br />the clicking.</h1><p>{RIVAL}</p></div>
      <Screen src={scene} />
    </Sheet>
  ),
  "gallery-1-talk": () => (
    <Sheet name="talk" size={GALLERY}>
      <div className="say"><Mark look={CAP} size={104} /><h1>Talk.<br />Joki does<br />the clicking.</h1><p>{RIVAL}</p></div>
      <Screen src={scene} />
    </Sheet>
  ),
  "gallery-2-scene": () => <Sheet name="scenes" cloth="night" size={GALLERY}><Scenes /></Sheet>,
  "gallery-3-shop": () => <Sheet name="shop" cloth="gold" size={GALLERY}><h1>Software you never learned.</h1><Made /></Sheet>,
  "gallery-4-proof": () => <Sheet name="proof" cloth="night" size={GALLERY}><h1>Every thread is a real step.</h1><Proof /></Sheet>,
  "gallery-5-models": () => (
    <Sheet name="models-sheet" cloth="gold" size={GALLERY}>
      <div className="say"><h1>Bring your<br />own AI.</h1><Brains /><p>Signed in to Claude Code, Codex or OpenCode? No API key needed.</p></div>
      <Window page="Models" />
    </Sheet>
  ),
  "gallery-6-languages": () => <Sheet name="learns languages" cloth="night" size={GALLERY}><Languages /></Sheet>,
  "gallery-7-reins": () => <Sheet name="reins" size={GALLERY}><Reins /></Sheet>,
  "gallery-8-learn": () => (
    <Sheet name="learns" cloth="night" size={GALLERY}>
      <div className="say"><h1>It learns.</h1><p>Every mistake becomes a note you can read, edit or delete.</p></div>
      <Window page="Learn" />
    </Sheet>
  ),
  "gallery-9-silks": () => <Sheet name="silks" cloth="night" size={GALLERY}><h1>Pick your silks.</h1><Hangers /></Sheet>,

  // The same subjects, lower and with see-through corners, for the README.
  "page-scenes": () => <Sheet name="page scenes" cloth="night" size={[1280, 560]}><Scenes /></Sheet>,
  "page-shop": () => <Sheet name="page shop" cloth="gold" size={[1280, 640]}><Made /></Sheet>,
  "page-models": () => <Sheet name="page models-page" cloth="gold" size={[1280, 560]}><Window page="Models" /></Sheet>,
  "page-languages": () => <Sheet name="page learns languages" cloth="night" size={[1280, 560]}><Languages /></Sheet>,
  "page-reins": () => <Sheet name="page reins" size={[1280, 600]}><Reins /></Sheet>,
  "page-silks": () => <Sheet name="page silks" cloth="night" size={[1280, 470]}><Hangers /></Sheet>,

  // The cards of the launch film. `cuts.json` puts them in order with the recordings, and `film.mjs` cuts it.
  "film-1-open": () => <Sheet name="film open" size={FILM}><Lockup size={150} /><h1>Talk. Joki does the clicking.</h1><p>{RIVAL}</p></Sheet>,
  ...Object.fromEntries(SAID.map((line, i) => [`film-2-say-${i + 1}`, () => (
    <Sheet name="film" cloth="night" size={FILM}><div className="asks"><h1>“{line}”</h1></div></Sheet>
  )])),
  "film-3-made": () => <Sheet name="film shop" cloth="gold" size={FILM}><h1>Software you never learned.</h1><Made /></Sheet>,
  "film-4-total": () => (
    <Sheet name="film total" cloth="night" size={FILM}>
      <h1>One coffee shop.<br />Nobody touched the mouse.</h1>
      <div className="bolt">{NAMES.map((name) => <div key={name} style={{ flexGrow: RUNS[name].took }}><Cloth name={name} /></div>)}</div>
      <p className="facts"><span>{NAMES.length} programs</span><span>{minutes} minutes</span><span>${cost}</span></p>
    </Sheet>
  ),
  "film-5-models": () => (
    <Sheet name="film models-sheet" cloth="gold" size={FILM}><div className="say"><h1>Bring your<br />own AI.</h1><Brains /></div><Window page="Models" /></Sheet>
  ),
  "film-6-languages": () => <Sheet name="film learns languages" cloth="night" size={FILM}><Languages /></Sheet>,
  "film-7-reins": () => <Sheet name="film reins" size={FILM}><Reins /></Sheet>,
  "film-8-end": () => <Sheet name="film end" size={FILM}><Lockup size={150} /><h1>Free for Mac,<br />Windows and Linux.</h1><p>{RIVAL}</p><p>joki.kejaa.id</p></Sheet>,
  "film-frame": () => <Sheet name="film hole" size={FILM} hole={960}>{null}</Sheet>,

  frame: () => <Sheet name="frame" size={[1100, frame + 76]} hole={frame}>{null}</Sheet>,
  // The first frame has to work on its own: that is what Product Hunt shows until the pointer is on it.
  ...Object.fromEntries(Array.from({ length: 12 }, (_, i) => [`thumb-${String(i).padStart(2, "0")}`, () => (
    <Sheet name="thumb" size={[240, 240]}>
      <div style={{ "--step": Math.sin((i / 12) * 2 * Math.PI) } as CSSProperties}><Mark look={CAP} size={168} /></div>
    </Sheet>
  )])),
  ...Object.fromEntries(NAMES.map((name) => [`cloth-${name}`, () => <main className="swatch" style={dye(LOOK)}><Cloth name={name} /></main>])),
};

const chosen = new URLSearchParams(location.search).get("sheet");
const Chosen = chosen ? SHEETS[chosen] : undefined;
(window as unknown as { sheets: string[] }).sheets = Object.keys(SHEETS);
createRoot(document.getElementById("root")!).render(Chosen ? <Chosen /> : <>{Object.entries(SHEETS).map(([id, S]) => <S key={id} />)}</>);

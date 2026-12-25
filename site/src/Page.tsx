import { useCallback, useEffect, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { flushSync } from "react-dom";
import type { Look } from "../../src/api";
import { COLORS, PROVIDERS } from "../../src/data";
import { Logo } from "../../src/Logo";
import { Jersey, Mark, Silk } from "../../src/parts";
import { Beside } from "./Beside";
import { Film, Loom, Talk, useFilm } from "./Film";
import { DEB } from "./downloads";
import { Get, Systems } from "./Get";
import { language, LANGUAGES, t } from "./i18n";
import { pathOf, tagOf } from "./languages";
import { CHECKS, GOALS, LATER, LICENSE, RELEASES, REPO } from "./links";
import { Reins } from "./Reins";
import { RUNS, type Shown } from "./runs";
import { Bill, Facts, Finished, Piece } from "./Shop";
import { around, fit, lines } from "./sentence";
import { Snow } from "./Snow";
import { useVisitor, type Visitor } from "./visitor";

/** The five uniforms of the app, each in its own cut. */
const CUTS = ["garis", "wajik", "selempang", "ban", "belah"] as const;
const LOOKS: (Look & { name: string })[] = COLORS.map((c, i) => ({ ...c, pattern: CUTS[i] }));

const HEADLINE = t("Ngomong aja.\nJoki yang\nngerjain.", "Talk.\nJoki does\nthe clicking.");

/** The uniform of the page. It is kept when the visitor changes the language or comes back. */
function useUniform() {
  const [at, setAt] = useState(0);
  const put = (n: number) => {
    const { a, b, ink } = LOOKS[n];
    const { style } = document.documentElement;
    Object.entries({ a, b, ink }).forEach(([k, v]) => style.setProperty(`--${k}`, v));
    setAt(n);
  };
  useEffect(() => {
    try {
      const { a } = JSON.parse(localStorage.look ?? "{}");
      const n = LOOKS.findIndex((l) => l.a === a);
      if (n > 0) put(n);
    } catch {
      // Without storage the page simply starts in blue and gold.
    }
  }, []);
  /** The dye spreads over the whole page from where it was picked. */
  const dye = useCallback((n: number, e: MouseEvent) => {
    try {
      localStorage.look = JSON.stringify(LOOKS[n]);
    } catch {
      // The uniform just is not remembered.
    }
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (calm || !document.startViewTransition) return put(n);
    const { left, top, width, height } = e.currentTarget.getBoundingClientRect();
    const [x, y] = [left + width / 2, top + height / 2];
    const far = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
    void document.startViewTransition(() => flushSync(() => put(n))).ready.then(() =>
      document.documentElement.animate(
        { clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${far}px at ${x}px ${y}px)`] },
        { duration: 700, easing: "cubic-bezier(0.3, 0, 0.2, 1)", pseudoElement: "::view-transition-new(root)" },
      ), () => {});
  }, []);
  return { at, look: LOOKS[at], dye };
}

export function Page() {
  const { at, look, dye } = useUniform();
  const visitor = useVisitor();
  const [scene, ...pieces] = RUNS;
  return (
    <div className="app site" style={language.code === "en" || language.code === "id" ? undefined : { "--fit": fit(HEADLINE, "Talk.\nJoki does\nthe clicking.") } as CSSProperties}>
      <a className="skip" href="#main">{t("Langsung ke isi", "Skip to content")}</a>
      <header className="top wide">
        <span className="lockup"><Mark look={{ ...look, a: look.b, b: look.a }} size={38} />Joki</span>
        <nav aria-label="Menu">
          <button className="swap" onClick={(e) => dye((at + 1) % LOOKS.length, e)} aria-label={t("Ganti seragam", "Change the uniform")} title={t("Ganti seragam", "Change the uniform")}><Silk look={look} size={34} /></button>
          <Tongues />
          <a className="hub" href={REPO}><Logo id="github" size={22} /><span>GitHub</span></a>
        </nav>
      </header>
      <main id="main">
        <Opening run={scene}>
          <h1>{lines(HEADLINE)}</h1>
          <p className="what">{t("Alternatif open source buat OpenAI\u00a0Skydive, pakai AI pilihanmu.", "The open source alternative to OpenAI\u00a0Skydive, with the AI you choose.")}</p>
          <Get visitor={visitor} />
        </Opening>
        <Shop scene={scene} pieces={pieces} look={look} />
        <Reins look={look} />
        <Beside />
        <Brains />
        <Silks at={at} dye={dye} />
        <Install visitor={visitor} />
      </main>
      <footer className="band night foot">
        <div className="wide">
          <span className="lockup"><Mark look={{ ...look, a: look.b, b: look.a }} size={30} />Joki</span>
          <a href={REPO}>GitHub</a>
          <a href={RELEASES}>{t("Rilis", "Releases")}</a>
          <a href={LICENSE}>Apache 2.0</a>
          <p>{around(t("Dibikin di Indonesia oleh {0}", "Made in Indonesia by {0}"), <a href="https://github.com/zeative">zeative</a>)}</p>
          <small>{t("Joki nggak berafiliasi sama OpenAI.", "Joki is not affiliated with OpenAI.")}</small>
        </div>
      </footer>
    </div>
  );
}

/** Every language on its own address, so this works without JavaScript too. */
function Tongues() {
  const pick = (code: string) => {
    try {
      localStorage.lang = code;
    } catch {
      // The browser decides again next time.
    }
  };
  const all = [...LANGUAGES].sort((a, b) => a.name.localeCompare(b.name, "en"));
  const list = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const away = (e: Event) => { if (list.current && !list.current.contains(e.target as Node)) list.current.open = false; };
    addEventListener("pointerdown", away);
    return () => removeEventListener("pointerdown", away);
  }, []);
  return (
    <details className="tongues" ref={list}>
      <summary aria-label={`${t("Bahasa", "Language")}: ${language.name}`}>{language.name}</summary>
      <ul>
        {all.map((l) => <li key={l.code}><a href={pathOf(l.code)} hrefLang={tagOf(l.code)} lang={l.code} aria-current={l.code === language.code ? "page" : undefined} onClick={() => pick(l.code)}>{l.name}</a></li>)}
      </ul>
    </details>
  );
}

/** The whole idea in one look: a conversation, the Mac doing it, and the cloth it leaves behind. The page goes along: it gets dark, and it snows. */
function Opening({ run, children }: { run: Shown; children: ReactNode }) {
  const reel = useFilm(run, true);
  return (
    <div className="opening" ref={reel.stage} data-mood={reel.mood}>
      <div className="band blue wall" aria-hidden />
      <Snow falling={reel.mood === "snow"} />
      <div className="say">{children}</div>
      <div className="show">
        <Film reel={reel} eager />
        <div className="paper">
          <Talk reel={reel} />
          <p className="facts"><Facts run={run} /> <a href={run.evidence}>{t("Buktinya", "Evidence")}</a></p>
        </div>
      </div>
      <Loom reel={reel} />
    </div>
  );
}

/** A coffee shop, made in five programs. */
function Shop({ scene, pieces, look }: { scene: Shown; pieces: Shown[]; look: Look }) {
  return (
    <section className="band night shop">
      <Finished run={scene} />
      <div className="wide">
        <h2>{t("Software yang nggak pernah kamu pelajari.", "Software you never learned.")}</h2>
        {pieces.map((run) => <Piece key={run.id} run={run} look={look} />)}
      </div>
      <Bill runs={[scene, ...pieces]} />
      <div className="wide"><Tally /></div>
    </section>
  );
}

/** One thread per try. A try that failed leaves its thread out. */
const Patches = ({ hit, of }: { hit: number; of: number }) => (
  <span className="patches" style={{ "--of": of } as CSSProperties} aria-hidden>
    <span className="cover" style={{ flexGrow: hit }}><span className="weave">{Array.from({ length: hit }, (_, i) => <i key={i} className={i % 2 ? "a" : "b"} style={{ flexGrow: 1 }} />)}</span></span>
    {Array.from({ length: of - hit }, (_, i) => <i key={i} />)}
  </span>
);

function Tally() {
  const rows = [
    { hit: 23, of: 26, what: t("tugas lengkap di app beneran, beres tanpa dibantu", "complete tasks in real apps, finished without help"), who: "Claude Sonnet 5.6", href: GOALS },
    { hit: 7, of: 7, what: t("tugas sejenis, pakai model kecil dan murah", "the same kind of tasks, with a small, cheap model"), who: "Claude Haiku 5.5", href: GOALS },
    { hit: 23, of: 25, what: t("sasaran yang nongol sekejap, kena", "hits on targets that flash up for a moment"), who: t("reaksi 93 ms, median, tes terakhir", "93 ms median reaction, latest run"), href: CHECKS },
  ];
  return (
    <div className="tally">
      <dl>
        {rows.map((r) => (
          <div key={r.what}>
            <dt>{r.what}<small>{r.who}</small></dt>
            <dd><a href={r.href}>{t(`${r.hit} dari ${r.of}`, `${r.hit} of ${r.of}`)}</a><Patches hit={r.hit} of={r.of} /></dd>
          </div>
        ))}
        <div><dt>{t("buat baca satu layar", "to read a screen")}<small>{t("median, jendela sederhana, tiga tes terakhir", "median, simple window, last three test runs")}</small></dt><dd><span>{around(t("{0} sampai {1}", "{0} to {1}"), <a href={CHECKS}>28</a>, <a href={LATER}>39 ms</a>)}</span></dd></div>
        <div><dt>{t("tes inti sebelum tiap rilis", "core tests before every release")}</dt><dd><a href={LATER}>223</a></dd></div>
      </dl>
      <p>{language.code === "en" ? "Measured on a real Mac, in GitHub Actions. Kopi Joki is the best of two takes. The test typed the sentences in, word for word." : t("Diukur di Mac asli, di GitHub Actions. Kopi Joki itu yang terbaik dari dua percobaan. Kalimatnya diketik sama tesnya, aslinya bahasa Inggris.", "Measured on a real Mac, in GitHub Actions. Kopi Joki is the best of two takes. The test typed the sentences in, in English originally.")} <a href={GOALS}>{t("Yang masih gagal juga ditulis.", "What still fails is written down too.")}</a></p>
    </div>
  );
}

/** Any of these can be the brain. */
function Brains() {
  const all = PROVIDERS.brain.filter((p) => p.id !== "custom");
  const names = (where: "login" | "laptop" | "internet") => (
    <ul>{all.filter((p) => p.where === where).map((p) => <li key={p.id}><Logo id={p.id} size={30} />{p.name}</li>)}</ul>
  );
  return (
    <section className="band gold brains">
      <div className="wide">
        <h2>{t("Pakai **AI-mu** sendiri.", "Bring **your own** AI.").split("**").map((part, i) => (i === 1 ? <span key={i} className="whole">{part}</span> : part))}</h2>
        <div className="labels">
          <h3>{t("Udah login di sini? Nggak perlu API key", "Already signed in here? No API key needed")}</h3>
          {names("login")}
          <h3>{t("Langsung bayar ke provider-nya", "You pay the provider directly")}</h3>
          {names("internet")}
          <h3>{t("Atau gratis, jalan di laptopmu", "Or free, on your own laptop")}</h3>
          {names("laptop")}
        </div>
      </div>
    </section>
  );
}

function Silks({ at, dye }: { at: number; dye: (n: number, e: MouseEvent) => void }) {
  return (
    <section className="band night silks">
      <div className="wide"><h2>{t("Pilih seragammu.", "Pick your silks.")}</h2></div>
      <div className="hangers" role="group" aria-label={t("Seragam", "Uniform")}>
        {LOOKS.map((look, i) => (
          <button key={look.name} aria-pressed={i === at} aria-label={look.name} style={{ "--a": look.a, "--b": look.b } as CSSProperties} onClick={(e) => dye(i, e)}><Jersey look={look} /></button>
        ))}
      </div>
    </section>
  );
}

/** What each system asks for once, and the box in which it does. */
const HURDLES = {
  mac: {
    open: () => t("Seret Joki ke Applications, terus buka.", "Drag Joki to Applications and open it."),
    why: () => t("macOS bakal nolak sekali, soalnya Joki belum dinotarisasi Apple. Buka System Settings, terus Privacy & Security.", "macOS blocks it once, because Joki is not notarized by Apple. Go to System Settings, then Privacy & Security."),
    says: () => t("“Joki” was blocked to protect your Mac."),
    click: () => t("Open Anyway"),
    keys: ["Option", "Space"],
  },
  windows: {
    open: () => t("Buka Joki-Setup.exe.", "Open Joki-Setup.exe."),
    why: () => t("Windows bakal ngasih peringatan sekali, soalnya Joki belum ditandatangani. Klik More info, terus Run anyway.", "Windows warns you once, because Joki is not signed yet. Click More info, then Run anyway."),
    says: () => t("Windows protected your PC"),
    click: () => t("Run anyway"),
    keys: ["Ctrl", "Alt", "Space"],
  },
  linux: {
    open: () => (
      <>
        {t("Izinin Joki.AppImage dijalankan sebagai program, terus buka.", "Allow Joki.AppImage to run as a program, then open it.")}{" "}
        <a href={DEB}>{t("Di Ubuntu dan Debian ada Joki.deb.", "Ubuntu and Debian have Joki.deb.")}</a>
      </>
    ),
    why: () => t("Di Wayland, desktop-mu nanya sekali apa Joki boleh lihat dan ngendaliin layar. Di GNOME, logout sekali habis itu.", "Under Wayland, your desktop asks once whether Joki may see and control the screen. On GNOME, log out once after that."),
    says: undefined,
    click: undefined,
    keys: ["Ctrl", "Alt", "Space"],
  },
};

function Install({ visitor }: { visitor?: Visitor }) {
  const system = visitor === "windows" || visitor === "linux" ? visitor : "mac";
  const { open, why, says, click, keys } = HURDLES[system];
  return (
    <section className="band blue install" id="install">
      <div className="wide">
        <div>
          <h2>{t("Pasang Joki.", "Get Joki.")}</h2>
          <Systems />
        </div>
        <ol>
          <li>{open()}</li>
          <li>
            {why()}
            {says && <span className="gate" aria-hidden><span><Mark look={{ ...LOOKS[0], a: "#fff", b: "var(--a)" }} size={26} /></span>{says()}<b>{click()}</b></span>}
            {click && <span className="unseen">{t(`Klik ${click()}.`, `Click ${click()}.`)}</span>}
          </li>
          <li>
            {t("Tekan ini, terus ngomong.", "Press this, and talk.")}
            <span className="combo">{keys.map((k) => <kbd key={k}>{k}</kbd>)}</span>
            {system !== "mac" && <span className="aside">{t("Di sini Joki download model buat dengerin sekali aja, 335 sampai 690 MB. Habis itu semuanya kedengeran tanpa internet dan tanpa API key.", "Here Joki downloads its model for listening once, 335 to 690 MB. From then on it hears you without internet and without an API key.")}</span>}
          </li>
        </ol>
      </div>
    </section>
  );
}


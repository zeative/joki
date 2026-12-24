import { useCallback, useEffect, useState, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { flushSync } from "react-dom";
import type { Look } from "../../src/api";
import { COLORS, PROVIDERS, seconds } from "../../src/data";
import { Logo } from "../../src/Logo";
import { Jersey, Mark, Silk } from "../../src/parts";
import { Film, Loom, Said, useFilm } from "./Film";
import { Get, Systems } from "./Get";
import { isEnglish, t } from "./i18n";
import { Made } from "./Made";
import { CHECKS, GOALS, RELEASES, REPO, TESTS } from "./links";
import { Reins } from "./Reins";
import { costOf, RUNS, type Shown } from "./runs";
import { useVisitor } from "./visitor";

/** The five uniforms of the app, each in its own cut. */
const CUTS = ["garis", "wajik", "selempang", "ban", "belah"] as const;
const LOOKS: (Look & { name: string })[] = COLORS.map((c, i) => ({ ...c, pattern: CUTS[i] }));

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
  const [first, ...rest] = RUNS;
  return (
    <div className="app site">
      <a className="skip" href="#main">{t("Langsung ke isi", "Skip to content")}</a>
      <header className="top wide">
        <span className="lockup"><Mark look={{ ...look, a: look.b, b: look.a }} size={38} />Joki</span>
        <nav aria-label="Menu">
          <button className="swap" onClick={(e) => dye((at + 1) % LOOKS.length, e)} aria-label={t("Ganti seragam", "Change the uniform")} title={t("Ganti seragam", "Change the uniform")}><Silk look={look} size={34} /></button>
          <a href={isEnglish ? "/id/" : "/"} hrefLang={isEnglish ? "id" : "en"} lang={isEnglish ? "id" : "en"}>{isEnglish ? "Indonesia" : "English"}</a>
          <a className="hub" href={REPO}><Logo id="github" size={22} /><span>GitHub</span></a>
        </nav>
      </header>
      <main id="main">
        <Opening run={first}>
          <h1>{t("Ngomong aja.", "Talk.")}<br />{t("Joki yang", "Joki does")}<br />{t("ngerjain.", "the clicking.")}</h1>
          <p className="what">{t("Agen suara gratis yang ngoperasiin komputermu, pakai AI pilihanmu.", "A free voice agent that operates your computer, with the AI you choose.")}</p>
          <Get visitor={visitor} />
        </Opening>
        <Proof first={first} runs={rest} look={look} />
        <Reins look={look} />
        <Brains />
        <Silks at={at} dye={dye} />
        <Install />
      </main>
      <footer className="band night foot">
        <div className="wide">
          <span className="lockup"><Mark look={{ ...look, a: look.b, b: look.a }} size={30} />Joki</span>
          <a href={REPO}>GitHub</a>
          <a href={RELEASES}>{t("Rilis", "Releases")}</a>
          <p>{t("Dibikin di Indonesia oleh", "Made in Indonesia by")} <a href="https://github.com/zeative">zeative</a></p>
        </div>
      </footer>
    </div>
  );
}

const Facts = ({ run }: { run: Shown }) => (
  <p className="facts">
    {t(`${run.count} langkah, ${seconds(run.took)}, ${costOf(run)}`, `${run.count} steps, ${seconds(run.took)}, ${costOf(run)}`)}
    {run.evidence && <> <a href={run.evidence}>{t("Buktinya", "Evidence")}</a></>}
  </p>
);

/** The whole idea in one look: a sentence, the Mac doing it, and the cloth it leaves behind. */
function Opening({ run, children }: { run: Shown; children: ReactNode }) {
  const reel = useFilm(run, true);
  return (
    <div className="opening">
      <div className="band blue wall" aria-hidden />
      <div className="say">{children}</div>
      <div className="show">
        <Film reel={reel} eager />
        <div className="paper">
          <div className="ink"><strong><Said reel={reel} /></strong><p>{run.result}</p></div>
          <Facts run={run} />
        </div>
      </div>
      <Loom reel={reel} />
    </div>
  );
}

function Proof({ first, runs, look }: { first: Shown; runs: Shown[]; look: Look }) {
  return (
    <section className="band night proof">
      <div className="wide">
        {first.made && <Made made={first.made} look={look} big />}
        <h2>{t("Tiap benang satu langkah beneran.", "Every thread is a real step.")}</h2>
        {runs.map((run) => <Bolt key={run.id} run={run} look={look} />)}
        <Tally />
      </div>
    </section>
  );
}

/** One more real run. Its film only plays when asked. */
function Bolt({ run, look }: { run: Shown; look: Look }) {
  const reel = useFilm(run);
  const talk = run.said.length > 1;
  return (
    <article className="bolt" data-made={!!run.made || undefined}>
      <Film reel={reel} />
      {run.made && <Made made={run.made} look={look} />}
      <div className="words">
        <h3 className={talk ? "unseen" : undefined}>{talk ? run.result : <Said reel={reel} />}</h3>
        {talk && <Said reel={reel} />}
        <p>{run.result}</p>
      </div>
      <div className="strip">
        <Loom reel={reel} />
        <Facts run={run} />
      </div>
    </article>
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
    { hit: 28, of: 28, what: t("sasaran yang nongol sekejap, kena semua", "hits on targets that flash up for a moment"), who: t("reaksi 92 ms, median", "92 ms median reaction"), href: CHECKS },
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
        <div><dt>{t("buat baca satu layar", "to read a screen")}<small>{t("median, jendela sederhana", "median, simple window")}</small></dt><dd><a href={CHECKS}>29 ms</a></dd></div>
        <div><dt>{t("tes inti sebelum tiap rilis", "core tests before every release")}</dt><dd><a href={TESTS}>223</a></dd></div>
      </dl>
      <p>{t("Diukur di Mac asli, di GitHub Actions.", "Measured on a real Mac, in GitHub Actions.")} <a href={GOALS}>{t("Yang masih gagal juga ditulis.", "What still fails is written down too.")}</a></p>
    </div>
  );
}

/** Any of these can be the brain. */
function Brains() {
  const all = PROVIDERS.brain.filter((p) => p.id !== "custom");
  const names = (where: "laptop" | "internet") => (
    <ul>{all.filter((p) => p.where === where).map((p) => <li key={p.id}><Logo id={p.id} size={30} />{p.name}</li>)}</ul>
  );
  return (
    <section className="band gold brains">
      <div className="wide">
        <h2>{t("Pakai AI-mu sendiri.", "Bring your own AI.")}</h2>
        <div className="labels">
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

function Install() {
  return (
    <section className="band blue install" id="install">
      <div className="wide">
        <div>
          <h2>{t("Pasang Joki.", "Get Joki.")}</h2>
          <Systems />
        </div>
        <ol>
          <li>{t("Seret Joki ke Applications, terus buka.", "Drag Joki to Applications and open it.")}</li>
          <li>
            {t("macOS bakal nolak sekali, soalnya Joki belum dinotarisasi Apple. Buka System Settings, terus Privacy & Security.", "macOS blocks it once, because Joki is not notarized by Apple. Go to System Settings, then Privacy & Security.")}
            <span className="gate" aria-hidden><span><Mark look={{ ...LOOKS[0], a: "#fff", b: "var(--a)" }} size={26} /></span>“Joki” was blocked to protect your Mac.<b>Open Anyway</b></span>
            <span className="unseen">{t("Klik Open Anyway.", "Click Open Anyway.")}</span>
          </li>
          <li>
            {t("Tekan ini, terus ngomong.", "Press this, and talk.")}
            <span className="combo"><kbd>Option</kbd><kbd>Space</kbd></span>
          </li>
        </ol>
      </div>
    </section>
  );
}


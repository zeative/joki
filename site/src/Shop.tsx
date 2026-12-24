import { useEffect, useRef, useState, type CSSProperties, type MouseEvent, type PointerEvent } from "react";
import type { Look } from "../../src/api";
import { seconds } from "../../src/data";
import { Weave } from "../../src/parts";
import logo from "../media/logo.svg?raw";
import { Film, Loom, Play, useFilm, type Reel } from "./Film";
import { t } from "./i18n";
import { Part } from "./Part";
import { asRun, dollars, file, type Shown, type Thing } from "./runs";

/** Numbers stay on one line with what they count. */
const whole = (text: string) => text.replaceAll(" ", "\u00a0");
export const Facts = ({ run }: { run: Shown }) => <>{whole(t(`${run.count} langkah`, `${run.count} steps`))}, {whole(seconds(run.took))}, {dollars(run.cost)}.</>;

/** The way to check it: the file that Joki made, and the log of the run. */
export const Proofs = ({ run }: { run: Shown }) => (
  <>
    <a href={file(run.made.file)} download={run.made.file}>{t("File aslinya", "The real file")} ({run.made.file.split(".").pop()!.toUpperCase()})</a>
    <a href={run.evidence}>{t("Buktinya", "Evidence")}</a>
  </>
);

/** Everything that Kopi Joki got besides the shop itself. Each thing can be used. */
export function Piece({ run, look }: { run: Shown; look: Look }) {
  const reel = useFilm(run);
  const [open, setOpen] = useState(false);
  const watch = (ms?: number) => {
    setOpen(true);
    if (ms === undefined) reel.play();
    else reel.seek(ms, true);
  };
  const { made } = run;
  return (
    <article className="piece" data-kind={made.kind} ref={reel.stage}>
      {made.kind === "app" && <App made={made} id={run.id} />}
      {made.kind === "logo" && <Emblem made={made} />}
      {made.kind === "music" && <Sheet made={made} id={run.id} />}
      {made.kind === "part" && <figure className="thing turnable"><Part src={file(`${run.id}.mesh`)} picture={file(`${run.id}.webp`)} name={made.alt} raised={made.raised} base={look.b} top={look.a} /></figure>}
      <div className="words">
        <h3>{t(`“${run.said[0].text}”`, `“${run.said[0].text}”`)}</h3>
        <p className="facts">{run.result} <Facts run={run} /></p>
        <p className="facts proofs">
          {run.film && <button className="watch" onClick={() => watch()}><Play />{t("Tonton rekamannya", "Watch it happen")}</button>}
          <Proofs run={run} />
        </p>
      </div>
      <Loom reel={reel} onPick={run.film ? watch : undefined} />
      {open && <Screen reel={reel} onClose={() => { reel.rest(); setOpen(false); }} />}
    </article>
  );
}

/** The recording of a run, big, with its cloth under it. */
function Screen({ reel, onClose }: { reel: Reel; onClose: () => void }) {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => box.current?.showModal(), []);
  const outside = (e: MouseEvent) => e.target === e.currentTarget && box.current?.close();
  const { width, height } = reel.run.film!;
  return (
    <dialog className="screen" ref={box} onClose={onClose} onClick={outside} aria-label={reel.run.title} style={{ "--shape": width / height } as CSSProperties}>
      <button className="shut" onClick={() => box.current?.close()} aria-label={t("Tutup", "Close")}><svg viewBox="0 0 16 16" aria-hidden><path d="M3 3l10 10M13 3L3 13" /></svg></button>
      <Film reel={reel} />
      <Loom reel={reel} />
    </dialog>
  );
}

/** The app that Joki wrote. Real pictures of it, one after each click that Joki did, and now the visitor does them. */
function App({ made: { shots, width, height, alt }, id }: { made: Thing<"app">; id: string }) {
  const [at, setAt] = useState(0);
  const [begun, setBegun] = useState(false);
  const { click, spot: [x, y, w, h] } = shots[at];
  const part = (v: number, of: number) => `${(v / of) * 100}%`;
  const press = () => {
    setBegun(true);
    setAt((at + 1) % shots.length);
  };
  return (
    <figure className="thing app-made" style={{ aspectRatio: `${width} / ${height}` }}>
      {shots.map((_, i) => <img key={i} src={file(`${id}-${i}.webp`)} width={width} height={height} alt={i ? "" : alt} loading="lazy" data-now={i === at || undefined} />)}
      <button className="spot" data-begun={begun || undefined} onClick={press} aria-label={t(`Klik “${click}”`, `Click “${click}”`)} style={{ left: part(x, width), top: part(y, height), width: part(w, width), height: part(h, height) }}>
        <span>{t("Klik ini", "Click this")}</span>
      </button>
    </figure>
  );
}

type Picked = { name: string; box: CSSProperties };
/** The logo as the vector file it is: pointing at a part picks it, like in Inkscape, with the name Joki gave it. */
function Emblem({ made }: { made: Thing<"logo"> }) {
  const frame = useRef<HTMLElement>(null);
  const [picked, setPicked] = useState<Picked>();
  const pick = (el?: Element | null) => {
    if (!el || !frame.current) return setPicked(undefined);
    const [box, all] = [el.getBoundingClientRect(), frame.current.getBoundingClientRect()];
    const part = (v: number, of: number) => `${(v / of) * 100}%`;
    setPicked({ name: el.getAttribute("data-part")!, box: { left: part(box.left - all.left, all.width), top: part(box.top - all.top, all.height), width: part(box.width, all.width), height: part(box.height, all.height) } });
  };
  useEffect(() => pick(frame.current?.querySelector(`[data-part="${made.show}"]`)), [made.show]);
  const point = (e: PointerEvent) => {
    const el = (e.target as Element).closest("[data-part]");
    // The paper and the group of everything are not parts.
    pick(el && el.getBoundingClientRect().width < frame.current!.getBoundingClientRect().width * 0.98 ? el : undefined);
  };
  return (
    <figure className="thing emblem" ref={frame} onPointerMove={point} onPointerDown={point}>
      <div role="img" aria-label={made.alt} dangerouslySetInnerHTML={{ __html: logo }} />
      {picked && <span className="picked" style={picked.box} aria-hidden><i /><i /><i /><i /><b data-low={parseFloat(String(picked.box.top)) < 15 || undefined}>{picked.name}</b></span>}
    </figure>
  );
}

/** The sheet music. Every note is dyed at the moment it sounds. */
function Sheet({ made, id }: { made: Thing<"music">; id: string }) {
  const audio = useRef<HTMLAudioElement>(null);
  const paper = useRef<HTMLDivElement>(null);
  const [playing, setPlaying] = useState(false);
  const dye = (second?: number) => {
    const beat = second === undefined ? undefined : made.beats.findLast(([at]) => at <= second);
    paper.current?.querySelectorAll<HTMLElement>(".stave").forEach((line, i) => {
      const [, now, percent] = beat ?? [0, 0, 0];
      line.style.setProperty("--dyed", `${i < now ? 100 : i === now ? percent : 0}%`);
    });
  };
  useEffect(() => {
    if (!playing) return;
    let frame = 0;
    const tick = () => {
      dye(audio.current?.currentTime);
      frame = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(frame);
  }, [playing]);
  const toggle = () => {
    const a = audio.current!;
    if (a.paused) void a.play().catch(() => {});
    else a.pause();
  };
  /** From the note that was clicked. */
  const from = (e: MouseEvent, line: number) => {
    const { left, width } = e.currentTarget.getBoundingClientRect();
    const percent = ((e.clientX - left) / width) * 100;
    const beat = made.beats.find(([, l, p]) => l === line && p >= percent) ?? made.beats.findLast(([, l]) => l === line)!;
    audio.current!.currentTime = beat[0];
    void audio.current!.play().catch(() => {});
  };
  return (
    <figure className="thing sheet">
      <div className="staves" ref={paper} role="img" aria-label={made.alt}>
        {made.lines.map(({ box: [, , w, h] }, i) => (
          <div key={i} className="stave" onClick={(e) => from(e, i)}><img src={file(`${id}-${i}.webp`)} width={w} height={h} alt="" loading="lazy" /><i /></div>
        ))}
      </div>
      <button className="pill get" onClick={toggle}><Play on={playing} /> {playing ? t("Jeda", "Pause") : t("Putar jingle-nya", "Play the jingle")}</button>
      <noscript><audio controls src={file("jingle.mp3")} /></noscript>
      <audio ref={audio} src={file("jingle.mp3")} preload="none" onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => { setPlaying(false); dye(); }} />
    </figure>
  );
}

/** What was left after the conversation, in full. */
export function Finished({ run }: { run: Shown }) {
  const { made } = run;
  return (
    <figure className="finished">
      <img src={file(`${run.id}-made.webp`)} width={made.width} height={made.height} alt={made.alt} loading="lazy" />
      <figcaption className="wide facts proofs"><span>{run.result}</span><Proofs run={run} /></figcaption>
    </figure>
  );
}

/** Everything together: one cloth, and the bill of the coffee shop. */
export function Bill({ runs }: { runs: Shown[] }) {
  const all = (key: "took" | "cost" | "count") => runs.reduce((sum, r) => sum + r[key], 0);
  return (
    <div className="payday">
      <div className="bolts" aria-hidden>
        {runs.map((r) => <div key={r.id} className="cover" style={{ flexGrow: r.took }}><Weave run={asRun(r)} /></div>)}
      </div>
      <div className="receipt">
        <div className="stamp" aria-hidden dangerouslySetInnerHTML={{ __html: logo }} />
        <h2>{t("Buka kedai kopi, modal ngomong.", "A coffee shop, opened by talking.")}</h2>
        <table>
          <thead className="unseen"><tr><th>{t("Barang", "Item")}</th><th>{t("Waktu", "Time")}</th><th>{t("Biaya", "Cost")}</th></tr></thead>
          <tbody>
            {runs.map((r) => <tr key={r.id}><th scope="row">{r.title} <small>{r.app}</small></th><td>{seconds(r.took)}</td><td>{dollars(r.cost)}</td></tr>)}
            <tr><th scope="row">Joki</th><td /><td>{t("gratis", "free")}</td></tr>
          </tbody>
          <tfoot><tr><th scope="row">{t("Total")} <small>{t(`${all("count")} langkah`, `${all("count")} steps`)}</small></th><td>{seconds(all("took"))}</td><td>{dollars(all("cost"))}</td></tr></tfoot>
        </table>
        <p>{t(`Dibayar ke Anthropic, buat ${runs[0].model}.`, `Paid to Anthropic, for ${runs[0].model}.`)}</p>
      </div>
    </div>
  );
}

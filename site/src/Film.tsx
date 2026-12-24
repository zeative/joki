import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import { clock } from "../../src/data";
import { ARROW } from "../../src/Overlay";
import { Weave } from "../../src/parts";
import { t } from "./i18n";
import { asRun, msAt, secondAt, speedAt, stepAt, textOf, threadAt, type Mood, type Shown } from "./runs";

type State = "still" | "playing" | "paused";
/** The cloth is unpicked before it is woven again. */
const UNPICK = 700;
const REST = 8000;
export const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const thrifty = () => !!(navigator as { connection?: { saveData?: boolean } }).connection?.saveData;

/** A recording and its cloth share one clock: the film weaves the cloth, and the cloth winds the film. */
export function useFilm(run: Shown, auto = false) {
  const video = useRef<HTMLVideoElement>(null);
  /** Everything that shows this run. How far the cloth is woven is written here. */
  const stage = useRef<HTMLDivElement>(null);
  const [state, setState] = useState<State>("still");
  const [wanted, setWanted] = useState(false);
  /** The step being done. Without one the cloth is finished. */
  const [step, setStep] = useState<number>();
  /** The sentence being worked on. Without one all of them are shown. */
  const [line, setLine] = useState<number>();
  const [speed, setSpeed] = useState(1);
  const [mood, setMood] = useState<Mood>();
  const timer = useRef(0);
  /** What to do as soon as the film is there: the second to start from. */
  const start = useRef<number>(undefined);
  const onward = useRef(false);
  const { took, film } = run;

  const weave = useCallback((ms: number) => {
    const at = Math.min(took, Math.max(0, ms));
    stage.current?.style.setProperty("--woven", String(at / took));
    setStep(at >= took ? undefined : stepAt(run, at));
    setLine(at >= took ? undefined : Math.max(0, run.said.findLastIndex((s) => s.at <= at)));
    setMood(run.moods?.findLast(([when]) => when <= at)?.[1]);
  }, [run, took]);

  const go = useCallback((second: number) => {
    const v = video.current;
    if (!v) return;
    v.currentTime = second;
    void v.play().catch(() => setState("paused"));
  }, []);

  /** From the first stitch. */
  const play = useCallback(() => {
    clearTimeout(timer.current);
    video.current?.pause();
    start.current = undefined;
    onward.current = true;
    setWanted(true);
    stage.current?.toggleAttribute("data-unpick", true);
    stage.current?.style.setProperty("--woven", "0");
    setMood(undefined);
    timer.current = window.setTimeout(() => {
      stage.current?.removeAttribute("data-unpick");
      setStep(-1);
      setLine(0);
      if (video.current?.readyState) go(0);
      else start.current = 0;
    }, calm() ? 0 : UNPICK);
  }, [go]);

  const toggle = useCallback(() => {
    const v = video.current;
    if (state === "still") return play();
    if (state === "playing") return v?.pause();
    void v?.play();
  }, [play, state]);

  const seek = useCallback((ms: number, play = false) => {
    clearTimeout(timer.current);
    stage.current?.removeAttribute("data-unpick");
    weave(ms);
    if (!film) return;
    const second = Math.min(film.length - 0.05, secondAt(film.cuts, ms));
    if (video.current?.readyState) {
      if (play) return go(second);
      video.current.currentTime = second;
      if (state !== "playing") setState("paused");
    } else {
      start.current = second;
      onward.current = play;
      setWanted(true);
    }
  }, [film, go, state, weave]);

  /** Back to the finished cloth. */
  const rest = useCallback(() => {
    clearTimeout(timer.current);
    stage.current?.removeAttribute("data-unpick");
    start.current = undefined;
    weave(took);
    setState("still");
  }, [took, weave]);

  // The sources are only added when they are wanted, so nobody downloads a film they do not watch.
  useEffect(() => {
    if (wanted) video.current?.load();
  }, [wanted]);

  useEffect(() => {
    if (state !== "playing" || !film) return;
    let frame = 0;
    const tick = () => {
      const now = video.current?.currentTime ?? 0;
      weave(msAt(film.cuts, now));
      setSpeed(speedAt(film.cuts, now));
      frame = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(frame);
  }, [film, state, weave]);

  // The opening film starts by itself, once the page has settled, and only while it can be seen.
  const own = useRef({ play, state });
  own.current = { play, state };
  useEffect(() => {
    const box = video.current?.parentElement;
    if (!auto || !box || calm() || thrifty()) return;
    let begun = false, held = false;
    const eye = new IntersectionObserver(([{ isIntersecting }]) => {
      const v = video.current;
      if (!isIntersecting && own.current.state === "playing") {
        held = true;
        v?.pause();
      } else if (isIntersecting && held) {
        held = false;
        void v?.play();
      } else if (isIntersecting && !begun) {
        begun = true;
        timer.current = window.setTimeout(() => own.current.play(), 1400);
      }
    }, { threshold: 0.35 });
    const watch = () => eye.observe(box);
    if (document.readyState === "complete") watch();
    else addEventListener("load", watch, { once: true });
    return () => {
      removeEventListener("load", watch);
      eye.disconnect();
      clearTimeout(timer.current);
    };
  }, [auto]);

  const events = {
    onPlay: () => setState("playing"),
    onPause: () => setState((s) => (!video.current || video.current.ended ? s : "paused")),
    onLoadedMetadata: () => {
      if (start.current === undefined || !video.current) return;
      if (onward.current) go(start.current);
      else {
        video.current.currentTime = start.current;
        setState("paused");
      }
      start.current = undefined;
    },
    onEnded: () => {
      // Back to the still, which shows the finished work at its best.
      weave(took);
      setState("still");
      if (auto && !calm()) timer.current = window.setTimeout(() => document.hidden || play(), REST);
    },
  };
  return { run, video, stage, state, wanted, step, line, speed, mood, play, toggle, seek, rest, events };
}
export type Reel = ReturnType<typeof useFilm>;

/** The Mac that did the work. */
export function Film({ reel: { run, video, state, wanted, speed, toggle, events }, eager }: { reel: Reel; eager?: boolean }) {
  if (!run.film) return null;
  const { width, height, still, sources } = run.film;
  const playing = state === "playing";
  return (
    <div className="film" data-state={state}>
      <div className="glass" style={{ aspectRatio: `${width} / ${height}` }} onClick={toggle}>
        <img src={still} width={width} height={height} alt={run.made.alt} {...(eager ? { fetchPriority: "high" } : { loading: "lazy" })} />
        <video ref={video} width={width} height={height} muted playsInline preload={wanted ? "auto" : "none"} aria-hidden tabIndex={-1} {...events}>
          {wanted && sources.map(([type, src]) => <source key={type} type={type} src={src} />)}
        </video>
      </div>
      <button className="reel" onClick={toggle} aria-label={playing ? t("Jeda rekaman", "Pause the recording") : t("Putar rekaman", "Play the recording")}>
        <Play on={playing} />
        {state !== "still" && <span>{speed}×</span>}
      </button>
    </div>
  );
}

export const Play = ({ on }: { on?: boolean }) => (
  <svg className="play" viewBox="0 0 16 16" aria-hidden><path d={on ? "M4 2.5h3v11H4zM9 2.5h3v11H9z" : "M4 2.2c0-.8.9-1.3 1.6-.9l8.3 5.8c.6.4.6 1.4 0 1.8l-8.3 5.8c-.7.4-1.6-.1-1.6-.9z"} /></svg>
);

/** A conversation. At rest all of it can be read. While the film runs, the sentence being worked on is said again. */
export function Talk({ reel: { run, line, state, seek } }: { reel: Reel }) {
  const now = line === undefined || state === "paused" ? undefined : run.said[line];
  return (
    <div className="talk" data-live={!!now || undefined}>
      <ol>
        {run.said.map(({ at, text }, i) => (
          <li key={at} data-now={i === line || undefined}><button onClick={() => seek(at, true)}>{t(`“${text}”`, `“${text}”`)}</button></li>
        ))}
      </ol>
      {now && (
        <p key={line} data-long={now.text.length > 70 || undefined} data-short={now.text.length < 20 || undefined} aria-hidden>
          {t(`“${now.text}”`, `“${now.text}”`).split(" ").map((word, i) => <span key={i} style={{ "--i": i } as CSSProperties}>{word} </span>)}
        </p>
      )}
    </div>
  );
}

/** The run as cloth. Each thread is one step, and it is as wide as the time the step took. */
export function Loom({ reel, onPick }: { reel: Reel; onPick?: (ms: number) => void }) {
  const { run, stage, state, step } = reel;
  const cloth = useMemo(() => asRun(run), [run]);
  const [hover, setHover] = useState<number>();
  const loom = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const live = hover ?? (state === "still" && run.film ? undefined : step);
  const at = (e: PointerEvent) => {
    const { left, width } = box.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - left) / width));
  };
  const point = (e: PointerEvent) => {
    const part = at(e);
    loom.current?.style.setProperty("--point", String(part));
    setHover(threadAt(run, part * run.took));
    if (onPick) e.type === "pointerdown" && e.pointerType === "mouse" && onPick(part * run.took);
    else if (run.film && (e.buttons || e.type === "pointerdown")) reel.seek(part * run.took);
  };
  const leave = () => setHover(undefined);
  // Past the middle, the words are on the other side of the cursor, so they stay inside the cloth.
  const [far, setFar] = useState(false);
  useEffect(() => {
    setFar(Number((hover !== undefined ? loom : stage).current?.style.getPropertyValue(hover !== undefined ? "--point" : "--woven") || 1) > 0.55);
  }, [live, hover, stage]);
  return (
    <div className="loom" ref={loom} data-hover={hover !== undefined || undefined} data-live={live !== undefined || undefined} data-pick={!!run.film || undefined}>
      <div className="threads" ref={box} onPointerDown={point} onPointerMove={point} onPointerLeave={leave} onPointerUp={(e) => e.pointerType !== "mouse" && leave()} onPointerCancel={leave}>
        <div className="warp"><Weave run={cloth} /></div>
        <div className="cover woven"><Weave run={cloth} on={hover} /></div>
        {/* A new sentence is a new piece of cloth, sewn to the one before. */}
        {run.said.slice(1).map(({ at }) => <i key={at} className="joint" style={{ left: `${(at / run.took) * 100}%` }} />)}
        <input
          type="range" min={0} max={run.took} step={1000} value={Math.round(step === undefined ? run.took : (run.steps[step]?.at ?? 0))}
          aria-label={t("Langkah-langkahnya", "Steps of this run")}
          aria-valuetext={step === undefined ? run.result : step < 0 ? "0:00" : `${clock(run.steps[step].at)}, ${textOf(run, step)}`}
          onChange={() => {}}
          onKeyDown={(e) => {
            const by = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[e.key];
            const last = run.steps.length;
            const to = by ? Math.min(last, Math.max(0, (step ?? last) + by)) : e.key === "Home" ? 0 : e.key === "End" ? last : undefined;
            if (to === undefined) return;
            e.preventDefault();
            setHover(undefined);
            reel.seek(run.steps[to]?.at ?? run.took);
          }}
        />
      </div>
      <span className="shuttle" data-far={far || undefined} aria-hidden>
        <svg width="25" height="36" viewBox="-2 -2 18 26"><path d={ARROW} fill="var(--b)" stroke="#fff" strokeWidth="1.8" strokeLinejoin="round" /></svg>
        {live !== undefined && live >= 0 && <span><time>{clock(run.steps[live]?.at ?? run.took)}</time>{textOf(run, live)}</span>}
      </span>
    </div>
  );
}

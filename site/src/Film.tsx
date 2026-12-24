import { useCallback, useEffect, useMemo, useRef, useState, type PointerEvent, type RefObject } from "react";
import { clock } from "../../src/data";
import { ARROW } from "../../src/Overlay";
import { Weave } from "../../src/parts";
import { t } from "./i18n";
import { asRun, speedOf, textOf, threadAt, type Shown } from "./runs";

type State = "still" | "playing" | "paused";
/** The cloth is unpicked before it is woven again. */
const UNPICK = 700;
const REST = 7000;
const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const thrifty = () => !!(navigator as { connection?: { saveData?: boolean } }).connection?.saveData;

/** A recording and its cloth share one clock: the film weaves the cloth, and the cloth winds the film. */
export function useFilm(run: Shown, auto = false) {
  const video = useRef<HTMLVideoElement>(null);
  const loom = useRef<HTMLDivElement>(null);
  const [state, setState] = useState<State>("still");
  const [wanted, setWanted] = useState(false);
  /** The thread being woven. Without one the cloth is finished. */
  const [thread, setThread] = useState<number>();
  /** The sentence being worked on. Without one all of them are shown. */
  const [line, setLine] = useState<number>();
  const timer = useRef(0);
  /** What to do as soon as the film is there: the second to start from. */
  const start = useRef<number>(undefined);
  const onward = useRef(false);
  const { took, film } = run;
  const span = film.to - film.from;

  const weave = useCallback((ms: number) => {
    const at = Math.min(took, Math.max(0, ms));
    loom.current?.style.setProperty("--woven", String(at / took));
    setThread(at >= took ? undefined : threadAt(run, at));
    setLine(at >= took ? undefined : Math.max(0, run.said.findLastIndex((s) => s.at <= at)));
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
    start.current = 0;
    setWanted(true);
    loom.current?.toggleAttribute("data-unpick", true);
    loom.current?.style.setProperty("--woven", "0");
    timer.current = window.setTimeout(() => {
      loom.current?.removeAttribute("data-unpick");
      setThread(0);
      setLine(0);
      go(0);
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
    const second = Math.min(film.length - 0.05, Math.max(0, ((ms - film.from) / span) * film.length));
    loom.current?.removeAttribute("data-unpick");
    weave(ms);
    if (wanted && video.current?.readyState) {
      if (play) return go(second);
      video.current.currentTime = second;
      if (state === "still") setState("paused");
    } else {
      start.current = second;
      onward.current = play;
      setWanted(true);
    }
  }, [film, go, span, state, wanted, weave]);

  // The sources are only added when they are wanted, so nobody downloads a film they do not watch.
  useEffect(() => {
    if (wanted) video.current?.load();
  }, [wanted]);

  useEffect(() => {
    if (state !== "playing") return;
    let frame = 0;
    const tick = () => {
      const v = video.current;
      if (v) weave(film.from + (v.currentTime / film.length) * span);
      frame = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(frame);
  }, [film, span, state, weave]);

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
    onPause: () => setState((s) => (video.current?.ended ? s : "paused")),
    onLoadedMetadata: () => {
      if (start.current === undefined || !video.current) return;
      if (onward.current) go(start.current);
      else {
        video.current.currentTime = start.current;
        if (start.current > 0) setState("paused");
      }
      start.current = undefined;
    },
    onEnded: () => {
      weave(took);
      setState("still");
      if (auto && !calm()) timer.current = window.setTimeout(() => document.hidden || play(), REST);
    },
  };
  return { run, video, loom, state, wanted, thread, line, toggle, seek, events };
}
export type Reel = ReturnType<typeof useFilm>;

/** The Mac that did the work. */
export function Film({ reel: { run, video, state, wanted, toggle, events }, eager }: { reel: Reel; eager?: boolean }) {
  const { width, height } = run.film;
  const speed = speedOf(run);
  const playing = state === "playing";
  return (
    <div className="film" data-state={state}>
      <div className="glass" style={{ aspectRatio: `${width} / ${height}` }} onClick={toggle}>
        <img src={run.still} width={width} height={height} alt={run.result} {...(eager ? { fetchPriority: "high" } : { loading: "lazy" })} />
        <video ref={video} width={width} height={height} muted playsInline preload={wanted ? "auto" : "none"} aria-hidden tabIndex={-1} {...events}>
          {wanted && run.films.map(([type, src]) => <source key={type} type={type} src={src} />)}
        </video>
      </div>
      <button className="reel" onClick={toggle} aria-label={playing ? t("Jeda rekaman", "Pause the recording") : t("Putar rekaman", "Play the recording")}>
        <svg viewBox="0 0 16 16" aria-hidden><path d={playing ? "M4 2.5h3v11H4zM9 2.5h3v11H9z" : "M4 2.2c0-.8.9-1.3 1.6-.9l8.3 5.8c.6.4.6 1.4 0 1.8l-8.3 5.8c-.7.4-1.6-.1-1.6-.9z"} /></svg>
        {speed > 1 && <span>{speed}×</span>}
      </button>
    </div>
  );
}

/** What was said. A conversation grows while the film plays, and each sentence leads to its own moment. */
export function Said({ reel: { run, line, seek } }: { reel: Reel }) {
  if (run.said.length === 1) return <>“{run.said[0].text}”</>;
  return (
    <ol className="said">
      {run.said.map(({ at, text }, i) => (
        <li key={at} data-when={line === undefined ? undefined : i < line ? "past" : i > line ? "next" : "now"}>
          <button onClick={() => seek(at, true)}>“{text}”</button>
        </li>
      ))}
    </ol>
  );
}

/** The run as cloth. Each thread is one step, and it is as wide as the time the step took. */
export function Loom({ reel: { run, loom, state, thread, seek } }: { reel: Reel }) {
  const cloth = useMemo(() => asRun(run), [run]);
  const [hover, setHover] = useState<number>();
  const box = useRef<HTMLDivElement>(null);
  const live = hover ?? (state === "still" ? undefined : thread);
  const at = (e: PointerEvent) => {
    const { left, width } = box.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - left) / width));
  };
  const point = (e: PointerEvent) => {
    const part = at(e);
    loom.current?.style.setProperty("--point", String(part));
    setHover(threadAt(run, part * run.took));
    if (e.buttons || e.type === "pointerdown") seek(part * run.took);
  };
  const leave = () => setHover(undefined);
  // The cursor of Joki moves along with the thread, so its words stay inside the cloth.
  const far = useFar(loom, live, hover !== undefined);
  return (
    <div className="loom" ref={loom} data-hover={hover !== undefined || undefined} data-live={live !== undefined || undefined}>
      <div className="threads" ref={box} onPointerDown={point} onPointerMove={point} onPointerLeave={leave} onPointerUp={(e) => e.pointerType !== "mouse" && leave()} onPointerCancel={leave}>
        <div className="warp"><Weave run={cloth} /></div>
        <div className="cover woven"><Weave run={cloth} on={hover} /></div>
        {/* A new sentence is a new piece of cloth, sewn to the one before. */}
        {run.said.slice(1).map(({ at }) => <i key={at} className="joint" style={{ left: `${(at / run.took) * 100}%` }} />)}
        <input
          type="range" min={0} max={run.took} step={1000} value={Math.round(run.steps[thread ?? -1]?.at ?? run.took)}
          aria-label={t("Langkah-langkahnya", "Steps of this run")}
          aria-valuetext={thread === undefined ? run.result : `${clock(run.steps[thread]?.at ?? run.took)}, ${textOf(run, thread)}`}
          onChange={() => {}}
          onKeyDown={(e) => {
            const by = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[e.key];
            const to = by ? Math.min(run.steps.length, Math.max(0, (thread ?? run.steps.length) + by)) : e.key === "Home" ? 0 : e.key === "End" ? run.steps.length : undefined;
            if (to === undefined) return;
            e.preventDefault();
            setHover(undefined);
            seek(run.steps[to]?.at ?? run.took);
          }}
        />
      </div>
      <span className="shuttle" data-far={far || undefined} aria-hidden>
        <svg width="25" height="36" viewBox="-2 -2 18 26"><path d={ARROW} fill="var(--b)" stroke="#fff" strokeWidth="1.8" strokeLinejoin="round" /></svg>
        {live !== undefined && <span><time>{clock(run.steps[live]?.at ?? run.took)}</time>{textOf(run, live)}</span>}
      </span>
    </div>
  );
}

/** Past the middle, the words are on the other side of the cursor. */
function useFar(loom: RefObject<HTMLDivElement | null>, live: number | undefined, hovering: boolean) {
  const [far, setFar] = useState(false);
  useEffect(() => {
    setFar(Number(loom.current?.style.getPropertyValue(hovering ? "--point" : "--woven") || 1) > 0.55);
  }, [live, hovering, loom]);
  return far;
}

import { t, tag } from "./i18n";
import { useEffect, useRef, useState } from "react";
import { call, type Run } from "./api";
import type { Joki } from "./App";
import { clock, seconds } from "./data";
import { Weave } from "./parts";

const OUTCOME: Record<Run["outcome"], string> = {
  running: t("Lagi jalan", "Running"), done: "", stopped: t("Di-stop", "Stopped"), rejected: t("Nggak jadi", "Cancelled"), failed: t("Gagal", "Failed"),
};

function dayOf(ms: number) {
  const start = (d: Date) => new Date(d).setHours(0, 0, 0, 0);
  const ago = Math.round((start(new Date()) - start(new Date(ms))) / 86_400_000);
  if (ago === 0) return t("Hari ini", "Today");
  if (ago === 1) return t("Kemarin", "Yesterday");
  return new Date(ms).toLocaleDateString(tag("en"), { weekday: "long", day: "numeric", month: "long" });
}

export function History({ joki, first }: { joki: Joki; first?: number }) {
  const { runs } = joki.state;
  const [open, setOpen] = useState(first);
  const days = new Map<string, Run[]>();
  runs.forEach((r) => days.set(dayOf(r.id), [...(days.get(dayOf(r.id)) ?? []), r]));
  return (
    <div className="page">
      <h1>{t("History")}</h1>
      {!runs.length && <p className="panel none">{t("Belum ada task", "No tasks yet")}</p>}
      {[...days].map(([day, runs]) => (
        <section key={day}>
          <h2>{day}</h2>
          <div className="panel lanes">
            {runs.map((run) => (
              <Lane key={run.id} run={run} open={open === run.id} onOpen={() => setOpen(open === run.id ? undefined : run.id)} joki={joki} />
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}

function Lane({ run, open, onOpen, joki }: { run: Run; open: boolean; onOpen: () => void; joki: Joki }) {
  const [on, setOn] = useState<number>();
  const box = useRef<HTMLElement>(null);
  const at = new Date(run.id).toLocaleTimeString(tag("id-ID"), { hour: "2-digit", minute: "2-digit" });
  // Opened directly from Home.
  useEffect(() => { if (open) box.current?.scrollIntoView({ block: "nearest" }); }, []);
  return (
    <article ref={box} className="lane" data-open={open || undefined}>
      <button aria-expanded={open} onClick={onOpen}>
        <span className="cover small"><Weave run={run} /></span>
        <span><strong>{run.goal}</strong><small>{at}, {seconds(run.took)}</small></span>
        {OUTCOME[run.outcome] && <b>{OUTCOME[run.outcome]}</b>}
      </button>
      {open && (
        <div className="story">
          <div className="cover wide"><Weave run={run} on={on} onHover={setOn} /></div>
          <ol>
            {run.steps.map((s, i) => (
              <li key={i} data-on={i === on || undefined} onPointerEnter={() => setOn(i)} onPointerLeave={() => setOn(undefined)}>
                <time>{clock(s.at)}</time>
                <span>
                  {s.kind === "confirm" ? `${t("Minta izin", "Asked first")}: ${s.text}` : s.kind === "blocked" ? `${t("Diblokir", "Blocked")}: ${s.text}` : s.text}
                  {s.code && (
                    <details className="shell">
                      <summary data-close={t("Tutup", "Close")}><pre>{s.code.trim().split("\n").join("; ")}</pre></summary>
                      <div><pre>{s.code.trim()}</pre>{s.out && <pre>{s.out}</pre>}</div>
                    </details>
                  )}
                  {(s.kind === "confirm" || s.kind === "ask") && (
                    <em>{s.answer ? `${t("Kamu", "You")}: ${t(`“${s.answer}”`, `“${s.answer}”`)}` : t("Nggak dijawab", "No answer")}, {seconds(s.waited)}</em>
                  )}
                </span>
              </li>
            ))}
            <li data-on={on === run.steps.length || undefined}><time>{clock(run.took)}</time><strong>{run.result}</strong></li>
          </ol>
          <div className="actions">
            <button className="solid" onClick={() => call("run_text", { goal: run.goal })}>{t("Jalanin lagi", "Run again")}</button>
            <button onClick={() => joki.act("delete_run", { id: run.id })}>{t("Hapus", "Delete")}</button>
          </div>
        </div>
      )}
    </article>
  );
}

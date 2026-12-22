import { useState, type FormEvent } from "react";
import { call, type Run, type Status } from "./api";
import type { Joki, Page } from "./App";
import { clock, keysOf, missing, missingAccess, seconds } from "./data";
import { Weave } from "./parts";

const EXAMPLES = ["Buka Notes, bikin catatan belanja", "Cari resep rendang di YouTube", "Rapihin tab browser yang dobel"];
const OUTCOME: Record<Run["outcome"], string> = {
  running: "", done: "", stopped: "Dihentikan", rejected: "Nggak jadi", failed: "Gagal",
};

export function Tasks({ joki, status, live, goTo }: { joki: Joki; status: Status; live?: Run; goTo: (p: Page) => void }) {
  const { state } = joki;
  const { runs } = state;
  const [open, setOpen] = useState<number>();
  const longest = Math.max(...runs.map((r) => r.took), 1);
  const brain = missing(state, "brain", state.settings.brain.provider);
  const access = missingAccess(state);

  let day = "";
  return (
    <>
      <Band joki={joki} status={status} live={live} goTo={goTo} />
      {(brain || access.length > 0) && (
        <ol className="setup">
          <li data-done={!brain || undefined}>
            <div><h2>Pasang otaknya</h2><p>{brain ? `${brain}. Bisa pakai Claude, OpenAI, Gemini, atau model lokal.` : "Udah kepasang."}</p></div>
            {brain && <button onClick={() => goTo("mesin")}>Pilih otak</button>}
          </li>
          <li data-done={!access.length || undefined}>
            <div><h2>Kasih izin</h2><p>{access.length ? `Yang belum: ${access.map((a) => a.name).join(", ")}.` : "Udah lengkap."}</p></div>
            {access.length > 0 && <button onClick={() => goTo("izin")}>Kasih izin</button>}
          </li>
        </ol>
      )}
      {!runs.length ? (
        <section className="empty">
          <h2>Belum ada tugas. Coba salah satu ini:</h2>
          {EXAMPLES.map((goal) => (
            <button key={goal} onClick={() => call("run_text", { goal })}>{goal}</button>
          ))}
        </section>
      ) : (
        <div className="lanes">
          {runs.map((run) => {
            const today = dayOf(run.id);
            const head = today !== day && <h2>{today}</h2>;
            day = today;
            return (
              <div key={run.id}>
                {head}
                <Lane run={run} width={run.took / longest} open={open === run.id} onOpen={() => setOpen(open === run.id ? undefined : run.id)} joki={joki} />
              </div>
            );
          })}
        </div>
      )}
    </>
  );
}

function dayOf(ms: number) {
  const start = (d: Date) => new Date(d).setHours(0, 0, 0, 0);
  const ago = Math.round((start(new Date()) - start(new Date(ms))) / 86_400_000);
  if (ago === 0) return "Hari ini";
  if (ago === 1) return "Kemarin";
  return new Date(ms).toLocaleDateString("id-ID", { weekday: "long", day: "numeric", month: "long" });
}

/** Kain di atas halaman. Saat Joki kerja, garisnya ditenun langsung di sini. */
function Band({ joki, status, live, goTo }: { joki: Joki; status: Status; live?: Run; goTo: (p: Page) => void }) {
  const [goal, setGoal] = useState("");
  const { phase, text, note, setup } = status;
  const busy = phase === "listening" || phase === "working" || phase === "confirm";
  const running = live?.outcome === "running";
  const send = (e: FormEvent) => {
    e.preventDefault();
    if (goal.trim()) void call("run_text", { goal: goal.trim() });
    else if (phase !== "ready") void call("toggle");
    setGoal("");
  };
  return (
    <section className="band" data-phase={phase}>
      {!busy ? (
        <>
          <form onSubmit={send}>
            <input aria-label="Perintah" placeholder="Mau disuruh apa?" value={goal} onChange={(e) => setGoal(e.target.value)} />
            {(goal.trim() || phase !== "ready") && <button className="act">{goal.trim() ? "Kerjain" : "Ngomong"}</button>}
          </form>
          {phase === "error" ? (
            <p>
              {text} {note}{" "}
              {setup ? <button onClick={() => goTo("mesin")}>Buka Mesin</button> : <button onClick={() => call("retry")}>Ulangi</button>}
            </p>
          ) : phase === "ready" ? (
            <p role="status">{text && `${text} `}Aku terus dengerin. Bilang “udahan” kalau mau kututup. <button onClick={() => call("toggle")}>Selesai</button></p>
          ) : phase === "done" ? (
            <p role="status">{text}</p>
          ) : (
            <p>Atau tekan {keysOf(joki.state.settings.shortcut).map((k) => <kbd key={k}>{k}</kbd>)} dari app mana pun, terus ngomong.</p>
          )}
        </>
      ) : (
        <>
          <div className="busy">
            <p className="big">
              {phase === "listening" ? text || "Ngomong aja, aku dengerin." : phase === "confirm" ? `${text}?` : live?.goal ?? text}
            </p>
            {phase === "confirm" ? (
              <div className="yesno">
                <button className="act" onClick={() => call("confirm", { yes: true })}>Ya, lanjut</button>
                <button className="act" onClick={() => call("confirm", { yes: false })}>Jangan</button>
              </div>
            ) : (
              <button className="act" onClick={() => call("stop")}>Stop</button>
            )}
          </div>
          <p role="status">
            {phase === "listening" ? "Teksnya muncul sambil kamu ngomong." : phase === "confirm" ? `Joki berhenti dulu, soalnya ${note}.` : note ? <span className="think">{note}</span> : text}
          </p>
        </>
      )}
      <div className="hem">{live && running && <Weave run={live} room={20_000} />}</div>
    </section>
  );
}

function Lane({ run, width, open, onOpen, joki }: { run: Run; width: number; open: boolean; onOpen: () => void; joki: Joki }) {
  const [on, setOn] = useState<number>();
  const at = new Date(run.id).toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
  return (
    <article className="lane" data-open={open || undefined}>
      <button className="goal" aria-expanded={open} onClick={onOpen}>
        <span>{run.goal}</span>
        <time>{at}</time>
      </button>
      <div className="track">
        <div style={{ width: open ? "100%" : `${Math.max(width * 100, 3)}%` }}>
          <Weave run={run} on={open ? on : undefined} onHover={open ? setOn : undefined} />
        </div>
        <span>{seconds(run.took)}{OUTCOME[run.outcome] && <b>{OUTCOME[run.outcome]}</b>}</span>
      </div>
      {open && (
        <div className="story">
          <ol>
            {run.steps.map((s, i) => (
              <li key={i} data-on={i === on || undefined} onPointerEnter={() => setOn(i)} onPointerLeave={() => setOn(undefined)}>
                <time>{clock(s.at)}</time>
                <span>
                  {s.kind === "confirm" ? `Minta izin: ${s.text}` : s.kind === "blocked" ? `Diblokir. ${s.text}` : s.text}
                  {(s.kind === "confirm" || s.kind === "ask") && (
                    <em>{s.answer ? `Kamu jawab “${s.answer}”` : "Nggak dijawab"}, nunggu {seconds(s.waited)}</em>
                  )}
                </span>
              </li>
            ))}
            <li data-on={on === run.steps.length || undefined}><time>{clock(run.took)}</time><strong>{run.result}</strong></li>
          </ol>
          <div className="actions">
            <button className="solid" onClick={() => call("run_text", { goal: run.goal })}>Suruh lagi</button>
            <button onClick={() => joki.act("delete_run", { id: run.id })}>Hapus</button>
          </div>
        </div>
      )}
    </article>
  );
}

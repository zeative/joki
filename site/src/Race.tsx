import { useEffect, useRef, useState, type CSSProperties } from "react";
import race from "../race.json";
import { t } from "./i18n";
import { RACE } from "./links";

/** What both were asked to do. The sentences themselves are in `tools/exam/tasks.sh`. */
const TASKS: Record<keyof typeof race.tasks, string> = {
  form: t("Isi form pakai data dari surat di jendela lain", "Fill in a form from a letter in another window"),
  seats: t("Pesan empat kursi yang bersebelahan", "Book four seats next to each other"),
  fleet: t("Naikin tiga pesanan telat yang paling mahal", "Escalate the three most expensive late orders"),
  chart: t("Gambar support dan resistance di chart", "Draw support and resistance on a chart"),
  route: t("Cari rute jalan kaki di peta", "Find a walking route on a map"),
  flow: t("Bikin diagram alur login", "Draw a flow chart of a login"),
  studio: t("Atur foto, terus ekspor", "Adjust a photo and export it"),
  board: t("Pindahin kartu yang tenggatnya udah dekat", "Move the cards that are due soon"),
};
const mean = (all: number[]) => all.reduce((a, b) => a + b, 0) / all.length;
const ROWS = (Object.keys(TASKS) as (keyof typeof TASKS)[])
  .map((id) => ({ id, joki: mean(race.tasks[id].joki), freefall: mean(race.tasks[id].freefall), missed: race.tasks[id].missed }))
  .sort((a, b) => b.freefall - b.joki - (a.freefall - a.joki));
const LONGEST = Math.max(...ROWS.flatMap((r) => [r.joki, r.freefall]));
/** This many seconds of the race go by in one second here. */
const FAST = 20;
const clock = (s: number) => (s < 60 ? t(`${Math.round(s)} detik`, `${Math.round(s)} s`) : `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, "0")}`);

const Thread = ({ who, name, s, note }: { who: "ours" | "theirs"; name: string; s: number; note?: string }) => (
  <span className={`run ${who}`} style={{ "--far": s / LONGEST, "--for": `${s / FAST}s` } as CSSProperties}>
    <span className="unseen">{name}: </span>
    <i aria-hidden />
    <b>{clock(s)}{note && <small>{note}</small>}</b>
  </span>
);

/** Two threads for every task, each as long as it took. They run at the same pace as they did in the race, only faster. */
export function Race() {
  const box = useRef<HTMLDivElement>(null);
  /** Without JavaScript, or for somebody who wants no movement, everybody has already arrived. */
  const [go, setGo] = useState<"wait" | "run">();
  useEffect(() => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches || !box.current) return;
    setGo("wait");
    const eye = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting) return;
      setGo("run");
      eye.disconnect();
    }, { threshold: 0.35 });
    eye.observe(box.current);
    return () => eye.disconnect();
  }, []);
  return (
    <div className="race" ref={box} data-go={go}>
      <h3>{t("Tugas sama, model sama.", "Same tasks, same model.")}</h3>
      <p className="riders"><span className="ours">Joki</span><span className="theirs">Freefall</span></p>
      <ol>
        {ROWS.map((r) => (
          <li key={r.id}>
            <span className="task">{TASKS[r.id]}</span>
            <Thread who="ours" name="Joki" s={r.joki} />
            <Thread who="theirs" name="Freefall" s={r.freefall} note={r.missed > 1 ? t("waktunya habis", "ran out of time") : r.missed ? t("sekali gagal", "failed once") : undefined} />
          </li>
        ))}
      </ol>
      <p className="facts">
        {t("Rata-rata tiga kali jalan, 25 Desember 2026, di Linux, dua-duanya pakai Claude Sonnet 5.5. Freefall 0.3.1 belum bisa pakai mouse di Linux, jadi kami yang pasangin. Otaknya tetap punya mereka.", "The average of three runs on December 25, 2026, on Linux, both with Claude Sonnet 5.5. Freefall 0.3.1 cannot use the mouse on Linux yet, so we gave it one. The thinking is all its own.")}{" "}
        <a href={RACE}>{t("Semua angkanya, dan cara ngulangnya.", "Every number, and how to repeat it.")}</a>
      </p>
    </div>
  );
}

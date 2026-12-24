import { useEffect, useState } from "react";
import { call, on, type Lesson } from "./api";
import type { Joki } from "./App";
import { t } from "./i18n";

const ANYWHERE = "*", ME = "@me";
const nameOf = (place: string) => (place === ANYWHERE ? t("Di mana saja", "Everywhere") : place === ME ? t("Tentang kamu", "About you") : place);

export function Learn({ joki: { state, save, act } }: { joki: Joki }) {
  const [all, setAll] = useState<Lesson[]>();
  const [open, setOpen] = useState<number>();
  const [text, setText] = useState("");
  const [place, setPlace] = useState("");

  useEffect(() => {
    void call<Lesson[]>("lessons").then(setAll);
    return on<Lesson[]>("lessons", setAll);
  }, []);

  const groups = new Map<string, Lesson[]>();
    // The user's own lessons are always at the top.
  [...(all ?? [])].sort((x, y) => Number(y.place === ME) - Number(x.place === ME)).forEach((l) => groups.set(l.place, [...(groups.get(l.place) ?? []), l]));
  return (
    <div className="page learn">
      <div className="top">
        <h1>{t("Learn")}</h1>
        <label className="auto"><input type="checkbox" checked={state.settings.learn} onChange={(e) => save({ learn: e.target.checked })} />{t("Belajar sendiri", "Learn on its own")}</label>
      </div>
      <form
        className="teach satin-a"
        onSubmit={(e) => {
          e.preventDefault();
                    void act("teach", { id: 0, place: place === nameOf(ME) ? ME : place, text });
          setText("");
        }}
      >
        <input aria-label={t("Pelajarannya", "The lesson")} placeholder={t("Ajarin Joki…", "Teach Joki…")} value={text} onChange={(e) => setText(e.target.value)} />
        <input aria-label={t("App atau situs", "App or site")} placeholder={t("App, boleh kosong", "App, optional")} list="places" value={place} onChange={(e) => setPlace(e.target.value)} />
        <datalist id="places">{[nameOf(ME), ...groups.keys()].filter((p) => p !== ANYWHERE && p !== ME).map((p) => <option key={p} value={p} />)}</datalist>
        <button className="pill" disabled={!text.trim()}>{t("Simpan", "Save")}</button>
      </form>
      {all && !all.length && <p className="panel none">{t("Belum ada pelajaran", "No lessons yet")}</p>}
      {[...groups].map(([place, list]) => (
        <section key={place}>
          <h2>{nameOf(place)}</h2>
          <div className="panel lanes">
            {list.map((l) => <Row key={l.id} lesson={l} open={open === l.id} onOpen={() => setOpen(open === l.id ? undefined : l.id)} act={act} />)}
          </div>
        </section>
      ))}
    </div>
  );
}

/** The more often it is used, the more stitches it has. */
function Stitches({ used }: { used: number }) {
  const label = used ? t(`Dipakai ${used} kali`, `Used ${used} times`) : t("Belum dipakai", "Not used yet");
  return (
    <span className="stitches" role="img" aria-label={label} title={label}>
      {Array.from({ length: 6 }, (_, i) => <i key={i} data-on={i < used || undefined} />)}
    </span>
  );
}

function Row({ lesson, open, onOpen, act }: { lesson: Lesson; open: boolean; onOpen: () => void; act: Joki["act"] }) {
  const [draft, setDraft] = useState(lesson.text);
  useEffect(() => setDraft(lesson.text), [lesson.text]);
  if (open)
    return (
      <article className="lane lesson" data-open>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void act("teach", { id: lesson.id, place: lesson.place, text: draft }).then(onOpen);
          }}
        >
          <Stitches used={lesson.used} />
          <div>
            <textarea autoFocus aria-label={t("Pelajarannya", "The lesson")} rows={3} value={draft} onChange={(e) => setDraft(e.target.value)} onKeyDown={(e) => e.key === "Escape" && onOpen()} />
            <div className="actions">
              <button className="solid" disabled={!draft.trim() || draft === lesson.text}>{t("Simpan", "Save")}</button>
              <button type="button" onClick={onOpen}>{t("Batal", "Cancel")}</button>
              <button type="button" onClick={() => act("forget", { id: lesson.id })}>{t("Lupain", "Forget")}</button>
            </div>
          </div>
        </form>
      </article>
    );
  return (
    <article className="lane lesson">
      <button aria-expanded={false} onClick={onOpen}>
        <Stitches used={lesson.used} />
        <span>
          <strong>{lesson.text}</strong>
          <small>{lesson.taught ? t("Dari kamu", "From you") : lesson.from}</small>
        </span>
      </button>
    </article>
  );
}

import { useEffect, useId, useMemo, useRef, useState } from "react";
import { t } from "./i18n";

export type Choice = {
  id: string;
  name: string;
  /** Other names it is found by. */
  also?: string;
  /** Comes before all others. */
  first?: boolean;
};

/** Letters without their marks, so that "francais" finds "Français". */
const bare = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** One of many, found by typing. It looks like the other fields, and its list opens over the page. */
export function Choose({ label, options, value, onChange }: { label: string; options: Choice[]; value: string; onChange: (id: string) => void }) {
  const [spot, setSpot] = useState<{ left: number; top: number; width: number; height: number }>();
  const [said, setSaid] = useState("");
  const [at, setAt] = useState(0);
  const button = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const id = useId();
  const now = options.find((o) => o.id === value);

  const found = useMemo(() => {
    const want = bare(said.trim());
    const all = [...options.filter((o) => o.first), ...options.filter((o) => !o.first)];
    if (!want) return all;
    const hits = all.filter((o) => bare(`${o.name} ${o.also ?? ""}`).includes(want));
    // A name that begins with what was typed comes first.
    const early = (o: Choice) => bare(o.name).startsWith(want) || bare(o.also ?? "").startsWith(want);
    return [...hits.filter(early), ...hits.filter((o) => !early(o))];
  }, [options, said]);

  const open = () => {
    const { left, top, bottom, width } = button.current!.getBoundingClientRect();
    const [under, over] = [innerHeight - bottom - 18, top - 18];
    const height = Math.min(380, Math.max(under, over));
    setSaid("");
    setAt(Math.max(0, found.indexOf(now!)));
    setSpot({ left, width: Math.max(width, 260), height, top: under >= height || under >= over ? bottom + 6 : top - height - 6 });
  };
  const close = () => {
    setSpot(undefined);
    button.current?.focus();
  };
  const take = (o?: Choice) => {
    if (!o) return;
    close();
    if (o.id !== value) onChange(o.id);
  };

  useEffect(() => {
    if (!spot) return;
    const away = (e: Event) => box.current?.contains(e.target as Node) || button.current?.contains(e.target as Node) || setSpot(undefined);
    const gone = () => setSpot(undefined);
    addEventListener("pointerdown", away);
    addEventListener("scroll", away, true);
    addEventListener("resize", gone);
    return () => {
      removeEventListener("pointerdown", away);
      removeEventListener("scroll", away, true);
      removeEventListener("resize", gone);
    };
  }, [spot]);
  useEffect(() => {
    if (spot) box.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" });
  }, [spot, at, found]);

  return (
    <div className="chooser">
      <button ref={button} type="button" className="chosen" aria-haspopup="listbox" aria-expanded={!!spot} aria-label={`${label}: ${now?.name ?? value}`} onClick={() => (spot ? close() : open())}>
        <bdi>{now?.name ?? value}</bdi>
      </button>
      {spot && (
        <div ref={box} className="choices-list" style={{ ...spot, position: "fixed" }}>
          <input
            autoFocus
            type="text"
            role="combobox"
            aria-label={label}
            aria-expanded
            aria-controls={id}
            aria-activedescendant={found[at] && `${id}-${at}`}
            placeholder={t("Cari", "Search")}
            value={said}
            spellCheck={false}
            onChange={(e) => {
              setSaid(e.target.value);
              setAt(0);
            }}
            onKeyDown={(e) => {
              const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[e.key];
              if (step) setAt(Math.min(found.length - 1, Math.max(0, at + step)));
              else if (e.key === "Enter") take(found[at]);
              else if (e.key === "Escape" || e.key === "Tab") close();
              else return;
              e.preventDefault();
              e.stopPropagation();
            }}
          />
          <ul id={id} role="listbox" aria-label={label}>
            {found.map((o, i) => (
              <li
                key={o.id}
                id={`${id}-${i}`}
                role="option"
                aria-selected={i === at}
                data-now={o.id === value || undefined}
                data-last={(!said && o.first && !found[i + 1]?.first) || undefined}
                onPointerMove={() => i !== at && setAt(i)}
                onClick={() => take(o)}
              >
                <bdi>{o.name}</bdi>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

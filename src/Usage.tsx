import { useEffect, useRef, useState } from "react";
import { call, on, type Part, type Report, type Spend } from "./api";
import type { Joki } from "./App";
import { find, seconds } from "./data";
import { t, tag } from "./i18n";
import { Logo } from "./Logo";


const LOCALE = tag();
const PARTS: [Part, string][] = [["brain", t("AI model")], ["ear", t("Speech to text")], ["voice", t("Suara", "Voice")]];
const whole = new Intl.NumberFormat(LOCALE);
const short = new Intl.NumberFormat(LOCALE, { notation: "compact", maximumFractionDigits: 1 });

/** Dollars. Amounts under one cent still show their figure, instead of becoming zero. */
export function money(n: number) {
  const digits = n === 0 || n >= 0.1 ? 2 : n >= 0.001 ? 3 : 4;
  return new Intl.NumberFormat(LOCALE, { style: "currency", currency: "USD", currencyDisplay: "narrowSymbol", minimumFractionDigits: 2, maximumFractionDigits: digits }).format(n);
}
/** The cost of one row: a question mark if the price is unknown, and approximate if only part of it is known. */
function price(s: Spend, provider: string) {
  // Paid for by the plan the user is signed in with.
  if (s.cost === 0 && !s.unpriced && ["claude-code", "codex"].includes(provider)) return t("Langganan", "Plan");
  if (s.unpriced && s.unpriced >= s.requests - s.failed) return "?";
  return (s.unpriced || s.guessed ? "≈ " : "") + money(s.cost);
}
const minutes = (s: number) => (s < 60 ? `${Math.round(s)} ${t("detik", "sec")}` : `${whole.format(Math.round(s / 60))} ${t("menit", "min")}`);

/** What is billed: tokens, characters, or duration of sound, depending on the part. */
function amount(part: Part, s: Spend) {
  if (part === "ear") return minutes(s.secs);
  if (part === "voice") return `${short.format(s.chars)} ${t("huruf", "characters")}`;
  return `${short.format(s.fresh + s.cached + s.wrote)} ${t("masuk", "in")}, ${short.format(s.out)} ${t("keluar", "out")}`;
}
const modelName = (part: Part, provider: string, model: string) => find(part, provider).models?.find(([id]) => id === model)?.[1] ?? (model || find(part, provider).name);

const SPANS: [string, string][] = [["1", t("Hari ini", "Today")], ["7", t("7 hari", "7 days")], ["30", t("30 hari", "30 days")]];

export function Usage({ joki, goTo }: { joki: Joki; goTo: (run: number) => void }) {
  const [span, setSpan] = useState("7");
  const [data, setData] = useState<Report>();
  const [sure, setSure] = useState(false);
  const wait = useRef(0);

  useEffect(() => {
    const load = () => void call<Report>("usage", { days: Number(span), shift: -new Date().getTimezoneOffset() }).then(setData);
    load();
    // One task can produce dozens of records, so reloading occasionally is enough.
    const off = on("usage", () => {
      clearTimeout(wait.current);
      wait.current = window.setTimeout(load, 400);
    });
    return () => {
      clearTimeout(wait.current);
      off();
    };
  }, [span]);

    if (!data) return <div className="page"><h1>{t("Usage")}</h1></div>;
  const { total, before } = data;
  const input = total.fresh + total.cached + total.wrote;
  const goal = new Map(joki.state.runs.map((r) => [r.id, r.goal]));
  const tasks = data.tasks.filter((x) => goal.has(x.id)).slice(0, 6);
  return (
    <div className="page">
            <h1>{t("Usage")}</h1>
      <section className="spent satin-b">
        <div>
          <strong>{total.unpriced + total.guessed > 0 && <small>≈</small>}{money(total.cost)}</strong>
                    <div className="spans" role="group" aria-label={t("Rentang", "Range")}>
            {SPANS.map(([id, name]) => <button key={id} type="button" aria-pressed={id === span} onClick={() => setSpan(id)}>{name}</button>)}
          </div>
        </div>
        <dl>
                    {before.requests > 0 && <div><dt>{t("Sebelumnya", "Before that")}</dt><dd>{money(before.cost)}</dd></div>}
          <div><dt>{t("Permintaan", "Requests")}</dt><dd>{whole.format(total.requests)}</dd></div>
          <div><dt>{t("Token")}</dt><dd>{short.format(input + total.out)}</dd></div>
          <div><dt>{t("Dari cache", "From cache")}</dt><dd>{input ? `${Math.round((total.cached / input) * 100)}%` : "0%"}</dd></div>
          <div><dt>{t("Dihemat", "Saved")}</dt><dd>{money(Math.max(0, total.saved))}</dd></div>
        </dl>
      </section>
      {!total.requests ? (
        <p className="panel none">{t("Belum ada pemakaian", "Nothing used yet")}</p>
      ) : (
        <>
          <Ribbons data={data} hourly={span === "1"} />
          <section>
            <h2>{t("Models")}</h2>
            <table className="panel bill">
              <thead><tr><th>{t("Model")}</th><th>{t("Permintaan", "Requests")}</th><th>{t("Kepakai", "Used")}</th><th>{t("Biaya", "Cost")}</th></tr></thead>
              <tbody>
                {data.models.map((m) => (
                  <tr key={m.part + m.provider + m.model}>
                    <td><span className="who"><Logo id={m.provider} /><span><b>{modelName(m.part, m.provider, m.model)}</b><small>{PARTS.find(([p]) => p === m.part)![1]}</small></span></span></td>
                    <td>{whole.format(m.requests)}{m.failed > 0 && <small>{whole.format(m.failed)} {t("gagal", "failed")}</small>}</td>
                    <td>{amount(m.part, m)}{m.part === "brain" && m.cached > 0 && <small>{short.format(m.cached)} {t("dari cache", "from cache")}</small>}</td>
                    <td>{price(m, m.provider)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
          {tasks.length > 0 && (
            <section>
              <h2>{t("Task termahal", "Most expensive tasks")}</h2>
              <div className="panel lanes">
                {tasks.map((x) => (
                  <article className="lane costly" key={x.id}>
                    <button className="open" onClick={() => goTo(x.id)}>
                      <strong>{goal.get(x.id)}</strong>
                      <small>{whole.format(x.requests)} {t("permintaan", "requests")}</small>
                      <b>{price(x, "")}</b>
                    </button>
                  </article>
                ))}
              </div>
            </section>
          )}
          <section>
            <h2>{t("Terbaru", "Latest")}</h2>
            <table className="panel bill latest">
              <thead><tr><th>{t("Jam", "Time")}</th><th>{t("Model")}</th><th>{t("Kepakai", "Used")}</th><th>{t("Lama", "Took")}</th><th>{t("Biaya", "Cost")}</th></tr></thead>
              <tbody>
                {data.latest.slice(0, 40).map((r, i) => {
                  const one: Spend = { ...r, cost: r.cost ?? 0, requests: 1, failed: Number(r.failed), unpriced: Number(r.cost == null && !r.failed), guessed: Number(r.guess), wrote: r.wrote + r.wrote_long };
                  return (
                    <tr key={i} data-failed={r.failed || undefined}>
                      <td>{new Date(r.at).toLocaleTimeString(LOCALE, { hour: "2-digit", minute: "2-digit", second: "2-digit" })}</td>
                      <td><span className="who"><Logo id={r.provider} size={16} />{modelName(r.part, r.provider, r.model)}</span></td>
                      <td>{r.failed ? t("Gagal", "Failed") : amount(r.part, one)}</td>
                      <td>{r.took ? seconds(r.took) : ""}</td>
                      <td>{r.failed ? "" : price(one, r.provider)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </section>
          <div className="actions">
            {sure ? (
              <>
                <button className="solid" onClick={() => { setSure(false); void joki.act("clear_usage").then(() => setData({ ...data, total: { ...total, requests: 0, cost: 0, saved: 0, fresh: 0, cached: 0, wrote: 0, out: 0 }, before: { ...before, requests: 0 } })); }}>{t("Hapus semua catatan", "Delete all records")}</button>
                <button onClick={() => setSure(false)}>{t("Batal", "Cancel")}</button>
              </>
            ) : (
              <button onClick={() => setSure(true)}>{t("Hapus catatan", "Delete records")}</button>
            )}
          </div>
        </>
      )}
    </div>
  );
}

/** The nearest round number above it, for the guide lines. */
function ceiling(n: number) {
  if (n <= 0) return 1;
  const step = 10 ** Math.floor(Math.log10(n));
  return [1, 2, 2.5, 5, 10].map((k) => k * step).find((k) => k >= n) ?? n;
}

/** Cost per day or per hour, as ribbons hung side by side. */
function Ribbons({ data, hourly }: { data: Report; hourly: boolean }) {
  const [at, setAt] = useState<number>();
  const { days } = data;
  const sum = (d: Report["days"][number]) => d.brain + d.ear + d.voice;
  const top = ceiling(Math.max(...days.map(sum)));
  const each = (p: Part) => days.reduce((a, d) => a + d[p], 0);
  const shown = PARTS.filter(([p]) => each(p) > 0);
  const name = (slot: number, long = false) => {
    if (hourly) return `${String(((slot % 24) + 24) % 24).padStart(2, "0")}.00`;
    // The day was already calculated in the user's time, so it is read as UTC so it does not shift
    // again.
    return new Date(slot * 86_400_000).toLocaleDateString(LOCALE, { timeZone: "UTC", ...(long ? { weekday: "long", day: "numeric", month: "long" } : days.length > 7 ? { day: "numeric" } : { weekday: "short" }) });
  };
  const every = hourly ? 6 : days.length > 7 ? 5 : 1;
  const d = at === undefined ? undefined : days[at];
  return (
    <section className="panel ribbons">
      <ul className="keys">
        {(shown.length ? shown : PARTS.slice(0, 1)).map(([p, label]) => <li key={p} data-part={p}><i />{label}<b>{money(each(p))}</b></li>)}
      </ul>
      <div className="plot" onPointerLeave={() => setAt(undefined)}>
        {[1, 0.5, 0].map((k) => <span key={k} className="rule" style={{ bottom: `${k * 100}%` }}><small>{money(top * k)}</small></span>)}
        <ol>
          {days.map((d, i) => (
            <li key={d.slot} tabIndex={0} data-on={at === i || undefined} onPointerEnter={() => setAt(i)} onFocus={() => setAt(i)} onBlur={() => setAt(undefined)} aria-label={`${name(d.slot, true)}: ${money(sum(d))}`}>
              <span className="ribbon" style={{ height: `${(sum(d) / top) * 100}%` }}>
                {[...PARTS].reverse().map(([p]) => d[p] > 0 && <i key={p} data-part={p} style={{ flexGrow: (d[p] / sum(d)) * 100 }} />)}
              </span>
              <small>{i % every === (days.length - 1) % every || (hourly && i % every === 0) ? name(d.slot) : ""}</small>
            </li>
          ))}
        </ol>
        {d && (
          <div className="tip" style={{ left: `${((at! + 0.5) / days.length) * 100}%` }} data-side={at! > days.length / 2 ? "left" : "right"}>
            <strong>{money(sum(d))}</strong>
            <span>{name(d.slot, true)}</span>
            {PARTS.map(([p, label]) => d[p] > 0 && <p key={p} data-part={p}><i />{label}<b>{money(d[p])}</b></p>)}
            <span>{whole.format(d.requests)} {t("permintaan", "requests")}, {short.format(d.tokens)} {t("token")}</span>
          </div>
        )}
      </div>
    </section>
  );
}

import { useEffect, useState } from "react";
import { call, type Part, type Release } from "./api";
import type { Joki } from "./App";
import { find, optionsOf } from "./data";
import { t, tag } from "./i18n";
import { Icon } from "./icons";
import { Logo } from "./Logo";
import { AppIcon } from "./parts";

const USED: [Part, string][] = [["ear", t("Speech to text")], ["brain", t("AI model")], ["voice", t("Suara", "Voice")]];
const PART_ICON = { ear: "text", brain: "models", voice: "speaker" } as const;
const day = new Intl.DateTimeFormat(tag("en-GB"), { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

export function About({ joki: { state, save }, attempt }: { joki: Joki; attempt: (go: () => Promise<unknown>) => Promise<void> }) {
  const { settings: s, version, update } = state;
  const [busy, setBusy] = useState(false);
  const [latest, setLatest] = useState(false);
  const [copied, setCopied] = useState(false);
  const [all, setAll] = useState<Release[]>();
  const [lost, setLost] = useState("");

  useEffect(() => {
    call<Release[]>("releases").then(setAll, (e) => setLost(String(e)));
  }, []);

  const go = async (work: () => Promise<unknown>) => {
    setBusy(true);
    await attempt(work);
    setBusy(false);
  };
  return (
    <div className="page rows">
      <h1>{t("About")}</h1>
      <section className="about satin-b">
        <AppIcon look={s.look} size={84} />
        <h2>Joki {version}</h2>
        <p role="status">{update ? t(`Versi ${update} siap dipasang`, `Version ${update} is ready`) : latest ? t("Udah paling baru", "Up to date") : state.system}</p>
        {update ? (
          <button className="pill" disabled={busy} onClick={() => go(() => call("install_update"))}>{busy ? t("Dipasang…", "Installing…") : t("Update")}</button>
        ) : (
          <button className="pill" disabled={busy} onClick={() => go(async () => setLatest(!(await call<string | null>("check_update"))))}>{busy ? t("Ngecek…", "Checking…") : t("Cek update", "Check for updates")}</button>
        )}
      </section>
      <div className="panel">
        <section>
          <h2><Icon name="update" size={20} />{t("Update")}</h2>
          <div className="checks">
            <label><input type="checkbox" checked={s.auto_update} onChange={(e) => save({ auto_update: e.target.checked })} />{t("Otomatis", "Automatic")}</label>
          </div>
        </section>
        {USED.map(([part, name]) => {
          const p = find(part, s[part].provider);
          const o = optionsOf(s, part, p.id);
          const model = o.model || p.model;
          return (
            <section key={part}>
              <h2><Icon name={PART_ICON[part]} size={20} />{name}</h2>
              <p className="using"><Logo id={p.id} /><span>{p.name}</span>{model && <span>{p.models?.find(([id]) => id === model)?.[1] ?? model}</span>}</p>
            </section>
          );
        })}
        <section>
          <h2><Icon name="ask" size={20} />{t("Bantuan", "Help")}</h2>
          <div><div className="actions">
            <button onClick={() => void call("open_page", { page: "home" })}><Logo id="github" size={18} />GitHub</button>
            <button onClick={() => void call("open_page", { page: "issues" })}><Icon name="report" size={18} />{t("Lapor masalah", "Report a problem")}</button>
            <button onClick={async () => { await call("copy_report"); setCopied(true); }}><Icon name={copied ? "done" : "copy"} size={18} />{copied ? t("Tersalin", "Copied") : t("Copy debug report")}</button>
          </div></div>
        </section>
      </div>
      <h2>{t("Yang baru", "What’s new")}</h2>
      {lost ? <p className="soft">{lost}</p> : (
        <ol className="panel versions" aria-busy={!all}>
          {all?.map((r) => {
            const news = s.language !== "id" && r.en.length ? r.en : r.id;
            return (
              <li key={r.version} data-now={r.version === version || undefined}>
                <strong>{r.version}</strong>
                <time dateTime={r.date}>{day.format(new Date(r.date))}</time>
                <ul>{news.map((n) => <li key={n}>{n}</li>)}</ul>
              </li>
            );
          })}
        </ol>
      )}
    </div>
  );
}

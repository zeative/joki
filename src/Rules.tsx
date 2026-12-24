import { t } from "./i18n";
import { Icon } from "./icons";
import { useEffect, useRef, useState } from "react";
import { call } from "./api";
import type { Joki } from "./App";
import { Choose } from "./Choose";
import { keysOf } from "./data";
import { TEXTS } from "./languages";
import { here } from "./os";
import { Field, Pick } from "./parts";

const ASK = [
  ["ask_send", t("Kirim pesan atau email", "Sending messages or email")],
  ["ask_delete", t("Hapus sesuatu", "Deleting things")],
  ["ask_share", t("Share atau upload file", "Sharing or uploading files")],
] as const;

export function Rules({ joki: { state, save, act } }: { joki: Joki }) {
  const { settings: s } = state;
  const [adding, setAdding] = useState("");
  const [sure, setSure] = useState(false);
  return (
    <div className="page rows">
      <h1>{t("Settings")}</h1>
      <div className="panel">
      <section>
        <h2><Icon name="language" size={20} />{t("Bahasa", "Language")}</h2>
        <div><Language joki={{ state, save, act }} /></div>
      </section>
      <section>
        <h2><Icon name="key" size={20} />{t("Shortcut")}</h2>
        <div>
          <Shortcut value={s.shortcut} onChange={(shortcut) => save({ shortcut })} />
          <div className="checks">
            <label><input type="checkbox" checked={s.stay} onChange={(e) => save({ stay: e.target.checked })} />{t("Terus dengerin", "Keep listening")}</label>
          </div>
        </div>
      </section>
      <section>
        <h2><Icon name="muted" size={20} />{t("Mute mic")}</h2>
        <div>
          <Shortcut value={s.mute_shortcut} onChange={(mute_shortcut) => save({ mute_shortcut })} />
        </div>
      </section>
      <section>
        <h2><Icon name="mode" size={20} />{t("Mode")}</h2>
        <div>
          <Modes joki={{ state, save, act }} />
          {s.mode === "full" && (
            <p className="danger" role="alert">{t("Nggak ada konfirmasi, termasuk waktu ngirim, ngehapus, dan bayar.", "No confirmation, even for sending, deleting and paying.")}</p>
          )}
        </div>
      </section>
      {s.mode === "auto" && <section>
        <h2><Icon name="ask" size={20} />{t("Tanya dulu sebelum", "Ask before")}</h2>
        <div className="checks">
          {ASK.map(([id, name]) => (
            <label key={id}><input type="checkbox" checked={s[id]} onChange={(e) => save({ [id]: e.target.checked })} />{name}</label>
          ))}
          <label><input type="checkbox" checked disabled />{t("Bayar, install, dan yang susah di-undo", "Paying, installing, and anything hard to undo")}</label>
        </div>
      </section>}
      <section>
        <h2><Icon name="block" size={20} />{t("Blocked apps")}</h2>
        <div>
          {s.blocked.length > 0 && (
            <ul className="chips">
              {s.blocked.map((b) => (
                <li key={b}>{b}<button aria-label={t(`Hapus ${b}`, `Remove ${b}`)} onClick={() => save({ blocked: s.blocked.filter((x) => x !== b) })}>×</button></li>
              ))}
            </ul>
          )}
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const name = adding.trim();
              if (name && !s.blocked.includes(name)) void save({ blocked: [...s.blocked, name] });
              setAdding("");
            }}
          >
            <input aria-label={t("Nama app atau situs", "App or site name")} placeholder={t("WhatsApp atau tokopedia.com", "WhatsApp or tokopedia.com")} value={adding} onChange={(e) => setAdding(e.target.value)} />
            <button disabled={!adding.trim()}>{t("Tambah", "Add")}</button>
          </form>
        </div>
      </section>
      <section>
        <h2><Icon name="steps" size={20} />{t("Max steps")}</h2>
        <label className="limit">
          <Field type="number" min={1} placeholder={t("Tanpa batas", "No limit")} value={s.max_steps ? String(s.max_steps) : ""} onCommit={(v) => save({ max_steps: Math.max(0, Math.round(Number(v) || 0)) })} />
        </label>
      </section>
      <section>
        <h2><Icon name="history" size={20} />{t("History")}</h2>
        <div>
          <div className="checks">
            <label><input type="checkbox" checked={s.keep_history} onChange={(e) => save({ keep_history: e.target.checked })} />{here(t("Simpan di laptop ini", "Keep on this Mac"), t("Simpan di laptop ini", "Keep on this computer"), t("Simpan di laptop ini", "Keep on this computer"))}</label>
          </div>
          {state.runs.length > 0 && (sure ? (
            <div className="actions">
              <button className="solid" onClick={() => { setSure(false); void act("clear_runs"); }}>{t(`Hapus ${state.runs.length} task`, `Delete ${state.runs.length} task`)}</button>
              <button onClick={() => setSure(false)}>{t("Batal", "Cancel")}</button>
            </div>
          ) : (
            <button onClick={() => setSure(true)}>{t("Hapus history", "Delete history")}</button>
          ))}
        </div>
      </section>
      </div>
    </div>
  );
}

/** How often Joki asks for permission. Full control is red, because there is no confirmation at all. */
export function Modes({ joki: { state, save } }: { joki: Joki }) {
  const { mode } = state.settings;
  return (
    <div className="modes" data-mode={mode}>
      <Pick
        label={t("Mode")}
        options={[["manual", t("Manual")], ["auto", t("Auto")], ["full", t("Full control")]]}
        value={mode}
        onChange={(mode) => save({ mode })}
      />
    </div>
  );
}

/** The display language. The language that is listened for is set separately in Models. */
export function Language({ joki: { state, save } }: { joki: Joki }) {
  return (
    <Choose label={t("Bahasa", "Language")} options={TEXTS} value={state.settings.language} onChange={(language) => save({ language })} />
  );
}

function Shortcut({ value, onChange }: { value: string; onChange: (v: string) => Promise<void> }) {
  const [waiting, setWaiting] = useState(false);
  /** The modifier keys currently held, so the key press is visibly registered. */
  const [held, setHeld] = useState<string[]>([]);
  const [hint, setHint] = useState("");
  const change = useRef(onChange);
  change.current = onChange;

  useEffect(() => {
    if (!waiting) return;
    setHeld([]);
    setHint("");
    // The old shortcut is released first. Otherwise the system takes the key press before it reaches
    // here.
    void call("pause_shortcuts", { paused: true });
    const modsOf = (e: KeyboardEvent) =>
      [e.metaKey && "Super", e.ctrlKey && "Control", e.altKey && "Alt", e.shiftKey && "Shift"].filter((m): m is string => !!m);
    const down = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const mods = modsOf(e);
      setHeld(mods);
      if (/^(Alt|Shift|Control|Meta)/.test(e.code)) return;
      if (e.code === "Escape" && !mods.length) return setWaiting(false);
      // Without a modifier key, the shortcut would hijack ordinary typing.
      if (!mods.some((m) => m !== "Shift") && !/^F\d+$/.test(e.code))
        return setHint(here(
          t("Tambahin Option, Command, atau Control", "Add Option, Command or Control"),
          t("Tambahin Ctrl, Alt, atau Win", "Add Ctrl, Alt or Win"),
          t("Tambahin Ctrl, Alt, atau Super", "Add Ctrl, Alt or Super"),
        ));
      void change.current([...mods, e.code].join("+")).finally(() => setWaiting(false));
    };
    const up = (e: KeyboardEvent) => setHeld(modsOf(e));
    const leave = () => setWaiting(false);
    addEventListener("keydown", down, true);
    addEventListener("keyup", up, true);
    addEventListener("blur", leave);
    return () => {
      removeEventListener("keydown", down, true);
      removeEventListener("keyup", up, true);
      removeEventListener("blur", leave);
      void call("pause_shortcuts", { paused: false });
    };
  }, [waiting]);

  const keys = (s: string[]) => s.map((k) => <kbd key={k}>{k}</kbd>);
  if (!waiting)
    return <p className="keys">{keys(keysOf(value))}<button onClick={() => setWaiting(true)}>{t("Ganti", "Change")}</button></p>;
  return (
    <p className="keys" role="status">
      <span className="record">{held.length ? keys(keysOf(held.join("+"))) : hint || t("Tekan shortcut baru", "Press a new shortcut")}</span>
      <button onClick={() => setWaiting(false)}>{t("Batal", "Cancel")}</button>
    </p>
  );
}

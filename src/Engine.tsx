import { t } from "./i18n";
import { useEffect, useState } from "react";
import { call, type Options, type Part, type State, type Weights } from "./api";
import type { Joki } from "./App";
import { Choose } from "./Choose";
import { find, missing, optionsOf, PARTS, PROVIDERS, type Provider } from "./data";
import { Logo } from "./Logo";
import { mine, nameOf, useHearing } from "./languages";
import { here } from "./os";
import { Field } from "./parts";

type Setup = Record<Part, string>;
const PRESETS: [string, Setup][] = [
  [t("Full local", "Fully local"), { ear: here("whisper", "system", "system"), brain: "ollama", voice: "system" }],
  [t("Satu API key", "One API key"), { ear: "system", brain: "anthropic", voice: "system" }],
  [t("Fastest"), { ear: "elevenlabs", brain: "cerebras", voice: "elevenlabs" }],
];

export function Engine({ joki }: { joki: Joki }) {
  const { state, save } = joki;
  const { settings } = state;
  const [part, setPart] = useState<Part>("brain");
  const [viewed, setViewed] = useState(settings.brain.provider);
  useLogins();
  const use = (setup: Partial<Setup>, fastest = false) =>
    save(Object.fromEntries(Object.entries(setup).map(([p, provider]) => {
      const part = p as Part;
      const { fast } = find(part, provider);
      const options = { ...settings[part].options };
      if (fastest && fast) options[provider] = { ...optionsOf(settings, part, provider), model: fast.model };
      return [part, { provider, options }];
    })));

  const row = (p: Provider) => (
    <button key={p.id} aria-pressed={p.id === viewed} onClick={() => setViewed(p.id)}>
      <Logo id={p.mark ?? p.id} />
      <span>{p.name}</span>
      <small>{p.id === settings[part].provider ? t("Dipakai", "In use") : standing(state, part, p)}</small>
    </button>
  );

  return (
    <div className="page models">
      <h1>{t("Models")}</h1>
      <div className="lineup" role="tablist" aria-label={t("Bagian", "Parts")}>
        {PARTS.map(({ id, name }) => {
          const p = find(id, settings[id].provider);
          const lack = missing(state, id, p.id);
          return (
            <button key={id} role="tab" aria-selected={id === part} onClick={() => { setPart(id); setViewed(p.id); }}>
              <span>{name}</span>
              <strong>{id === "voice" && !settings.speak ? t("Off") : p.name}</strong>
              <Logo id={p.mark ?? p.id} size={24} />
              {lack && <span className="lack">{lack}</span>}
            </button>
          );
        })}
      </div>
      <div className="engine panel" role="tabpanel" data-off={part === "voice" && !settings.speak || undefined}>
        <nav aria-label="Provider">
          {part === "voice" && (
            <label className="switch">{t("Joki ngomong", "Joki talks")}
              <input type="checkbox" role="switch" checked={settings.speak} onChange={(e) => save({ speak: e.target.checked })} />
            </label>
          )}
          {part === "brain" && <h2>{t("Tanpa API key", "No API key")}</h2>}
          {PROVIDERS[part].filter((p) => p.where === "login").map(row)}
          <h2>{t("Local")}</h2>
          {PROVIDERS[part].filter((p) => p.where === "laptop").map(row)}
          <h2>{t("Cloud")}</h2>
          {PROVIDERS[part].filter((p) => p.where === "internet").map(row)}
        </nav>
        <Detail key={part + viewed} joki={joki} part={part} p={find(part, viewed)} onUse={() => use({ [part]: viewed })} />
      </div>
      <footer className="panel">
        <h2>{t("Preset")}</h2>
        <div className="presets">
          {PRESETS.map(([name, setup]) => (
            <button key={name} onClick={() => { void use(setup, setup === PRESETS[2][1]); setViewed(setup[part]); }}>{name}</button>
          ))}
        </div>
      </footer>
    </div>
  );
}

/** Whether it can be used right away, or what has to be done first. One word, so the list stays a list. */
export function standing(state: State, part: Part, p: Provider) {
  const lack = missing(state, part, p.id);
  if (p.where === "login") return { signed_in: t("Ready"), signed_out: t("Login"), missing: t("Install"), unknown: "" }[state.logins[p.id]?.state ?? "unknown"];
  return p.needsKey && !lack ? t("Ready") : p.live ? t("Realtime") : "";
}

/** Looks again when the page opens, and when the user comes back from signing in. */
export function useLogins() {
  useEffect(() => {
    const go = () => void call("find_logins");
    go();
    window.addEventListener("focus", go);
    return () => window.removeEventListener("focus", go);
  }, []);
}

/** Without `onUse`, this provider is considered already selected. */
export function Detail({ joki, part, p, onUse }: { joki: Joki; part: Part; p: Provider; onUse?: () => void }) {
  const { state, save, act } = joki;
  const { settings } = state;
  const options = optionsOf(settings, part, p.id);
  const used = settings[part].provider === p.id;
  const lack = missing(state, part, p.id);
  const hasKey = state.keys.includes(`${part}.${p.id}`);
  const online = p.id !== "system";
  const login = p.where === "login";
  const heard = useHearing(part === "ear" ? p.id : "", options.model, settings.locale);
  const [test, setTest] = useState<{ busy?: boolean; ok?: boolean; text: string }>({ text: "" });

  const set = async (patch: Partial<Options>) => {
    const mine = { ...settings[part], options: { ...settings[part].options, [p.id]: { ...options, ...patch } } };
    await save({ [part]: mine });
    // The key is tied to the server address, so the status can change.
    if ("url" in patch) await act("get_state");
  };
  const run = async () => {
    setTest({ busy: true, text: part === "ear" ? t("Coba ngomong sesuatu…", "Say something…") : t("Testing…") });
    try {
      setTest({ ok: true, text: await call<string>("test_engine", { part, provider: p.id }) });
    } catch (e) {
      setTest({ ok: false, text: String(e) });
    }
  };

  return (
    <div className="detail">
      <h3><Logo id={p.mark ?? p.id} size={26} />{p.name}</h3>
      {p.about && <p>{p.about}</p>}
      {p.url !== undefined && (
        <label>{t("Server URL")}
          <Field value={options.url} placeholder={p.url || "https://"} onCommit={(url) => set({ url })} spellCheck={false} />
        </label>
      )}
      {(p.needsKey || p.id === "custom") && (
        <Key key={String(hasKey)} saved={hasKey} vault={state.vault} optional={!p.needsKey} onSave={(key) => act("set_key", { part, provider: p.id, key })} />
      )}
      {part === "brain" && !(login && lack) && (
        <Model part={part} p={p} value={options.model} ready={login ? !lack && !!state.logins[p.id] : (!p.needsKey || hasKey) && !(p.url === "" && !options.url)} onChange={(model) => set({ model })} at={options.url + hasKey} />
      )}
      {part !== "brain" && online && p.id !== "piper" && p.id !== "whisper" && (
        <label>{t("Model")}
          {p.models ? (
            <select value={options.model || p.model} onChange={(e) => set({ model: e.target.value })}>
              {p.models.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
            </select>
          ) : (
            <Field value={options.model} placeholder={p.model ?? t("Model ID")} onCommit={(model) => set({ model })} spellCheck={false} />
          )}
        </label>
      )}
      {p.fast && !(login && lack) && ((options.model || p.model) === p.fast.model ? (
        null
      ) : (
        <button onClick={() => set({ model: p.fast!.model })}>{t("Fastest")}: {p.fast.name}</button>
      ))}
      {part === "voice" && (p.id === "system" ? (
        <SystemVoice value={options.voice || p.voice || ""} onChange={(voice) => set({ voice })} />
      ) : p.id === "elevenlabs" && hasKey ? (
        <AccountVoice value={options.voice || p.voice!} onChange={(voice) => set({ voice })} />
      ) : (
        <label>{t("Voice")}<Field value={options.voice} placeholder={p.voice ?? t("Voice ID")} onCommit={(voice) => set({ voice })} spellCheck={false} /></label>
      ))}
      {part === "ear" && (
        <div className="group">{t("Bahasa", "Language")}
          <Choose label={t("Bahasa", "Language")} options={heard} value={settings.locale} onChange={(locale) => save({ locale })} />
        </div>
      )}
      {/* Below the language, because that decides which models there are. */}
      {part === "ear" && p.id === "system" && state.hearing && <Offline weights={state.hearing} act={act} />}
      {part === "voice" && (
        <label>{t("Kecepatan", "Speed")}
          <input type="range" min="0.7" max="1.5" step="0.1" value={settings.speed} onChange={(e) => save({ speed: Number(e.target.value) })} />
        </label>
      )}
      <div className="actions">
        {login && lack ? (
          <button className="solid" onClick={() => act("sign_in", { provider: p.id })}>{standing(state, part, p)}</button>
        ) : onUse && <button className="solid" disabled={used} onClick={onUse}>{used ? t("Dipakai", "In use") : t(`Pakai ${p.name}`, `Use ${p.name}`)}</button>}
        {!(login && lack) && (
          <button disabled={!!lack || test.busy} onClick={run}>
            {part === "voice" ? t("Play sample") : part === "ear" ? t("Test mic") : t("Test connection")}
          </button>
        )}
      </div>
      <p className="result" role="status" data-ok={test.ok}>{test.text}</p>
    </div>
  );
}

const size = (bytes: number) => (bytes < 1e9 ? `${Math.round(bytes / 1e6)} MB` : `${(bytes / 1e9).toFixed(1)} GB`);

const PACE = { quick: t("Cepat", "Fast"), fair: t("Sedang", "Medium"), slow: t("Lambat", "Slow") };

/** The speech models that can run on this computer. Nothing is downloaded before the user picks one. */
function Offline({ weights: { offers, used, coming, problem }, act }: { weights: Weights; act: Joki["act"] }) {
  if (!offers.length) return <p className="lack">{t("Bahasa ini belum bisa didengerin offline.", "This language can't be heard offline yet.")}</p>;
  return (
    <div className="offers">
      <table>
        <thead><tr><th scope="col">{t("Model")}</th><th scope="col">{t("Ukuran", "Size")}</th><th scope="col">{t("Akurasi", "Accuracy")}</th><th scope="col">{t("Kecepatan", "Speed")}</th><td /></tr></thead>
        <tbody>
          {offers.map((o) => {
            const here = coming?.[0] === o.id ? coming[1] : null;
            return (
              <tr key={o.id} data-used={o.id === used || undefined}>
                <th scope="row">{o.name}</th>
                <td>{size(o.bytes)}</td>
                <td>{o.right}%</td>
                <td>{PACE[o.pace]}</td>
                <td>
                  {here !== null ? (
                    <><progress value={here} max={o.bytes} aria-label={o.name} /><button className="link" onClick={() => act("stop_fetching")}>{t("Stop")}</button></>
                  ) : o.ready ? (
                    <>
                      {o.id === used ? <span>{t("Dipakai", "In use")}</span> : <button onClick={() => act("use_hearing", { id: o.id })}>{t("Pakai", "Use")}</button>}
                      <button className="link" onClick={() => act("drop_hearing", { id: o.id })}>{t("Hapus", "Delete")}</button>
                    </>
                  ) : (
                    <button disabled={!!coming} onClick={() => act("fetch_hearing", { id: o.id })}>{t("Download")}</button>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {problem && <p className="lack">{problem}</p>}
    </div>
  );
}

function Key({ saved, vault, optional, onSave }: { saved: boolean; vault: string; optional: boolean; onSave: (key: string | null) => Promise<void> }) {
  const [draft, setDraft] = useState("");
  if (saved)
    return (
      <div className="group">API key
        <p>{t(`Tersimpan di ${vault}.`, `Saved in ${vault}.`)} <button className="link" onClick={() => onSave(null)}>{t("Hapus", "Delete")}</button></p>
      </div>
    );
  return (
    <form className="key" onSubmit={(e) => { e.preventDefault(); void onSave(draft); }}>
      <label>{optional ? t("API key (opsional)", "API key (optional)") : "API key"}
        <input type="password" value={draft} placeholder={t("Paste di sini", "Paste here")} autoComplete="off" onChange={(e) => setDraft(e.target.value)} />
      </label>
      <button disabled={!draft.trim()}>{t("Simpan", "Save")}</button>
    </form>
  );
}

function Model(props: { part: Part; p: Provider; value: string; ready: boolean; at: string; onChange: (m: string) => void }) {
  const { part, p, ready, at } = props;
  const [list, setList] = useState<string[]>();
  const [problem, setProblem] = useState("");
  const [round, setRound] = useState(0);
  const value = props.value || p.model || "";

  useEffect(() => {
    if (!ready) return;
    let gone = false;
    setProblem("");
    call<string[]>("models", { part, provider: p.id }).then(
      (l) => !gone && setList(p.where === "login" ? l : [...l].sort()),
      (e) => !gone && setProblem(String(e)),
    );
    return () => { gone = true; };
  }, [part, p.id, ready, at, round]);

  return (
    <label>{t("Model")}
      {list?.length ? (
        <select value={value} onChange={(e) => props.onChange(e.target.value)}>
          {p.where === "login" && !p.model ? <option value="">{t("Default")}</option> : !value && <option value="">{t("Pilih model", "Choose a model")}</option>}
          {value && !list.includes(value) && <option>{value}</option>}
          {list.map((m) => <option key={m} value={m}>{p.models?.find(([id]) => id === m)?.[1] ?? m}</option>)}
        </select>
      ) : (
        <Field value={props.value} placeholder={p.model || (p.where === "login" ? t("Default") : t("Model ID"))} onCommit={props.onChange} spellCheck={false} />
      )}
      {problem && <span className="lack">{problem} <button type="button" className="link" onClick={() => setRound(round + 1)}>{t("Cek lagi", "Try again")}</button></span>}
    </label>
  );
}

/** The voices in the ElevenLabs account, including self-made ones. */
function AccountVoice({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [voices, setVoices] = useState<[string, string][]>();
  const [problem, setProblem] = useState("");
  useEffect(() => {
    call<[string, string][]>("voices", { provider: "elevenlabs" }).then(setVoices, (e) => setProblem(String(e)));
  }, []);
  if (problem)
    return (
      <label>{t("Voice ID")}
        <Field value={value} placeholder={t("Voice ID")} onCommit={onChange} spellCheck={false} />
        <span className="lack">{problem} </span>
      </label>
    );
  return (
    <label>{t("Voice")}
      <select value={value} disabled={!voices} onChange={(e) => onChange(e.target.value)}>
        {!voices?.some(([id]) => id === value) && <option value={value}>{voices ? t("Default") : t("Loading…")}</option>}
        {voices?.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
      </select>
    </label>
  );
}

function SystemVoice({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [voices, setVoices] = useState<[string, string][]>([]);
  useEffect(() => void call<[string, string][]>("system_voices").then(setVoices), []);
  // The languages of the user first, then the others by name.
  const groups = [...new Set(voices.map(([, l]) => nameOf(l)))].sort((a, b) => Number(mine(b)) - Number(mine(a)) || a.localeCompare(b, "en"));
  const known = voices.some(([v]) => v === value);
  return (
    <label>{t("Voice")}
      <select value={value} onChange={(e) => onChange(e.target.value)}>
        {!known && <option value={value}>{value || t("Default")}{value && voices.length ? t(" (belum di-download)", " (not downloaded)") : ""}</option>}
        {groups.map((g) => <optgroup key={g} label={g}>{voices.filter(([, l]) => nameOf(l) === g).map(([v, l]) => <option key={v + l} value={v}>{v}</option>)}</optgroup>)}
      </select>
    </label>
  );
}

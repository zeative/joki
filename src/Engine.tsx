import { useEffect, useState } from "react";
import { call, type Options, type Part, type Settings } from "./api";
import type { Joki } from "./App";
import { find, missing, optionsOf, PARTS, PROVIDERS, type Provider } from "./data";
import { Field, Pick } from "./parts";

type Setup = Record<Part, string>;
const PRESETS: [string, Setup][] = [
  ["Semua di laptop", { ear: "whisper", brain: "ollama", voice: "system" }],
  ["Cukup satu API key", { ear: "system", brain: "anthropic", voice: "system" }],
  ["Paling kenceng", { ear: "elevenlabs", brain: "cerebras", voice: "elevenlabs" }],
];

function leaving(s: Settings): string[] {
  const what: Record<Part, string> = {
    ear: "Rekaman suara kamu",
    brain: "Isi jendela aktif, kadang plus fotonya,",
    voice: "Teks jawaban Joki",
  };
  const lines = PARTS.flatMap(({ id }) => {
    const p = find(id, s[id].provider);
    return p.where === "internet" ? [`${what[id]} dikirim ke ${p.id === "custom" ? "server kamu" : p.name}.`] : [];
  });
  if (s.ear.provider === "system") lines.unshift("Suara kamu bisa diproses di server Apple, tergantung bahasanya.");
  return lines;
}

export function Engine({ joki }: { joki: Joki }) {
  const { state, save } = joki;
  const { settings } = state;
  const [part, setPart] = useState<Part>("brain");
  const [viewed, setViewed] = useState(settings.brain.provider);
  const out = leaving(settings);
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
      {p.name}
      <small>{p.id === settings[part].provider ? "Dipakai" : p.needsKey && !missing(state, part, p.id) ? "Siap" : p.live ? "Realtime" : ""}</small>
    </button>
  );

  return (
    <div className="page mesin">
      <h1>Mesin</h1>
      <div className="lineup" role="tablist" aria-label="Bagian Joki">
        {PARTS.map(({ id, name }) => {
          const p = find(id, settings[id].provider);
          const lack = missing(state, id, p.id);
          return (
            <button key={id} role="tab" aria-selected={id === part} onClick={() => { setPart(id); setViewed(p.id); }}>
              <span>{name}</span>
              <strong>{p.name}</strong>
              <span className={lack ? "lack" : ""}>{lack ?? (p.where === "laptop" ? "Di laptop" : "Lewat internet")}</span>
              {id !== part && <em>Ganti {name.toLowerCase()}</em>}
            </button>
          );
        })}
      </div>
      <div className="engine panel" role="tabpanel">
        <nav aria-label="Pilihan provider">
          <h2>Di laptop</h2>
          {PROVIDERS[part].filter((p) => p.where === "laptop").map(row)}
          <h2>Lewat internet</h2>
          {PROVIDERS[part].filter((p) => p.where === "internet").map(row)}
        </nav>
        <Detail key={part + viewed} joki={joki} part={part} p={find(part, viewed)} onUse={() => use({ [part]: viewed })} />
      </div>
      <footer className="panel">
        <div>
          <h2>Yang keluar dari laptop</h2>
          <p>{out.length ? out.join(" ") : "Nggak ada. Semuanya jalan di laptop ini."}</p>
        </div>
        <div className="presets">
          {PRESETS.map(([name, setup]) => (
            <button key={name} onClick={() => { void use(setup, name === "Paling kenceng"); setViewed(setup[part]); }}>{name}</button>
          ))}
        </div>
      </footer>
    </div>
  );
}

/** Tanpa `onUse`, provider ini dianggap sudah dipilih. */
export function Detail({ joki, part, p, onUse }: { joki: Joki; part: Part; p: Provider; onUse?: () => void }) {
  const { state, save, act } = joki;
  const { settings } = state;
  const options = optionsOf(settings, part, p.id);
  const used = settings[part].provider === p.id;
  const lack = missing(state, part, p.id);
  const hasKey = state.keys.includes(`${part}.${p.id}`);
  const online = p.id !== "system";
  const [test, setTest] = useState<{ busy?: boolean; ok?: boolean; text: string }>({ text: "" });

  const set = async (patch: Partial<Options>) => {
    const mine = { ...settings[part], options: { ...settings[part].options, [p.id]: { ...options, ...patch } } };
    await save({ [part]: mine });
    // Key terikat ke alamat server, jadi statusnya bisa berubah.
    if ("url" in patch) await act("get_state");
  };
  const run = async () => {
    setTest({ busy: true, text: part === "ear" ? "Coba ngomong sesuatu…" : "Lagi dites…" });
    try {
      setTest({ ok: true, text: await call<string>("test_engine", { part, provider: p.id }) });
    } catch (e) {
      setTest({ ok: false, text: String(e) });
    }
  };

  return (
    <div className="detail">
      <h3>{p.name}</h3>
      <p>{p.about}</p>
      {p.url !== undefined && (
        <label>Alamat server
          <Field value={options.url} placeholder={p.url || "https://"} onCommit={(url) => set({ url })} spellCheck={false} />
        </label>
      )}
      {(p.needsKey || p.id === "custom") && (
        <Key key={String(hasKey)} saved={hasKey} optional={!p.needsKey} onSave={(key) => act("set_key", { part, provider: p.id, key })} />
      )}
      {part === "brain" && (
        <Model part={part} p={p} value={options.model} ready={(!p.needsKey || hasKey) && !(p.url === "" && !options.url)} onChange={(model) => set({ model })} at={options.url + hasKey} />
      )}
      {part !== "brain" && online && p.id !== "piper" && p.id !== "whisper" && (
        <label>Model
          {p.models ? (
            <select value={options.model || p.model} onChange={(e) => set({ model: e.target.value })}>
              {p.models.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
            </select>
          ) : (
            <Field value={options.model} placeholder={p.model ?? "Nama model"} onCommit={(model) => set({ model })} spellCheck={false} />
          )}
        </label>
      )}
      {p.fast && ((options.model || p.model) === p.fast.model ? (
        <p className="fastest">Ini model paling kenceng dari {p.name}.</p>
      ) : (
        <button onClick={() => set({ model: p.fast!.model })}>Pakai yang paling kenceng, {p.fast.name}</button>
      ))}
      {part === "voice" && (p.id === "system" ? (
        <SystemVoice value={options.voice || p.voice!} onChange={(voice) => set({ voice })} />
      ) : p.id === "elevenlabs" && hasKey ? (
        <AccountVoice value={options.voice || p.voice!} onChange={(voice) => set({ voice })} />
      ) : (
        <label>Suara<Field value={options.voice} placeholder={p.voice ?? "Nama suara"} onCommit={(voice) => set({ voice })} spellCheck={false} /></label>
      ))}
      {part === "ear" && (
        <div className="group">Bahasa
          <Pick
            label="Bahasa"
            options={[["id-ID", "Indonesia"], ["en-US", "Inggris"], ...(p.id === "system" || p.id === "deepgram" ? [] : [["auto", "Campur"] as [string, string]])]}
            value={settings.locale}
            onChange={(locale) => save({ locale })}
          />
        </div>
      )}
      {part === "voice" && (
        <label>Kecepatan ngomong
          <input type="range" min="0.7" max="1.5" step="0.1" value={settings.speed} onChange={(e) => save({ speed: Number(e.target.value) })} />
        </label>
      )}
      <div className="actions">
        {onUse && <button className="solid" disabled={used} onClick={onUse}>{used ? "Lagi dipakai" : `Pakai ${p.name}`}</button>}
        <button disabled={!!lack || test.busy} onClick={run}>
          {part === "voice" ? "Dengerin contoh" : part === "ear" ? "Tes ngomong" : "Tes koneksi"}
        </button>
      </div>
      <p className="result" role="status" data-ok={test.ok}>{test.text}</p>
    </div>
  );
}

function Key({ saved, optional, onSave }: { saved: boolean; optional: boolean; onSave: (key: string | null) => Promise<void> }) {
  const [draft, setDraft] = useState("");
  if (saved)
    return (
      <div className="group">API key
        <p>Tersimpan di Keychain. <button className="link" onClick={() => onSave(null)}>Hapus</button></p>
      </div>
    );
  return (
    <form className="key" onSubmit={(e) => { e.preventDefault(); void onSave(draft); }}>
      <label>{optional ? "API key, kalau ada" : "API key"}
        <input type="password" value={draft} placeholder="Tempel di sini" autoComplete="off" onChange={(e) => setDraft(e.target.value)} />
      </label>
      <button disabled={!draft.trim()}>Simpan</button>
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
      (l) => !gone && setList([...l].sort()),
      (e) => !gone && setProblem(String(e)),
    );
    return () => { gone = true; };
  }, [part, p.id, ready, at, round]);

  return (
    <label>Model
      {list?.length ? (
        <select value={value} onChange={(e) => props.onChange(e.target.value)}>
          {!value && <option value="">Pilih model</option>}
          {value && !list.includes(value) && <option>{value}</option>}
          {list.map((m) => <option key={m}>{m}</option>)}
        </select>
      ) : (
        <Field value={props.value} placeholder={p.model || "Nama model"} onCommit={props.onChange} spellCheck={false} />
      )}
      {problem && <span className="lack">{problem} <button type="button" className="link" onClick={() => setRound(round + 1)}>Cek lagi</button></span>}
    </label>
  );
}

/** Suara yang ada di akun ElevenLabs, termasuk buatan sendiri. */
function AccountVoice({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [voices, setVoices] = useState<[string, string][]>();
  const [problem, setProblem] = useState("");
  useEffect(() => {
    call<[string, string][]>("voices", { provider: "elevenlabs" }).then(setVoices, (e) => setProblem(String(e)));
  }, []);
  if (problem)
    return (
      <label>ID suara
        <Field value={value} placeholder="Tempel ID suara" onCommit={onChange} spellCheck={false} />
        <span className="lack">{problem} Daftar suaranya nggak bisa diambil, jadi isi ID-nya.</span>
      </label>
    );
  return (
    <label>Suara
      <select value={value} disabled={!voices} onChange={(e) => onChange(e.target.value)}>
        {!voices?.some(([id]) => id === value) && <option value={value}>{voices ? "Bawaan" : "Ngambil daftar suara…"}</option>}
        {voices?.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
      </select>
    </label>
  );
}

function SystemVoice({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [voices, setVoices] = useState<[string, string][]>([]);
  useEffect(() => void call<[string, string][]>("system_voices").then(setVoices), []);
  const group = (lang: string) => voices.filter(([, l]) => l.startsWith(lang)).map(([v]) => <option key={v}>{v}</option>);
  const known = voices.some(([v]) => v === value);
  return (
    <label>Suara
      <select value={value} onChange={(e) => onChange(e.target.value)}>
        {!known && <option value={value}>{value}{voices.length ? " (belum di-download)" : ""}</option>}
        <optgroup label="Indonesia">{group("id")}</optgroup>
        <optgroup label="Inggris">{group("en")}</optgroup>
      </select>
    </label>
  );
}

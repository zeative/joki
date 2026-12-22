import { useState } from "react";
import type { Joki } from "./App";
import { keysOf } from "./data";
import { Field } from "./parts";

const ASK = [
  ["ask_send", "Ngirim pesan atau email"],
  ["ask_delete", "Ngehapus sesuatu"],
  ["ask_share", "Berbagi atau upload file"],
] as const;

export function Rules({ joki: { state, save, act } }: { joki: Joki }) {
  const { settings: s } = state;
  const [adding, setAdding] = useState("");
  const [sure, setSure] = useState(false);
  return (
    <div className="page rows">
      <h1>Aturan</h1>
      <div className="panel">
      <section>
        <h2>Panggil Joki</h2>
        <div>
          <Shortcut value={s.shortcut} onChange={(shortcut) => save({ shortcut })} />
          <div className="checks">
            <label><input type="checkbox" checked={s.stay} onChange={(e) => save({ stay: e.target.checked })} />Terus dengerin sampai kututup</label>
          </div>
          <p className="soft">Mikrofonnya nyala terus sampai kamu bilang “udahan”, klik ✕ di island, atau tekan shortcut-nya lagi. Kalau dimatiin, Joki dengerin satu perintah per panggilan.</p>
        </div>
      </section>
      <section>
        <h2>Bisukan mikrofon</h2>
        <div>
          <Shortcut value={s.mute_shortcut} onChange={(mute_shortcut) => save({ mute_shortcut })} />
          <p className="soft">Mikrofonnya beneran mati, tapi obrolannya tetap kebuka. Bisa juga lewat ikon mikrofon di island.</p>
        </div>
      </section>
      <section>
        <h2>Tanya dulu sebelum</h2>
        <div className="checks">
          {ASK.map(([id, name]) => (
            <label key={id}><input type="checkbox" checked={s[id]} onChange={(e) => save({ [id]: e.target.checked })} />{name}</label>
          ))}
          <label><input type="checkbox" checked disabled />Bayar, install, dan hal lain yang susah dibatalin</label>
        </div>
      </section>
      <section>
        <h2>Nggak boleh disentuh</h2>
        <div>
          {s.blocked.length > 0 && (
            <ul className="chips">
              {s.blocked.map((b) => (
                <li key={b}>{b}<button aria-label={`Hapus ${b} dari daftar`} onClick={() => save({ blocked: s.blocked.filter((x) => x !== b) })}>×</button></li>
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
            <input aria-label="Nama app atau situs" placeholder="WhatsApp atau tokopedia.com" value={adding} onChange={(e) => setAdding(e.target.value)} />
            <button disabled={!adding.trim()}>Tambah</button>
          </form>
          <p className="soft">Selalu diblokir: {state.always_blocked.join(", ")}.</p>
        </div>
      </section>
      <section>
        <h2>Berhenti sendiri setelah</h2>
        <label className="limit">
          <Field type="number" min={1} max={200} value={String(s.max_steps)} onCommit={(v) => save({ max_steps: Math.round(Number(v)) })} />langkah
        </label>
      </section>
      <section>
        <h2>Riwayat</h2>
        <div>
          <div className="checks">
            <label><input type="checkbox" checked={s.keep_history} onChange={(e) => save({ keep_history: e.target.checked })} />Simpan riwayat tugas di laptop ini</label>
          </div>
          <p className="soft">Isinya termasuk teks yang diketik Joki.</p>
          {state.runs.length > 0 && (sure ? (
            <div className="actions">
              <button className="solid" onClick={() => { setSure(false); void act("clear_runs"); }}>Hapus {state.runs.length} tugas</button>
              <button onClick={() => setSure(false)}>Batal</button>
            </div>
          ) : (
            <button onClick={() => setSure(true)}>Hapus riwayat</button>
          ))}
        </div>
      </section>
      </div>
    </div>
  );
}

function Shortcut({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [waiting, setWaiting] = useState(false);
  if (!waiting)
    return (
      <p className="keys">{keysOf(value).map((k) => <kbd key={k}>{k}</kbd>)}<button onClick={() => setWaiting(true)}>Ganti</button></p>
    );
  return (
    <p className="keys">
      <button
        autoFocus
        className="record"
        onBlur={() => setWaiting(false)}
        onKeyDown={(e) => {
          e.preventDefault();
          if (/^(Alt|Shift|Control|Meta)/.test(e.code)) return;
          if (e.code === "Escape") return setWaiting(false);
          const mods = [e.metaKey && "Super", e.ctrlKey && "Control", e.altKey && "Alt", e.shiftKey && "Shift"].filter(Boolean);
          // Tanpa tombol pengubah, shortcut-nya bakal ngerebut ketikan biasa.
          if (!mods.some((m) => m !== "Shift") && !/^F\d+$/.test(e.code)) return;
          setWaiting(false);
          onChange([...mods, e.code].join("+"));
        }}
      >
        Tekan kombinasi baru, misalnya Option Space
      </button>
    </p>
  );
}

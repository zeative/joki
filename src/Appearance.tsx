import { useState } from "react";
import type { Look } from "./api";
import type { Joki } from "./App";
import { COLORS, PATTERNS } from "./data";
import { attachedTo, FLOATING, Island } from "./Island";
import { Pick, Silk } from "./parts";

const nothing = () => {};
type Dress = { look: Look; onChange: (l: Look) => void };

export const Colors = ({ look, onChange }: Dress) => (
  <div className="swatches">
    {COLORS.map(({ name, ...c }) => (
      <button key={name} aria-label={name} title={name} aria-pressed={c.a === look.a} onClick={() => onChange({ ...look, ...c })}>
        <Silk look={{ ...look, ...c }} size={44} />
      </button>
    ))}
  </div>
);

export const Patterns = ({ look, onChange }: Dress) => (
  <div className="swatches">
    {PATTERNS.map(([pattern, name]) => (
      <button key={pattern} aria-pressed={pattern === look.pattern} onClick={() => onChange({ ...look, pattern })}>
        <Silk look={{ ...look, pattern }} size={44} />{name}
      </button>
    ))}
  </div>
);

export function Appearance({ joki: { state, save } }: { joki: Joki }) {
  const { settings: s } = state;
  const { look } = s;
  const [asking, setAsking] = useState(true);
  return (
    <div className="page rows">
      <h1>Seragam</h1>
      <div className="preview satin-b" aria-label="Contoh island">
        <Island
          look={look}
          big={s.big_island}
          shape={s.float_island ? FLOATING : attachedTo(0, 0)}
          elapsed={0}
          status={asking
            ? { phase: "confirm", text: "Klik “Kirim” di Mail", note: "ini bakal ngirim sesuatu", setup: false }
            : { phase: "idle", text: "", note: "", setup: false }}
          onAnswer={() => setAsking(false)}
          onTalk={() => setAsking(true)}
          onOpen={() => setAsking(true)}
          onStop={nothing}
          onRetry={nothing}
        />
      </div>
      <div className="panel">
      <section>
        <h2>Warna seragam</h2>
        <Colors look={look} onChange={(look) => save({ look })} />
      </section>
      <section>
        <h2>Pola</h2>
        <Patterns look={look} onChange={(look) => save({ look })} />
      </section>
      <section>
        <h2>Posisi island</h2>
        <div><Pick label="Posisi island" options={[["nempel", "Nempel di atas"], ["melayang", "Melayang"]]} value={s.float_island ? "melayang" : "nempel"} onChange={(v) => save({ float_island: v === "melayang" })} /></div>
      </section>
      <section>
        <h2>Ukuran island</h2>
        <div><Pick label="Ukuran island" options={[["pas", "Pas"], ["besar", "Besar"]]} value={s.big_island ? "besar" : "pas"} onChange={(v) => save({ big_island: v === "besar" })} /></div>
      </section>
      <section>
        <h2>Gerakan kursor</h2>
        <div>
          <Pick label="Gerakan kursor" options={[["slow", "Pelan"], ["normal", "Seimbang"], ["fast", "Langsung"]]} value={s.pace} onChange={(pace) => save({ pace })} />
          <p className="soft">Pelan enak buat belajar, karena tiap langkahnya kelihatan.</p>
        </div>
      </section>
      <section>
        <h2>Bunyi</h2>
        <div className="checks">
          <label><input type="checkbox" checked={s.sounds} onChange={(e) => save({ sounds: e.target.checked })} />Bunyi derap waktu mulai, nanya, dan beres</label>
        </div>
      </section>
      </div>
    </div>
  );
}

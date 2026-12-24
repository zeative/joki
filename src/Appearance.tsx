import { t } from "./i18n";
import { Icon } from "./icons";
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
      <h1>{t("Theme")}</h1>
      <div className="preview satin-b" aria-label={t("Preview island", "Island preview")}>
        <Island
          look={look}
          big={s.big_island}
          shape={s.float_island ? FLOATING : attachedTo(0, 0)}
          status={asking
            ? { phase: "confirm", text: t("Klik “Send” di Mail", "Click “Send” in Mail"), note: t("ini bakal ngirim sesuatu", "this will send something"), setup: false }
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
        <h2><Icon name="color" size={20} />{t("Warna", "Color")}</h2>
        <Colors look={look} onChange={(look) => save({ look })} />
      </section>
      <section>
        <h2><Icon name="pattern" size={20} />{t("Pola", "Pattern")}</h2>
        <Patterns look={look} onChange={(look) => save({ look })} />
      </section>
      <section>
        <h2><Icon name="position" size={20} />{t("Posisi island", "Island position")}</h2>
        <div><Pick label={t("Posisi island", "Island position")} options={[["nempel", t("Nempel di atas", "Attached")], ["melayang", t("Floating")]]} value={s.float_island ? "melayang" : "nempel"} onChange={(v) => save({ float_island: v === "melayang" })} /></div>
      </section>
      <section>
        <h2><Icon name="size" size={20} />{t("Ukuran island", "Island size")}</h2>
        <div><Pick label={t("Ukuran island", "Island size")} options={[["pas", t("Normal")], ["besar", t("Besar", "Large")]]} value={s.big_island ? "besar" : "pas"} onChange={(v) => save({ big_island: v === "besar" })} /></div>
      </section>
      <section>
        <h2><Icon name="cursor" size={20} />{t("Cursor speed")}</h2>
        <div>
          <Pick label={t("Cursor speed")} options={[["slow", t("Pelan", "Slow")], ["normal", t("Normal")], ["fast", t("Instan", "Instant")]]} value={s.pace} onChange={(pace) => save({ pace })} />
        </div>
      </section>
      <section>
        <h2><Icon name="speaker" size={20} />{t("Sound")}</h2>
        <div className="checks">
          <label><input type="checkbox" checked={s.sounds} onChange={(e) => save({ sounds: e.target.checked })} />{t("Sound effects")}</label>
        </div>
      </section>
      </div>
    </div>
  );
}

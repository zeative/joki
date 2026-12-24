import { useState } from "react";
import { DOWNLOADS, type System } from "./downloads";
import { t } from "./i18n";
import { RELEASES } from "./links";
import type { Visitor } from "./visitor";

const pick = (w?: { en: string; id: string }) => w && t(w.id, w.en);
const facts = ({ needs, size }: (typeof DOWNLOADS)[System]) => [pick(needs), size?.replace(" ", "\u00a0")].filter(Boolean).join(", ");
const ready = (s: System) => DOWNLOADS[s].url !== null;
const SYSTEMS = Object.keys(DOWNLOADS) as System[];
/** What Joki runs on today. */
export const needs = SYSTEMS.filter(ready).map((s) => pick(DOWNLOADS[s].needs)).join(". ");
/** "Windows and Linux", but only what is still being built. */
const names = SYSTEMS.filter((s) => !ready(s)).map((s) => DOWNLOADS[s].name);
const building = t(names.join(" dan "), names.join(" and "));
export const soon = building && (names.length > 1 ? t(`Versi ${building} lagi dibikin.`, `${building} are being built.`) : t(`Versi ${building} lagi dibikin.`, `${building} is being built.`));

/** Shown when the download starts: the steps that macOS asks for come next. */
const guide = () => setTimeout(() => document.getElementById("install")?.scrollIntoView({ behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" }), 700);

const Button = ({ system }: { system: System }) => {
  const { url, name } = DOWNLOADS[system];
  const label = system === "mac" ? "Mac" : name;
  return <a className="pill get" href={url!} onClick={guide}>{t(`Download buat ${label}`, `Download for ${label}`)}</a>;
};

/** What this visitor can do right now. */
export function Get({ visitor = "mac" }: { visitor?: Visitor }) {
  const mac = DOWNLOADS.mac;
  const system: System = visitor === "phone" || visitor === "intel" ? "mac" : visitor;
  if (visitor === "phone") return <div className="offer"><Share /><p>{t("Joki jalan di Mac, Windows, dan Linux.", "Joki runs on Mac, Windows and Linux.")}</p></div>;
  if (!ready(system)) {
    const { name } = DOWNLOADS[system];
    return (
      <div className="offer">
        <a className="pill get" href={RELEASES}>{t(`Pantau versi ${name}`, `Follow the ${name} version`)}</a>
        <p>{t("Lagi dibikin.", "Being built.")}<br /><a href={mac.url!}>{t("Download buat Mac", "Download for Mac")}</a></p>
      </div>
    );
  }
  return (
    <div className="offer">
      <Button system={system} />
      {visitor === "intel"
        ? <p>{t("Kayaknya ini Mac Intel. Di Mac, Joki cuma jalan di Apple silicon.", "This looks like an Intel Mac. On a Mac, Joki only runs on Apple silicon.")}</p>
        : <p>{pick(DOWNLOADS[system].needs)?.split(", ").map((line) => <span key={line}>{line}</span>)}</p>}
    </div>
  );
}

/** On a phone nothing can be installed, so the page goes to the computer instead. */
function Share() {
  const [copied, setCopied] = useState(false);
  const send = async () => {
    const url = location.origin + location.pathname;
    try {
      if (navigator.share) return await navigator.share({ title: "Joki", url });
      await navigator.clipboard.writeText(url);
      setCopied(true);
    } catch {
      // Closing the share sheet is not a problem.
    }
  };
  return <button className="pill get" onClick={send}><span role="status">{copied ? t("Link-nya udah di-copy", "Link copied") : t("Kirim ke komputermu", "Send to your computer")}</span></button>;
}

/** Every system, and where it stands. */
export const Systems = () => (
  <ul className="systems">
    {SYSTEMS.map((s) => {
      const { name, url } = DOWNLOADS[s];
      return (
        <li key={s}>
          <h3>{name}</h3>
          <p>{url ? facts(DOWNLOADS[s]) : t("Lagi dibikin", "Being built")}</p>
          {url && <a className="pill get" href={url} onClick={guide}>Download<span className="unseen"> {name}</span></a>}
        </li>
      );
    })}
  </ul>
);

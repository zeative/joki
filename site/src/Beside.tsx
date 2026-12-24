import { useEffect, useState, type ReactNode } from "react";
import { needs, soon } from "./Get";
import { t } from "./i18n";
import { around } from "./sentence";
import { LICENSE, SKYDIVE } from "./links";

/** The free holiday trial of Skydive ends on January 2, 2027, at 10 a.m. in California. After that the page stops mentioning it. */
const TRIAL = Date.UTC(2027, 0, 2, 18);

/** Joki next to OpenAI Skydive: a label sewn into the clothes, that says what each of them is made of. Only facts that OpenAI publishes itself, checked on the day below. */
export function Beside() {
  const [trial, setTrial] = useState(true);
  useEffect(() => setTrial(Date.now() < TRIAL), []);
  const rows: [what: string, joki: ReactNode, skydive: ReactNode][] = [
    [t("Kode", "Source"), <a href={LICENSE}>{t("Terbuka, Apache\u00a02.0", "Open, Apache\u00a02.0")}</a>, t("Tertutup", "Closed")],
    [
      t("Harga", "Price"),
      t("Gratis. Pakai Claude Code, Codex, atau OpenCode yang udah kamu punya, API key sendiri, atau model lokal.", "Free. Use the Claude Code, Codex or OpenCode you already have, your own API key, or a local model."),
      <>
        {t("Bagian dari ChatGPT Pro dan Business Premium.", "Part of ChatGPT Pro and Business Premium.")}
        {trial && <> {t("Plus dan Business Standard bisa nyoba 60 menit seminggu, sampai 2 Januari.", "Plus and Business Standard can try 60 minutes a week until January 2.")}</>}
      </>,
    ],
    ["AI", t("Pilihanmu", "Your choice"), "OpenAI"],
    [
      t("Waktu", "Time"),
      t("Nggak dibatasi Joki", "No limit from Joki"),
      t("5 sampai 25 jam seminggu di kecepatan Default, tergantung paketnya, dibagi sama Codex. Bisa nambah pakai kredit.", "5 to 25 hours a week at Default speed, depending on the plan, shared with Codex. More with credits."),
    ],
    [t("Jalan di", "Runs on"), [needs, soon].filter(Boolean).join(". "), t("macOS 26 dan Windows 10 ke atas", "macOS 26 and Windows 10, or later")],
  ];
  const [page, docs, help] = SKYDIVE;
  return (
    <section className="band night beside">
      <div className="wide">
        <h2>{t("Disandingin sama OpenAI Skydive.", "Next to OpenAI Skydive.")}</h2>
        <div className="care">
          <table>
            <thead><tr><td /><th scope="col">Joki</th><th scope="col">Skydive</th></tr></thead>
            <tbody>{rows.map(([what, joki, skydive]) => <tr key={what}><th scope="row">{what}</th><td>{joki}</td><td>{skydive}</td></tr>)}</tbody>
          </table>
        </div>
        <p className="facts">
          {around(
            t("Keduanya belum pernah diadu. Dicek 24 Desember 2026 di {0}, {1} dan {2}.", "The two have never raced. Checked on December 24, 2026, in {0}, {1} and {2}."),
            <a href={page}>{t("pengumuman", "the announcement")}</a>,
            <a href={docs}>{t("dokumentasi", "the docs")}</a>,
            <a href={help}>{t("halaman bantuan OpenAI", "the help pages of OpenAI")}</a>,
          )}
        </p>
      </div>
    </section>
  );
}

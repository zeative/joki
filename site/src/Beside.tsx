import { useEffect, useState, type ReactNode } from "react";
import { needs, soon } from "./Get";
import { t } from "./i18n";
import { around } from "./sentence";
import { FREEFALL, LICENSE, SKYDIVE } from "./links";
import { Race } from "./Race";

/** The free holiday trial of Skydive ends on January 2, 2027, at 10 a.m. in California. After that the page stops mentioning it. */
const TRIAL = Date.UTC(2027, 0, 2, 18);

/** Joki next to OpenAI Skydive and Freefall: a race, and a label sewn into the clothes that says what each of them is made of. Only facts that they publish themselves, checked on the day below. */
export function Beside() {
  const [trial, setTrial] = useState(true);
  useEffect(() => setTrial(Date.now() < TRIAL), []);
  const rows: [what: string, joki: ReactNode, skydive: ReactNode, freefall: ReactNode][] = [
    [t("Kode", "Source"), <a href={LICENSE}>{t("Terbuka, Apache\u00a02.0", "Open, Apache\u00a02.0")}</a>, t("Tertutup", "Closed"), t("Terbuka, MIT", "Open, MIT")],
    [
      t("Harga", "Price"),
      t("Gratis. Pakai Claude Code, Codex, atau OpenCode yang udah kamu punya, API key sendiri, atau model lokal.", "Free. Use the Claude Code, Codex or OpenCode you already have, your own API key, or a local model."),
      <>
        {t("Bagian dari ChatGPT Pro dan Business Premium.", "Part of ChatGPT Pro and Business Premium.")}
        {trial && <> {t("Plus dan Business Standard bisa nyoba 60 menit seminggu, sampai 2 Januari.", "Plus and Business Standard can try 60 minutes a week until January 2.")}</>}
      </>,
      t("Gratis. Pakai langganan ChatGPT-mu, API key sendiri, atau model lokal.", "Free. Use your ChatGPT plan, your own API key, or a local model."),
    ],
    ["AI", t("Pilihanmu", "Your choice"), "OpenAI", t("Pilihanmu", "Your choice")],
    [
      t("Waktu", "Time"),
      t("Nggak dibatasi Joki", "No limit from Joki"),
      t("5 sampai 25 jam seminggu di kecepatan Default, tergantung paketnya, dibagi sama Codex. Bisa nambah pakai kredit.", "5 to 25 hours a week at Default speed, depending on the plan, shared with Codex. More with credits."),
      t("Nggak dibatasi Freefall", "No limit from Freefall"),
    ],
    [
      t("Mouse-mu", "Your mouse"),
      t("Dipakai bareng. Kalau kamu gerakin, Joki nunggu.", "Shared. When you move it, Joki waits."),
      t("Dipakai bareng. Kalau kamu gerakin, kamu yang pegang.", "Shared. When you move it, you take over."),
      t("Di Mac bebas kamu pakai, karena dia kerja di belakang.", "Free for you on a Mac, because it works in the background."),
    ],
    [t("Jalan di", "Runs on"), [needs, soon].filter(Boolean).join(". "), t("macOS 26 dan Windows 10 ke atas", "macOS 26 and Windows 10, or later"), t("macOS 14 ke atas. Windows dan Linux masih pratinjau", "macOS 14 or later. Windows and Linux are a preview")],
  ];
  const [page, docs, help] = SKYDIVE;
  return (
    <section className="band night beside">
      <div className="wide">
        <h2>{t("Joki lawan Skydive lawan Freefall.", "Joki vs Skydive vs Freefall.")}</h2>
        <Race />
        <div className="care">
          <table>
            <thead><tr><td /><th scope="col">Joki</th><th scope="col">Skydive</th><th scope="col">Freefall</th></tr></thead>
            <tbody>{rows.map(([what, joki, skydive, freefall]) => <tr key={what}><th scope="row">{what}</th><td>{joki}</td><td>{skydive}</td><td>{freefall}</td></tr>)}</tbody>
          </table>
        </div>
        <p className="facts">
          {around(
            t("Joki belum pernah diadu sama Skydive. Dicek 25 Desember 2026 di {0}, {1}, {2} dan {3}.", "Joki has never raced Skydive. Checked on December 25, 2026, in {0}, {1}, {2} and {3}."),
            <a href={page}>{t("pengumuman", "the announcement")}</a>,
            <a href={docs}>{t("dokumentasi", "the docs")}</a>,
            <a href={help}>{t("halaman bantuan OpenAI", "the help pages of OpenAI")}</a>,
            <a href={FREEFALL}>{t("repo Freefall", "the repository of Freefall")}</a>,
          )}
        </p>
      </div>
    </section>
  );
}

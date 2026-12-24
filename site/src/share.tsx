import "@fontsource-variable/gabarito";
import { createRoot } from "react-dom/client";
import { COLORS } from "../../src/data";
import { Mark, Weave } from "../../src/parts";
import "../../src/style.css";
import { t } from "./i18n";
import { asRun, RUNS } from "./runs";
import { lines } from "./sentence";
import "./site.css";

/** 1200 x 630, photographed by `site/tools/share.mjs`. Not part of the published page. */
const LOOK = { ...COLORS[0], pattern: "garis" as const };
const [run] = RUNS;

createRoot(document.getElementById("root")!).render(
  <div className="app site share">
    <div className="band blue wall" />
    <span className="lockup"><Mark look={{ ...LOOK, a: LOOK.b, b: LOOK.a }} size={84} />Joki</span>
    <h1>{lines(t("Ngomong aja.\nJoki yang\nngerjain.", "Talk.\nJoki does\nthe clicking."))}</h1>
    <p className="what">{t("Alternatif open source", "The open source alternative")}<br />{t("buat OpenAI Skydive", "to OpenAI Skydive")}</p>
    <div className="film"><div className="glass"><img src={run.film!.still} alt="" /></div></div>
    <div className="loom"><div className="threads"><div className="cover woven"><Weave run={asRun(run)} /></div></div></div>
    <div className="paper"><p>“{run.said[2].text}”</p></div>
  </div>,
);

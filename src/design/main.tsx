import "@fontsource-variable/gabarito";
import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import { App } from "../App";
import { call, connect } from "../api";
import { Pick } from "../parts";
import "../style.css";
import { demo, startOver } from "./demo";
import "./design.css";
import { Stage } from "./Stage";

connect(demo);
document.documentElement.classList.add("design");

function Design() {
  const [view, setView] = useState<"app" | "awal">("app");
  const [notch, setNotch] = useState<"notch" | "tanpa">("notch");
  const [round, setRound] = useState(0);
  return (
    <div className="design">
      <div className="controls">
        <Pick
          label="Layar"
          options={[["app", "App"], ["awal", "Pertama kali buka"]]}
          value={view}
          onChange={(v) => {
            startOver(v === "awal");
            setView(v);
            setRound(round + 1);
          }}
        />
      </div>
      <div className="frame"><div className="lights" aria-hidden><i /><i /><i /></div><App key={round} /></div>
      <div className="controls">
        <button className="solid" onClick={() => call("toggle")}>Tekan Option Space</button>
        <Pick label="Jenis layar" options={[["notch", "Mac dengan notch"], ["tanpa", "Tanpa notch"]]} value={notch} onChange={setNotch} />
      </div>
      <Stage notch={notch === "notch"} />
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<StrictMode><Design /></StrictMode>);

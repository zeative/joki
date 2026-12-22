import { useState } from "react";
import { call } from "./api";
import type { Joki } from "./App";
import { ACCESS } from "./data";

export function Access({ joki: { state, act } }: { joki: Joki }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="page rows access">
      <h1>Izin</h1>
      <div className="panel">
      {ACCESS.map(({ id, name }) => (
        <section key={id}>
          <h2>{name}</h2>
          {state.access[id] ? <strong>Aktif</strong> : <button onClick={() => act("request_access", { kind: id })}>Izinkan</button>}
        </section>
      ))}
      <section>
        <h2>Laporan masalah</h2>
        <button onClick={async () => { await call("copy_report"); setCopied(true); }}>{copied ? "Tersalin" : "Salin"}</button>
      </section>
      </div>
    </div>
  );
}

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
      {ACCESS.map(({ id, name, why }) => (
        <section key={id}>
          <div><h2>{name}</h2><p>{why}</p></div>
          {state.access[id] ? <strong>Aktif</strong> : <button onClick={() => act("request_access", { kind: id })}>Kasih izin</button>}
        </section>
      ))}
      <section>
        <div><h2>Ada yang nggak beres?</h2><p>Salin catatan teknis buat dikirim ke pembuat Joki. Isi perintah dan API key nggak ikut.</p></div>
        <button onClick={async () => { await call("copy_report"); setCopied(true); }}>{copied ? "Udah disalin" : "Salin laporan"}</button>
      </section>
      </div>
      <p className="soft">Kalau statusnya belum berubah setelah diizinkan, tutup Joki lewat menu bar, terus buka lagi.</p>
    </div>
  );
}

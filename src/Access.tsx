import type { Joki } from "./App";
import { ACCESS } from "./data";

export function Access({ joki: { state, act } }: { joki: Joki }) {
  return (
    <div className="page rows access">
      <h1>Izin</h1>
      {ACCESS.map(({ id, name, why }) => (
        <section key={id}>
          <div><h2>{name}</h2><p>{why}</p></div>
          {state.access[id] ? <strong>Aktif</strong> : <button onClick={() => act("request_access", { kind: id })}>Kasih izin</button>}
        </section>
      ))}
      <p className="soft">Kalau statusnya belum berubah setelah diizinkan, tutup Joki lewat menu bar, terus buka lagi.</p>
    </div>
  );
}

import { t } from "./i18n";
import { Icon } from "./icons";
import type { Joki } from "./App";
import { accessHere } from "./data";

export function Access({ joki: { state, act } }: { joki: Joki }) {
  return (
    <div className="page rows access">
      <h1>Permissions</h1>
      {state.limits.map((l) => <p key={l} className="problem">{l}</p>)}
      <div className="panel">
      {accessHere(state).map(({ id, name, icon }) => (
        <section key={id}>
          <h2><Icon name={icon} size={20} />{name}</h2>
          {state.access[id] ? <strong>{t("Aktif", "On")}</strong> : <button onClick={() => act("request_access", { kind: id })}>{t("Izinkan", "Allow")}</button>}
        </section>
      ))}
      </div>
    </div>
  );
}

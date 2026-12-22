import { useCallback, useEffect, useState, type CSSProperties } from "react";
import { call, IDLE, on, type Run, type Settings, type State, type Status } from "./api";
import { missingAccess } from "./data";
import { Access } from "./Access";
import { Appearance } from "./Appearance";
import { Engine } from "./Engine";
import { Onboarding } from "./Onboarding";
import { Mark } from "./parts";
import { Rules } from "./Rules";
import { Tasks } from "./Tasks";

export type Page = "tugas" | "mesin" | "aturan" | "tampilan" | "izin";
const PAGES: [Page, string][] = [
  ["tugas", "Tugas"],
  ["mesin", "Mesin"],
  ["aturan", "Aturan"],
  ["tampilan", "Tampilan"],
  ["izin", "Izin"],
];

export type Joki = {
  state: State;
  /** Simpan sebagian pengaturan. Balik ke semula kalau ditolak. */
  save: (patch: Partial<Settings>) => Promise<void>;
  /** Jalankan perintah, tampilkan kalau gagal, lalu muat ulang. */
  act: (command: string, args?: Record<string, unknown>) => Promise<void>;
};

export function App() {
  const [page, setPage] = useState<Page>("tugas");
  const [state, setState] = useState<State>();
  const [status, setStatus] = useState<Status>(IDLE);
  const [live, setLive] = useState<Run>();
  const [problem, setProblem] = useState("");
  const [updating, setUpdating] = useState(false);

  const refresh = useCallback(async () => {
    const s = await call<State>("get_state");
    setState(s);
    if (s.status) setStatus(s.status);
  }, []);

  useEffect(() => {
    void refresh();
    // Izin diubah di System Settings, jadi dicek lagi begitu user balik ke sini.
    window.addEventListener("focus", refresh);
    const offs = [
      on<Status>("status", setStatus),
      on<string>("update", (update) => setState((s) => s && { ...s, update })),
      on<Run>("run", (run) => {
        setLive(run);
        if (run.outcome !== "running")
          setState((s) => s && s.settings.keep_history ? { ...s, runs: [run, ...s.runs.filter((r) => r.id !== run.id)] } : s);
      }),
    ];
    return () => {
      window.removeEventListener("focus", refresh);
      offs.forEach((off) => off());
    };
  }, [refresh]);

  if (!state) return null;

  const attempt = async (go: () => Promise<unknown>) => {
    setProblem("");
    try {
      await go();
    } catch (e) {
      setProblem(String(e));
      await refresh();
    }
  };
  const joki: Joki = {
    state,
    save: (patch) => {
      const settings = { ...state.settings, ...patch };
      setState({ ...state, settings });
      return attempt(() => call("save_settings", { settings }));
    },
    act: (command, args) =>
      attempt(async () => {
        await call(command, args);
        await refresh();
      }),
  };

  const { look } = state.settings;
  const dress = { "--a": look.a, "--b": look.b, "--ink": look.ink } as CSSProperties;
  if (!state.settings.onboarded)
    return (
      <div className="app first" style={dress}>
        <Onboarding joki={joki} status={status} problem={problem} onAccess={(access) => setState((s) => s && { ...s, access })} />
      </div>
    );
  const needs = missingAccess(state).length;
  return (
    <div className="app" style={dress}>
      <aside data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region><Mark look={look} size={34} /><strong>Joki</strong></div>
        <nav aria-label="Halaman">
          {PAGES.map(([id, name]) => (
            <button key={id} aria-current={id === page ? "page" : undefined} onClick={() => setPage(id)}>
              {name}
              {id === "izin" && needs > 0 && <small>{needs} belum</small>}
            </button>
          ))}
        </nav>
        {state.update ? (
          <div className="update">
            <p>Versi {state.update} udah ada.</p>
            <button
              className="solid"
              disabled={updating}
              onClick={async () => {
                setUpdating(true);
                await attempt(() => call("install_update"));
                setUpdating(false);
              }}
            >
              {updating ? "Lagi dipasang…" : "Pasang sekarang"}
            </button>
          </div>
        ) : (
          <p className="version">Versi {state.version}</p>
        )}
      </aside>
      <main>
        <div className="drag" data-tauri-drag-region />
        {problem && (
          <p className="problem" role="alert">{problem}<button onClick={() => setProblem("")}>Tutup</button></p>
        )}
        {page === "tugas" && <Tasks joki={joki} status={status} live={live} goTo={setPage} />}
        {page === "mesin" && <Engine joki={joki} />}
        {page === "aturan" && <Rules joki={joki} />}
        {page === "tampilan" && <Appearance joki={joki} />}
        {page === "izin" && <Access joki={joki} />}
      </main>
    </div>
  );
}

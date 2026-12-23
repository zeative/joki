import { speak, t } from "./i18n";
import { useCallback, useEffect, useState, type CSSProperties } from "react";
import { call, IDLE, on, type Mic, type Run, type Settings, type State, type Status } from "./api";
import { COLORS, missingAccess } from "./data";
import { About } from "./About";
import { Access } from "./Access";
import { Appearance } from "./Appearance";
import { Engine } from "./Engine";
import { History } from "./History";
import { Home } from "./Home";
import { Icon, type IconName } from "./icons";
import { Learn } from "./Learn";
import { Onboarding } from "./Onboarding";
import { AppIcon } from "./parts";
import { fabric, paint } from "./icon";
import { Usage } from "./Usage";
import { Modes, Rules } from "./Rules";

export type Page = "beranda" | "riwayat" | "belajar" | "pakai" | "mesin" | "aturan" | "seragam" | "izin" | "tentang";
const PAGES: [Page, string, IconName][] = [
  ["beranda", "Home", "beranda"],
    ["riwayat", "History", "riwayat"],
  ["belajar", "Learn", "belajar"],
    ["pakai", "Usage", "pakai"],
  ["mesin", "Models", "mesin"],
  ["aturan", "Settings", "aturan"],
  ["seragam", "Theme", "seragam"],
  ["izin", "Permissions", "izin"],
];

export type Joki = {
  state: State;
  /** Saves part of the settings. Reverts to the original if rejected. */
  save: (patch: Partial<Settings>) => Promise<void>;
  /** Runs a command, shows it if it fails, then reloads. */
  act: (command: string, args?: Record<string, unknown>) => Promise<void>;
};

export function App() {
  const [page, setPage] = useState<Page>("beranda");
  const [state, setState] = useState<State>();
  const [status, setStatus] = useState<Status>(IDLE);
  const [live, setLive] = useState<Run>();
  const [mic, setMic] = useState<Mic>("off");
  /** The task that is opened directly in History. */
  const [picked, setPicked] = useState<number>();
  const [problem, setProblem] = useState("");

  const refresh = useCallback(async () => {
    const s = await call<State>("get_state");
    setState(s);
    speak(s.settings.language);
    if (s.status) setStatus(s.status);
    setMic(s.mic);
  }, []);

  useEffect(() => {
    void refresh();
    // Permissions are changed in System Settings, so they are checked again as soon as the user
    // returns here.
    window.addEventListener("focus", refresh);
    const offs = [
      on<Status>("status", setStatus),
      on<Mic>("mic", setMic),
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

  // Joki knows the contents of its own window from here, not through Accessibility.
  useEffect(() => {
    const t = setTimeout(() => void call("own_view", { text: document.body.innerText.slice(0, 12000) }), 250);
    return () => clearTimeout(t);
  });

    // The Dock icon follows the uniform colour.
  const [a, b] = [state?.settings.look.a, state?.settings.look.b];
  useEffect(() => {
    if (!a || !b) return;
    const usual = a === COLORS[0].a && b === COLORS[0].b;
    void (usual ? Promise.resolve("") : fabric().then((img) => paint(512, { a, b, ink: "", pattern: "garis" }, img).toDataURL("image/png").split(",")[1]))
      .then((png) => call("dress_icon", { png }));
  }, [a, b]);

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
      return attempt(async () => {
        await call("save_settings", { settings });
        speak(settings.language);
      });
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
      <div className="app" style={dress}>
        <Onboarding joki={joki} status={status} problem={problem} onAccess={(access) => setState((s) => s && { ...s, access })} />
      </div>
    );
  const needs = missingAccess(state).length;
  const goTo = (to: Page, run?: number) => {
    setPicked(run);
    setPage(to);
  };
  return (
    <div className="app" style={dress}>
      <div className="deck">
        <header data-tauri-drag-region>
          <AppIcon look={look} size={44} />
          <strong>Joki</strong>
          <Modes joki={joki} />
        </header>
        <nav className="rail" aria-label={t("Halaman", "Pages")}>
          {PAGES.map(([id, name, icon]) => (
            <button key={id} aria-current={id === page ? "page" : undefined} onClick={() => goTo(id)}>
              <Icon name={icon} />
              {name}
              {id === "izin" && needs > 0 && <i aria-label={`${needs} permission`}>{needs}</i>}
            </button>
          ))}
          <button className={state.update ? "new" : undefined} aria-current={page === "tentang" ? "page" : undefined} onClick={() => goTo("tentang")}>
            <Icon name="pita" />
            {state.update ? "Update" : "About"}
          </button>
        </nav>
        <main>
          {problem && (
            <p className="problem" role="alert">{problem}<button onClick={() => setProblem("")}>{t("Tutup", "Close")}</button></p>
          )}
          {page === "beranda" && <Home joki={joki} status={status} mic={mic} live={live} goTo={goTo} />}
                    {page === "riwayat" && <History key={picked} joki={joki} first={picked} />}
          {page === "belajar" && <Learn joki={joki} />}
                    {page === "pakai" && <Usage joki={joki} goTo={(run) => goTo("riwayat", run)} />}
          {page === "mesin" && <Engine joki={joki} />}
          {page === "aturan" && <Rules joki={joki} />}
          {page === "seragam" && <Appearance joki={joki} />}
          {page === "izin" && <Access joki={joki} />}
          {page === "tentang" && <About joki={joki} attempt={attempt} />}
        </main>
      </div>
    </div>
  );
}

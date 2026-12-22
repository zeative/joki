import { useEffect, useRef, useState } from "react";
import { call, IDLE, on, type Look, type Mic, type Settings, type State, type Status } from "./api";
import { COLORS } from "./data";
import { speak } from "./i18n";

export type Shell = { code: string; out: string; over: boolean; at: number };

/** Semua yang dibutuhkan island, dari kejadian yang dikirim mesin. */
export function useIsland() {
  const [status, setStatus] = useState<Status>(IDLE);
  const [look, setLook] = useState<Look>({ ...COLORS[0], pattern: "garis" });
  const [big, setBig] = useState(false);
  const [floating, setFloating] = useState(false);
  const [heard, setHeard] = useState("");
  /** Tugas panjang: bagian ke berapa, dari berapa. */
  const [part, setPart] = useState<[number, number]>();
  const [mic, setMic] = useState<Mic>("off");
  /** Kode yang lagi jalan dan keluarannya. */
  const [shell, setShell] = useState<Shell>();
  const last = useRef(IDLE);

  useEffect(() => {
    const dress = (s: Settings) => {
      speak(s.language);
      setLook(s.look);
      setBig(s.big_island);
      setFloating(s.float_island);
    };
    void call<State>("get_state").then((s) => {
      dress(s.settings);
      setMic(s.mic);
      if (s.status) setStatus((last.current = s.status));
    });
    const offs = [
      on<Settings>("settings", dress),
      on<number>("level", (l) => document.documentElement.style.setProperty("--level", String(l))),
      on<string>("heard", setHeard),
      on<[number, string[]]>("plan", ([done, items]) => setPart(items.length ? [Math.min(done + 1, items.length), items.length] : undefined)),
      on<Mic>("mic", setMic),
      on<string>("code", (code) => setShell({ code, out: "", over: false, at: Date.now() })),
      on<string>("output", (out) => setShell((s) => s && { ...s, out })),
      on<null>("ran", () => setShell((s) => s && { ...s, over: true })),
      on<Status>("status", (s) => {
        const before = last.current;
        if (s.phase !== before.phase) setHeard("");
        if (!["working", "confirm", "ask"].includes(s.phase)) {
          setPart(undefined);
          setShell(undefined);
        }
        last.current = s;
        setStatus(s);
      }),
    ];
    return () => offs.forEach((off) => off());
  }, []);

  const { phase } = status;
  useEffect(() => {
    // Hasilnya ditunjukin sebentar, terus island-nya mengecil lagi.
    if (phase === "ready") {
      const t = setTimeout(() => setStatus((s) => (s === last.current ? { ...s, text: "" } : s)), 3500);
      return () => clearTimeout(t);
    }
    if (phase === "done" || phase === "error") {
      const t = setTimeout(() => setStatus((s) => (s === last.current ? IDLE : s)), phase === "done" ? 6000 : 15000);
      return () => clearTimeout(t);
    }
  }, [phase, status]);
  // Yang selesainya sekejap tetap sempat kebaca.
  useEffect(() => {
    if (!shell?.over) return;
    const t = setTimeout(() => setShell((s) => (s === shell ? undefined : s)), Math.max(900, 2200 - (Date.now() - shell.at)));
    return () => clearTimeout(t);
  }, [shell]);
  useEffect(() => {
    if (!heard) return;
    const t = setTimeout(() => setHeard(""), 4000);
    return () => clearTimeout(t);
  }, [heard]);

  return {
    status, look, big, floating, heard, mic, part, shell,
    onMute: () => void call("toggle_mute"),
    onTalk: () => void call("toggle"),
    onStop: () => void call("stop"),
    onRetry: () => void call("retry"),
    onOpen: () => void call("open_app"),
    onAnswer: (yes: boolean) => void call("confirm", { yes }),
  };
}

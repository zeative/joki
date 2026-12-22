import { useEffect, useRef, useState } from "react";
import { call, IDLE, on, type Look, type Mic, type Settings, type State, type Status } from "./api";
import { COLORS } from "./data";
import { speak } from "./i18n";

/** Semua yang dibutuhkan island, dari kejadian yang dikirim mesin. */
export function useIsland() {
  const [status, setStatus] = useState<Status>(IDLE);
  const [look, setLook] = useState<Look>({ ...COLORS[0], pattern: "garis" });
  const [big, setBig] = useState(false);
  const [floating, setFloating] = useState(false);
  const [previous, setPrevious] = useState<string>();
  const [elapsed, setElapsed] = useState(0);
  const [heard, setHeard] = useState("");
  const [mic, setMic] = useState<Mic>("off");
  const last = useRef(IDLE);
  const begun = useRef(0);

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
      on<Mic>("mic", setMic),
      on<Status>("status", (s) => {
        const before = last.current;
        const fresh = before.phase !== "working" && before.phase !== "confirm";
        if (s.phase === "working" && fresh) {
          begun.current = performance.now();
          setPrevious(undefined);
          setElapsed(0);
        } else if (s.phase === "working" && before.text !== s.text) {
          setPrevious(before.text);
        }
        if (s.phase !== before.phase) setHeard("");
        last.current = s;
        setStatus(s);
      }),
    ];
    return () => offs.forEach((off) => off());
  }, []);

  const { phase } = status;
  useEffect(() => {
    if (phase === "working") {
      const t = setInterval(() => setElapsed(performance.now() - begun.current), 500);
      return () => clearInterval(t);
    }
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
  useEffect(() => {
    if (!heard) return;
    const t = setTimeout(() => setHeard(""), 4000);
    return () => clearTimeout(t);
  }, [heard]);

  return {
    status, look, big, floating, previous, elapsed, heard, mic,
    onMute: () => void call("toggle_mute"),
    onTalk: () => void call("toggle"),
    onStop: () => void call("stop"),
    onRetry: () => void call("retry"),
    onOpen: () => void call("open_app"),
    onAnswer: (yes: boolean) => void call("confirm", { yes }),
  };
}

import { useCallback, useEffect, useRef, useState } from "react";
import { call, on } from "./api";
import { attachedTo, FLOATING, Island, type Shape } from "./Island";
import { useIsland } from "./useIsland";

/** Room for the curved edge and the animation's bounce. */
const SIDE = 44;
const BOTTOM = 18;

export function IslandWindow() {
  const island = useIsland();
  const { floating } = island;
  const [shape, setShape] = useState<Shape>(attachedTo(0, 0));
  const sent = useRef({ w: 0, h: 0 });
  const shrink = useRef(0);

  const wanted = useRef({ width: 0, height: 0 });

  const fit = useCallback((width: number, height: number) => {
    wanted.current = { width, height };
    const w = Math.ceil(width) + SIDE;
    const h = Math.ceil(height) + BOTTOM;
    const send = async (w: number, h: number) => {
      sent.current = { w, h };
      const s = await call<{ notch: number; bar: number } | null>("fit_island", { width: w, height: h, floating });
      if (!s) return;
      const next = floating ? FLOATING : attachedTo(s.notch, s.bar);
      setShape((old) => (old.attached === next.attached && old.notch === next.notch && old.bar === next.bar ? old : next));
    };
    // Grows immediately, shrinks after the animation finishes.
    clearTimeout(shrink.current);
    void send(Math.max(w, sent.current.w), Math.max(h, sent.current.h));
    shrink.current = window.setTimeout(() => void send(w, h), 650);
  }, [floating]);

  // The user moved to another monitor. The menu bar height and the notch can differ.
  useEffect(() => on("screen", () => fit(wanted.current.width, wanted.current.height)), [fit]);

  return <Island {...island} shape={shape} onSize={fit} />;
}

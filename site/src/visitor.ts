import { useEffect, useState } from "react";
import type { System } from "./downloads";

/** `intel`: a Mac that Joki does not run on. */
export type Visitor = System | "intel" | "phone";

/** What the visitor is on. Unknown until the page runs, and then the page talks to Mac users. */
export function useVisitor() {
  const [visitor, setVisitor] = useState<Visitor>();
  useEffect(() => {
    const { userAgent: ua, maxTouchPoints } = navigator;
    // An iPad says it is a Mac, but no Mac has a touch screen.
    if (/iPhone|iPad|iPod|Android/i.test(ua) || (/Macintosh/.test(ua) && maxTouchPoints > 1)) return setVisitor("phone");
    if (/Windows/.test(ua)) return setVisitor("windows");
    if (!/Macintosh/.test(ua)) return setVisitor("linux");
    setVisitor("mac");
    // Only Chromium tells the chip. Safari and Firefox call every Mac an Intel Mac.
    type Hints = { getHighEntropyValues?: (names: string[]) => Promise<{ architecture?: string }> };
    void (navigator as { userAgentData?: Hints }).userAgentData?.getHighEntropyValues?.(["architecture"]).then(({ architecture }) => architecture === "x86" && setVisitor("intel"));
  }, []);
  return visitor;
}

type Here = {
  os: "macos" | "windows" | "linux";
  /** The system has its own speech recogniser and its own voice that Joki can use. */
  ear: boolean;
  voice: boolean;
};

/** The system Joki runs on. The engine tells it before the page loads. The browser prototype shows the Mac. */
export const HERE: Here = (window as { __JOKI__?: Here }).__JOKI__ ?? { os: "macos", ear: true, voice: true };
document.documentElement.dataset.os = HERE.os;

/** Picks what fits this system. */
export const here = <T>(macos: T, windows: T, linux: T): T => ({ macos, windows, linux })[HERE.os];

export const SYSTEM = here("macOS", "Windows", "Linux");

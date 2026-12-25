/**
 * What can be downloaded, per operating system. This is the only file to change when a system becomes
 * available: fill in its `url`, and the page offers it to its visitors everywhere.
 */
export type System = "mac" | "windows" | "linux";
export type Download = {
  name: string;
  /** `null` while it is still being built. */
  url: string | null;
  size?: string;
  needs?: { en: string; id: string };
};

const LATEST = "https://github.com/zeative/joki/releases/latest/download";

/** What Ubuntu and Debian install, instead of the file that runs everywhere. */
export const DEB = `${LATEST}/Joki.deb`;

export const DOWNLOADS: Record<System, Download> = {
  mac: {
    name: "macOS",
    url: `${LATEST}/Joki.dmg`,
    size: "11 MB",
    needs: { en: "Apple silicon, macOS 13 or later", id: "Apple silicon, macOS 13 ke atas" },
  },
  windows: {
    name: "Windows",
    url: `${LATEST}/Joki-Setup.exe`,
    size: "8 MB",
    needs: { en: "Windows 11, beta", id: "Windows 11, beta" },
  },
  linux: {
    name: "Linux",
    url: `${LATEST}/Joki.AppImage`,
    size: "101 MB",
    needs: { en: "Ubuntu 22.04 or later, beta", id: "Ubuntu 22.04 ke atas, beta" },
  },
};

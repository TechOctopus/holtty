// The three systems Holtty is built for, and what the site says about each.

export type OS = "mac" | "win" | "linux";
export const SYSTEMS: readonly OS[] = ["mac", "win", "linux"];

export const PLATFORMS: Record<OS, { label: string; arch: string; suffix: string; note: string }> = {
  mac: {
    label: "macOS",
    arch: "Apple silicon and Intel",
    suffix: "macos-universal.zip",
    note: "Unzip it and move Holtty to Applications. It is not notarized yet, so the first time, right-click it and choose Open.",
  },
  win: {
    label: "Windows",
    arch: "x86_64",
    suffix: "windows-x86_64.zip",
    note: "Unzip it and run holtty-app.exe. If Windows warns about an unknown publisher, choose More info, then Run anyway.",
  },
  linux: {
    label: "Linux",
    arch: "x86_64",
    suffix: "linux-x86_64.tar.gz",
    note: "Unpack it and run ./install.sh, which adds a menu entry and the holtty command to ~/.local/bin.",
  },
};

/** The system Layout.astro detected before the first paint, if it is a desktop one. */
export function detectedOS(): OS | null {
  if (typeof document === "undefined") return null;
  const os = document.documentElement.dataset.os;
  return os === "mac" || os === "win" || os === "linux" ? os : null;
}

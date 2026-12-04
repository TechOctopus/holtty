// The three systems Holtty is built for, and what the site says about each.

export type OS = "mac" | "win" | "linux";
export const SYSTEMS: readonly OS[] = ["mac", "win", "linux"];

export interface Platform {
  label: string;
  arch: string;
  /** The release file the download button gets: holtty-<version>-<suffix>. */
  suffix: string;
  /** A copy of that file under a plain name, which the button gets instead when the release has it. */
  name?: string;
  note: string;
  /** A second file, offered as a link under the button. */
  alt?: { suffix: string; label: string };
}

export const PLATFORMS: Record<OS, Platform> = {
  mac: {
    label: "macOS",
    arch: "Apple silicon and Intel",
    suffix: "macos-universal.dmg",
    note: "Open it and drag Holtty to Applications. It is not notarized yet, so macOS stops the first open: then in System Settings › Privacy & Security, click Open Anyway.",
  },
  win: {
    label: "Windows",
    arch: "x86_64",
    suffix: "windows-x86_64.exe",
    // Saved as Holtty.exe, the portable app is named like the app wherever it is kept.
    name: "Holtty.exe",
    note: "Portable: nothing to install. Save it anywhere and run it, and it updates itself where it is. If Windows warns about an unknown publisher, choose More info, then Run anyway.",
    alt: { suffix: "windows-x86_64.zip", label: "Or the .zip, with the holtty command" },
  },
  linux: {
    label: "Linux",
    arch: "x86_64",
    suffix: "linux-x86_64.tar.gz",
    note: "Paste this in a terminal. It installs Holtty for you in ~/.local, with a menu entry and the holtty command, after checking the download. No sudo.",
  },
};

/** Installs the latest Linux build; the script is public/install.sh. */
export const INSTALL_COMMAND = "curl -fsSL https://holtty.davydautech.org/install.sh | sh";

/** The system Layout.astro detected before the first paint, if it is a desktop one. */
export function detectedOS(): OS | null {
  if (typeof document === "undefined") return null;
  const os = document.documentElement.dataset.os;
  return os === "mac" || os === "win" || os === "linux" ? os : null;
}

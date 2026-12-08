// The latest release, read once at build time. The release workflow redeploys the site after publishing,
// so the version and links stay current without asking GitHub on every visit.

import { readFileSync } from "node:fs";

import { PLATFORMS, SYSTEMS, type OS } from "./platform";

export const REPO = "TechOctopus/holtty";
export const REPO_URL = `https://github.com/${REPO}`;

export interface Release {
  /** "0.2.0", or null when there is no release yet or GitHub could not be reached. */
  version: string | null;
  /** The release page, for notes and checksums. */
  url: string;
  downloads: Record<OS, string>;
  /** Each platform's second file, if it has one. */
  alts: Record<OS, string | null>;
}

interface GitHubRelease {
  tag_name: string;
  html_url: string;
  assets: { name: string; browser_download_url: string }[];
}

/** Links to the copy without a version, which every release from 0.1.0 on carries. */
const stable = (suffix: string) => `${REPO_URL}/releases/latest/download/holtty-${suffix}`;

function each<T>(f: (os: OS) => T): Record<OS, T> {
  return Object.fromEntries(SYSTEMS.map((os) => [os, f(os)])) as Record<OS, T>;
}
const altSuffix = (os: OS) => PLATFORMS[os].alt?.suffix ?? null;

export async function latestRelease(): Promise<Release> {
  const headers: Record<string, string> = { Accept: "application/vnd.github+json", "User-Agent": "holtty-site" };
  // Builds share addresses with other users of the host, so a token keeps GitHub's rate limit out of the way.
  const token = import.meta.env.GITHUB_TOKEN;
  if (token) headers.Authorization = `Bearer ${token}`;
  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers });
    if (res.status === 404) {
      console.warn("[release] No release yet: download buttons open the releases page.");
      const page = `${REPO_URL}/releases`;
      return { version: null, url: page, downloads: each(() => page), alts: each((os) => (altSuffix(os) ? page : null)) };
    }
    if (!res.ok) throw new Error(`GitHub answered ${res.status}`);
    const release = (await res.json()) as GitHubRelease;
    const find = (suffix: string, name?: string) => {
      // The file under its plain name if it has one (Holtty.exe), else the versioned file, so its name says
      // what you get; the copy without the version is the fallback.
      const asset =
        (name ? release.assets.find((a) => a.name === name) : undefined) ??
        release.assets.find((a) => a.name !== `holtty-${suffix}` && a.name.endsWith(`-${suffix}`)) ??
        release.assets.find((a) => a.name === `holtty-${suffix}`);
      return asset?.browser_download_url ?? release.html_url;
    };
    return {
      version: release.tag_name.replace(/^v/, ""),
      url: release.html_url,
      downloads: each((os) => find(PLATFORMS[os].suffix, PLATFORMS[os].name)),
      alts: each((os) => (altSuffix(os) ? find(altSuffix(os)!) : null)),
    };
  } catch (error) {
    console.warn(`[release] Could not read the latest release (${error}); linking to the stable file names.`);
    return {
      version: null,
      url: `${REPO_URL}/releases/latest`,
      downloads: each((os) => stable(PLATFORMS[os].suffix)),
      alts: each((os) => (altSuffix(os) ? stable(altSuffix(os)!) : null)),
    };
  }
}

/** The version in the workspace's Cargo.toml, for when GitHub could not be reached. The build runs in marketing/. */
export function sourceVersion(): string | null {
  try {
    return readFileSync("../Cargo.toml", "utf8").match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? null;
  } catch {
    return null;
  }
}

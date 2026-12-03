// The latest release, read once at build time. The release workflow redeploys the site after publishing,
// so the version and links stay current without asking GitHub on every visit.

import { PLATFORMS, SYSTEMS, type OS } from "./platform";

export const REPO = "TechOctopus/holtty";
export const REPO_URL = `https://github.com/${REPO}`;

export interface Release {
  /** "0.2.0", or null when there is no release yet or GitHub could not be reached. */
  version: string | null;
  /** The release page, for notes and checksums. */
  url: string;
  downloads: Record<OS, string>;
}

interface GitHubRelease {
  tag_name: string;
  html_url: string;
  assets: { name: string; browser_download_url: string }[];
}

/** Links to the copy without a version, which every release from 0.2.0 on carries. */
const stable = (os: OS) => `${REPO_URL}/releases/latest/download/holtty-${PLATFORMS[os].suffix}`;

function each(f: (os: OS) => string): Record<OS, string> {
  return Object.fromEntries(SYSTEMS.map((os) => [os, f(os)])) as Record<OS, string>;
}

export async function latestRelease(): Promise<Release> {
  const headers: Record<string, string> = { Accept: "application/vnd.github+json", "User-Agent": "holtty-site" };
  // Builds share addresses with other users of the host, so a token keeps GitHub's rate limit out of the way.
  const token = import.meta.env.GITHUB_TOKEN;
  if (token) headers.Authorization = `Bearer ${token}`;
  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers });
    if (res.status === 404) {
      console.warn("[release] No release yet: download buttons open the releases page.");
      return { version: null, url: `${REPO_URL}/releases`, downloads: each(() => `${REPO_URL}/releases`) };
    }
    if (!res.ok) throw new Error(`GitHub answered ${res.status}`);
    const release = (await res.json()) as GitHubRelease;
    const find = (os: OS) => {
      const suffix = PLATFORMS[os].suffix;
      // The versioned file, so its name says what you get; the copy without the version is the fallback.
      const asset =
        release.assets.find((a) => a.name !== `holtty-${suffix}` && a.name.endsWith(`-${suffix}`)) ??
        release.assets.find((a) => a.name === `holtty-${suffix}`);
      return asset?.browser_download_url ?? release.html_url;
    };
    return { version: release.tag_name.replace(/^v/, ""), url: release.html_url, downloads: each(find) };
  } catch (error) {
    console.warn(`[release] Could not read the latest release (${error}); linking to the stable file names.`);
    return { version: null, url: `${REPO_URL}/releases/latest`, downloads: each(stable) };
  }
}

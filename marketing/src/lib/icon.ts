import { ramp, rgba } from "./color";

/** The app icon as a small dot matrix: a pulse wave coloured by height. */
export function iconSvg(size: number): string {
  const heights = [3, 3, 4, 6, 7, 7, 6, 5, 4];
  const n = 9, pad = 1.6, step = (16 - pad * 2) / (n - 1);
  let dots = "";
  for (let x = 0; x < n; x++)
    for (let y = 0; y < n; y++) {
      const lit = y < heights[x];
      const c = lit ? rgba(ramp("cpu", (y / 7) * 100), 0.55 + (0.45 * (y + 1)) / heights[x]) : "rgba(255,255,255,.12)";
      dots += `<circle cx="${(pad + x * step).toFixed(2)}" cy="${(16 - pad - y * step).toFixed(2)}" r="${lit ? 0.62 : 0.45}" fill="${c}"/>`;
    }
  return `<svg width="${size}" height="${size}" viewBox="0 0 16 16" aria-hidden="true"><rect width="16" height="16" rx="3.6" fill="#000"/>${dots}</svg>`;
}

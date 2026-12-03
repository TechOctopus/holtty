// Colours and ramps from the app (crates/holtty-core/src/ramp.rs), shared by the demo and the page.
// Ramps mix their stops in Oklab, as the app does.

export type Rgb = [number, number, number];
type Ramp = ReadonlyArray<readonly [number, string]>;

export const RAMPS = {
  cpu: [[0, "#50f095"], [50, "#f2e266"], [100, "#fa1e1e"]],
  temp: [[0, "#3a66e8"], [35, "#3fb0f2"], [55, "#f5d23f"], [70, "#f7843a"], [85, "#ef2f3c"]],
  mem: [[0, "#9c3d55"], [50, "#d9626d"], [100, "#ff4769"]],
  gpu: [[0, "#3d7a1a"], [50, "#76b900"], [100, "#c6f432"]],
  disk: [[0, "#d9bc8c"], [50, "#e8952a"], [100, "#d4552e"]],
  down: [[0, "#158f78"], [0.5, "#2ed3b0"], [1, "#a8f5e2"]],
  up: [[0, "#6b3d9e"], [0.5, "#a061d1"], [1, "#e3b5f0"]],
  avail: [[0, "#b08a2a"], [50, "#ffd77a"], [100, "#ffb814"]],
  cached: [[0, "#2a6a8a"], [50, "#74e6fc"], [100, "#26c5ff"]],
  free: [[0, "#4f7a2a"], [50, "#b5e685"], [100, "#dcff85"]],
  swap: [[0, "#f2a541"], [50, "#e4572e"], [100, "#c41e3a"]],
} as const satisfies Record<string, Ramp>;
export type RampName = keyof typeof RAMPS;

/** The value of a ramp's last stop: 100 for most, 1 for the network ones. */
export const rampMax = (name: RampName) => RAMPS[name][RAMPS[name].length - 1][0];

/** The foreground a spark mixes into its dot's colour. */
export const FG: Rgb = [245, 245, 245];

export function hex(h: string): Rgb {
  return [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)];
}

/** sRGB mix, used for sparks. */
export function mix(a: Rgb, b: Rgb, t: number): Rgb {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
}

export function rgba(c: Rgb, a = 1): string {
  return `rgba(${Math.round(c[0])},${Math.round(c[1])},${Math.round(c[2])},${a})`;
}

/** A spark's colour: mostly the foreground, tinted by the dot's own colour. */
export const spark = (c: Rgb) => mix(c, FG, 0.7);

// Oklab, for mixing ramp stops.
const lin = (v: number) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const gam = (v: number) => 255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055);
function toOklab([r, g, b]: Rgb): Rgb {
  const [R, G, B] = [lin(r), lin(g), lin(b)];
  const l = Math.cbrt(0.4122214708 * R + 0.5363325363 * G + 0.0514459929 * B);
  const m = Math.cbrt(0.2119034982 * R + 0.6806995451 * G + 0.1073969566 * B);
  const s = Math.cbrt(0.0883024619 * R + 0.2817188376 * G + 0.6299787005 * B);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
}
function fromOklab([L, a, b]: Rgb): Rgb {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const c = (v: number) => Math.max(0, Math.min(255, gam(v)));
  return [c(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s), c(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s), c(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s)];
}
const LAB = new Map<string, Rgb>();
const lab = (h: string) => LAB.get(h) ?? (LAB.set(h, toOklab(hex(h))), LAB.get(h)!);

/** The colour a ramp gives `v`, on the ramp's own scale (0–100, or 0–1 for the network ramps). */
export function ramp(name: RampName, v: number): Rgb {
  const stops: Ramp = RAMPS[name];
  if (v <= stops[0][0]) return hex(stops[0][1]);
  for (let i = 1; i < stops.length; i++) {
    const [b, cb] = stops[i];
    if (v < b) {
      const [a, ca] = stops[i - 1];
      const t = (v - a) / (b - a), x = lab(ca), y = lab(cb);
      return fromOklab([x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t]);
    }
  }
  return hex(stops[stops.length - 1][1]);
}

/** A CSS gradient through a ramp's stops, left to right, mixed in Oklab. */
export function rampGradient(name: RampName): string {
  const stops: Ramp = RAMPS[name], max = rampMax(name);
  return `linear-gradient(to right in oklab, ${stops.map(([v, c]) => `${c} ${(v / max) * 100}%`).join(", ")})`;
}

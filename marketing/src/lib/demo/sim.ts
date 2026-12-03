// Simulated readings, one sample a second with ten minutes of history, as the app keeps them
// (holtty-core/src/history.rs). The history starts full, as if Holtty had been open a while.

import type { SystemData } from "./data";
import type { Series } from "./dots";

export const SAMPLE_MS = 1000;
const WINDOW_MS = 600_000;
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));

export class Sim {
  /** Simulated clock, in ms; starts high so slot ids stay positive. */
  now = 10_000_000;
  times: number[] = [];
  cpu: number[] = [];
  gpu: number[] = [];
  temp: number[] = [];
  rx: number[] = [];
  tx: number[] = [];
  cores: number[];
  coreTemps: number[];
  memUsed = 0;
  swapUsed = 0;
  rxTotal = 3.52 * 2 ** 30;
  txTotal = 3.92 * 2 ** 30;
  private load = 18;
  private burst = 0;
  private g = 3;
  private t = 50;
  private m = 0.36;

  constructor(private sys: SystemData) {
    this.cores = Array.from({ length: sys.threads }, () => 10);
    this.coreTemps = Array.from({ length: sys.threads }, () => 55);
    this.swapUsed = sys.swap * 0.42;
    const end = this.now;
    for (let i = WINDOW_MS / SAMPLE_MS; i >= 0; i--) this.step(end - i * SAMPLE_MS);
  }

  /** Take the next sample. */
  step(at = this.now + SAMPLE_MS) {
    this.now = at;
    if (this.burst <= 0 && Math.random() < 0.035) this.burst = 8 + Math.random() * 25;
    const busy = this.burst-- > 0;
    this.load = clamp(this.load + ((busy ? 62 : 14) - this.load) * 0.2 + (Math.random() - 0.5) * 9, 2, 97);
    this.g = clamp(this.g + (busy ? 3 : -2) + (Math.random() - 0.5) * 3, 0, 48);
    this.t += (44 + this.load * 0.42 - this.t) * 0.12 + (Math.random() - 0.5);
    this.m = clamp(this.m + (Math.random() - 0.5) * 0.006 + (busy ? 0.002 : -0.0015), 0.3, 0.48);
    this.memUsed = this.m * this.sys.ram;
    this.cores = this.cores.map(() => clamp(this.load * (0.4 + Math.random() * 1.2), 0, 100));
    this.coreTemps = this.coreTemps.map((c) => c + (this.t - 2 + Math.random() * 4 - c) * 0.5);
    const rx = Math.random() < 0.16 ? (60 + Math.random() * 1800) * 1024 : Math.random() * 18 * 1024;
    const tx = Math.random() < 0.1 ? (40 + Math.random() * 500) * 1024 : Math.random() * 12 * 1024;
    this.rxTotal += rx;
    this.txTotal += tx;
    for (const [a, v] of [[this.cpu, this.load], [this.gpu, this.g], [this.temp, this.t], [this.rx, rx], [this.tx, tx], [this.times, at]] as const) {
      a.push(v);
      if (a.length > WINDOW_MS / SAMPLE_MS + 2) a.shift();
    }
  }

  last(a: number[]) {
    return a[a.length - 1] ?? 0;
  }

  /** The ten minutes as `cols` columns: each the average of its samples, or the peak for the network. */
  series(a: number[], cols: number, peak = false): Series {
    const span = WINDOW_MS / cols, start = this.now - WINDOW_MS;
    const sum = new Array<number>(cols).fill(0), n = new Array<number>(cols).fill(0);
    for (let i = 0; i < a.length; i++) {
      const t = this.times[i];
      if (t <= start || t > this.now + 1000) continue;
      const c = Math.min(cols - 1, Math.floor((t - start) / span));
      sum[c] = peak ? Math.max(sum[c], a[i]) : sum[c] + a[i];
      n[c]++;
    }
    let lastV: number | null = null;
    const values = sum.map((s, c) => {
      if (n[c]) lastV = peak ? s : s / n[c];
      return lastV;
    });
    return { values, firstId: Math.round(start / span) };
  }

  /** The highest of the last ten minutes. */
  peak(a: number[]) {
    return Math.max(...a);
  }
}

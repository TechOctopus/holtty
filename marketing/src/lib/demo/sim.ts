// The demo's readings, from Holtty's own core compiled to WebAssembly (crates/holtty-web): a simulator plays a
// scenario on the machine in data.ts and produces the same Snapshot the app's Sampler reads, and holtty-core
// keeps its ten-minute history, words the cards and lays out the dots, as it does in the app. One sample a
// second; the history starts full, as if Holtty had been open a while.

import type { SystemData } from "./data";
import wasmUrl from "./holtty_web.wasm?url";

export const SAMPLE_MS = 1000;

// ---------- What the core hands over (serde's JSON of holtty-core's types) ----------

export interface Snapshot {
  at_ms: number;
  cpu: { model: string; threads: number; mhz: number; usage: number; per_core: number[]; load: [number, number, number] | null };
  memory: { total: number; used: number; available: number; free: number; cached: number | null; swap_total: number; swap_used: number };
  gpu: { name: string; usage: number | null; vram_used: number | null; vram_total: number | null; temperature: number | null } | null;
  temperature: { cpu: number | null; hottest: number | null; per_cpu: (number | null)[]; fans: { label: string; rpm: number; duty: number | null }[] };
  disk: { total: number; used: number; available: number } | null;
  network: { rx_rate: number; tx_rate: number; rx_total: number; tx_total: number };
}

export interface Meter {
  label: string;
  percent: number | null;
  value: string;
}
export interface Cards {
  cpu: { meta: string; value: string; cores: Meter[]; load: string | null };
  memory: { meta: string; value: string; unit: string; percent: number; caption: string; meters: Meter[] };
  gpu: { meta: string; value: string; vram: Meter | null; rows: [string, string][] };
  temperature: { meta: string; value: string; chips_title: string; chips: { label: string; value: string; celsius: number | null }[]; chip_columns: number; rows: [string, string][] };
  storage: { meta: string; value: string; unit: string; percent: number | null; caption: string; used: Meter; rows: [string, string][] };
  network: {
    meta: string;
    down: { value: string; unit: string; peak: string; total: string };
    up: { value: string; unit: string; peak: string; total: string };
    scale: number;
    scale_label: string;
  };
}

/** What the scenario's own app uses right now. */
export interface Owned {
  cpu: number;
  mem: number;
  gpu: number;
  rx: number;
  tx: number;
  stage: string;
}

interface State {
  snapshot: Snapshot;
  cards: Cards;
  scenario: number;
  owned: Owned;
  sensors: number[];
  downloaded: number;
}

interface Core {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  demo_new(ptr: number, len: number, scenario: number, seed: number, nowMs: number): number;
  demo_free(d: number): void;
  demo_step(d: number, nowMs: number): void;
  demo_set_scenario(d: number, scenario: number): void;
  demo_give_back(d: number, bytes: number): void;
  demo_set_files(d: number, bytes: number): void;
  demo_set_disk(d: number, ptr: number, len: number): void;
  demo_state(d: number): number;
  demo_out_ptr(d: number): number;
  demo_graph(d: number, which: number, cols: number, rows: number): number;
  demo_fill(d: number, which: number, cols: number, rows: number): number;
  demo_dots_ptr(d: number): number;
}

let compiled: Promise<WebAssembly.Module> | null = null;

/** The core, compiled once per page and shared by every demo on it. */
export function loadCore(): Promise<WebAssembly.Module> {
  compiled ??= fetch(wasmUrl)
    .then((r) => {
      if (!r.ok) throw new Error(`holtty_web.wasm: HTTP ${r.status}`);
      return r.arrayBuffer();
    })
    .then((b) => WebAssembly.compile(b));
  compiled.catch(() => (compiled = null));
  return compiled;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** Which time graph, by the core's numbering. */
export const GRAPH = { cpu: 0, gpu: 1, temp: 2, down: 3, up: 4 } as const;
/** Which fill, by the core's numbering. */
export const FILL = { memory: 0, storage: 1 } as const;

/** One demo machine: its readings, history and dots, owned by the core. */
export class Sim {
  private core: Core;
  private d: number;
  now: number;
  state!: State;

  constructor(module: WebAssembly.Module, sys: SystemData, scenario: number) {
    this.core = new WebAssembly.Instance(module, {}).exports as unknown as Core;
    this.now = Math.floor(Date.now() / SAMPLE_MS) * SAMPLE_MS;
    const [ptr, len] = this.put(JSON.stringify(sys));
    this.d = this.core.demo_new(ptr, len, scenario, (Math.random() * 2 ** 32) >>> 0, this.now);
    if (!this.d) throw new Error("holtty-web: the system profile did not parse");
    this.read();
  }

  /** Copy a string into the core's memory; the export it is passed to takes it over. */
  private put(s: string): [number, number] {
    const bytes = encoder.encode(s);
    const ptr = this.core.alloc(bytes.length);
    new Uint8Array(this.core.memory.buffer, ptr, bytes.length).set(bytes);
    return [ptr, bytes.length];
  }

  private read() {
    const n = this.core.demo_state(this.d);
    const ptr = this.core.demo_out_ptr(this.d);
    this.state = JSON.parse(decoder.decode(new Uint8Array(this.core.memory.buffer, ptr, n)));
  }

  /** Take the next sample. */
  step() {
    this.now += SAMPLE_MS;
    this.core.demo_step(this.d, this.now);
    this.read();
  }

  setScenario(i: number) {
    this.core.demo_set_scenario(this.d, i);
  }

  /** An app quit: its memory comes back. */
  giveBack(bytes: number) {
    this.core.demo_give_back(this.d, bytes);
  }

  /** What the RAM disks hold now (Linux). */
  setFiles(bytes: number) {
    this.core.demo_set_files(this.d, bytes);
  }

  /** What fills the disk, by category. */
  setDisk(parts: { name: string; size: number; color: string }[]) {
    const [ptr, len] = this.put(JSON.stringify(parts));
    this.core.demo_set_disk(this.d, ptr, len);
    this.read();
  }

  /**
   * A graph's or fill's dots, 7 numbers each: column, row, kind (0 no samples, 1 unlit, 2 dim, 3 bright,
   * 4 spark, 5 leading spark), spark phase, red, green, blue. A view into the core's memory: use it before
   * the next call.
   */
  graph(which: (typeof GRAPH)[keyof typeof GRAPH], cols: number, rows: number): Float32Array {
    return this.dots(this.core.demo_graph(this.d, which, cols, rows));
  }

  fill(which: (typeof FILL)[keyof typeof FILL], cols: number, rows: number): Float32Array {
    return this.dots(this.core.demo_fill(this.d, which, cols, rows));
  }

  private dots(n: number): Float32Array {
    return new Float32Array(this.core.memory.buffer, this.core.demo_dots_ptr(this.d), n * 7);
  }

  free() {
    if (this.d) this.core.demo_free(this.d);
    this.d = 0;
  }

  // The readings the pages use most.
  get snap() {
    return this.state.snapshot;
  }
  get cards() {
    return this.state.cards;
  }
  get owned() {
    return this.state.owned;
  }
  get cpu() {
    return this.snap.cpu.usage;
  }
  get gpu() {
    return this.snap.gpu?.usage ?? 0;
  }
  get temp() {
    return this.snap.temperature.cpu ?? this.snap.temperature.hottest ?? 0;
  }
  get gpuTemp() {
    return this.snap.gpu?.temperature ?? null;
  }
  get vramUsed() {
    return this.snap.gpu?.vram_used ?? 0;
  }
  get rx() {
    return this.snap.network.rx_rate;
  }
  get tx() {
    return this.snap.network.tx_rate;
  }
  get memUsed() {
    return this.snap.memory.used;
  }
  get swapUsed() {
    return this.snap.memory.swap_used;
  }
  get cached() {
    return this.snap.memory.cached ?? 0;
  }
  get diskUsed() {
    return this.snap.disk?.used ?? 0;
  }
  get sensors() {
    return this.state.sensors;
  }
  get downloaded() {
    return this.state.downloaded;
  }
}

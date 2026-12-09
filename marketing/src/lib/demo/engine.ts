// The interactive copy of Holtty: the overview and every page, at the app's own sizes. The readings are made
// up, in scenarios, by Holtty's own core in WebAssembly (sim.ts), which also words the overview's cards and
// lays out their dots. Plain DOM and canvas, so the page ships no framework for it beyond the island that
// mounts it.

import { hex, ramp, rampGradient, rgba, type RampName, type Rgb } from "@/lib/color";
import type { OS } from "@/lib/platform";
import { APPS_BLURB, CACHE_PARTS, diskCategories, GiB, KERNEL_PARTS, KiB, MEMORY_CATEGORIES, MiB, SCENARIOS, scenarioApp, SYSTEM_DATA, type DiskCategory, type Proc, type ScenarioKey, type SystemData } from "./data";
import { createDesk } from "./desk";
import { bar, CELL, dotMeter, drawDots, prepare, type Segment } from "./dots";
import { FILL, GRAPH, loadCore, SAMPLE_MS, Sim } from "./sim";

export interface Demo {
  setOS(os: OS): void;
  setScenario(key: ScenarioKey): void;
  destroy(): void;
}

export interface Options {
  scenario: ScenarioKey;
  /** The demo ended a scenario itself (its app was quit on a page). */
  onScenario(key: ScenarioKey): void;
  /** The latest release's version, shown on the About page; null leaves it out. */
  version: string | null;
}

type PageKey = "procs" | "memory" | "gpu" | "temp" | "network" | "disk" | "about";
const PAGE_TITLE: Record<PageKey, string> = { procs: "Processes", memory: "Memory", gpu: "GPU", temp: "Temperature", network: "Network", disk: "Disk", about: "About Holtty" };

const FRAME_MS = 83;
const WIDE = { w: 1440, h: 900 };
const NARROW = { w: 640, h: 1200 };
const ME = "alex";

// Formatting, as the app writes numbers.
const clamp = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
function bytes(b: number): string {
  if (b >= GiB) return `${(b / GiB).toFixed(1)} GiB`;
  if (b >= MiB) return `${Math.round(b / MiB)} MiB`;
  if (b >= KiB) return `${Math.round(b / KiB)} KiB`;
  return `${Math.round(b)} B`;
}
function rateParts(b: number): [string, string] {
  if (b >= MiB) return [(b / MiB).toFixed(1), "MiB/s"];
  if (b >= KiB) return [String(Math.round(b / KiB)), "KiB/s"];
  return [String(Math.round(b)), "B/s"];
}
const rate = (b: number) => rateParts(b).join(" ");
const pct = (v: number) => (v >= 10 || v === 0 ? `${v.toFixed(0)}%` : `${v.toFixed(1)}%`);
function upFor(s: number): string {
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} m`;
  if (s < 86400) return `${Math.round(s / 3600)} h`;
  return `${Math.round(s / 86400)} d`;
}
const ago = (d: number) => (d === 0 ? "today" : d < 60 ? `${d} d ago` : d < 365 ? `${Math.round(d / 30)} mo ago` : `${Math.round(d / 365)} y ago`);

// Lucide-style icons, as in crates/holtty-app/src/icons.rs.
const PATHS: Record<string, string> = {
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4M12 8h.01"/>',
  close: '<path d="M18 6 6 18M6 6l12 12"/>',
  search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
  power: '<path d="M12 2v10"/><path d="M18.4 6.6a9 9 0 1 1-12.77.04"/>',
  folder: '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
  file: '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>',
  app: '<rect x="2" y="4" width="20" height="16" rx="2"/><path d="M10 4v4M2 8h20M6 4v4"/>',
  cpu: '<rect x="4" y="4" width="16" height="16" rx="2"/><rect x="9" y="9" width="6" height="6" rx="1"/><path d="M15 2v2M15 20v2M2 15h2M2 9h2M20 15h2M20 9h2M9 2v2M9 20v2"/>',
  thermometer: '<path d="M14 4v10.54a4 4 0 1 1-4 0V4a2 2 0 0 1 4 0Z"/>',
  fan: '<path d="M10.83 16.38a6.08 6.08 0 0 1-8.62-7l5.41 1.45a6.08 6.08 0 0 1 7-8.62l-1.45 5.41a6.08 6.08 0 0 1 8.62 7l-5.41-1.45a6.08 6.08 0 0 1-7 8.62l1.45-5.41Z"/><path d="M12 12v.01"/>',
  trash: '<path d="M3 6h18M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/>',
  chevron: '<path d="m9 18 6-6-6-6"/>',
  drive: '<path d="M22 12H2M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11zM6 16h.01M10 16h.01"/>',
  refresh: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
  loader: '<path d="M21 12a9 9 0 1 1-6.22-8.56"/>',
  source: '<path d="m16 18 6-6-6-6M8 6l-6 6 6 6"/>',
  download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3"/>',
  check: '<path d="M20 6 9 17l-5-5"/>',
  alert: '<circle cx="12" cy="12" r="10"/><path d="M12 8v4M12 16h.01"/>',
  min: '<path d="M5 12h14"/>',
  max: '<rect x="5" y="5" width="14" height="14" rx="1"/>',
};
const icon = (name: string, small = false) => `<svg class="i${small ? " s" : ""}" viewBox="0 0 24 24" aria-hidden="true">${PATHS[name]}</svg>`;

/** A meter of 3 px ticks, lit along the ramp up to `share`. */
const meter = (key: string, name: RampName) =>
  `<div class="hd-meter"><i data-m="${key}" style="background:${rampGradient(name)};clip-path:inset(0 100% 0 0)"></i></div>`;

/** The Memory card's meters, by the core's labels, and the ramp each is drawn in. */
const MEM_RAMP: Record<string, RampName> = { Available: "avail", Cached: "cached", Free: "free", Swap: "swap" };

interface LiveProc extends Proc {
  now: number;
  /** Run by the scenario: quitting it ends the scenario. */
  scenario?: boolean;
}
interface NetProc {
  pid: number;
  name: string;
  down: number;
  up: number;
  now: [number, number];
  total: [number, number];
}

interface State {
  page: PageKey | null;
  filter: string;
  sort: "cpu" | "mem";
  mine: boolean;
  picked: string | null;
  armed: { id: string; until: number } | null;
  going: Set<string>;
  msg: string | null;
  memCat: number;
  diskCat: number;
  junkOnly: boolean;
  gpuSort: "usage" | "mem";
  netSort: "now" | "total";
  check: "idle" | "looking" | "done";
  hover: number | null;
}

const freshState = (): State => ({
  page: null,
  filter: "",
  sort: "cpu",
  mine: false,
  picked: null,
  armed: null,
  going: new Set(),
  msg: null,
  memCat: 0,
  diskCat: 0,
  junkOnly: false,
  gpuSort: "usage",
  netSort: "now",
  check: "idle",
  hover: null,
});

export function mount(root: HTMLElement, initial: OS, opts: Options): Demo {
  let os = initial;
  let sys: SystemData = SYSTEM_DATA[os];
  let scenario: ScenarioKey = opts.scenario;
  let core: WebAssembly.Module | null = null;
  let sim!: Sim;
  let st = freshState();
  let procs: LiveProc[] = [];
  let net: NetProc[] = [];
  let cats: DiskCategory[] = [];
  let files: NonNullable<SystemData["filesInRam"]> = [];
  let gpuNow: number[] = [];
  /** The scenario app's network use, kept across samples for its running total. */
  let scNet: NetProc | null = null;
  /** When the scenario started, in the demo's clock. */
  let scSince = 0;
  let size = WIDE;
  let scale = 1;
  /** Whether the window is up, in the Dock (or taskbar), or closed. */
  let shown: "open" | "minimized" | "closed" = "open";
  let visible = false;
  const timers = new Set<number>();
  const later = (fn: () => void, ms: number) => {
    const id = window.setTimeout(() => (timers.delete(id), fn()), ms);
    timers.add(id);
  };

  const stage = document.createElement("div");
  stage.className = "hd-stage";
  const win = document.createElement("div");
  win.tabIndex = -1;
  stage.append(win);
  root.replaceChildren(stage);

  const desk = createDesk(stage, {
    onOpen: () => restore(),
    cpuDots: (cols, rows) => (core ? sim.graph(GRAPH.cpu, cols, rows) : new Float32Array()),
    prey: () => (core ? liveProcs().map((p) => ({ name: p.name, mem: p.mem })) : []),
    memory: () => (core ? { total: sys.ram, used: sim.memUsed } : { total: 16 * GiB, used: 6 * GiB }),
  });

  const refs = new Map<string, HTMLElement>();
  const text = (k: string, v: string) => {
    const el = refs.get(k);
    if (el && el.textContent !== v) el.textContent = v;
  };
  const setMeter = (k: string, share: number) => {
    const el = refs.get(`m:${k}`);
    if (el) el.style.clipPath = `inset(0 ${(100 - clamp(share, 0, 1) * 100).toFixed(2)}% 0 0)`;
  };

  // ---------- Data that moves ----------

  const scenarioIndex = () => SCENARIOS.findIndex((x) => x.key === scenario);

  function resetData() {
    sys = SYSTEM_DATA[os];
    sim?.free();
    sim = new Sim(core!, sys, scenarioIndex());
    scSince = sim.now - 600_000;
    st = freshState();
    procs = sys.procs.map((p) => ({ ...p, now: p.cpu }));
    net = (sys.netProcs ?? []).map((p) => ({ ...p, now: [p.down, p.up], total: [0, 0] }));
    scNet = null;
    cats = diskCategories(os).map((c) => ({ ...c, items: [...c.items] }));
    files = [...(sys.filesInRam ?? [])];
    sim.setFiles(files.reduce((a, f) => a + f.size, 0));
    sim.setDisk(diskParts());
    gpuNow = sys.gpuProcs.map((p) => p.usage);
  }

  /** What fills the disk, for the core: the categories' sizes and colors. */
  const diskParts = () => cats.map((c) => ({ name: c.name, size: c.items.reduce((a, i) => a + i.size, 0), color: c.color }));

  /** The scenario's app, while it runs (a finished build or a closed leak has none). */
  function scenarioRunning() {
    const app = scenarioApp(os, scenario), stage = sim.owned.stage;
    return app && stage !== "done" && stage !== "closed" ? app : null;
  }

  /** The processes, with the scenario's own first. */
  function liveProcs(): LiveProc[] {
    const app = scenarioRunning(), o = sim.owned;
    const up = Math.max(60, (sim.now - scSince) / 1000);
    const extra: LiveProc[] = (app?.procs ?? []).map((p) => ({ pid: p.pid, name: p.name, cpu: 0, now: o.cpu * p.share, mem: o.mem * p.share, up, user: ME, cmd: p.cmd, threads: p.threads, app: app!.app, scenario: true }));
    return [...extra, ...procs];
  }

  /** Spread the readings over the processes that make them. */
  function jitter() {
    const o = sim.owned;
    const load = Math.max(0, sim.cpu - o.cpu), base = procs.reduce((a, p) => a + p.cpu, 0) || 1;
    for (const p of procs) p.now = Math.max(0, p.cpu * (load / base) * (0.55 + Math.random() * 0.9));
    const g = Math.max(0, sim.gpu - o.gpu), gb = sys.gpuProcs.reduce((a, p) => a + p.usage, 0) || 1;
    gpuNow = sys.gpuProcs.map((p) => p.usage * (g / gb) * (0.6 + Math.random() * 0.8));
    const rx = Math.max(0, sim.rx - o.rx), tx = Math.max(0, sim.tx - o.tx);
    const nd = net.reduce((a, p) => a + p.down, 0) || 1, nu = net.reduce((a, p) => a + p.up, 0) || 1;
    for (const p of net) {
      p.now = [(p.down / nd) * rx * (0.6 + Math.random() * 0.8), (p.up / nu) * tx * (0.6 + Math.random() * 0.8)];
      p.total[0] += p.now[0];
      p.total[1] += p.now[1];
    }
    const app = scenarioRunning();
    if (app && o.rx + o.tx > 0) {
      const head = app.procs[0];
      if (!scNet || scNet.pid !== head.pid) scNet = { pid: head.pid, name: head.name, down: 0, up: 0, now: [0, 0], total: [0, 0] };
      scNet.now = [o.rx, o.tx];
      scNet.total[0] += o.rx;
      scNet.total[1] += o.tx;
    } else if (scNet) scNet.now = [0, 0];
  }

  /** The scenario ends: its app was quit on a page. */
  function endScenario() {
    setScenario("everyday");
    opts.onScenario("everyday");
  }
  function setScenario(key: ScenarioKey) {
    if (key === scenario) return;
    scenario = key;
    scSince = sim?.now ?? 0;
    sim?.setScenario(scenarioIndex());
    scNet = null;
  }

  const kernelBytes = () => sys.ram * (os === "mac" ? 0.11 : 0.07);
  /** A category's size on the Disk page; a download lands in Documents. */
  const categorySize = (c: DiskCategory) => c.items.reduce((a, i) => a + i.size, 0) + (c.name === "Documents" ? sim.downloaded : 0);
  const isDownloads = (it: DiskCategory["items"][number]) => /Downloads[\\/]$/.test(it.name);
  /** What uses memory, by the Memory page's categories. */
  function memoryParts() {
    const used = sim.memUsed, procs = liveProcs();
    const system = procs.filter((p) => !p.app && !p.kernel).reduce((a, p) => a + p.mem, 0);
    const inFiles = files.reduce((a, f) => a + f.size, 0);
    const kernel = kernelBytes();
    const appsRaw = procs.filter((p) => p.app).reduce((a, p) => a + p.mem, 0) || 1;
    const apps = Math.max(appsRaw * 0.3, used - system - inFiles - kernel);
    return { used, apps, appsK: apps / appsRaw, system, files: inFiles, kernel, cache: sim.cached };
  }

  // ---------- The window ----------

  function titleBar(): string {
    const info = `<button class="hd-ib" data-act="about" data-tip="About Holtty" aria-label="About Holtty">${icon("info")}</button>`;
    const full = document.fullscreenElement === root;
    const maxLabel = full ? "Exit full screen" : os === "mac" ? "Enter full screen" : "Maximize";
    if (os === "mac") {
      // The traffic lights show their marks on hover, as macOS draws them.
      const light = (act: string, label: string, mark: string) => `<button data-act="${act}" aria-label="${label}"><svg viewBox="0 0 12 12" aria-hidden="true">${mark}</svg></button>`;
      return `<div class="hd-bar"><div class="hd-lights">${light("wclose", "Close", '<path d="M3.8 3.8l4.4 4.4M8.2 3.8 3.8 8.2"/>')}${light("wmin", "Minimize", '<path d="M3 6h6"/>')}${light("wmax", maxLabel, '<path d="M3.6 3.6h3.4L3.6 7z M8.4 8.4H5L8.4 5z" fill="currentColor" stroke="none"/>')}</div><div class="hd-spacer"></div>${info}</div>`;
    }
    const caps = (cls: string) =>
      `<div class="${cls}"><button data-act="wmin" aria-label="Minimize">${icon("min", true)}</button><button data-act="wmax" aria-label="${maxLabel}">${icon("max", true)}</button><button data-act="wclose" aria-label="Close">${icon("close", true)}</button></div>`;
    return `<div class="hd-bar"><div class="hd-spacer"></div>${info}${caps(os === "win" ? "hd-caps" : "hd-lcaps")}</div>`;
  }

  const card = (page: PageKey, label: string, inner: string, extra = "") =>
    `<div class="hd-card${extra}" role="button" tabindex="0" data-act="open:${page}" aria-label="${esc(label)}">${inner}</div>`;
  const title = (name: string, meta: string[], key = "") =>
    `<div class="hd-title"><b>${name}</b><div class="hd-meta"${key ? ` data-k="${key}"` : ""}>${meta.map((m, i) => `<span>${i ? "&nbsp;·&nbsp;" : ""}${esc(m)}</span>`).join("")}</div></div>`;
  const reading = (k: string, unit: string) => `<div class="hd-read"><b data-k="${k}"></b><i data-k="${k}-u">${unit}</i></div>`;
  const caption = (left: string, hint: string, right: string) =>
    `<div class="hd-cap"><span>${left}</span><span class="mid hint">${hint}</span><span>${right}</span></div>`;
  const swapCaption = (left: string, nowKey: string, alt: string, right: string) =>
    `<div class="hd-cap"><span>${left}</span><span class="mid swap"><span class="now" data-k="${nowKey}"></span><span class="alt">${alt}</span></span><span>${right}</span></div>`;
  const mrow = (label: string, key: string, name: RampName) => `<div class="hd-mrow"><span>${label}</span>${meter(key, name)}<span data-k="${key}"></span></div>`;
  const kv = (label: string, key: string, cls = "") => `<div class="hd-kv${cls}"><span>${label}</span><span data-k="${key}"></span></div>`;

  function overview(): string {
    const c = sim.cards;
    const cores = c.cpu.cores.map((_, i) => `<div class="hd-core"><span>C${i}</span>${meter(`core${i}`, "cpu")}<span data-k="core${i}"></span></div>`).join("");
    const cpu = card(
      "procs",
      "CPU: show processes",
      title("CPU", [], "cpumeta") +
        reading("cpu", "%") +
        `<div class="hd-graph"><canvas data-c="cpu"></canvas></div>` +
        caption("10 min", "Show processes", "now") +
        `<div class="hd-details"><div class="hd-cores">${cores}</div>${c.cpu.load != null ? kv("Load average", "load", " hd-load") : ""}</div>`,
    );
    const memory = card(
      "memory",
      "Memory: show what uses memory",
      title("Memory", [], "memmeta") +
        reading("mem", "GiB used") +
        `<div class="hd-graph"><canvas data-c="mem"></canvas></div>` +
        caption("0%", "Show what uses memory", "100%") +
        `<div class="hd-details">${c.memory.meters.map((m) => mrow(m.label, `mm:${m.label}`, MEM_RAMP[m.label] ?? "mem")).join("")}</div>`,
    );
    const gpuDetails = (c.gpu.vram ? mrow("VRAM", "vram", "gpu") : "") + c.gpu.rows.map(([label], i) => kv(esc(label), `gr${i}`)).join("");
    const gpu = card(
      "gpu",
      "GPU: show processes",
      title("GPU", [], "gpumeta") + reading("gpu", "%") + `<div class="hd-graph"><canvas data-c="gpu"></canvas></div>` + caption("10 min", "Show processes", "now") + `<div class="hd-details">${gpuDetails}</div>`,
    );
    const t = c.temperature;
    const chips = `<div class="hd-11 hd-m">${esc(t.chips_title)}</div><div class="hd-chips" style="grid-template-columns:repeat(${t.chip_columns},1fr)">${t.chips.map((x, i) => `<div class="hd-chip"><span>${esc(x.label)}</span><span data-k="chip${i}"></span></div>`).join("")}</div>`;
    const fans = t.rows.map(([label], i) => kv(esc(label), `fan${i}`)).join("");
    const temp = card(
      "temp",
      "Temperature: show every sensor",
      title("Temperature", [], "tempmeta") +
        reading("temp", "°C") +
        `<div class="hd-graph"><canvas data-c="temp"></canvas></div>` +
        swapCaption("10 min", "temprange", "Show every sensor", "now") +
        `<div class="hd-details">${chips}${fans}</div>`,
    );
    const storage = card(
      "disk",
      "Storage: show what fills the disk",
      title("Storage", [], "diskmeta") +
        reading("disk", "GiB free") +
        `<div class="hd-graph"><canvas data-c="disk"></canvas></div>` +
        caption("0%", "Show what fills the disk", "100%") +
        `<div class="hd-details">${mrow("Used", "used", "disk")}${c.storage.rows.map(([label], i) => kv(esc(label), `sr${i}`)).join("")}</div>`,
    );
    const dir = (name: string, mark: string, k: string) =>
      `<div class="hd-dir"><div class="hd-legend"><span class="hd-mark" style="background:${mark}"></span>${name}</div>${reading(k, "KiB/s")}<div class="hd-netpeak hd-12">${kv("Peak", `${k}peak`)}${kv("Since boot", `${k}total`)}</div></div>`;
    const network = card(
      "network",
      "Network: show processes",
      title("Network", [], "netmeta") +
        `<div class="hd-net"><div class="hd-netl">${dir("Download", "#2ed3b0", "rx")}${dir("Upload", "#a061d1", "tx")}</div><div class="hd-netr"><div class="hd-graph tall"><canvas data-c="net"></canvas></div>${swapCaption("10 min", "netscale", "Show processes", "now")}</div></div>`,
      " wide",
    );
    const rows = size === WIDE ? [[cpu, memory, gpu, temp], [storage, network]] : [[cpu, memory], [gpu, temp], [storage, network]];
    return `<div class="hd-body">${rows.map((r) => `<div class="hd-rowx">${r.join("")}</div>`).join("")}</div>`;
  }

  function build() {
    if (!core) return;
    win.className = `hd-win hd-os-${os}${size === NARROW ? " hd-narrow" : ""}${shown === "open" ? "" : " hd-off"}`;
    desk.setOS(os, sys.font);
    win.style.setProperty("--hd-font", sys.font);
    win.style.width = `${size.w}px`;
    win.style.height = `${size.h}px`;
    win.innerHTML = titleBar() + overview() + `<div class="hd-pagehost"></div>`;
    refs.clear();
    win.querySelectorAll<HTMLElement>("[data-k]").forEach((el) => refs.set(el.dataset.k!, el));
    win.querySelectorAll<HTMLElement>("[data-m]").forEach((el) => refs.set(`m:${el.dataset.m}`, el));
    fit();
    update();
    renderPage();
    draw();
  }

  /** Scale the window to the page, and drop the detail rows if they do not fit. */
  function fit() {
    const width = root.clientWidth || size.w;
    const want = width >= 700 ? WIDE : NARROW;
    if (want !== size) {
      size = want;
      if (core) return build();
    }
    scale = width / size.w;
    let at = "";
    if (document.fullscreenElement === root) {
      // Full screen: the whole window fits the screen, in its middle.
      const height = root.clientHeight;
      scale = Math.min(scale, height / size.h);
      at = `translate(${(width - size.w * scale) / 2}px, ${(height - size.h * scale) / 2}px) `;
      stage.style.height = `${height}px`;
    } else stage.style.height = `${size.h * scale}px`;
    rest = `${at}scale(${scale})`;
    if (!moving) win.style.transform = rest;
    stage.style.aspectRatio = "auto";
    const body = win.querySelector<HTMLElement>(".hd-body");
    if (body) {
      win.classList.remove("hd-compact");
      if (body.scrollHeight > body.clientHeight + 1) win.classList.add("hd-compact");
    }
  }

  // ---------- Overview readings, once a sample: the core's words for every card ----------

  function update() {
    const c = sim.cards;
    const pct01 = (m: { percent: number | null }) => (m.percent ?? 0) / 100;
    text("cpumeta", c.cpu.meta);
    text("cpu", c.cpu.value);
    c.cpu.cores.forEach((m, i) => (text(`core${i}`, m.value), setMeter(`core${i}`, pct01(m))));
    if (c.cpu.load != null) text("load", c.cpu.load);

    text("memmeta", c.memory.meta);
    text("mem", c.memory.value);
    text("mem-u", c.memory.unit);
    for (const m of c.memory.meters) {
      text(`mm:${m.label}`, m.value);
      setMeter(`mm:${m.label}`, pct01(m));
    }

    text("gpumeta", c.gpu.meta);
    text("gpu", c.gpu.value);
    if (c.gpu.vram) {
      text("vram", c.gpu.vram.value);
      setMeter("vram", pct01(c.gpu.vram));
    }
    c.gpu.rows.forEach(([, v], i) => text(`gr${i}`, v));

    const t = c.temperature;
    text("tempmeta", t.meta);
    text("temp", t.value);
    text("temprange", "0–100 °C");
    t.chips.forEach((x, i) => {
      text(`chip${i}`, x.value);
      const el = refs.get(`chip${i}`);
      if (el && x.celsius != null) el.style.color = rgba(ramp("temp", x.celsius));
    });
    t.rows.forEach(([, v], i) => text(`fan${i}`, v));

    text("diskmeta", c.storage.meta);
    text("disk", c.storage.value);
    text("disk-u", c.storage.unit);
    text("used", c.storage.used.value);
    setMeter("used", pct01(c.storage.used));
    c.storage.rows.forEach(([, v], i) => text(`sr${i}`, v));

    text("netmeta", c.network.meta);
    for (const [k, d] of [["rx", c.network.down], ["tx", c.network.up]] as const) {
      text(k, d.value);
      text(`${k}-u`, d.unit);
      text(`${k}peak`, d.peak);
      text(`${k}total`, d.total);
    }
    text("netscale", c.network.scale_label);
  }

  // ---------- Canvases, every frame: dots the core laid out ----------

  /** A time graph, bottom up. */
  function plotGraph(ctx: CanvasRenderingContext2D, w: number, h: number, which: (typeof GRAPH)[keyof typeof GRAPH], time: number) {
    const cols = Math.max(1, Math.floor(w / CELL)), rows = Math.max(1, Math.floor(h / CELL));
    drawDots(ctx, sim.graph(which, cols, rows), (w - cols * CELL) / 2, h, -1, time);
  }

  function draw() {
    if (shown !== "open") return;
    const time = performance.now() / 1000;
    for (const cv of win.querySelectorAll<HTMLCanvasElement>("canvas[data-c]")) {
      const p = prepare(cv, scale);
      if (!p) continue;
      const { ctx, w, h } = p;
      const cols = Math.max(1, Math.floor(w / CELL));
      switch (cv.dataset.c) {
        case "cpu":
          plotGraph(ctx, w, h, GRAPH.cpu, time);
          break;
        case "gpu":
          plotGraph(ctx, w, h, GRAPH.gpu, time);
          break;
        case "temp":
          plotGraph(ctx, w, h, GRAPH.temp, time);
          break;
        case "mem":
        case "disk": {
          const rows = Math.max(1, Math.floor(h / CELL));
          const dots = sim.fill(cv.dataset.c === "mem" ? FILL.memory : FILL.storage, cols, rows);
          drawDots(ctx, dots, (w - cols * CELL) / 2, h - (h - rows * CELL) / 2, -1, time);
          break;
        }
        case "net": {
          // Download grows up from the middle and upload down from it, on one scale.
          const mid = h / 2, rows = Math.max(1, Math.floor(mid / CELL)), x0 = (w - cols * CELL) / 2;
          drawDots(ctx, sim.graph(GRAPH.down, cols, rows), x0, mid, -1, time);
          drawDots(ctx, sim.graph(GRAPH.up, cols, rows), x0, mid, 1, time);
          break;
        }
        case "membar": {
          const m = memoryParts();
          const segs = memSegments(m);
          bar(ctx, w, h, segs, sys.ram, st.hover, 0, time);
          break;
        }
        case "swapbar":
          bar(ctx, w, h, [{ color: "#e4572e", value: sim.swapUsed }], sys.swap, null, 7, time);
          break;
        case "diskbar":
          bar(ctx, w, h, cats.map((c) => ({ color: c.color, value: categorySize(c) })), sys.disk.total, st.hover, 3, time);
          break;
      }
    }
  }

  // ---------- Pages ----------

  const host = () => win.querySelector<HTMLElement>(".hd-pagehost")!;
  const headCard = (inner: string, aside = "") => `<div class="hd-pcard"><div class="hd-headed"><div>${inner}</div>${aside}</div></div>`;
  const live = (label = "Live") => `<div class="hd-status"><span class="hd-pulse"></span>${label}</div>`;
  const note = (s: string) => `<div class="hd-note">${esc(s)}</div>`;
  const tb = (act: string, label: string, on = false, cls = "") => `<button class="hd-tb${on ? " on" : ""}${cls ? ` ${cls}` : ""}" data-act="${act}">${label}</button>`;
  const cells = (cols: [string, number?][]) => cols.map(([c, w]) => (w ? `<span style="width:${w}px">${c}</span>` : `<span>${c}</span>`)).join("");
  const message = () => (st.msg ? `<div class="hd-msg hd-m" style="margin:0 6px 10px">${icon("check", true)}<span>${esc(st.msg)}</span></div>` : "");
  const armedFor = (id: string) => st.armed?.id === id && st.armed.until > Date.now();

  function filterField(): string {
    return `<label class="hd-field${st.filter ? " filled" : ""}">${icon("search", true)}<input data-id="filter" type="text" spellcheck="false" autocomplete="off" placeholder="Type to filter by name, command, PID or user" value="${esc(st.filter)}"/>${st.filter ? `<button class="hd-clear" data-act="clear-filter" aria-label="Clear the filter">${icon("close", true)}</button>` : ""}</label>`;
  }

  function procsPage(): string {
    const procs = liveProcs(), total = sim.cpu, threads = procs.reduce((a, p) => a + p.threads, 0);
    const head = headCard(
      `<div class="hd-headline"><span class="big">${pct(total)}</span><span>CPU</span><span>${procs.length} processes</span><span>${threads} threads</span></div>` +
        note(`CPU: share of all ${sys.threads} cores over the last 2 seconds, so the rows add up to the CPU graph. Memory: what each process keeps for itself.`),
      live(),
    );
    const q = st.filter.trim().toLowerCase();
    let rows = procs.filter((p) => (!st.mine || p.user === ME) && (!q || `${p.name} ${p.cmd} ${p.pid} ${p.user}`.toLowerCase().includes(q)));
    rows = rows.sort((a, b) => (st.sort === "cpu" ? b.now - a.now : b.mem - a.mem));
    const maxCpu = Math.max(1, ...procs.map((p) => p.now)), maxMem = Math.max(1, ...procs.map((p) => p.mem));
    const tone: Rgb = st.sort === "cpu" ? ramp("cpu", 15) : ramp("mem", 60);
    const list = rows
      .map((p) => {
        const id = `p${p.pid}`, mine = p.user === ME && !p.kernel, going = st.going.has(id);
        const act = going
          ? `<span class="hd-tag">quitting</span>`
          : armedFor(`q${p.pid}`)
            ? tb(`quit:${p.pid}`, `Quit ${p.pid}?`, false, "armed")
            : `<button class="hd-ib${mine ? "" : " blocked"}" ${mine ? `data-act="arm:q${p.pid}" data-tip="Quit"` : `data-tip="Only your own processes can be quit"`} aria-label="Quit ${esc(p.name)}">${icon("power")}</button>`;
        const ex =
          st.picked === id
            ? `<div class="hd-ex"><span><b>${p.pid}</b> ${esc(p.cmd || p.name)}</span><span>as ${esc(p.user)}${p.app ? ` · in ${esc(p.app)}` : ""} · ${p.threads} threads</span></div>`
            : "";
        return `<div class="hd-lr${st.picked === id ? " picked" : ""}${going ? " going" : ""}" data-act="pick:${id}"><div class="hd-li">${cells([
          [`<span class="hd-name">${icon(p.kernel ? "cpu" : "app", true)}<span>${esc(p.name)}</span></span>`],
          [pct(p.now), 56],
          [dotMeter(st.sort === "cpu" ? p.now : p.mem, st.sort === "cpu" ? maxCpu : maxMem, tone), 84],
          [bytes(p.mem), 72],
          [`<span class="hd-m">${upFor(p.up)}</span>`, 40],
          [`<span class="hd-acts">${act}</span>`, 96],
        ])}</div>${ex}</div>`;
      })
      .join("");
    const empty = rows.length ? "" : `<div class="hd-empty">${q ? "No process matches this filter. Esc clears it." : "No processes to show."}</div>`;
    return (
      head +
      `<div class="hd-pcard"><div class="hd-tools">${filterField()}<div class="hd-tg">${tb("sort:cpu", "CPU", st.sort === "cpu")}${tb("sort:mem", "Memory", st.sort === "mem")}</div>${tb("mine", "Only mine", st.mine)}</div>` +
      message() +
      `<div class="hd-lh">${cells([["Name"], ["CPU", 56], ["", 84], ["Memory", 72], ["Up", 40], ["", 96]])}</div><div class="hd-list">${list}</div>${empty}</div>`
    );
  }

  function memSegments(m: ReturnType<typeof memoryParts>): Segment[] {
    const values: Record<string, number> = { apps: m.apps, system: m.system, files: m.files, kernel: m.kernel, cache: m.cache };
    return memCats().map((c) => ({ color: c.color, value: values[c.key] }));
  }
  const memCats = () => MEMORY_CATEGORIES.filter((c) => c.key !== "files" || os === "linux");

  function memoryPage(): string {
    const m = memoryParts(), list = memCats(), segs = memSegments(m);
    // Linux's pressure stall figure (holtty-app/src/pages/memory.rs words it): apps wait once RAM runs short.
    const stall = Math.max(0, (m.used / sys.ram - 0.88) * 400);
    const pressure =
      os !== "linux"
        ? "Live"
        : stall < 1
          ? "Live · no memory pressure"
          : stall < 10
            ? `Live · light memory pressure (${stall.toFixed(1)}%)`
            : `Live · apps wait for memory ${stall.toFixed(0)}% of the time`;
    const head =
      headCard(
        `<div class="hd-headline"><span class="big">${bytes(m.used)}</span><span>of ${bytes(sys.ram)}</span><span>${bytes(sys.ram - m.used)} available</span></div>`,
        live(pressure),
      ).replace(/<\/div>$/, "") +
      `<div class="hd-barc"><canvas data-c="membar"></canvas></div><div class="hd-swapl"><span>Swap</span><span>${sys.swap ? `${bytes(sim.swapUsed)} of ${bytes(sys.swap)}` : "No swap"}</span></div><div class="hd-barc swapbar"><canvas data-c="swapbar"></canvas></div></div>`;
    const side = `<div class="hd-pcard side" style="width:380px"><div class="hd-subhead">Categories</div>${list
      .map((c, i) => `<button class="hd-cat${st.memCat === i ? " on" : ""}" data-act="memcat:${i}" data-hover="${i}"><span class="hd-sw" style="background:${c.color}"></span><span class="n">${c.name}</span><span class="v">${bytes(segs[i].value)}</span></button>`)
      .join("")}</div>`;
    const cat = list[Math.min(st.memCat, list.length - 1)];
    const blurb = cat.key === "apps" ? (os === "linux" ? APPS_BLURB.linux : APPS_BLURB.other) : "blurb" in cat ? cat.blurb : "";
    let rows = "";
    const tone = hex(cat.color);
    if (cat.key === "apps") {
      const groups = new Map<string, LiveProc[]>();
      for (const p of liveProcs()) if (p.app) groups.set(p.app, [...(groups.get(p.app) ?? []), p]);
      const apps = [...groups].map(([name, ps]) => ({ name, ps, mem: ps.reduce((a, p) => a + p.mem, 0) * m.appsK })).sort((a, b) => b.mem - a.mem);
      const max = Math.max(1, ...apps.map((a) => a.mem));
      rows = apps
        .map((a) => {
          const id = `a:${a.name}`, going = st.going.has(id);
          const act = going ? `<span class="hd-tag">quitting</span>` : armedFor(`qa:${a.name}`) ? tb(`quitapp:${a.name}`, `Quit ${esc(a.name)}?`, false, "armed") : `<button class="hd-ib" data-act="arm:qa:${esc(a.name)}" data-tip="Quit" aria-label="Quit ${esc(a.name)}">${icon("power")}</button>`;
          const top = [...a.ps].sort((x, y) => y.mem - x.mem)[0];
          const ex =
            st.picked === id
              ? `<div class="hd-ex">${a.ps.map((p) => `<span>${p.pid} ${esc(p.name)} · ${bytes(p.mem * m.appsK)}</span>`).join("")}</div>`
              : "";
          return `<div class="hd-lr${st.picked === id ? " picked" : ""}${going ? " going" : ""}" data-act="pick:${esc(id)}"><div class="hd-li">${cells([
            [`<span class="hd-name">${icon("app", true)}<span>${esc(a.name)}</span><span class="hd-sm">${a.ps.length > 1 ? `└ ${a.ps.length} processes, mostly ${esc(top.name)}` : ""}</span></span>`],
            [dotMeter(a.mem, max, tone), 84],
            [bytes(a.mem), 72],
            [`<span class="hd-acts">${act}</span>`, 96],
          ])}</div>${ex}</div>`;
        })
        .join("");
    } else if (cat.key === "system") {
      const ps = liveProcs().filter((p) => !p.app && !p.kernel).sort((a, b) => b.mem - a.mem);
      const max = Math.max(1, ...ps.map((p) => p.mem));
      rows = ps
        .map((p) => `<div class="hd-lr"><div class="hd-li">${cells([[`<span class="hd-name">${icon("cpu", true)}<span>${esc(p.name)}</span><span class="hd-sm">as ${esc(p.user)}</span></span>`], [dotMeter(p.mem, max, tone), 84], [bytes(p.mem), 72], ["", 96]])}</div></div>`)
        .join("");
    } else if (cat.key === "files") {
      const max = Math.max(1, ...files.map((f) => f.size));
      rows = files
        .map((f, i) => {
          const act = armedFor(`rf${i}`) ? tb(`rmfile:${i}`, "Delete for good?", false, "armed") : `<button class="hd-ib" data-act="arm:rf${i}" data-tip="Delete" aria-label="Delete ${esc(f.name)}">${icon("trash")}</button>`;
          return `<div class="hd-lr"><div class="hd-li">${cells([[`<span class="hd-name">${icon(f.folder ? "folder" : "file", true)}<span>${esc(f.name)}</span></span>`], [dotMeter(f.size, max, tone), 84], [bytes(f.size), 72], [`<span class="hd-acts">${act}</span>`, 96]])}</div></div>`;
        })
        .join("");
      if (!files.length) rows = `<div class="hd-empty">Nothing here.</div>`;
    } else {
      const parts = cat.key === "kernel" ? KERNEL_PARTS : CACHE_PARTS, whole = cat.key === "kernel" ? m.kernel : m.cache;
      rows = parts.map(([n, s]) => `<div class="hd-lr"><div class="hd-li">${cells([[`<span class="hd-name"><span>${n}</span></span>`], [dotMeter(s, parts[0][1] > s ? parts[0][1] : s, tone), 84], [bytes(whole * s), 72], ["", 96]])}</div></div>`).join("");
    }
    const main = `<div class="hd-pcard main"><div class="hd-top"><b style="font-weight:500">${cat.name}</b><span class="hd-m">${bytes(segs[st.memCat]?.value ?? 0)}</span></div><div class="hd-blurb" style="margin:4px 0 12px">${esc(blurb)}</div>${message()}<div class="hd-list">${rows}</div></div>`;
    return head + `<div class="hd-split${size === NARROW ? " stack" : ""}">${side}${main}</div>`;
  }

  function gpuPage(): string {
    const g = sim.gpu, gt = sim.gpuTemp, app = scenarioRunning(), o = sim.owned;
    const head = headCard(
      `<div class="hd-headline"><span class="big">${pct(g)}</span><span>GPU</span><span>${esc(sys.gpu)}${gt != null ? ` · ${gt.toFixed(0)}°C` : ""}</span>${sys.otherGraphics ? `<span>Also ${esc(sys.otherGraphics)}</span>` : ""}</div>` +
        note(sys.gpuAbout),
      live(),
    );
    const own = app && o.gpu >= 1 ? [{ pid: app.procs[0].pid, name: app.procs[0].name, usage: 0, now: o.gpu, mem: sys.vram ? sim.vramUsed * 0.7 : null }] : [];
    const rows = [...own, ...sys.gpuProcs.map((p, i) => ({ ...p, now: gpuNow[i] ?? p.usage }))].sort((a, b) => (st.gpuSort === "usage" ? b.now - a.now : (b.mem ?? 0) - (a.mem ?? 0)));
    const max = Math.max(1, ...rows.map((r) => r.now)), tone = ramp("gpu", 55);
    const list = rows
      .map((p) => {
        const id = `g${p.pid}`, ex = st.picked === id ? `<div class="hd-ex"><span><b>${p.pid}</b> ${esc(p.name)}</span><span>as ${ME}</span></div>` : "";
        return `<div class="hd-lr${st.picked === id ? " picked" : ""}" data-act="pick:${id}"><div class="hd-li">${cells([
          [`<span class="hd-name">${icon("app", true)}<span>${esc(p.name)}</span></span>`],
          [pct(p.now), 56],
          [dotMeter(p.now, max, tone), 84],
          ...(sys.vram ? ([[p.mem == null ? "–" : bytes(p.mem), 96]] as [string, number][]) : []),
        ])}</div>${ex}</div>`;
      })
      .join("");
    const tools = sys.vram ? `<div class="hd-tools"><div class="hd-tg">${tb("gsort:usage", "Usage", st.gpuSort === "usage")}${tb("gsort:mem", "Video memory", st.gpuSort === "mem")}</div></div>` : "";
    const foot = sys.vram ? `<div class="hd-note" style="margin:12px 6px 0">${bytes(sim.vramUsed)} of ${bytes(sys.vram)} video memory</div>` : "";
    return head + `<div class="hd-pcard">${tools}<div class="hd-lh">${cells([["Process"], ["GPU", 56], ["", 84], ...(sys.vram ? ([["Video memory", 96]] as [string, number][]) : [])])}</div><div class="hd-list">${list}</div>${foot}</div>`;
  }

  function tempPage(): string {
    const now = sim.sensors, hot = now.reduce((b, v, i) => (v > now[b] ? i : b), 0);
    const head = headCard(
      `<div class="hd-headline"><span class="big">${sim.temp.toFixed(0)}°C</span><span>hottest ${esc(sys.sensors[hot].label)} at ${now[hot].toFixed(0)}°C</span></div>`,
      live(),
    );
    const sensors = sys.sensors
      .map((s, i) => {
        const v = now[i], steady = s.hi - s.lo < 4;
        return `<div class="hd-lr"><div class="hd-li">${cells([
          [`<span class="hd-name">${icon("thermometer", true)}<span>${esc(s.label)}</span>${s.full && s.full !== s.label ? `<span class="hd-sm">${esc(s.full)}</span>` : ""}</span>`],
          [`<span style="color:${rgba(ramp("temp", v))}">${v.toFixed(0)}°C</span>`, 64],
          [`<span class="hd-m">${steady ? "steady" : `${s.lo}–${s.hi}°C`}</span>`, 96],
        ])}</div></div>`;
      })
      .join("");
    const fans = sys.fans.length
      ? `<div class="hd-pcard"><b style="font-weight:500">Fans</b><div class="hd-list" style="margin-top:12px">${sys.fans
          .map((f, i) => {
            const live = sim.snap.temperature.fans[i], rpm = live?.rpm ?? f.rpm, duty = live?.duty ?? f.duty;
            return `<div class="hd-lr"><div class="hd-li">${cells([[`<span class="hd-name">${icon("fan", true)}<span>${esc(f.label)}</span><span class="hd-sm">driven at ${duty.toFixed(0)}%</span></span>`], [`${rpm} rpm`, 96]])}</div></div>`;
          })
          .join("")}</div></div>`
      : "";
    return head + `<div class="hd-pcard"><b style="font-weight:500">Sensors</b><div class="hd-lh" style="margin-top:12px">${cells([["Sensor"], ["Now", 64], ["10 min", 96]])}</div><div class="hd-list">${sensors}</div></div>` + fans;
  }

  function networkPage(): string {
    const head = headCard(
      `<div class="hd-headline"><span class="big">${rate(sim.rx)}</span><span>down</span><span>${rate(sim.tx)} up</span></div>` +
        note(`${bytes(sim.snap.network.rx_total)} down and ${bytes(sim.snap.network.tx_total)} up since boot`),
      live(),
    );
    if (!sys.netProcs) return head + `<div class="hd-pcard"><div class="hd-empty">${esc(sys.netAbout)}</div></div>`;
    const k = st.netSort === "now" ? "now" : "total";
    const rows = [...(scNet ? [scNet] : []), ...net].sort((a, b) => b[k][0] + b[k][1] - (a[k][0] + a[k][1]));
    const max = Math.max(1, ...rows.map((r) => r[k][0])), tone = ramp("down", 0.5);
    const fmt = (v: number) => (k === "now" ? rate(v) : bytes(v));
    const list = rows
      .map((p) => {
        const id = `n${p.pid}`, ex = st.picked === id ? `<div class="hd-ex"><span><b>${p.pid}</b> ${esc(p.name)}</span><span>as ${ME}</span></div>` : "";
        return `<div class="hd-lr${st.picked === id ? " picked" : ""}" data-act="pick:${id}"><div class="hd-li">${cells([
          [`<span class="hd-name">${icon("app", true)}<span>${esc(p.name)}</span></span>`],
          [dotMeter(p[k][0], max, tone), 84],
          [fmt(p[k][0]), 96],
          [fmt(p[k][1]), 96],
        ])}</div>${ex}</div>`;
      })
      .join("");
    return (
      head +
      `<div class="hd-pcard"><div class="hd-tools"><div class="hd-tg">${tb("nsort:now", "Now", st.netSort === "now")}${tb("nsort:total", "Since opened", st.netSort === "total")}</div></div>` +
      `<div class="hd-note" style="margin:0 6px 12px">${esc(sys.netAbout)}</div>` +
      `<div class="hd-lh">${cells([["Process"], ["", 84], [k === "now" ? "Down" : "Down, since opened", 96], [k === "now" ? "Up" : "Up, since opened", 96]])}</div><div class="hd-list">${list}</div></div>`
    );
  }

  function diskPage(): string {
    const used = sim.diskUsed, total = sys.disk.total;
    const head =
      headCard(
        `<div class="hd-headline"><span class="big">${bytes(used)}</span><span>of ${bytes(total)} used</span><span>${bytes(total - used)} free</span></div>`,
        `<div class="hd-status">${icon("check", true)}Measured ${sys.disk.drive === "/" ? "/" : esc(sys.disk.drive)}</div>`,
      ).replace(/<\/div>$/, "") + `<div class="hd-barc"><canvas data-c="diskbar"></canvas></div></div>`;
    const sizes = cats.map(categorySize);
    const side = `<div class="hd-pcard side" style="width:360px"><div class="hd-subhead">Categories</div>${cats
      .map((c, i) => `<button class="hd-cat${st.diskCat === i ? " on" : ""}" data-act="diskcat:${i}" data-hover="${i}"><span class="hd-sw" style="background:${c.color}"></span><span class="n">${c.name}</span><span class="v">${bytes(sizes[i])}</span></button>`)
      .join("")}</div>`;
    const cat = cats[st.diskCat], catSize = sizes[st.diskCat];
    const flagged = cat.items.filter((i) => i.tag === "junk" || i.tag === "unused");
    const flaggedSize = flagged.reduce((a, i) => a + i.size, 0);
    const lower = cat.name.toLowerCase();
    let action = "";
    if (cat.name === "Caches" && cat.items.length)
      action = st.armed?.id === "clearall" && armedFor("clearall") ? tb("clearall", `Delete all ${lower} for good?`, false, "armed") : tb("arm:clearall", "Clear all caches");
    else if (cat.name === "Trash" && cat.items.length)
      action = armedFor("empty") ? tb("empty", `Empty the ${sys.trashName} for good?`, false, "armed") : tb("arm:empty", `Empty the ${sys.trashName}`);
    const actionRow =
      action || flagged.length
        ? `<div class="hd-action"><span class="junk">${flagged.length ? `${bytes(flaggedSize)} probably not needed` : ""}</span>${action}</div>`
        : "";
    // The download in progress lands in Downloads.
    const sizeOf = (it: DiskCategory["items"][number]) => it.size + (isDownloads(it) ? sim.downloaded : 0);
    const items = cat.items.filter((i) => !st.junkOnly || i.tag === "junk" || i.tag === "unused").sort((a, b) => sizeOf(b) - sizeOf(a));
    const max = Math.max(1, ...items.map(sizeOf)), tone = hex(cat.color);
    const list = items
      .map((it) => {
        const i = cat.items.indexOf(it), id = `d${st.diskCat}:${i}`;
        const system = it.tag === "system" || cat.name === "Trash";
        const act = system
          ? ""
          : armedFor(`mv${id}`)
            ? tb(`move:${i}`, "Move to Trash?", false, "armed")
            : `<button class="hd-ib" data-act="arm:mv${id}" data-tip="Move to ${esc(sys.trashName)}" aria-label="Move ${esc(it.name)} to the ${esc(sys.trashName)}">${icon("trash")}</button>`;
        const tag = it.tag ? `<span class="hd-tag${it.tag === "junk" || it.tag === "unused" ? " warn" : ""}">${it.tag}</span>` : "";
        const why = [it.reason ? esc(it.reason) : "", it.mostly ? `└ mostly in ${esc(it.mostly[0])} · ${bytes(it.mostly[1])}` : ""].filter(Boolean);
        const ex =
          st.picked === id
            ? `<div class="hd-ex">${why.map((w) => `<span>${w}</span>`).join("")}<span>${bytes(sizeOf(it))} · ${pct((sizeOf(it) / total) * 100)} of the disk</span></div>`
            : why.length
              ? `<div class="hd-ex"><span class="why">${why[0]}</span></div>`
              : "";
        return `<div class="hd-lr${st.picked === id ? " picked" : ""}" data-act="pick:${id}"><div class="hd-li">${cells([
          [`<span class="hd-name">${icon(it.folder ? "folder" : "file", true)}<span>${esc(it.name)}</span>${tag}</span>`],
          [dotMeter(sizeOf(it), max, tone), 84],
          [bytes(sizeOf(it)), 72],
          [`<span class="hd-m">${ago(it.age)}</span>`, 84],
          [`<span class="hd-acts">${act}</span>`, 128],
        ])}</div>${ex}</div>`;
      })
      .join("");
    const empty = items.length ? "" : `<div class="hd-empty">${st.junkOnly ? "Nothing labelled junk or unused here." : "Nothing here."}</div>`;
    const crumbs = `<div class="hd-crumbs"><span class="hd-crumb">${icon("drive", true)}${esc(sys.disk.drive)}</span>${icon("chevron", true)}<span class="hd-crumb cur">${cat.name}</span></div>`;
    const main = `<div class="hd-pcard main"><div class="hd-top">${crumbs}<span class="hd-m" style="white-space:nowrap">${bytes(catSize)} · ${pct((catSize / total) * 100)} of the disk</span></div><div class="hd-blurb">${esc(cat.blurb)}</div>${actionRow}<div class="hd-tools" style="margin:${actionRow ? 0 : 12}px 0 12px">${tb("junk", "Only junk and unused", st.junkOnly)}</div>${message()}<div class="hd-lh">${cells([["Name"], ["", 84], ["Size", 72], ["Last used", 84], ["", 128]])}</div><div class="hd-list">${list}</div>${empty}</div>`;
    return head + `<div class="hd-split${winNarrow() ? " stack" : ""}">${side}${main}</div>`;
  }
  const winNarrow = () => size === NARROW;

  function aboutPage(): string {
    const status =
      st.check === "looking"
        ? `<div class="hd-aside">${icon("loader", true).replace('class="i s"', 'class="i s hd-spin"')}Looking for a new version…</div>`
        : st.check === "done"
          ? `<div class="hd-aside">${icon("check", true)}${opts.version ? `Holtty ${esc(opts.version)} is` : "You have"} the newest version.</div>`
          : `<div class="hd-aside">${icon("info", true)}Holtty looks for a new version once it has started, then every six hours.</div>`;
    return `<div style="display:flex;flex-direction:column;align-items:center;gap:6px;padding:12px 0 4px;text-align:center"><img src="/favicon.svg" width="56" height="56" alt="" style="border-radius:12px;margin-bottom:6px"/><b style="font-size:16px;font-weight:600">Holtty</b>${opts.version ? `<span class="hd-m">Version ${esc(opts.version)}</span>` : ""}<span class="hd-m hd-12">CPU, memory, GPU, temperature, storage and network as dot-matrix graphs.</span><div style="display:flex;gap:8px;margin-top:10px"><a class="hd-tb" href="https://github.com/TechOctopus/holtty" target="_blank" rel="noopener" style="text-decoration:none">${icon("source", true)}Source on GitHub</a><a class="hd-tb" href="https://github.com/TechOctopus/holtty/releases" target="_blank" rel="noopener" style="text-decoration:none">${icon("download", true)}All releases</a></div></div><div class="hd-pcard"><b style="font-weight:500">Updates</b><div class="hd-12" style="margin:10px 0 12px">${status}</div>${tb("check", `${icon("refresh", true)}Check for updates`)}</div>`;
  }

  function renderPage() {
    const h = host();
    if (!st.page) {
      if (h.childElementCount) h.replaceChildren();
      return;
    }
    let panel = h.querySelector<HTMLElement>(".hd-panel");
    if (!panel || panel.dataset.page !== st.page) {
      const about = st.page === "about";
      const dims = about ? "width:min(100% - 32px,460px)" : "width:min(100% - 32px,1280px);height:calc(100% - 48px)";
      h.innerHTML = `<div class="hd-overlay"><div class="hd-scrim" data-act="close"></div><div class="hd-panel" data-page="${st.page}" role="dialog" aria-label="${PAGE_TITLE[st.page]}" style="${dims}"><div class="hd-phead"><b>${PAGE_TITLE[st.page]}</b><button class="hd-ib" data-act="close" data-tip="Close (Esc)" aria-label="Close">${icon("close")}</button></div><div class="hd-pbody"></div></div></div>`;
      panel = h.querySelector<HTMLElement>(".hd-panel")!;
    }
    const body = panel.querySelector<HTMLElement>(".hd-pbody")!;
    // Keep focus and the caret across the redraw.
    const active = document.activeElement as HTMLElement | null;
    const focusId = active && body.contains(active) ? (active.dataset.id ?? active.dataset.act) : null;
    const caret = active instanceof HTMLInputElement ? [active.selectionStart, active.selectionEnd] : null;
    const html = { procs: procsPage, memory: memoryPage, gpu: gpuPage, temp: tempPage, network: networkPage, disk: diskPage, about: aboutPage }[st.page]();
    body.innerHTML = html;
    if (focusId) {
      const el = body.querySelector<HTMLElement>(`[data-id="${focusId}"],[data-act="${CSS.escape(focusId)}"]`);
      if (el) {
        el.focus({ preventScroll: true });
        if (caret && el instanceof HTMLInputElement) el.setSelectionRange(caret[0], caret[1]);
      } else win.focus({ preventScroll: true });
    }
  }

  function open(page: PageKey) {
    st = { ...freshState(), page, check: st.check };
    if (page === "network") for (const p of net) p.total = [0, 0];
    renderPage();
    draw();
    const input = win.querySelector<HTMLInputElement>('[data-id="filter"]');
    (input ?? win.querySelector<HTMLElement>('.hd-phead [data-act="close"]'))?.focus({ preventScroll: true });
  }
  function close() {
    const was = st.page;
    st = { ...freshState(), check: st.check };
    renderPage();
    const back = was && was !== "about" ? win.querySelector<HTMLElement>(`[data-act="open:${was}"]`) : win.querySelector<HTMLElement>('[data-act="about"]');
    (back ?? win).focus({ preventScroll: true });
  }

  // ---------- The window's own buttons ----------

  /** The window's transform at rest; fit() keeps it, and animations return to it. */
  let rest = "scale(1)";
  let moving = false;
  const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

  /** Run the window from one transform to another, then call done. */
  function glide(from: string, to: string, fade: [number, number], ms: number, done: () => void) {
    if (calm()) return done();
    moving = true;
    win.classList.remove("hd-off");
    win.style.transition = "none";
    win.style.transform = from;
    win.style.opacity = String(fade[0]);
    void win.offsetWidth;
    win.style.transition = `transform ${ms}ms cubic-bezier(0.3, 0.7, 0.2, 1), opacity ${ms}ms ease`;
    win.style.transform = to;
    win.style.opacity = String(fade[1]);
    later(() => {
      moving = false;
      win.style.transition = "";
      win.style.opacity = "";
      win.style.transform = rest;
      done();
    }, ms + 20);
  }
  /** The transform that shrinks the window into the app's icon. */
  function inIcon(): string {
    const icon = desk.iconRect(), box = stage.getBoundingClientRect(), k = (icon.width * 0.9) / size.w;
    const x = icon.left - box.left + icon.width / 2 - (size.w * k) / 2, y = icon.top - box.top + icon.height / 2 - (size.h * k) / 2;
    return `translate(${x}px, ${y}px) scale(${k})`;
  }
  /** The transform of the window a little smaller, about its middle, for closing and opening. */
  function shrunk(): string {
    const w = size.w * scale, h = size.h * scale;
    return `translate(${w * 0.03}px, ${h * 0.03}px) ${rest}`.replace(/scale\(([\d.e-]+)\)$/, (_, k) => `scale(${+k * 0.94})`);
  }
  async function leaveFullScreen() {
    if (document.fullscreenElement === root) await document.exitFullscreen().catch(() => {});
  }

  function minimize() {
    if (shown !== "open" || moving) return;
    tip.remove();
    leaveFullScreen().then(() => {
      shown = "minimized";
      desk.show("minimized");
      glide(rest, inIcon(), [1, 0.2], 420, () => win.classList.add("hd-off"));
    });
  }
  function closeWindow() {
    if (shown !== "open" || moving) return;
    tip.remove();
    leaveFullScreen().then(() => {
      shown = "closed";
      desk.show("closed");
      glide(rest, shrunk(), [1, 0], 220, () => {
        win.classList.add("hd-off");
        // A closed app opens again from the start.
        st = { ...freshState(), check: st.check };
        renderPage();
        desk.focus();
      });
    });
  }
  function restore() {
    if (shown === "open" || moving) return;
    const was = shown;
    shown = "open";
    draw();
    if (was === "closed") desk.bounce();
    glide(was === "minimized" ? inIcon() : shrunk(), rest, [was === "minimized" ? 0.2 : 0, 1], was === "minimized" ? 380 : 240, () => {
      desk.hide();
      win.focus({ preventScroll: true });
    });
    if (calm()) {
      win.classList.remove("hd-off");
      desk.hide();
    }
  }
  function toggleFullScreen() {
    if (document.fullscreenElement === root) return void document.exitFullscreen().catch(() => {});
    if (!root.requestFullscreen) return;
    root.requestFullscreen().catch(() => {});
  }
  // Entering or leaving full screen changes the maximize button's words and the window's fit.
  const onFull = () => {
    if (!core) return fit();
    build();
  };
  document.addEventListener("fullscreenchange", onFull);

  // ---------- Input ----------

  function act(a: string) {
    const [verb, ...rest] = a.split(":");
    const arg = rest.join(":");
    switch (verb) {
      case "open":
        return open(arg as PageKey);
      case "about":
        return open("about");
      case "wclose":
        return closeWindow();
      case "wmin":
        return minimize();
      case "wmax":
        return toggleFullScreen();
      case "close":
        return close();
      case "sort":
        st.sort = arg as State["sort"];
        break;
      case "mine":
        st.mine = !st.mine;
        break;
      case "gsort":
        st.gpuSort = arg as State["gpuSort"];
        break;
      case "nsort":
        st.netSort = arg as State["netSort"];
        break;
      case "junk":
        st.junkOnly = !st.junkOnly;
        break;
      case "clear-filter":
        st.filter = "";
        renderPage();
        win.querySelector<HTMLInputElement>('[data-id="filter"]')?.focus();
        return;
      case "pick":
        st.picked = st.picked === arg ? null : arg;
        break;
      case "memcat":
        st.memCat = +arg;
        st.picked = null;
        st.msg = null;
        break;
      case "diskcat":
        st.diskCat = +arg;
        st.picked = null;
        st.msg = null;
        st.armed = null;
        break;
      case "arm":
        st.armed = { id: arg, until: Date.now() + 5000 };
        later(() => st.armed?.id === arg && st.armed.until <= Date.now() && ((st.armed = null), renderPage()), 5050);
        break;
      case "quit": {
        const p = liveProcs().find((x) => x.pid === +arg);
        if (!p) break;
        const id = `p${p.pid}`;
        st.armed = null;
        st.going.add(id);
        later(() => {
          // Quitting the scenario's app ends the scenario; its load and memory wind down in the core.
          if (p.scenario) endScenario();
          else {
            procs = procs.filter((x) => x.pid !== p.pid);
            sim.giveBack(p.mem);
          }
          st.going.delete(id);
          if (st.picked === id) st.picked = null;
          st.msg = `Quit ${p.name}: about ${bytes(p.mem)} back.`;
          renderPage();
        }, 900);
        break;
      }
      case "quitapp": {
        const id = `a:${arg}`, gone = liveProcs().filter((x) => x.app === arg), back = gone.reduce((s, p) => s + p.mem, 0);
        st.armed = null;
        st.going.add(id);
        later(() => {
          if (gone.some((p) => p.scenario)) endScenario();
          const mine = gone.filter((p) => !p.scenario);
          procs = procs.filter((x) => x.app !== arg);
          sim.giveBack(mine.reduce((s, p) => s + p.mem, 0));
          st.going.delete(id);
          st.msg = `Quit ${arg}: about ${bytes(back)} back.`;
          renderPage();
        }, 900);
        break;
      }
      case "rmfile": {
        const f = files[+arg];
        st.armed = null;
        if (f) {
          files = files.filter((x) => x !== f);
          sim.setFiles(files.reduce((a, x) => a + x.size, 0));
          st.msg = `Deleted ${f.name} (${bytes(f.size)}).`;
        }
        break;
      }
      case "move": {
        const cat = cats[st.diskCat], it = cat.items[+arg];
        st.armed = null;
        if (it) {
          cat.items = cat.items.filter((x) => x !== it);
          const trash = cats.find((c) => c.name === "Trash")!;
          trash.items.push({ ...it, name: it.name.replace(/^.*[\\/](?=[^\\/]+[\\/]?$)/, ""), tag: undefined, reason: undefined, mostly: undefined, age: 0 });
          sim.setDisk(diskParts());
          st.picked = null;
          st.msg = `Moved ${it.name} (${bytes(it.size)}) to the ${sys.trashName}. Empty the ${sys.trashName} to get the space back.`;
        }
        break;
      }
      case "empty":
      case "clearall": {
        const cat = cats[st.diskCat], freed = cat.items.reduce((a, i) => a + i.size, 0);
        st.armed = null;
        cat.items = [];
        sim.setDisk(diskParts());
        st.msg = verb === "empty" ? `Deleted ${sys.trashName} (${bytes(freed)}).` : `${cat.name}: ${bytes(freed)} cleared.`;
        update();
        break;
      }
      case "check":
        if (st.check === "looking") return;
        st.check = "looking";
        later(() => ((st.check = "done"), st.page === "about" && renderPage()), 1400);
        break;
    }
    renderPage();
  }

  const onClick = (e: MouseEvent) => {
    const el = (e.target as HTMLElement).closest<HTMLElement>("[data-act]");
    if (!el || !win.contains(el)) return;
    // A click on a button inside a row is the button's, not the row's.
    e.stopPropagation();
    act(el.dataset.act!);
  };
  const onKey = (e: KeyboardEvent) => {
    const inside = win.contains(document.activeElement) || document.activeElement === document.body;
    if (!inside) return;
    if (e.key === "Escape" && st.page) {
      e.preventDefault();
      if (st.armed) st.armed = null;
      else if (st.picked) st.picked = null;
      else if (st.filter) st.filter = "";
      else return close();
      renderPage();
      return;
    }
    const el = document.activeElement as HTMLElement | null;
    if ((e.key === "Enter" || e.key === " ") && el?.classList.contains("hd-card") && win.contains(el)) {
      e.preventDefault();
      act(el.dataset.act!);
    }
  };
  const onInput = (e: Event) => {
    const t = e.target as HTMLInputElement;
    if (t.dataset.id !== "filter") return;
    st.filter = t.value;
    st.picked = null;
    renderPage();
  };

  // Tooltips and bar highlights, by hover.
  const tip = document.createElement("div");
  tip.className = "hd-tip";
  const onOver = (e: MouseEvent) => {
    const t = e.target as HTMLElement;
    const hov = t.closest<HTMLElement>("[data-hover]");
    st.hover = hov ? +hov.dataset.hover! : null;
    const el = t.closest<HTMLElement>("[data-tip]");
    if (!el) return tip.remove();
    const r = el.getBoundingClientRect(), w = win.getBoundingClientRect();
    tip.textContent = el.dataset.tip!;
    win.append(tip);
    const x = (r.left + r.width / 2 - w.left) / scale, y = (r.bottom - w.top) / scale + 6;
    tip.style.left = `${clamp(x - tip.offsetWidth / 2, 8, size.w - tip.offsetWidth - 8)}px`;
    tip.style.top = `${y}px`;
  };
  const onLeave = () => {
    tip.remove();
    st.hover = null;
  };

  win.addEventListener("click", onClick);
  win.addEventListener("input", onInput);
  win.addEventListener("mouseover", onOver);
  win.addEventListener("mouseleave", onLeave);
  document.addEventListener("keydown", onKey);

  // ---------- Clocks ----------

  const sampler = window.setInterval(() => {
    if (!core || !visible || document.hidden) return;
    sim.step();
    jitter();
    update();
    if (st.page && st.page !== "about") renderPage();
  }, SAMPLE_MS);
  const framer = window.setInterval(() => core && visible && !document.hidden && draw(), FRAME_MS);
  const io = new IntersectionObserver(([e]) => (visible = e.isIntersecting), { rootMargin: "100px" });
  io.observe(root);
  const ro = new ResizeObserver(() => fit());
  ro.observe(root);

  // The core is fetched once per page; until it arrives the stage keeps the window's place.
  let gone = false;
  fit();
  loadCore().then(
    (module) => {
      if (gone) return;
      core = module;
      resetData();
      jitter();
      build();
    },
    (err) => {
      if (gone) return;
      console.error(err);
      stage.insertAdjacentHTML("beforeend", `<div class="hd-failed">The live demo could not load. Reload the page to try again.</div>`);
    },
  );

  return {
    setOS(next) {
      if (next === os) return;
      os = next;
      if (!core) return;
      resetData();
      jitter();
      tip.remove();
      build();
    },
    setScenario(key) {
      setScenario(key);
      if (!core) return;
      jitter();
      update();
      if (st.page && st.page !== "about") renderPage();
    },
    destroy() {
      gone = true;
      sim?.free();
      window.clearInterval(sampler);
      window.clearInterval(framer);
      timers.forEach((t) => window.clearTimeout(t));
      io.disconnect();
      ro.disconnect();
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("fullscreenchange", onFull);
      desk.destroy();
      root.replaceChildren();
    },
  };
}

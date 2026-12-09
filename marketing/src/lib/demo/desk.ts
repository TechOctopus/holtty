// The desktop behind the demo window. It shows when the window is minimized (with the app's icon in the
// Dock, taskbar or dock, drawing a live CPU graph) or closed. Closed, it hides a game: a memory leak, played
// as a snake on the app's dot grid, that eats processes until the OOM killer gets it.

import { ramp, rgba } from "@/lib/color";
import type { OS } from "@/lib/platform";

export interface DeskOptions {
  /** The app's icon was clicked, or "Open Holtty". */
  onOpen(): void;
  /** The CPU graph's dots for the icon, laid out by the core. */
  cpuDots(cols: number, rows: number): Float32Array;
  /** Processes the leak can eat: names and resident memory in bytes. */
  prey(): { name: string; mem: number }[];
  /** The machine's memory in bytes, and how much is in use. */
  memory(): { total: number; used: number };
}

export interface Desk {
  setOS(os: OS, font: string): void;
  /** Show the desktop: the window is now minimized or closed. */
  show(as: "minimized" | "closed"): void;
  hide(): void;
  /** The app's icon on the page, which a minimizing window flies into. */
  iconRect(): DOMRect;
  /** Bounce the icon, as a launching app does. */
  bounce(): void;
  focus(): void;
  destroy(): void;
}

type Phase = "off" | "minimized" | "closed" | "playing" | "over";
interface Cell {
  x: number;
  y: number;
}
interface Game {
  body: Cell[];
  dir: Cell;
  queue: Cell[];
  grow: number;
  used: number;
  total: number;
  leaked: number;
  food: (Cell & { name: string; gb: number }) | null;
  pops: { x: number; y: number; text: string; t: number }[];
  auto: boolean;
  speed: number;
  over: boolean;
}

const GiB = 1024 ** 3;
const DOCK_NAME: Record<OS, string> = { mac: "Dock", win: "taskbar", linux: "dock" };
const BEST_KEY = "hd-leak-best";
const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const KEYS: Record<string, [number, number]> = {
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  w: [0, -1],
  s: [0, 1],
  a: [-1, 0],
  d: [1, 0],
};

export function createDesk(stage: HTMLElement, opts: DeskOptions): Desk {
  let os: OS = "mac";
  let phase: Phase = "off";
  let best = 0;
  try {
    best = Number(localStorage.getItem(BEST_KEY)) || 0;
  } catch {
    /* No storage: the best leak lasts as long as the page. */
  }

  const el = document.createElement("div");
  el.className = "hd-desk";
  el.tabIndex = -1;
  el.setAttribute("aria-label", "Desktop");
  el.innerHTML =
    `<canvas class="hd-field" aria-hidden="true"></canvas>` +
    `<div class="hd-hud" hidden><span>Memory <span class="hd-hudm"></span> <b data-h="used"></b> of <span data-h="total"></span></span><span>Leaked <b data-h="leaked"></b></span></div>` +
    `<div class="hd-dmsg" role="status" aria-live="polite"></div>` +
    `<div class="hd-dock"><button class="hd-app" aria-label="Holtty"><canvas width="128" height="128"></canvas></button></div>`;
  stage.prepend(el);
  const field = el.querySelector<HTMLCanvasElement>(".hd-field")!;
  const hud = el.querySelector<HTMLElement>(".hd-hud")!;
  const msg = el.querySelector<HTMLElement>(".hd-dmsg")!;
  const app = el.querySelector<HTMLButtonElement>(".hd-app")!;
  const icon = app.querySelector("canvas")!;

  // ---------- The grid ----------

  let step = 16, cols = 0, rows = 0, ox = 0, oy = 0;
  function layout() {
    const w = el.clientWidth, h = el.clientHeight;
    if (!w || !h) return;
    const k = Math.min(2, devicePixelRatio || 1);
    if (field.width !== Math.round(w * k) || field.height !== Math.round(h * k)) {
      field.width = Math.round(w * k);
      field.height = Math.round(h * k);
    }
    step = Math.max(12, Math.min(20, Math.round(w / 56)));
    el.classList.toggle("hd-dnarrow", w < 520);
    // The dock's side stays clear, and the top for the readout.
    const dock = el.querySelector<HTMLElement>(".hd-dock")!.getBoundingClientRect(), box = el.getBoundingClientRect();
    const left = os === "linux" ? dock.right - box.left + 4 : 8, bottom = os === "linux" ? 8 : box.bottom - dock.top + 6, top = w < 520 ? 52 : 40;
    const was = [cols, rows];
    cols = Math.max(8, Math.floor((w - left - 8) / step));
    rows = Math.max(8, Math.floor((h - top - bottom) / step));
    ox = left + (w - left - 8 - cols * step) / 2 + step / 2;
    oy = top + step / 2;
    // A new size starts the background leak over, so it never runs off the grid.
    if ((was[0] !== cols || was[1] !== rows) && phase !== "playing") attract = newGame(true);
  }

  // ---------- The game ----------

  function newGame(auto: boolean): Game {
    const { total, used } = opts.memory();
    const y = Math.floor(rows / 2), x = Math.min(6, Math.floor(cols / 3));
    const g: Game = {
      body: [0, 1, 2, 3].map((i) => ({ x: x - i, y })),
      dir: { x: 1, y: 0 },
      queue: [],
      grow: 0,
      // The leak starts on the machine as the demo shows it, with most of its memory still to take.
      used: Math.min(used, total * 0.3) / GiB,
      total: total / GiB,
      leaked: 0,
      food: null,
      pops: [],
      auto,
      speed: 120,
      over: false,
    };
    place(g);
    return g;
  }
  let attract: Game = newGame(true);
  let game: Game | null = null;

  function place(g: Game) {
    // The biggest processes: a leak that eats 50 MB at a time is no fun.
    const prey = opts
      .prey()
      .filter((p) => p.mem >= 150 * 1024 ** 2)
      .sort((a, b) => b.mem - a.mem)
      .slice(0, 12);
    const p = prey[Math.floor(Math.random() * prey.length)] ?? { name: "node", mem: GiB };
    let c: Cell, tries = 0;
    do c = { x: Math.floor(Math.random() * cols), y: Math.floor(Math.random() * rows) };
    while (tries++ < 200 && g.body.some((b) => b.x === c.x && b.y === c.y));
    const name = p.name.length > 18 ? `${p.name.slice(0, 17)}…` : p.name;
    g.food = { ...c, name, gb: Math.max(0.1, p.mem / GiB) };
  }

  /** The background leak: greedy, and it tries not to bite itself. */
  function steerAuto(g: Game) {
    const h = g.body[0], f = g.food!;
    const dirs = [{ x: 1, y: 0 }, { x: -1, y: 0 }, { x: 0, y: 1 }, { x: 0, y: -1 }].filter((d) => d.x !== -g.dir.x || d.y !== -g.dir.y);
    const free = (d: Cell) => {
      const n = { x: h.x + d.x, y: h.y + d.y };
      return n.x >= 0 && n.y >= 0 && n.x < cols && n.y < rows && !g.body.some((b) => b.x === n.x && b.y === n.y);
    };
    const away = (d: Cell) => Math.abs(h.x + d.x - f.x) + Math.abs(h.y + d.y - f.y);
    const pick = (dirs.some(free) ? dirs.filter(free) : dirs).sort((a, b) => away(a) - away(b));
    g.dir = Math.random() < 0.08 && pick[1] ? pick[1] : pick[0];
  }

  function advance(g: Game) {
    if (g.auto) steerAuto(g);
    else if (g.queue.length) g.dir = g.queue.shift()!;
    const h = g.body[0], n = { x: h.x + g.dir.x, y: h.y + g.dir.y };
    const self = g.body.some((b) => b.x === n.x && b.y === n.y);
    if (self || n.x < 0 || n.y < 0 || n.x >= cols || n.y >= rows) return end(g, self ? "self" : "wall");
    g.body.unshift(n);
    const f = g.food;
    if (f && n.x === f.x && n.y === f.y) {
      g.used += f.gb;
      g.leaked += f.gb;
      g.grow += Math.max(1, Math.ceil(f.gb * 2));
      g.pops.push({ x: n.x, y: n.y, text: `+${gb(f.gb)} from ${f.name}`, t: 0 });
      g.speed = Math.max(60, 120 - g.leaked * 3);
      if (g.used >= g.total) return end(g, "oom");
      place(g);
    }
    if (g.grow > 0) g.grow--;
    else g.body.pop();
  }

  function end(g: Game, why: "oom" | "self" | "wall") {
    g.over = true;
    if (g.auto) {
      later(() => phase === "closed" && (attract = newGame(true)), 900);
      return;
    }
    phase = "over";
    el.classList.remove("hd-playing");
    if (g.leaked > best) {
      best = g.leaked;
      try {
        localStorage.setItem(BEST_KEY, String(best));
      } catch {
        /* Kept for this page only. */
      }
    }
    const leaked = `<b>${gb(g.leaked)}</b>`, record = `Best leak: ${gb(best)}.`;
    const [head, body] =
      why === "oom"
        ? ["Out of memory", `The kernel's OOM killer found you after you leaked ${leaked}.`]
        : why === "self"
          ? ["Segmentation fault", `You ran into your own memory after leaking ${leaked}.`]
          : ["Segmentation fault", `You ran off the end of the address space after leaking ${leaked}.`];
    say(head, `${body}<br/>${record}`, [["play", "Leak again", "Space", true], ["open", "Open Holtty"]]);
  }

  function play() {
    phase = "playing";
    game = newGame(false);
    el.classList.add("hd-playing");
    hud.hidden = false;
    msg.replaceChildren();
    el.focus({ preventScroll: true });
    lastStep = performance.now();
  }

  function steer(dx: number, dy: number) {
    if (!game) return;
    const last = game.queue[game.queue.length - 1] ?? game.dir;
    if ((dx === -last.x && dy === -last.y) || (dx === last.x && dy === last.y) || game.queue.length > 2) return;
    game.queue.push({ x: dx, y: dy });
  }

  const gb = (v: number) => `${v.toFixed(1)} GiB`;

  // ---------- Words over the grid ----------

  function say(head: string, body: string, buttons: [string, string, string?, boolean?][]) {
    msg.innerHTML =
      `<div class="hd-dbox"><b>${head}</b><p>${body}</p><div class="hd-drow">` +
      buttons.map(([act, label, key, main]) => `<button data-d="${act}"${main ? ` class="main"` : ""}>${label}${key ? ` <kbd>${key}</kbd>` : ""}</button>`).join("") +
      `</div></div>`;
  }
  function closedWords() {
    say("Holtty is closed", "Your computer keeps going with nobody watching.<br/>Something in the background is eating memory…", [
      ["open", "Open Holtty", undefined, true],
      ["play", "Become the leak", "Space"],
    ]);
  }

  // ---------- Drawing ----------

  function drawIcon(time: number) {
    const k = icon.width / 64, ctx = icon.getContext("2d")!;
    ctx.setTransform(k, 0, 0, k, 0, 0);
    ctx.clearRect(0, 0, 64, 64);
    const bg = ctx.createRadialGradient(32, 19, 2, 32, 19, 52);
    bg.addColorStop(0, "#1b1b1b");
    bg.addColorStop(1, "#000");
    ctx.fillStyle = bg;
    ctx.beginPath();
    ctx.roundRect(0, 0, 64, 64, 14);
    ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,0.12)";
    ctx.lineWidth = 1;
    ctx.stroke();
    // The window's CPU graph, still running: the core's dots for the last minutes, drawn large enough to read.
    const dots = opts.cpuDots(6, 6), pitch = 8.5, x0 = (64 - 6 * pitch) / 2 + pitch / 2;
    for (let i = 0; i + 6 < dots.length; i += 7) {
      const x = x0 + dots[i] * pitch, y = 64 - x0 - dots[i + 1] * pitch, lit = dots[i + 2] >= 2;
      const tw = dots[i + 2] >= 4 ? 0.75 + 0.25 * Math.sin(time * 3 + dots[i + 3] * 6.283) : 1;
      ctx.fillStyle = lit ? `rgba(${dots[i + 4]},${dots[i + 5]},${dots[i + 6]},${dots[i + 2] === 2 ? 0.55 : 0.95 * tw})` : "rgba(237,237,237,0.13)";
      ctx.beginPath();
      ctx.arc(x, y, lit ? 3 : 1.8, 0, 7);
      ctx.fill();
    }
  }

  function drawField(now: number) {
    const w = el.clientWidth, h = el.clientHeight, k = field.width / (w || 1);
    const ctx = field.getContext("2d")!;
    ctx.setTransform(k, 0, 0, k, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const s = step / 16;
    const g = phase === "playing" || phase === "over" ? game : phase === "closed" ? attract : null;
    const lit = new Map<number, { c: string; r: number; a: number; glow?: boolean }>();
    if (g) {
      const heat = g.used / g.total;
      g.body.forEach((b, i) => {
        const c = !g.auto && g.over ? "#ff5e63" : rgba(ramp("cpu", 100 * heat * (1 - (i / (g.body.length + 6)) * 0.5)));
        lit.set(b.y * cols + b.x, { c, r: (i === 0 ? 4.6 : 3.8) * s, a: i === 0 ? 1 : 0.55 + 0.45 * (1 - i / g.body.length) });
      });
      if (g.food) lit.set(g.food.y * cols + g.food.x, { c: "#ededed", r: (3.4 + (reduced() ? 0 : Math.sin(now / 160) * 1.2)) * s, a: 1, glow: true });
    }
    const dim = phase === "closed" ? 0.5 : 1;
    ctx.fillStyle = "rgba(255,255,255,0.055)";
    for (let y = 0; y < rows; y++)
      for (let x = 0; x < cols; x++) {
        if (lit.has(y * cols + x)) continue;
        ctx.beginPath();
        ctx.arc(ox + x * step, oy + y * step, 1.4 * s, 0, 7);
        ctx.fill();
      }
    for (const [i, d] of lit) {
      ctx.globalAlpha = d.a * dim;
      if (d.glow) {
        ctx.shadowColor = "#fff";
        ctx.shadowBlur = 10;
      }
      ctx.fillStyle = d.c;
      ctx.beginPath();
      ctx.arc(ox + (i % cols) * step, oy + Math.floor(i / cols) * step, d.r, 0, 7);
      ctx.fill();
      ctx.shadowBlur = 0;
    }
    ctx.globalAlpha = 1;
    if (!g) return;
    ctx.font = `${Math.round(11 * Math.max(1, s * 0.9))}px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace`;
    if (g.food) {
      const px = ox + g.food.x * step, py = oy + g.food.y * step, label = `${g.food.name} ${gb(g.food.gb)}`;
      const tw = ctx.measureText(label).width, lx = px + 10 + tw > w - 8 ? px - 10 - tw : px + 10;
      ctx.fillStyle = `rgba(237,237,237,${0.75 * dim})`;
      ctx.fillText(label, lx, py + 4);
    }
    g.pops = g.pops.filter((p) => {
      p.t += 1;
      ctx.globalAlpha = Math.max(0, 1 - p.t / 60) * dim;
      ctx.fillStyle = "#50f095";
      ctx.fillText(p.text, ox + p.x * step + 10, oy + p.y * step - 8 - p.t * 0.4);
      return p.t < 60;
    });
    ctx.globalAlpha = 1;
  }

  function drawHud() {
    if (!game || hud.hidden) return;
    const share = Math.min(1, game.used / game.total), n = 12, on = Math.round(share * n), c = rgba(ramp("cpu", share * 100));
    hud.querySelector(".hd-hudm")!.innerHTML = Array.from({ length: n }, (_, i) => `<i${i < on ? ` style="background:${c}"` : ""}></i>`).join("");
    hud.querySelector('[data-h="used"]')!.textContent = gb(Math.min(game.used, game.total));
    hud.querySelector('[data-h="total"]')!.textContent = gb(game.total);
    hud.querySelector('[data-h="leaked"]')!.textContent = gb(game.leaked);
  }

  // ---------- Clock: only while the desktop shows ----------

  let raf = 0, lastStep = 0;
  const timers = new Set<number>();
  const later = (fn: () => void, ms: number) => {
    const id = window.setTimeout(() => (timers.delete(id), fn()), ms);
    timers.add(id);
  };
  function frame(now: number) {
    raf = requestAnimationFrame(frame);
    const g = phase === "playing" ? game : phase === "closed" && !reduced() ? attract : null;
    if (g && !g.over && now - lastStep > (phase === "playing" ? g.speed : 130)) {
      lastStep = now;
      advance(g);
    }
    drawField(now);
    drawHud();
    drawIcon(now / 1000);
  }
  const run = () => (raf ||= requestAnimationFrame(frame));
  const stop = () => (cancelAnimationFrame(raf), (raf = 0));

  // ---------- Input ----------

  app.addEventListener("click", () => opts.onOpen());
  msg.addEventListener("click", (e) => {
    const d = (e.target as HTMLElement).closest<HTMLElement>("[data-d]")?.dataset.d;
    if (d === "open") opts.onOpen();
    else if (d === "play") play();
  });
  const onKey = (e: KeyboardEvent) => {
    if (e.key === " " && (phase === "closed" || phase === "over") && !(e.target as HTMLElement).closest("button")) {
      e.preventDefault();
      return play();
    }
    if (e.key === "Escape" && (phase === "playing" || phase === "over")) {
      e.preventDefault();
      phase = "closed";
      game = null;
      hud.hidden = true;
      el.classList.remove("hd-playing");
      attract = newGame(true);
      return closedWords();
    }
    const d = KEYS[e.key];
    if (d && phase === "playing") {
      e.preventDefault();
      steer(...d);
    }
  };
  el.addEventListener("keydown", onKey);
  // Swipes steer on touch screens; the page only stops scrolling under them while a game runs.
  let touch: { x: number; y: number } | null = null;
  el.addEventListener("pointerdown", (e) => {
    if (phase === "playing") touch = { x: e.clientX, y: e.clientY };
    else if (!(e.target as HTMLElement).closest("button")) el.focus({ preventScroll: true });
  });
  el.addEventListener("pointermove", (e) => {
    if (!touch || phase !== "playing") return;
    const dx = e.clientX - touch.x, dy = e.clientY - touch.y;
    if (Math.max(Math.abs(dx), Math.abs(dy)) < 24) return;
    if (Math.abs(dx) > Math.abs(dy)) steer(Math.sign(dx), 0);
    else steer(0, Math.sign(dy));
    touch = { x: e.clientX, y: e.clientY };
  });
  const lift = () => (touch = null);
  window.addEventListener("pointerup", lift);
  const ro = new ResizeObserver(() => layout());
  ro.observe(el);

  return {
    setOS(next, font) {
      os = next;
      el.dataset.os = next;
      el.style.setProperty("--hd-font", font);
      app.setAttribute("aria-label", `Holtty in the ${DOCK_NAME[next]}`);
      layout();
      if (phase === "minimized") this.show("minimized");
    },
    show(as) {
      const from = phase;
      el.classList.add("on");
      app.classList.toggle("running", as === "minimized");
      layout();
      if (as === "minimized") {
        phase = "minimized";
        msg.innerHTML = `<div class="hd-dhint">Holtty is minimized. Click its icon in the ${DOCK_NAME[os]} to bring it back.</div>`;
      } else if (from !== "closed" && from !== "playing" && from !== "over") {
        phase = "closed";
        attract = newGame(true);
        closedWords();
      }
      run();
    },
    hide() {
      phase = "off";
      game = null;
      hud.hidden = true;
      el.classList.remove("on", "hd-playing");
      app.classList.add("running");
      msg.replaceChildren();
      stop();
    },
    iconRect: () => app.getBoundingClientRect(),
    bounce() {
      if (reduced()) return;
      app.classList.remove("bounce");
      void app.offsetWidth;
      app.classList.add("bounce");
    },
    focus: () => el.focus({ preventScroll: true }),
    destroy() {
      stop();
      timers.forEach((t) => window.clearTimeout(t));
      ro.disconnect();
      window.removeEventListener("pointerup", lift);
      el.remove();
    },
  };
}

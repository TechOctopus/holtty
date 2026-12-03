// The app's dot matrix (crates/holtty-app/src/dots.rs, holtty-core/src/matrix.rs) on a canvas:
// the same 9 px grid, the same dot kinds and the same twinkle, so a graph here looks like one there.

import { hex, rampMax, ramp, rgba, spark, type RampName, type Rgb } from "@/lib/color";

export const CELL = 9;
const R = Math.max(1, Math.round(CELL * 0.24 * 2) / 2); // 2
const R_IDLE = R * 0.8;
const DOT: Rgb = [237, 237, 237];

/** The app's integer hash, exactly: it decides which dots are dim, bright or sparkling. */
export function hash(a: number, b: number): number {
  let h = Math.imul((a + 374761393) | 0, 668265263) ^ Math.imul((b + 1274126177) | 0, 2246822519 | 0);
  h = Math.imul(h ^ (h >>> 13), 3266489917 | 0);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

/** A canvas sized to its element, drawn in CSS pixels of the unscaled window. */
export function prepare(cv: HTMLCanvasElement, scale: number): { ctx: CanvasRenderingContext2D; w: number; h: number } | null {
  const w = cv.offsetWidth, h = cv.offsetHeight;
  if (!w || !h) return null;
  const k = Math.min(2, window.devicePixelRatio || 1) * scale;
  const bw = Math.round(w * k), bh = Math.round(h * k);
  if (cv.width !== bw || cv.height !== bh) {
    cv.width = bw;
    cv.height = bh;
  }
  const ctx = cv.getContext("2d")!;
  ctx.setTransform(k, 0, 0, k, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { ctx, w, h };
}

function circle(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, c: Rgb, a: number) {
  if (a <= 0.004) return;
  ctx.fillStyle = rgba(c, Math.min(1, a));
  ctx.beginPath();
  ctx.arc(x, y, r, 0, 6.2832);
  ctx.fill();
}

function sparkDot(ctx: CanvasRenderingContext2D, x: number, y: number, c: Rgb, phase: number, edge: boolean, time: number) {
  const a = edge ? 0.85 + 0.15 * Math.sin(2 * time + 6 * phase) : 0.6 + 0.4 * Math.sin(time * (0.8 + 2.6 * phase) + 40 * phase);
  const tone = spark(c), g = (edge ? 0.7 : 0.5) * a;
  circle(ctx, x, y, R * 3.2, tone, 0.12 * g);
  circle(ctx, x, y, R * 2.3, tone, 0.18 * g);
  circle(ctx, x, y, R * 1.6, tone, 0.28 * g);
  circle(ctx, x, y, R, tone, edge ? a : 0.85 * a);
}

/** A lit dot: dim, bright or a spark, by its hash. */
function lit(ctx: CanvasRenderingContext2D, x: number, y: number, c: Rgb, s: number, phase: number, time: number) {
  if (s < 0.5) circle(ctx, x, y, R, c, 0.4);
  else if (s < 0.88) circle(ctx, x, y, R, c, 0.85);
  else sparkDot(ctx, x, y, c, phase, false, time);
}

export interface Series {
  /** One value per column, or null where there is no data yet. */
  values: (number | null)[];
  /** The id of the first column, so sparks stay with their slot of time while the graph scrolls. */
  firstId: number;
}

/** A time graph: columns of lit dots from the bottom, coloured by row. */
export function graph(ctx: CanvasRenderingContext2D, w: number, h: number, s: Series, rampName: RampName, max: number, time: number) {
  const cols = s.values.length, rows = Math.floor(h / CELL), x0 = (w - cols * CELL) / 2;
  half(ctx, x0, cols, rows, (row) => h - (row * CELL + 4.5), s, rampName, max, 0, time);
}

/** Download up from the middle and upload down from it, on one scale. */
export function mirrored(ctx: CanvasRenderingContext2D, w: number, h: number, down: Series, up: Series, max: number, time: number) {
  const cols = down.values.length, mid = h / 2, rows = Math.floor(mid / CELL), x0 = (w - cols * CELL) / 2;
  half(ctx, x0, cols, rows, (row) => mid - (row * CELL + 4.5), down, "down", max, 0, time);
  half(ctx, x0, cols, rows, (row) => mid + (row * CELL + 4.5), up, "up", max, 1, time);
}

function half(ctx: CanvasRenderingContext2D, x0: number, cols: number, rows: number, y: (row: number) => number, s: Series, rampName: RampName, max: number, seed: number, time: number) {
  const top = rampMax(rampName);
  const colors = Array.from({ length: rows }, (_, row) => ramp(rampName, ((row + 1) / rows) * top));
  for (let col = 0; col < cols; col++) {
    const v = s.values[col], cx = x0 + col * CELL + 4.5, id = s.firstId + col;
    const n = v == null || v <= 0 ? 0 : Math.max(1, Math.min(rows, Math.round((v / max) * rows)));
    for (let row = 0; row < rows; row++) {
      const cy = y(row);
      if (v == null) circle(ctx, cx, cy, R_IDLE, DOT, 0.03);
      else if (row >= n) circle(ctx, cx, cy, R_IDLE, DOT, 0.06);
      else lit(ctx, cx, cy, colors[row], hash(id, row + 31 * seed), hash(row + 101, id + 17), time);
    }
  }
}

export interface Segment {
  color: string;
  value: number;
}

/** Split `lit` dots between segments by size (largest remainder), each non-empty one getting at least one. */
function split(segments: Segment[], lit: number): number[] {
  const total = segments.reduce((a, s) => a + s.value, 0);
  if (!total || !lit) return segments.map(() => 0);
  const exact = segments.map((s) => (s.value / total) * lit);
  const out = exact.map((e, i) => (segments[i].value > 0 ? Math.max(1, Math.floor(e)) : 0));
  let left = lit - out.reduce((a, b) => a + b, 0);
  const order = exact.map((e, i) => [e - Math.floor(e), i]).sort((a, b) => b[0] - a[0]);
  for (let k = 0; left > 0 && k < order.length * 4; k++) {
    const i = order[k % order.length][1];
    if (segments[i].value > 0) (out[i]++, left--);
  }
  while (left < 0) {
    const i = out.indexOf(Math.max(...out));
    out[i]--;
    left++;
  }
  return out;
}

/** A fill: dots lit column by column from the left, in segment colours or a ramp by column. */
export function fill(ctx: CanvasRenderingContext2D, w: number, h: number, share: number, segments: Segment[] | null, fallback: RampName, time: number) {
  const cols = Math.floor(w / CELL), rows = Math.floor(h / CELL);
  const x0 = (w - cols * CELL) / 2, y0 = h - (h - rows * CELL) / 2;
  const total = cols * rows, n = Math.round(Math.max(0, Math.min(1, share)) * total);
  const counts = segments ? split(segments, n) : null;
  const colorAt = (i: number, col: number): Rgb => {
    if (counts && segments) {
      let acc = 0;
      for (let k = 0; k < counts.length; k++) if (i < (acc += counts[k])) return hex(segments[k].color);
    }
    return ramp(fallback, ((col + 0.5) / cols) * 100);
  };
  for (let col = 0; col < cols; col++)
    for (let row = 0; row < rows; row++) {
      const i = col * rows + row, cx = x0 + col * CELL + 4.5, cy = y0 - (row * CELL + 4.5);
      if (i >= n) circle(ctx, cx, cy, R_IDLE, DOT, 0.06);
      else if (i + rows >= n) sparkDot(ctx, cx, cy, colorAt(i, col), hash(row + 101, col + 17), i + 2 >= n, time);
      else lit(ctx, cx, cy, colorAt(i, col), hash(col, row), hash(row + 101, col + 17), time);
    }
}

/** The pages' bar: segments side by side, each as wide as its share, on a faint wash. */
export function bar(ctx: CanvasRenderingContext2D, w: number, h: number, segments: Segment[], total: number, hovered: number | null, seed: number, time: number) {
  const cell = w < 500 ? 7 : CELL, r = cell * 0.24;
  const cols = Math.floor(w / cell), rows = Math.max(1, Math.floor(h / cell));
  const x0 = (w - cols * cell) / 2, y0 = (h - rows * cell) / 2;
  let x = 0;
  const spans = segments.map((s) => {
    const sw = (s.value / total) * w, span = { from: x, to: x + sw, c: hex(s.color) };
    x += sw;
    return span;
  });
  spans.forEach((s, k) => {
    const level = hovered == null ? 1 : hovered === k ? 1.15 : 0.4;
    ctx.fillStyle = rgba(s.c, 0.08 * level);
    ctx.beginPath();
    ctx.roundRect(s.from, 0, Math.max(0, s.to - s.from), h, Math.min(cell * 0.45, (s.to - s.from) / 2));
    ctx.fill();
  });
  for (let col = 0; col < cols; col++) {
    const cx = x0 + col * cell + cell / 2;
    const k = spans.findIndex((s) => cx >= s.from && cx < s.to);
    for (let row = 0; row < rows; row++) {
      const cy = y0 + row * cell + cell / 2;
      if (k < 0) {
        circle(ctx, cx, cy, r * 0.8, DOT, 0.07);
        continue;
      }
      const s = spans[k];
      if (cx - s.from < cell * 0.3 || s.to - cx < cell * 0.3) continue;
      const level = hovered == null ? 1 : hovered === k ? 1.15 : 0.4;
      const kind = hash(col + seed, row), phi = hash(row + 101, col + 17);
      const tw = 0.72 + 0.28 * Math.sin(time * (0.8 + 2.6 * phi) + 40 * phi);
      if (kind < 0.5) circle(ctx, cx, cy, r, s.c, 0.45 * tw * level);
      else if (kind < 0.86) circle(ctx, cx, cy, r, s.c, 0.95 * tw * level);
      else {
        const tone = spark(s.c);
        for (const [m, a] of [[3.2, 0.12], [2.3, 0.18], [1.6, 0.28]]) circle(ctx, cx, cy, r * m, tone, a * 0.4 * tw * level);
        circle(ctx, cx, cy, r, tone, 0.95 * tw * Math.min(level, 1));
      }
    }
  }
}

/** The lists' small meter: 14 dots, the last lit one a spark. An SVG string, since lists redraw rarely. */
export function dotMeter(part: number, whole: number, tone: Rgb, pitch = 6): string {
  const n = 14, on = part > 0 && whole > 0 ? Math.max(1, Math.min(n, Math.round((n * part) / whole))) : 0;
  let s = "";
  for (let i = 0; i < n; i++) {
    const x = (i + 0.5) * pitch, y = pitch / 2;
    if (i >= on) s += `<circle cx="${x}" cy="${y}" r="1.1" fill="#ededed" fill-opacity="0.14"/>`;
    else s += `<circle cx="${x}" cy="${y}" r="${i === on - 1 ? 1.9 : 1.8}" fill="${rgba(i === on - 1 ? spark(tone) : tone)}"/>`;
  }
  return `<svg class="hd-dm" width="${n * pitch}" height="${pitch}" viewBox="0 0 ${n * pitch} ${pitch}" aria-hidden="true">${s}</svg>`;
}

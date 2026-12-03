// Draws public/og.png, the 1200×630 image link previews show: "Holtty" in dots above a CPU graph.
// Run with `npm run og` after changing it; it needs ImageMagick (`magick`).
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const W = 1200, H = 630;
const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const STOPS = [[0, hex("#50f095")], [50, hex("#f2e266")], [100, hex("#fa1e1e")]];
function heat(v) {
  for (let i = 1; i < STOPS.length; i++) {
    const [b, cb] = STOPS[i], [a, ca] = STOPS[i - 1];
    if (v <= b) return ca.map((c, j) => Math.round(c + (cb[j] - c) * ((v - a) / (b - a))));
  }
  return STOPS[2][1];
}
// The same random dots on every run.
let seed = 7;
const rand = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;

// 5×7 letters, top row first.
const GLYPHS = {
  H: ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
  o: ["00000", "00000", "01110", "10001", "10001", "10001", "01110"],
  l: ["01100", "00100", "00100", "00100", "00100", "00100", "01110"],
  t: ["01000", "01000", "11110", "01000", "01000", "01001", "00110"],
  y: ["00000", "00000", "10001", "10001", "01111", "00001", "01110"],
};
const dots = [];
const P = 26, word = "Holtty", x0 = (W - (word.length * 6 - 1) * P) / 2 + P / 2, y0 = 96;
[...word].forEach((ch, i) =>
  GLYPHS[ch].forEach((row, y) =>
    [...row].forEach((bit, x) => {
      if (bit === "1") dots.push(`<circle cx="${x0 + (i * 6 + x) * P}" cy="${y0 + y * P}" r="10" fill="#f5f5f5"/>`);
    }),
  ),
);

// A CPU graph along the bottom, coloured by height like the app's.
const SP = 20, rows = 9, cols = Math.floor(W / SP), base = H - 40;
for (let x = 0; x < cols; x++) {
  const v = 0.3 + 0.18 * Math.sin(x * 0.21) + 0.12 * Math.sin(x * 0.057 + 1) + (rand() < 0.08 ? 0.35 : 0) + rand() * 0.1;
  const n = Math.min(rows, Math.round(v * rows));
  for (let y = 0; y < rows; y++) {
    const cx = SP / 2 + x * SP, cy = base - y * SP;
    if (y >= n) dots.push(`<circle cx="${cx}" cy="${cy}" r="3.4" fill="#ededed" fill-opacity="0.08"/>`);
    else {
      const [r, g, b] = heat((y / (rows - 1)) * 100);
      dots.push(`<circle cx="${cx}" cy="${cy}" r="4.2" fill="rgb(${r},${g},${b})" fill-opacity="${(0.5 + (0.5 * (y + 1)) / n).toFixed(2)}"/>`);
    }
  }
}

const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}"><rect width="${W}" height="${H}" fill="#000"/>${dots.join("")}</svg>`;
const out = fileURLToPath(new URL("../public/og", import.meta.url));
writeFileSync(`${out}.svg`, svg);
execFileSync("magick", [`${out}.svg`, "-strip", `${out}.png`]);
execFileSync("rm", [`${out}.svg`]);
console.log("Wrote public/og.png");

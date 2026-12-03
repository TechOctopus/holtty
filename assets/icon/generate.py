#!/usr/bin/env python3
"""Draws Holtty's icon: a dot-matrix graph on black, like the app's, filled under one smooth pulse wave and
colored by the app's CPU ramp, green at the baseline to red at the crest.

    python3 assets/icon/generate.py

writes assets/icon.svg (full-bleed rounded square: README, Linux, Windows) and assets/icon/macos.svg (on
Apple's icon grid: a smaller body with a margin and a shadow). With rsvg-convert (librsvg) and ImageMagick
on PATH it also renders png/ and macos/ at every size the platforms ask for, and holtty.ico for Windows.
"""

import random
import shutil
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ASSETS = HERE.parent

# The top lit row of each column; the grid is as many rows tall as it is wide.
WAVE = [2, 2, 3, 5, 7, 8, 8, 7, 6, 6, 5]
N = len(WAVE)
BASE = 2  # the baseline row the colors start from
RAMP = [(0.0, 0x50F095), (0.5, 0xF2E266), (1.0, 0xFA1E1E)]  # the app's CPU ramp

SIZE, CORNER, PAD = 1024, 230, 170
PITCH = (SIZE - 2 * PAD) / (N - 1)
R = PITCH * 0.30

PNG_SIZES = [16, 24, 32, 48, 64, 128, 256, 512]
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
# Apple's grid: a 824 px body centered on 1024, so the icon sits in line with the system's own.
MAC_BODY, MAC_CORNER = 824, 185
MAC_SIZES = {"16x16": 16, "16x16@2x": 32, "32x32": 32, "32x32@2x": 64, "128x128": 128,
             "128x128@2x": 256, "256x256": 256, "256x256@2x": 512, "512x512": 512, "512x512@2x": 1024}


def ramp(t: float) -> str:
    t = max(0.0, min(1.0, t))
    for (a, ca), (b, cb) in zip(RAMP, RAMP[1:]):
        if t <= b:
            k = (t - a) / (b - a)
            lo = [(ca >> s) & 255 for s in (16, 8, 0)]
            hi = [(cb >> s) & 255 for s in (16, 8, 0)]
            return "#%02x%02x%02x" % tuple(round(lo[i] + (hi[i] - lo[i]) * k) for i in range(3))
    raise ValueError(t)


def body(corner: float) -> str:
    """The icon on a 1024 square: background, then glows, then dots."""
    rnd = random.Random(7)  # fixed, so unlit dots twinkle the same way on every run
    glow, dots = [], []
    for c in range(N):
        for row in range(N):
            x, y = PAD + c * PITCH, SIZE - PAD - row * PITCH
            top = WAVE[c]
            if row <= top:
                color = ramp((row - BASE) / (max(WAVE) - BASE))
                # The crest of each column at full strength, the fill under it a little dimmer lower down.
                a = 1.0 if row == top else 0.55 + 0.35 * row / max(top, 1)
                glow.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{R * 1.15:.1f}" fill="{color}" opacity="{0.45 * a:.2f}"/>')
                dots.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{R:.1f}" fill="{color}" opacity="{a:.2f}"/>')
            else:
                dots.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{R * 0.72:.1f}" fill="#fff" opacity="{0.09 + 0.04 * rnd.random():.3f}"/>')
    return "\n".join([
        f'<rect width="{SIZE}" height="{SIZE}" rx="{corner}" fill="url(#bg)"/>',
        f'<rect x="2" y="2" width="{SIZE - 4}" height="{SIZE - 4}" rx="{corner - 2}" fill="none" stroke="#fff" stroke-opacity="0.09" stroke-width="4"/>',
        f'<g filter="url(#glow)">{"".join(glow)}</g>',
        *dots,
    ])


DEFS = f'''<radialGradient id="bg" cx="50%" cy="30%" r="80%"><stop offset="0" stop-color="#171717"/><stop offset="1" stop-color="#000"/></radialGradient>
<filter id="glow" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="{R * 0.8:.1f}"/></filter>'''


def full_bleed() -> str:
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {SIZE} {SIZE}">\n<defs>\n{DEFS}\n</defs>\n{body(CORNER)}\n</svg>\n'


def macos() -> str:
    scale = MAC_BODY / SIZE
    offset = (SIZE - MAC_BODY) / 2
    corner = MAC_CORNER / scale
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {SIZE} {SIZE}">
<defs>
{DEFS}
<filter id="shadow" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="12" stdDeviation="14" flood-color="#000" flood-opacity="0.35"/></filter>
</defs>
<rect x="{offset}" y="{offset}" width="{MAC_BODY}" height="{MAC_BODY}" rx="{MAC_CORNER}" fill="#000" filter="url(#shadow)"/>
<g transform="translate({offset} {offset}) scale({scale})">
{body(corner)}
</g>
</svg>
'''


def render(svg: Path, png: Path, px: int) -> None:
    png.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["rsvg-convert", "-w", str(px), "-h", str(px), "-o", str(png), str(svg)], check=True)


def main() -> None:
    main_svg, mac_svg = ASSETS / "icon.svg", HERE / "macos.svg"
    main_svg.write_text(full_bleed())
    mac_svg.write_text(macos())
    print(f"wrote {main_svg} and {mac_svg}")

    magick = shutil.which("magick") or shutil.which("convert")
    if not shutil.which("rsvg-convert") or not magick:
        print("rsvg-convert or ImageMagick not found: PNGs and the .ico were left as they are")
        return
    for px in PNG_SIZES:
        render(main_svg, HERE / "png" / f"{px}.png", px)
    for name, px in MAC_SIZES.items():
        render(mac_svg, HERE / "macos" / f"{name}.png", px)
    pngs = [str(HERE / "png" / f"{px}.png") for px in ICO_SIZES]
    subprocess.run([magick, *pngs, str(HERE / "holtty.ico")], check=True)
    print(f"rendered png/, macos/ and holtty.ico in {HERE}")


if __name__ == "__main__":
    main()

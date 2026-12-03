#!/usr/bin/env python3
"""Draw the disk image's window background: the app's dot grid, with an arrow of lit dots from Holtty to
Applications. Writes dmg-background.png and dmg-background@2x.png next to this file (needs Pillow).

The window is 600 x 400 points, and dmg.py puts the two icons' centres at (160, 190) and (440, 190).
It is light, so Finder's black icon labels stay readable in light mode, as in most disk images."""

from pathlib import Path

from PIL import Image, ImageDraw

W, H = 600, 400
PITCH = 9  # the app's dot cell
BG = (246, 246, 246)
IDLE = (226, 226, 226)
LIT = (150, 150, 150)
TIP = (70, 70, 70)
Y = 190
FROM, TO = 236, 364  # just clear of the two 128-point icons


def arrow_dots():
    """Grid cells on the arrow: a one-dot shaft and a chevron head, pointing right."""
    row = round(Y / PITCH)
    first, last = round(FROM / PITCH), round(TO / PITCH)
    cells = {(c, row) for c in range(first, last + 1)}
    for k in range(1, 5):
        cells.add((last - k, row - k))
        cells.add((last - k, row + k))
    return cells, (last, row)


def draw(scale: int, out: Path):
    img = Image.new("RGB", (W * scale, H * scale), BG)
    d = ImageDraw.Draw(img)
    lit, tip = arrow_dots()
    cols, rows = W // PITCH + 1, H // PITCH + 1
    for c in range(cols):
        for r in range(rows):
            x, y = c * PITCH * scale, r * PITCH * scale
            if (c, r) == tip:
                rad, color = 2.4, TIP
            elif (c, r) in lit:
                rad, color = 2.0, LIT
            else:
                rad, color = 1.2, IDLE
            rad *= scale
            d.ellipse((x - rad, y - rad, x + rad, y + rad), fill=color)
    img.save(out, optimize=True)


here = Path(__file__).resolve().parent
draw(1, here / "dmg-background.png")
draw(2, here / "dmg-background@2x.png")

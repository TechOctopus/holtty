# Holtty themes

Holtty's look comes from a theme: colors, dot-matrix geometry, glow, card material, typography, canvas
atmosphere, and data palettes. Settings (the sliders button in the title bar, or Ctrl+, / ⌘,) picks a
theme and an appearance (system, light, or dark).

Your own themes are JSON files in the themes folder, one theme per file:

| System  | Themes folder                                                   | Settings file                                        |
| ------- | --------------------------------------------------------------- | ---------------------------------------------------- |
| Linux   | `~/.config/holtty/themes` (or `$XDG_CONFIG_HOME/holtty/themes`) | `~/.config/holtty/settings.json`                     |
| macOS   | `~/Library/Application Support/Holtty/themes`                   | `~/Library/Application Support/Holtty/settings.json` |
| Windows | `%APPDATA%\Holtty\themes`                                       | `%APPDATA%\Holtty\settings.json`                     |

`HOLTTY_CONFIG_DIR` moves both. Holtty writes this guide into the themes folder as `README.md`.

Holtty checks the folder and `settings.json` once a second: saving a theme file applies it immediately,
without restarting. Any mistake in a file is reported in Settings with the exact field path.

## Choosing a theme without the app

`settings.json` holds the choice. `theme` is a theme file's name without `.json`, or a built-in theme's id
(`holtty`, `phosphor`, `neon`, `paper`, `blueprint`, `ember`); `appearance` is `system`, `light`, or `dark`.

```json
{
  "theme": "phosphor",
  "appearance": "system"
}
```

## Minimal theme file

Every new option is optional. The smallest valid theme is still just a canvas and an accent — Holtty
derives the rest:

```json
{
  "name": "Fjord",
  "dark": { "canvas": "#0b1420", "accent": "#5ec8f2" },
  "light": { "canvas": "#f2f6fa", "accent": "#0b6fa4" }
}
```

- `name`: display name in Settings (defaults to the file's name).
- `dark`, `light`: the two palettes. A theme may define only one of them; it is then used in both
  appearances (e.g. a CRT theme stays dark even in light mode).
- `accent`, `colors`, `style`, `data` at the top level are shared by both palettes; keys inside `dark` or
  `light` override them.

Each palette (`dark` or `light`) accepts:

- `canvas`: window background; derives card surfaces and tinted text greys automatically.
- `accent`: focus, primary actions, selection highlights.
- `colors`: exact overrides for any color role below.
- `dotGain`: opacity multiplier for unlit graph dots, `0` to `4` (defaults: `1` dark, `1.5` light).
- `style`: geometry, dot shape, glow, meter style, card material, font, gradient, texture, reactive mode.
- `data`: data-color harmony mode, spark color, custom metric ramps, and category colors.

Colors use `"#rgb"`, `"#rrggbb"`, or `"#rrggbbaa"` (with alpha). Unknown keys and values are errors so
typos never pass silently.

## Color roles (`colors`)

| Role                | What it colors                                                                 |
| ------------------- | ------------------------------------------------------------------------------ |
| `canvas`            | Window background (top stop when `style.canvasGradient` is set).               |
| `surface`           | Cards, one step off the canvas.                                                |
| `raised`            | Floating surfaces: tooltips, stats overlay, glass highlights.                  |
| `text`              | Main text and display readings.                                                |
| `textMuted`         | Labels and secondary text.                                                     |
| `textFaint`         | Axis labels, captions, subtle metadata.                                        |
| `border`            | Hairlines between and around surfaces. Best translucent (`#ffffff14`).         |
| `control`           | Button borders, search field edge, brutalist card frame.                       |
| `controlBackground` | Resting button fill.                                                           |
| `hover`             | Hovered button or row fill. Best translucent.                                  |
| `pressed`           | Pressed button or card fill.                                                   |
| `selected`          | Active toggle or selected row fill.                                            |
| `track`             | Unlit portion of a meter.                                                      |
| `accent`            | Focus, primary actions, active theme ring.                                     |
| `success`           | Success status text.                                                           |
| `warning`           | Warning status text.                                                           |
| `error`             | Error status text.                                                             |
| `scrim`             | Dimming backdrop behind an open page.                                          |
| `shadow`            | Shadow under raised surfaces and elevated/brutal cards.                        |
| `dot`               | Unlit dot-matrix grid color (alpha ignored; scaled by `dotGain`).              |

## Style options (`style`)

| Key              | Values                                                      | Default        | What it changes                                              |
| ---------------- | ----------------------------------------------------------- | -------------- | ------------------------------------------------------------ |
| `dotShape`       | `"circle"`, `"square"`, `"rounded"`, `"diamond"`            | `"circle"`     | Shape of every dot in graphs, fills, bars, and previews.     |
| `dotScale`       | number `0.6`–`1.4`                                          | `1.0`          | Scales dot size inside each 9 px cell.                       |
| `glow`           | number `0.0`–`2.5`                                          | `1.0` / `0.5`  | Spark halo strength; `0` is crisp matte ink, `>1.15` blooms. |
| `meterStyle`     | `"bars"`, `"dots"`, `"solid"`                               | `"bars"`       | Horizontal meters (CPU cores, Memory, Storage, VRAM).        |
| `radius`         | `"sharp"`, `"crisp"`, `"round"`, `"soft"`                   | `"round"`      | Sets card, control, and tag radii together (2 / 6 / 12 / 18).|
| `cardRadius`     | number `0`–`24`                                             | `12`           | Exact card and dialog corner radius in px.                   |
| `controlRadius`  | number `0`–`16`                                             | `6`            | Exact button and control corner radius in px.                |
| `cardStyle`      | `"flat"`, `"elevated"`, `"brutal"`, `"glow"`, `"glass"`     | `"flat"`       | Card finish: hairline, drop shadow, hard offset, aura, glass.|
| `font`           | `"sans"`, `"mono"`, `"serif"`, or any installed family name | `"sans"`       | UI and display typography across the app.                    |
| `displayWeight`  | `"light"`, `"normal"`, `"medium"`, `"semibold"`, `"bold"`   | `"normal"`     | Font weight of the large dashboard readings.                 |
| `canvasGradient` | color `"#rrggbb"`                                           | none           | Bottom color of a smooth vertical canvas gradient.           |
| `texture`        | `"none"`, `"scanlines"`, `"grid"`, `"dots"`, `"grain"`      | `"none"`       | CRT scanlines overlay, drafting grid/dots, or paper grain.   |
| `textureOpacity` | number `0.0`–`0.5`                                          | `0.08`         | Strength of the chosen texture.                              |
| `reactive`       | `true` / `false`                                            | `false`        | Gently shifts accent and card border warmth with CPU heat.   |

## Data palette options (`data`)

By default, graphs and meters use Holtty's semantic ramps (green→red CPU, blue→red temp, etc.). The
`data` block lets a theme harmonize or completely redesign how data is colored:

| Key          | Values                                                                  | What it does                                                   |
| ------------ | ----------------------------------------------------------------------- | -------------------------------------------------------------- |
| `mode`       | `"default"`, `"harmonized"`, `"muted"`, `"monochrome"`, `"duotone"`     | Automatic Oklab treatment applied to all non-overridden data.  |
| `secondary`  | color `"#rrggbb"`                                                       | Warm counterpart color for `duotone` (and `reactive` shift).   |
| `tint`       | number `0.0`–`1.0`                                                      | Strength of `mode` (each mode picks a sensible default).       |
| `spark`      | color `"#rrggbb"`                                                       | Highlight color mixed into twinkling spark dots.               |
| `ramps`      | object of metric → array of 2–6 colors                                  | Custom gradient stops for any metric (bypasses `mode`).        |
| `categories` | object of `apps`, `compressed`, `files`, `kernel` → color               | Custom segment colors for Memory & Disk fills.                 |

Supported `ramps` keys: `cpu`, `temp`, `mem`, `gpu`, `disk`, `down`, `up`, `avail`, `cached`, `free`, `swap`.

## Full example

A dark CRT-inspired theme using monochrome phosphor data, sharp corners, square dots, monospace type, and
scanlines:

```json
{
  "name": "Amber CRT",
  "style": {
    "dotShape": "square",
    "dotScale": 1.12,
    "glow": 1.8,
    "meterStyle": "bars",
    "radius": "sharp",
    "cardStyle": "glow",
    "font": "mono",
    "displayWeight": "medium",
    "texture": "scanlines",
    "textureOpacity": 0.14
  },
  "data": {
    "mode": "monochrome",
    "spark": "#fff3cc",
    "ramps": {
      "cpu": ["#7a4400", "#ff9d00", "#ffe49e"]
    }
  },
  "dark": {
    "canvas": "#090500",
    "accent": "#ffb000",
    "style": { "canvasGradient": "#140a00" },
    "colors": {
      "surface": "#120900",
      "text": "#ffe5a8",
      "textMuted": "#c99642",
      "border": "#ffb0002e",
      "dot": "#ffb000"
    }
  }
}
```

**New theme** in Settings copies the active theme into a new file with every color, style, and data field
spelled out as a starting point.

## Tips for a great theme

- Give the theme a clear visual identity: pair `dotShape`, `radius`, `cardStyle`, `font`, and `texture`
  together (e.g. matte `glow: 0` + `brutal` + `serif` + `grain` for print, or `square` + `sharp` + `mono`
  + `scanlines` for CRT).
- Keep `text` and `textMuted` readable on `canvas` and `surface` (contrast ≥ 4.5:1).
- Keep translucent roles (`border`, `hover`, `pressed`, `selected`, `track`) translucent so they work
  cleanly across both `canvas` and `surface`.
- A file named like a built-in theme (`phosphor.json`) replaces that built-in theme.

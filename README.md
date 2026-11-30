<img src="assets/icon.svg" width="64" height="64" alt="">

# gtop

A system monitor that draws CPU, memory, GPU, temperature, storage and network as twinkling dot-matrix
graphs. It runs on macOS, Linux and Windows. It started as the Status tab of the Brainhome dashboard
(`~/.t3/projects/dasboard-brainhome`, `public/status-view.js`) and keeps its look: the same cards, color
ramps, 10-minute graphs and memory/disk fills.

It comes in two parts:

| | What | License |
| --- | --- | --- |
| **`gtop` CLI** | Terminal dashboard, `--json` and `--once` output | MIT |
| **gtop app** | Native window drawn on the GPU with [GPUI](https://gpui.rs) (Zed's UI framework); click a card for details | MIT |

![Desktop app](docs/app-linux.png)
![Terminal](docs/cli.png)

## Layout

```
crates/
  gtop-core/   shared: Sampler (reads the machine), History, card text (view), dot-matrix layout, color ramps
  gtop-cli/    `gtop` binary: ratatui terminal UI
  gtop-app/    `gtop-app` binary: GPUI desktop app
third_party/xattr/   one-line patch for a gpui dependency (see Cargo.toml)
```

In the app, a card opens a page, built like the Brainhome dashboard's:

- **Processes** (CPU card): what runs, its share of all cores, the memory it keeps for itself and how long it
  has run; type to filter, sort by CPU or memory. Quit your own processes with two clicks, force quit if they
  hang.
- **Memory** (Memory card): RAM and swap by what holds them (your apps, system, files in RAM, kernel, cache).
  Apps are grouped by the service, app scope, session or container that started them (on Linux; by app
  elsewhere); open one for its processes, or quit it.
- **Disk** (Storage card): switch between drives (other disks, a Windows partition or another Linux install,
  the boot partition; those three are look only), each by category (Apps, Developer, Photos, Videos, Documents, Music, System
  data, Caches, Trash, after [fix-storage](https://github.com/govijr/fix-storage)), the biggest folders of
  each with a label (junk, unused, system) and why, when each was last changed, and where the space inside a
  folder is ("mostly in …, Go there"). Move things to the Trash (the Finder Trash, the Recycle Bin, or the
  freedesktop Trash your Linux file manager shows) and clear Caches or empty the Trash, each with two clicks;
  folders the system or your account needs, and anything a package manager owns, are never removed. The last
  scan is saved, so the Storage card's fill is split by category from then on; Rescan measures again.

Esc closes a page; Backspace goes up a folder.

Both front ends only draw. All readings, numbers, labels, colors and dot positions come from `gtop-core`,
so the CLI and the app always agree, and each new platform reading reaches both of them.

## Run

```bash
cargo run -p gtop-cli                  # terminal dashboard (q or Esc quits)
cargo run -p gtop-cli -- --once        # one reading as text
cargo run -p gtop-cli -- --json        # one reading as JSON (for scripts, status bars)
cargo run -p gtop-app --release        # desktop app
```

The app on Linux needs a few dev packages to build:

```bash
sudo apt install build-essential clang libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libvulkan-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev libssl-dev libzstd-dev
```

On macOS you need Xcode and its Metal Toolchain, which recent Xcode versions download separately:

```bash
xcodebuild -downloadComponent MetalToolchain
```

If Homebrew's `llvm` comes first on your `PATH`, gpui's build script cannot find the macOS SDK
(`'dispatch/dispatch.h' file not found`). Point it at the SDK:

```bash
SDKROOT=$(xcrun --show-sdk-path) cargo run -p gtop-app --release
```

To build without the Metal Toolchain, add `--features gpui/runtime_shaders`. The shaders are then compiled when
the app starts.

On Windows you need the MSVC toolchain.

## What each platform reports

Most readings come from [sysinfo](https://crates.io/crates/sysinfo). `crates/gtop-core/src/platform/` adds
the rest. Anything a platform cannot report is shown as "—" and never guessed.

| Reading | macOS | Linux | Windows |
| --- | --- | --- | --- |
| CPU total, per core, model, GHz | ✓ (+ P/E core split) | ✓ | ✓ |
| Load average | ✓ | ✓ | — (Windows has none) |
| Memory used / available / free / swap | ✓ | ✓ | ✓ |
| Cached | file-backed + purgeable | `Cached + SReclaimable` | system file cache |
| Memory fill split by kind | App, Wired, Compressed | Apps, Files in RAM, Kernel | plain ramp |
| GPU load, VRAM | Apple GPU load (shared memory, no VRAM) | NVIDIA (NVML), AMD, Raspberry Pi V3D (`gpu_stats`, shared memory) | D3DKMT counters |
| GPU temperature | ✓ (SMC) | NVIDIA | NVIDIA |
| Headline temperature | CPU die (SMC) | CPU sensor (coretemp, k10temp, `cpu_thermal`), else the hottest hwmon sensor | often needs admin (WMI) |
| Per-CPU temperature | — (sensor list instead) | Intel coretemp | — (sensor list instead) |
| Fans | — | hwmon `fanN_input` (rpm, PWM duty) | — |
| Storage | Data volume | volume holding `$HOME` | system drive |
| Network | `en*` adapters | adapters backed by a device | adapters with a hardware address, filters/VPNs/Hyper-V excluded |

A runtime-suspended NVIDIA GPU (on Optimus laptops) is reported as *Sleeping*. Querying it would wake it up
and drain the battery.

## Develop

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
cargo check -p gtop-core -p gtop-cli --target aarch64-apple-darwin     # type-check other OSes from Linux
cargo check -p gtop-core -p gtop-cli --target x86_64-pc-windows-msvc
```

CI (`.github/workflows/ci.yml`) tests the core and CLI and builds the app on all three OSes.

`gtop --render-html FILE --size 200x50` (hidden) samples for a few seconds and writes the terminal UI as an
HTML page, for screenshots.

To screenshot the app on a headless Linux box, run it in Xvfb with a window manager (without one, GPUI
never draws) and Mesa's software Vulkan:

```bash
Xvfb :94 -screen 0 1440x900x24 & DISPLAY=:94 openbox &
DISPLAY=:94 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json target/release/gtop-app &
sleep 20; DISPLAY=:94 import -window root shot.png
```

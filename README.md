<img src="assets/icon.svg" width="64" height="64" alt="">

# Holtty

A system monitor that draws CPU, memory, GPU, temperature, storage and network as twinkling dot-matrix
graphs, on macOS, Linux and Windows. It is a desktop app (`holtty-app`, drawn on the GPU with
[GPUI](https://gpui.rs)) and a small command, `holtty`, that prints every reading once.

![Desktop app](docs/app-linux.png)

## What it does

Six cards with 10-minute graphs: CPU (per core, load), memory, GPU, temperature (per core and sensors),
storage and network. In the app, clicking a card opens a page:

- **Processes** (CPU card): every process with its CPU share, memory and age. Type to filter, sort by CPU
  or memory, and quit your own processes with two clicks.
- **Memory**: RAM and swap by what holds them (your apps, the system, files in RAM, the kernel, the cache).
  Apps are grouped by the service or app that started them; open one to see its processes.
- **GPU**: which processes use the GPU, with each one's share of it and the video memory it holds (NVIDIA
  through its driver; Intel, AMD and other GPUs on Linux from the kernel; Apple GPUs from the IORegistry).
- **Temperature**: every sensor with its range over the last 10 minutes, and the fans.
- **Network**: which processes use the network, download and upload now and since the page opened (macOS
  through `nettop`; Linux from the kernel's TCP statistics, so UDP traffic such as QUIC is not split by
  process). Windows does not say which process uses the network.
- **Disk** (Storage card): what fills each drive, by category (Apps, Developer, Documents, Caches, Trash…),
  with labels for what is probably junk, where the space inside a folder really is, and buttons to move
  things to the Trash or clear caches. Folders the system needs are never touched.

Esc closes a page; Backspace goes up a folder. F12 shows or hides a small overlay with what the app
itself costs: frames per second, time per frame, and its own CPU, memory and threads.

## Run

```bash
cargo run -p holtty-app --release        # desktop app
cargo run -p holtty-cli                  # print every reading once
cargo run -p holtty-cli -- --json        # the same as JSON
```

```
$ holtty
CPU       21%
Model     Intel Core i7-7700HQ · 4 cores, 8 threads · 3384 MHz
  Core 0   46%  74°C
  Core 1   41%  64°C
Load      3.65 2.69 2.49

Memory          4.27 GiB of 14.9 GiB used (29%)
Available       10.6 GiB
Free            2.59 GiB
Cached          8.35 GiB
  Apps          2.59 GiB
  Files in RAM  69.9 MiB
  Kernel        1.61 GiB
Swap            3.53 GiB of 4.00 GiB
…
```

Building the app needs:

- **Linux:** `sudo apt install build-essential clang libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev
  libvulkan-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev libssl-dev libzstd-dev`
- **macOS:** Xcode and its Metal Toolchain (`xcodebuild -downloadComponent MetalToolchain`). If Homebrew's
  `llvm` is first on your `PATH`, run with `SDKROOT=$(xcrun --show-sdk-path)`. Without the Metal Toolchain,
  add `--features gpui/runtime_shaders`.
- **Windows:** the MSVC toolchain.

## Install the app

- **macOS:** `cargo install cargo-bundle`, then `cargo bundle --release` in `crates/holtty-app` makes
  `target/release/bundle/osx/Holtty.app`, with its icon.
- **Linux:** after `cargo build -p holtty-app --release`, put the app, its menu entry and its icon in place:

  ```bash
  install -Dm755 target/release/holtty-app ~/.local/bin/holtty-app
  install -Dm644 assets/linux/holtty.desktop ~/.local/share/applications/holtty.desktop
  install -Dm644 assets/icon.svg ~/.local/share/icons/hicolor/scalable/apps/holtty.svg
  for s in 16 24 32 48 64 128 256 512; do
    install -Dm644 assets/icon/png/$s.png ~/.local/share/icons/hicolor/${s}x$s/apps/holtty.png
  done
  ```

- **Windows:** the icon is built into `holtty-app.exe`.

## How it is built

```
crates/
  holtty-core/   reads the machine and decides everything shown: numbers, labels, colors, dot positions
  holtty-cli/    `holtty`: prints every reading once
  holtty-app/    the desktop app (GPUI)
assets/
  icon.svg       the icon; icon/generate.py draws it and renders every size from it
  icon/          PNGs for Linux, macos/ for the macOS app, holtty.ico for Windows
  linux/         the menu entry
third_party/xattr/   a one-line patch for a gpui dependency
```

The icon is a dot-matrix graph like the app's. To change it, edit `assets/icon/generate.py` and run
`python3 assets/icon/generate.py`; with `rsvg-convert` (librsvg) and ImageMagick installed it also redraws
the PNGs and the `.ico`.

The app and `holtty` only show what `holtty-core` gives them, so they always agree. Most readings come from
[sysinfo](https://crates.io/crates/sysinfo); `holtty-core/src/platform/` adds what it lacks (Apple SMC
temperatures, NVIDIA through NVML, AMD and Raspberry Pi GPUs, fans, the memory split). Anything a platform
cannot report is shown as "—", never guessed.

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

CI tests and builds everything on Linux, macOS and Windows.

## Credits

The Disk page is inspired by [fix-storage](https://github.com/govijr/fix-storage) (MIT): its categories,
folder rules, junk labels and cleanup rules are ported from it, and so is the dot-matrix look of the graphs.

## License

MIT, see [LICENSE](LICENSE).

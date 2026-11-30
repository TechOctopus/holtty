<img src="assets/icon.svg" width="64" height="64" alt="">

# gtop

A system monitor that draws CPU, memory, GPU, temperature, storage and network as twinkling dot-matrix
graphs, on macOS, Linux and Windows. It comes as a terminal dashboard (`gtop`) and a desktop app
(`gtop-app`, drawn on the GPU with [GPUI](https://gpui.rs)).

![Desktop app](docs/app-linux.png)
![Terminal](docs/cli.png)

## What it does

Six cards with 10-minute graphs: CPU (per core, load), memory, GPU, temperature (per core and sensors),
storage and network. In the app, clicking a card opens a page:

- **Processes** (CPU card): every process with its CPU share, memory and age. Type to filter, sort by CPU
  or memory, and quit your own processes with two clicks.
- **Memory**: RAM and swap by what holds them (your apps, the system, files in RAM, the kernel, the cache).
  Apps are grouped by the service or app that started them; open one to see its processes.
- **Disk** (Storage card): what fills each drive, by category (Apps, Developer, Documents, Caches, Trash…),
  with labels for what is probably junk, where the space inside a folder really is, and buttons to move
  things to the Trash or clear caches. Folders the system needs are never touched.

Esc closes a page; Backspace goes up a folder.

## Run

```bash
cargo run -p gtop-cli                  # terminal dashboard (q or Esc quits)
cargo run -p gtop-cli -- --once        # one reading as text
cargo run -p gtop-cli -- --json        # one reading as JSON
cargo run -p gtop-app --release        # desktop app
```

Building the app needs:

- **Linux:** `sudo apt install build-essential clang libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev
  libvulkan-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev libssl-dev libzstd-dev`
- **macOS:** Xcode and its Metal Toolchain (`xcodebuild -downloadComponent MetalToolchain`). If Homebrew's
  `llvm` is first on your `PATH`, run with `SDKROOT=$(xcrun --show-sdk-path)`. Without the Metal Toolchain,
  add `--features gpui/runtime_shaders`.
- **Windows:** the MSVC toolchain.

## How it is built

```
crates/
  gtop-core/   reads the machine and decides everything shown: numbers, labels, colors, dot positions
  gtop-cli/    the terminal dashboard (ratatui)
  gtop-app/    the desktop app (GPUI)
third_party/xattr/   a one-line patch for a gpui dependency
```

Both front ends only draw what `gtop-core` gives them, so they always agree. Most readings come from
[sysinfo](https://crates.io/crates/sysinfo); `gtop-core/src/platform/` adds what it lacks (Apple SMC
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

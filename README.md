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

Keys 1 to 6 open the cards' pages in the order the cards read, from the dashboard or another page (on the
Processes page, where digits go to the filter, use Ctrl+1 to 6, or ⌘ on a Mac); Ctrl/⌘+F finds a process. Esc
closes a page; Backspace goes up a folder. F12 shows or hides a small overlay with what the app itself costs:
frames per second, time per frame, and its own CPU, memory and threads.

On a Mac the menu bar has what Mac apps have: About, Settings… (⌘,), Services, Hide (⌘H, ⌥⌘H for the
others), Quit (⌘Q), Close Window (⌘W), Paste and Find Process (⌘F), the pages under View (⌘1 to ⌘6),
Minimize (⌘M), Zoom, full screen (⌃⌘F) and links to the project under Help.

On a Mac, Holtty asks once for Full Disk Access, which the Disk page needs to measure Desktop, Documents,
Downloads, iCloud Drive and other apps' data. If you say not now, it does not ask again at start; the Disk
page has the same request. Releases are all signed with one certificate, so macOS keeps the access across
updates.

Resting the pointer on a card starts reading its page's processes, so the page opens on its list. On Linux,
what the Disk page moved to the Trash can be put back from the line that says so. With the system's reduce
motion setting on (macOS, Windows, GNOME, KDE), nothing twinkles, blinks or fades, and the window is drawn only
when a reading arrives; `HOLTTY_REDUCE_MOTION=1` (or `0`) overrides it.

**Settings** (the sliders button in the title bar, or Ctrl/⌘+,) picks the appearance (as the system, light or
dark) and the color theme: Holtty's own, six more built in, or your own. Your themes are small JSON files in
the themes folder, a canvas and an accent color being enough; Holtty shows a theme as soon as its file is
saved. **Copy prompt for an agent** puts a ready prompt on the clipboard: paste it to Claude Code, Codex or
another agent, say what the theme should look like, and it writes the file and switches Holtty to it. The
format is in [docs/themes.md](docs/themes.md).

## Run

The everyday commands are in the [Taskfile](Taskfile.yml), for [Task](https://taskfile.dev) (`brew install
go-task`, `winget install Task.Task`, or see [its install page](https://taskfile.dev/installation/)); `task`
lists them all.

```bash
task run                 # desktop app
task cli                 # print every reading once
task cli -- --json       # the same as JSON
```

Without Task, `cargo run -p holtty-app --release` and `cargo run -p holtty-cli` do the same.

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

## Download

Every [release](https://github.com/TechOctopus/holtty/releases) has builds for each platform, and
[holtty.davydautech.org](https://holtty.davydautech.org) offers yours first:

- **macOS** (Apple silicon and Intel): `holtty-<version>-macos-universal.dmg`. Open it and drag Holtty to
  Applications. It is not notarized yet, so macOS stops the first open; then in System Settings › Privacy &
  Security, click Open Anyway. The `holtty` command is inside:
  `ln -s /Applications/Holtty.app/Contents/MacOS/holtty /usr/local/bin/holtty`. The same app comes as a
  `.zip` too, which is what the updater downloads.
- **Linux** (x86_64): paste this in a terminal. It installs the latest release for you in `~/.local`, with
  the menu entry, icons and the `holtty` command, after checking it against `SHA256SUMS`; no sudo.

  ```sh
  curl -fsSL https://holtty.davydautech.org/install.sh | sh
  ```

  `sh -s -- --uninstall` instead of `sh` removes it. The script is
  [marketing/public/install.sh](marketing/public/install.sh). By hand: `holtty-<version>-linux-x86_64.tar.gz`
  is laid out like `~/.local`, so `tar -xzf holtty-*-linux-x86_64.tar.gz -C ~/.local --strip-components=1`
  does the same. Running `holtty-app` requires glibc 2.34+ (Ubuntu 22.04+, Debian 12+, RHEL/Rocky/Alma 9+,
  Fedora, Arch, openSUSE), `libxkbcommon-x11`, and a Vulkan driver (or Mesa Lavapipe).
- **Windows** (x86_64): `Holtty.exe` is the portable app: nothing to install, it runs from wherever you save
  it (`holtty-<version>-windows-x86_64.exe` is the same file). `holtty-<version>-windows-x86_64.zip` has it
  with `holtty.exe`, the command.

`SHA256SUMS` in each release lists the checksums of its builds.

### Updates

The app from a release tells you when there is a newer one. A little after it starts and every six hours it
looks for a new release, and when there is one the title bar offers "Update to 0.2.0". Nothing is downloaded
until you click it: then Holtty downloads the new version, checks it against `SHA256SUMS` and puts it in
place, and it starts the next time Holtty opens, or at once with "Restart to update". The ⓘ button in the
title bar (Holtty › Check for Updates… on macOS) opens the About page, where you can look for an update
now. Holtty updates itself where it can write to its own folder: Applications on macOS, `~/.local/bin` on
Linux, any folder you own on Windows.

A build from source does not look for updates: the updater is the `self-update` feature, which releases
turn on (`cargo run -p holtty-app --release --features self-update` to try it).

### Install a build from source

- **macOS:** `task build bundle` makes `target/release/Holtty.app`.
- **Linux:** `task install` builds Holtty and installs it in `~/.local` (`PREFIX=…` for elsewhere), with
  the menu entry and icons; `task uninstall` removes it.
- **Windows:** `task build`; the icon is built into `holtty-app.exe`.

`task package` builds this platform's release archive into `dist/`, as the Release workflow does.

## Releasing

Push a version tag and the [Release workflow](.github/workflows/release.yml) builds every platform and
publishes them with their checksums and generated notes (run it by hand from the Actions tab to only build
them):

```bash
git tag v0.2.0
git push origin v0.2.0
```

The tag sets the version the builds report. A tag with a suffix (`v0.2.0-beta.1`) makes a pre-release, which
the apps do not update to.

The macOS build is signed with the certificate in the `MACOS_SIGNING_CERT` secret (the `.p12` in base64, its
password in `MACOS_SIGNING_CERT_PASSWORD`); a tag without it fails rather than publish an ad-hoc signed app.
macOS keeps Full Disk Access for "this bundle ID signed by this certificate", so keep using the same one: a new
certificate makes every Mac forget the access once more. A self-signed one is enough for that; a Developer
ID would also let Holtty be notarized. To sign a local `task bundle` the same way, import the `.p12` into
your keychain and set `HOLTTY_SIGN_IDENTITY` to its name or SHA-1.

## How it is built

```
crates/
  holtty-core/   reads the machine and decides everything shown: numbers, labels, colors, dot positions
  holtty-cli/    `holtty`: prints every reading once
  holtty-app/    the desktop app (GPUI)
assets/
  icon.svg       the icon; icon/generate.py draws it and renders every size from it
  icon/          PNGs for Linux, macos/ for the macOS app, holtty.ico for Windows
packaging/
  linux/         the menu entry
  macos/         Info.plist for Holtty.app
third_party/xattr/   a one-line patch for a gpui dependency
Taskfile.yml         build, check, install and package (`task` lists it all)
```

The icon is a dot-matrix graph like the app's. To change it, edit `assets/icon/generate.py` and run
`task icon`; with `rsvg-convert` (librsvg) and ImageMagick installed it also redraws
the PNGs and the `.ico`.

The app and `holtty` only show what `holtty-core` gives them, so they always agree. Most readings come from
[sysinfo](https://crates.io/crates/sysinfo); `holtty-core/src/platform/` adds what it lacks (Apple SMC
temperatures, NVIDIA through NVML, AMD and Raspberry Pi GPUs, fans, the memory split). Anything a platform
cannot report is shown as "—", never guessed.

```bash
task test
task lint
```

CI tests and builds everything on Linux, macOS and Windows.

## Credits

The Disk page is inspired by [fix-storage](https://github.com/govijr/fix-storage) (MIT): its categories,
folder rules, junk labels and cleanup rules are ported from it, and so is the dot-matrix look of the graphs.

## License

MIT, see [LICENSE](LICENSE).

// What the demo shows on each system. The readings are made up (crates/holtty-web simulates them from the
// hardware below); the names, sources, texts and limits are the app's (crates/holtty-app/src/pages,
// crates/holtty-core). The whole SystemData goes to the WebAssembly core as JSON, so keep its field names.

import type { OS } from "@/lib/platform";

export const KiB = 1024, MiB = KiB * 1024, GiB = MiB * 1024;

export interface Proc {
  pid: number;
  name: string;
  /** Share of all cores, in percent. */
  cpu: number;
  mem: number;
  /** Seconds since it started. */
  up: number;
  user: string;
  cmd: string;
  threads: number;
  /** The app it belongs to on the Memory page; system processes have none. */
  app?: string;
  kernel?: boolean;
}

export interface DiskItem {
  name: string;
  size: number;
  folder: boolean;
  tag?: "junk" | "unused" | "system";
  /** Days since it was last used. */
  age: number;
  reason?: string;
  mostly?: [string, number];
}

export interface DiskCategory {
  name: string;
  color: string;
  blurb: string;
  items: DiskItem[];
}

export interface SystemData {
  font: string;
  host: string;
  osName: string;
  cpuModel: string;
  threads: number;
  physicalCores: number | null;
  /** Performance and efficiency cores (Apple silicon). */
  coreSplit: [number, number] | null;
  ghz: number | null;
  loadAverage: boolean;
  ram: number;
  swap: number;
  /** The Memory card's colours, by platform; null colours it by the MEM ramp. */
  memSegments: { name: string; kind: "apps" | "kernel" | "compressed" | "files"; color: string }[] | null;
  /** RAM disks such as /tmp; Linux only. */
  filesInRam: { name: string; size: number; folder: boolean; age: number }[] | null;
  gpu: string;
  gpuVendor: string;
  vram: number | null;
  gpuTemp: boolean;
  otherGraphics: string | null;
  gpuAbout: string;
  gpuProcs: { pid: number; name: string; usage: number; mem: number | null }[];
  /** Per-core temperatures (Linux) or named sensors. */
  perCoreTemps: boolean;
  /** `lo`–`hi`: idle to sustained full load. `on`: what warms it. The first on the CPU leads the card. */
  sensors: { label: string; full?: string; lo: number; hi: number; on: "cpu" | "gpu" | "case" }[];
  /** The CPU die, °C, idle and under sustained full load. */
  heat: { idle: number; full: number };
  fans: { label: string; rpm: number; duty: number }[];
  iface: string;
  netAbout: string;
  /** null where the system does not say which process uses the network. */
  netProcs: { pid: number; name: string; down: number; up: number }[] | null;
  disk: { total: number; drive: string };
  trashName: string;
  procs: Proc[];
}

const home = { mac: "~", win: "C:\\Users\\alex", linux: "~" };

export const SYSTEM_DATA: Record<OS, SystemData> = {
  mac: {
    font: '-apple-system,BlinkMacSystemFont,"SF Pro Text","Geist Variable",system-ui,sans-serif',
    host: "alex-macbook-air",
    osName: "macOS 15.4 Sequoia",
    cpuModel: "Apple M2",
    threads: 8,
    physicalCores: 8,
    coreSplit: [4, 4],
    ghz: null,
    loadAverage: true,
    ram: 16 * GiB,
    swap: 2 * GiB,
    memSegments: [
      { name: "App memory", kind: "apps", color: "#569cff" },
      { name: "Wired", kind: "kernel", color: "#f06078" },
      { name: "Compressed", kind: "compressed", color: "#aa7eff" },
    ],
    filesInRam: null,
    gpu: "Apple M2",
    gpuVendor: "Apple",
    vram: null,
    gpuTemp: false,
    otherGraphics: null,
    gpuAbout: "Each app's share of the GPU: the GPU's utilization, split by the GPU time each app used since the last reading.",
    gpuProcs: [
      { pid: 412, name: "WindowServer", usage: 9, mem: null },
      { pid: 2261, name: "Safari", usage: 6, mem: null },
      { pid: 3307, name: "Xcode", usage: 3, mem: null },
      { pid: 4120, name: "Holtty", usage: 1, mem: null },
    ],
    perCoreTemps: false,
    sensors: [
      { label: "CPU", full: "PMU tdie1", lo: 41, hi: 94, on: "cpu" },
      { label: "GPU", full: "PMU tdev2", lo: 38, hi: 78, on: "gpu" },
      { label: "SSD", full: "NAND CH0 temp", lo: 36, hi: 47, on: "case" },
      { label: "Battery", full: "gas gauge battery", lo: 30, hi: 36, on: "case" },
      { label: "Memory", full: "PMU tdev5", lo: 39, hi: 62, on: "case" },
    ],
    heat: { idle: 41, full: 94 },
    fans: [],
    iface: "en0",
    netAbout: "Bytes on each process's connections, TCP and UDP, as nettop counts them.",
    netProcs: [
      { pid: 2261, name: "Safari", down: 1.9 * MiB, up: 120 * KiB },
      { pid: 2950, name: "Music", down: 620 * KiB, up: 8 * KiB },
      { pid: 2711, name: "Slack", down: 80 * KiB, up: 30 * KiB },
      { pid: 588, name: "cloudd", down: 40 * KiB, up: 210 * KiB },
      { pid: 731, name: "mDNSResponder", down: 2 * KiB, up: 1 * KiB },
    ],
    disk: { total: 494.4 * GiB, drive: "Macintosh HD" },
    trashName: "Trash",
    procs: [
      { pid: 2261, name: "Safari", cpu: 6.2, mem: 1.84 * GiB, up: 7200, user: "alex", cmd: "/Applications/Safari.app/Contents/MacOS/Safari", threads: 38, app: "Safari" },
      { pid: 2264, name: "Safari Web Content", cpu: 3.1, mem: 912 * MiB, up: 7100, user: "alex", cmd: "com.apple.WebKit.WebContent", threads: 21, app: "Safari" },
      { pid: 412, name: "WindowServer", cpu: 4.4, mem: 610 * MiB, up: 259200, user: "_windowserver", cmd: "/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer -daemon", threads: 17 },
      { pid: 0, name: "kernel_task", cpu: 2.6, mem: 2.3 * GiB, up: 259200, user: "root", cmd: "", threads: 512, kernel: true },
      { pid: 3307, name: "Xcode", cpu: 2.3, mem: 2.1 * GiB, up: 2700, user: "alex", cmd: "/Applications/Xcode.app/Contents/MacOS/Xcode", threads: 64, app: "Xcode" },
      { pid: 3390, name: "SourceKitService", cpu: 1.4, mem: 740 * MiB, up: 2600, user: "alex", cmd: "SourceKitService", threads: 12, app: "Xcode" },
      { pid: 2711, name: "Slack", cpu: 1.6, mem: 720 * MiB, up: 18000, user: "alex", cmd: "/Applications/Slack.app/Contents/MacOS/Slack", threads: 31, app: "Slack" },
      { pid: 2714, name: "Slack Helper (Renderer)", cpu: 0.9, mem: 410 * MiB, up: 18000, user: "alex", cmd: "Slack Helper (Renderer) --type=renderer", threads: 19, app: "Slack" },
      { pid: 341, name: "mds_stores", cpu: 1.4, mem: 240 * MiB, up: 259200, user: "root", cmd: "/System/Library/Frameworks/CoreServices.framework/mds_stores", threads: 9 },
      { pid: 4120, name: "Holtty", cpu: 0.6, mem: 92 * MiB, up: 180, user: "alex", cmd: "/Applications/Holtty.app/Contents/MacOS/holtty-app", threads: 14, app: "Holtty" },
      { pid: 2950, name: "Music", cpu: 0.2, mem: 310 * MiB, up: 3600, user: "alex", cmd: "/System/Applications/Music.app/Contents/MacOS/Music", threads: 22, app: "Music" },
      { pid: 1188, name: "Finder", cpu: 0.3, mem: 180 * MiB, up: 259200, user: "alex", cmd: "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder", threads: 11, app: "Finder" },
      { pid: 455, name: "coreaudiod", cpu: 0.5, mem: 40 * MiB, up: 259200, user: "_coreaudiod", cmd: "/usr/sbin/coreaudiod", threads: 8 },
      { pid: 588, name: "cloudd", cpu: 0.2, mem: 64 * MiB, up: 259200, user: "alex", cmd: "/System/Library/PrivateFrameworks/CloudKitDaemon.framework/cloudd", threads: 6, app: "iCloud" },
      { pid: 731, name: "mDNSResponder", cpu: 0.1, mem: 12 * MiB, up: 259200, user: "_mdnsresponder", cmd: "/usr/sbin/mDNSResponder", threads: 5 },
      { pid: 1, name: "launchd", cpu: 0.1, mem: 22 * MiB, up: 259200, user: "root", cmd: "/sbin/launchd", threads: 4 },
    ],
  },
  win: {
    font: '"Segoe UI Variable Text","Segoe UI","Geist Variable",system-ui,sans-serif',
    host: "ALEX-LAPTOP",
    osName: "Windows 11 Home 24H2",
    cpuModel: "Intel Core i7-1165G7",
    threads: 8,
    physicalCores: 4,
    coreSplit: null,
    ghz: 2.8,
    loadAverage: false,
    ram: 16 * GiB,
    swap: 4.75 * GiB,
    memSegments: null,
    filesInRam: null,
    gpu: "GeForce RTX 3050 Laptop GPU",
    gpuVendor: "NVIDIA",
    vram: 4 * GiB,
    gpuTemp: true,
    otherGraphics: "Intel Iris Xe Graphics",
    gpuAbout: "Each process's share of the NVIDIA GPU, from its driver. Other GPUs do not say which process uses them.",
    gpuProcs: [
      { pid: 1204, name: "dwm.exe", usage: 7, mem: 310 * MiB },
      { pid: 6612, name: "msedge.exe", usage: 5, mem: 540 * MiB },
      { pid: 8020, name: "Code.exe", usage: 2, mem: 190 * MiB },
      { pid: 9311, name: "holtty-app.exe", usage: 1, mem: 52 * MiB },
    ],
    perCoreTemps: false,
    sensors: [
      { label: "CPU", full: "ACPI thermal zone TZ00", lo: 44, hi: 90, on: "cpu" },
      { label: "GPU", full: "GeForce RTX 3050 Laptop GPU", lo: 39, hi: 84, on: "gpu" },
      { label: "NVMe SSD", full: "Samsung SSD 980 1TB", lo: 40, hi: 52, on: "case" },
    ],
    heat: { idle: 44, full: 90 },
    fans: [],
    iface: "Wi-Fi",
    netAbout: "This system does not tell Holtty which process uses the network.",
    netProcs: null,
    disk: { total: 953.2 * GiB, drive: "Local Disk (C:)" },
    trashName: "Recycle Bin",
    procs: [
      { pid: 6612, name: "msedge.exe", cpu: 5.9, mem: 1.65 * GiB, up: 7200, user: "alex", cmd: '"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe"', threads: 52, app: "Microsoft Edge" },
      { pid: 6688, name: "msedge.exe", cpu: 2.2, mem: 620 * MiB, up: 7100, user: "alex", cmd: "msedge.exe --type=renderer", threads: 18, app: "Microsoft Edge" },
      { pid: 1204, name: "dwm.exe", cpu: 3.2, mem: 280 * MiB, up: 259200, user: "DWM-1", cmd: "C:\\Windows\\system32\\dwm.exe", threads: 21 },
      { pid: 8020, name: "Code.exe", cpu: 2.6, mem: 1.22 * GiB, up: 14400, user: "alex", cmd: '"C:\\Users\\alex\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe"', threads: 44, app: "Visual Studio Code" },
      { pid: 7714, name: "ms-teams.exe", cpu: 1.7, mem: 860 * MiB, up: 18000, user: "alex", cmd: "ms-teams.exe", threads: 61, app: "Microsoft Teams" },
      { pid: 3120, name: "MsMpEng.exe", cpu: 1.1, mem: 310 * MiB, up: 259200, user: "SYSTEM", cmd: "C:\\ProgramData\\Microsoft\\Windows Defender\\Platform\\MsMpEng.exe", threads: 40 },
      { pid: 5544, name: "explorer.exe", cpu: 0.9, mem: 190 * MiB, up: 259200, user: "alex", cmd: "C:\\Windows\\explorer.exe", threads: 98, app: "Windows Explorer" },
      { pid: 9002, name: "Spotify.exe", cpu: 0.7, mem: 410 * MiB, up: 3600, user: "alex", cmd: '"C:\\Users\\alex\\AppData\\Roaming\\Spotify\\Spotify.exe"', threads: 37, app: "Spotify" },
      { pid: 9311, name: "holtty-app.exe", cpu: 0.6, mem: 88 * MiB, up: 180, user: "alex", cmd: "C:\\Users\\alex\\Holtty\\holtty-app.exe", threads: 14, app: "Holtty" },
      { pid: 4, name: "System", cpu: 0.4, mem: 4 * MiB, up: 259200, user: "SYSTEM", cmd: "", threads: 280, kernel: true },
      { pid: 1460, name: "svchost.exe", cpu: 0.3, mem: 62 * MiB, up: 259200, user: "SYSTEM", cmd: "C:\\Windows\\system32\\svchost.exe -k netsvcs", threads: 31 },
      { pid: 2210, name: "SearchHost.exe", cpu: 0.2, mem: 170 * MiB, up: 259200, user: "alex", cmd: "C:\\Windows\\SystemApps\\MicrosoftWindows.Client.CBS\\SearchHost.exe", threads: 47, app: "Windows Search" },
      { pid: 880, name: "lsass.exe", cpu: 0.1, mem: 26 * MiB, up: 259200, user: "SYSTEM", cmd: "C:\\Windows\\system32\\lsass.exe", threads: 9 },
    ],
  },
  linux: {
    font: '"IBM Plex Sans",Ubuntu,Cantarell,"Noto Sans","Geist Variable",system-ui,sans-serif',
    host: "alex-thinkpad",
    osName: "Ubuntu 24.04.2 LTS",
    cpuModel: "Intel Core i7-7700HQ",
    threads: 8,
    physicalCores: 4,
    coreSplit: null,
    ghz: 2.2,
    loadAverage: true,
    ram: 15.5 * GiB,
    swap: 4 * GiB,
    memSegments: [
      { name: "Apps", kind: "apps", color: "#569cff" },
      { name: "Files in RAM", kind: "files", color: "#ffac40" },
      { name: "Kernel", kind: "kernel", color: "#f06078" },
    ],
    filesInRam: [
      { name: "/tmp/rust-analyzer-proc-macro/", size: 312 * MiB, folder: true, age: 0 },
      { name: "/dev/shm/firefox-shm/", size: 148 * MiB, folder: true, age: 0 },
      { name: "/tmp/screenshot-recording.webm", size: 96 * MiB, folder: false, age: 2 },
      { name: "/run/user/1000/doc/", size: 4 * MiB, folder: true, age: 1 },
    ],
    gpu: "GeForce GTX 1050",
    gpuVendor: "NVIDIA",
    vram: 4 * GiB,
    gpuTemp: true,
    otherGraphics: "HD Graphics 630",
    gpuAbout:
      "NVIDIA: each process's share of the GPU, from its driver. Intel, AMD and other GPUs: the share of time each process kept its busiest engine busy, from the kernel. Only your own processes show unless Holtty runs as root.",
    gpuProcs: [
      { pid: 1912, name: "Xwayland", usage: 8, mem: 96 * MiB },
      { pid: 1803, name: "gnome-shell", usage: 6, mem: 140 * MiB },
      { pid: 4410, name: "firefox", usage: 4, mem: 210 * MiB },
      { pid: 7702, name: "holtty-app", usage: 1, mem: 40 * MiB },
    ],
    perCoreTemps: true,
    sensors: [
      { label: "Package id 0", full: "coretemp Package id 0", lo: 46, hi: 93, on: "cpu" },
      { label: "Core 0", full: "coretemp Core 0", lo: 45, hi: 91, on: "cpu" },
      { label: "Core 1", full: "coretemp Core 1", lo: 44, hi: 90, on: "cpu" },
      { label: "Core 2", full: "coretemp Core 2", lo: 46, hi: 92, on: "cpu" },
      { label: "Core 3", full: "coretemp Core 3", lo: 45, hi: 91, on: "cpu" },
      { label: "acpitz", full: "acpitz temp1", lo: 50, hi: 58, on: "case" },
      { label: "nvme Composite", lo: 36, hi: 48, on: "case" },
    ],
    heat: { idle: 46, full: 93 },
    fans: [{ label: "Fan", rpm: 2400, duty: 38 }],
    iface: "eno1",
    netAbout:
      "Bytes on each process's TCP connections, from the kernel. UDP traffic (QUIC, video calls, DNS) is not counted per process, and other users' processes show only when Holtty runs as root.",
    netProcs: [
      { pid: 4410, name: "firefox", down: 1.4 * MiB, up: 90 * KiB },
      { pid: 5120, name: "telegram-desktop", down: 310 * KiB, up: 40 * KiB },
      { pid: 6031, name: "code", down: 50 * KiB, up: 20 * KiB },
      { pid: 1377, name: "dockerd", down: 20 * KiB, up: 110 * KiB },
    ],
    disk: { total: 456.3 * GiB, drive: "/" },
    trashName: "Trash",
    procs: [
      { pid: 4410, name: "firefox", cpu: 6.6, mem: 2.1 * GiB, up: 7200, user: "alex", cmd: "/usr/lib/firefox/firefox", threads: 96, app: "Firefox" },
      { pid: 4471, name: "Isolated Web Co", cpu: 2.4, mem: 640 * MiB, up: 7000, user: "alex", cmd: "/usr/lib/firefox/firefox -contentproc -isForBrowser", threads: 28, app: "Firefox" },
      { pid: 1803, name: "gnome-shell", cpu: 3.6, mem: 520 * MiB, up: 259200, user: "alex", cmd: "/usr/bin/gnome-shell", threads: 24, app: "GNOME Shell" },
      { pid: 6031, name: "code", cpu: 2.7, mem: 1.34 * GiB, up: 14400, user: "alex", cmd: "/usr/share/code/code --unity-launch", threads: 40, app: "Visual Studio Code" },
      { pid: 6112, name: "rust-analyzer", cpu: 1.9, mem: 1.1 * GiB, up: 14000, user: "alex", cmd: "~/.vscode/extensions/rust-lang.rust-analyzer/server/rust-analyzer", threads: 17, app: "Visual Studio Code" },
      { pid: 1912, name: "Xwayland", cpu: 1.0, mem: 120 * MiB, up: 259200, user: "alex", cmd: "/usr/bin/Xwayland :0 -rootless", threads: 9, app: "GNOME Shell" },
      { pid: 5120, name: "telegram-desktop", cpu: 0.8, mem: 390 * MiB, up: 21600, user: "alex", cmd: "/snap/telegram-desktop/current/usr/bin/telegram-desktop", threads: 33, app: "Telegram" },
      { pid: 1640, name: "pipewire", cpu: 0.7, mem: 38 * MiB, up: 259200, user: "alex", cmd: "/usr/bin/pipewire", threads: 3, app: "PipeWire" },
      { pid: 7702, name: "holtty-app", cpu: 0.6, mem: 84 * MiB, up: 180, user: "alex", cmd: "~/.local/bin/holtty-app", threads: 14, app: "Holtty" },
      { pid: 1377, name: "dockerd", cpu: 0.4, mem: 210 * MiB, up: 259200, user: "root", cmd: "/usr/bin/dockerd -H fd://", threads: 22 },
      { pid: 402, name: "systemd-journald", cpu: 0.1, mem: 64 * MiB, up: 259200, user: "root", cmd: "/usr/lib/systemd/systemd-journald", threads: 1 },
      { pid: 911, name: "NetworkManager", cpu: 0.1, mem: 22 * MiB, up: 259200, user: "root", cmd: "/usr/sbin/NetworkManager --no-daemon", threads: 4 },
      { pid: 2, name: "kthreadd", cpu: 0, mem: 0, up: 259200, user: "root", cmd: "", threads: 1, kernel: true },
      { pid: 118, name: "kworker/u16:3", cpu: 0.2, mem: 0, up: 3000, user: "root", cmd: "", threads: 1, kernel: true },
    ],
  },
};

/** The Memory page's categories (holtty-core/src/procs.rs). */
export const MEMORY_CATEGORIES = [
  { key: "apps", name: "Your apps", color: "#569cff" },
  { key: "system", name: "System", color: "#aa7eff", blurb: "Services that run as root or another user, and containers. Shown for reference: Holtty does not stop them." },
  { key: "files", name: "Files in RAM", color: "#ffac40", blurb: "/tmp and the other RAM disks keep their files in memory, or in swap when memory runs short. Deleting what you no longer need gives that memory back." },
  { key: "kernel", name: "Kernel", color: "#f06078", blurb: "Memory the kernel and drivers use for themselves. It cannot be freed from here." },
  { key: "cache", name: "Cache", color: "#40c496", blurb: "Copies of files kept in RAM so they open faster. The system gives this memory to apps whenever they need it, so it counts as available." },
] as const;
export const APPS_BLURB = {
  linux: "Programs running as you, grouped by the service or app that started them. The size is the memory each keeps for itself; shared files and libraries are not counted.",
  other: "Programs running as you, grouped by app. The size is the memory each holds in RAM.",
};
export const KERNEL_PARTS: [string, number][] = [["Kernel objects", 0.38], ["Page tables", 0.12], ["Kernel stacks", 0.05], ["Drivers, graphics and other", 0.45]];
export const CACHE_PARTS: [string, number][] = [["File cache", 0.81], ["Disk buffers", 0.04], ["Reclaimable kernel caches", 0.13], ["Swap cache", 0.02]];

/** The Disk page (holtty-core/src/storage), with folders like the ones a scan finds on each system. */
export function diskCategories(os: OS): DiskCategory[] {
  const h = home[os], sep = os === "win" ? "\\" : "/";
  const p = (...parts: string[]) => parts.join(sep);
  const sys = {
    linux: "The system, packages, logs, swap, snapshots and anything this scan cannot read. Your package manager handles these.",
    mac: "macOS, logs, snapshots and anything this scan cannot read. The system manages these.",
    win: "Windows, the page file, restore points and anything this scan cannot read. Windows manages these.",
  }[os];
  const C = (name: string, color: string, blurb: string, items: DiskItem[]): DiskCategory => ({ name, color, blurb, items });
  const f = (name: string, gib: number, age: number, more: Partial<DiskItem> = {}): DiskItem => ({ name, size: gib * GiB, folder: /[\\/]$/.test(name), age, ...more });
  const apps = {
    linux: [f("/opt/", 6.2, 30), f(p(h, ".local/share/Steam/"), 41.8, 12), f("/var/lib/flatpak/", 9.4, 6), f("/snap/", 7.1, 3), f(p(h, ".config/"), 2.3, 0)],
    mac: [f("/Applications/Xcode.app/", 11.9, 2), f("/Applications/Final Cut Pro.app/", 4.2, 140, { tag: "unused" }), f(p(h, "Library/Application Support/"), 18.6, 0), f("/Applications/Docker.app/", 2.1, 9), f("/Applications/Slack.app/", 0.6, 0)],
    win: [f("C:\\Program Files\\", 38.2, 5), f("C:\\Program Files (x86)\\Steam\\", 96.4, 21), f(p(h, "AppData", "Local", "Programs\\"), 6.8, 1), f(p(h, "AppData", "Roaming\\"), 9.1, 0)],
  }[os];
  const dev = {
    linux: [f(p(h, ".rustup/"), 4.6, 3), f(p(h, ".cargo/"), 2.9, 1), f(p(h, "projects/holtty/target/"), 18.4, 34, { tag: "junk", reason: "build output · cargo clean", mostly: ["release/", 12.1 * GiB] }), f("/var/lib/docker/", 22.7, 8), f(p(h, "projects/site/node_modules/"), 0.9, 61, { tag: "junk", reason: "packages npm can download again" })],
    mac: [f(p(h, "Library/Developer/Xcode/DerivedData/"), 21.3, 18, { tag: "junk", reason: "Xcode's build products · rebuilt when needed", mostly: ["Holtty-fzx/", 9.2 * GiB] }), f(p(h, "Library/Developer/CoreSimulator/"), 14.8, 95, { tag: "unused", reason: "simulators you have not opened in months" }), f(p(h, ".rustup/"), 3.4, 2), f(p(h, "Library/Containers/com.docker.docker/"), 24.1, 7)],
    win: [f(p(h, ".rustup\\"), 4.1, 3), f(p(h, "source\\repos\\"), 12.6, 0, { mostly: ["holtty\\target\\", 9.4 * GiB] }), f(p(h, "AppData", "Local", "Docker\\"), 31.0, 11), f(p(h, ".nuget\\packages\\"), 3.8, 40, { tag: "junk", reason: "packages NuGet can download again" })],
  }[os];
  const caches = {
    linux: [f(p(h, ".cache/mozilla/"), 1.8, 0, { tag: "junk", reason: "Firefox's cache" }), f(p(h, ".cache/pip/"), 2.4, 22, { tag: "junk", reason: "pip's downloads · pip cache purge" }), f("/var/cache/apt/archives/", 1.3, 9, { tag: "junk", reason: "apt's package downloads · sudo apt clean" }), f(p(h, ".cache/thumbnails/"), 0.7, 0, { tag: "junk" })],
    mac: [f(p(h, "Library/Caches/com.apple.Safari/"), 1.6, 0, { tag: "junk", reason: "Safari's cache" }), f(p(h, "Library/Caches/Homebrew/"), 4.2, 15, { tag: "junk", reason: "Homebrew's downloads · brew cleanup" }), f(p(h, "Library/Caches/com.spotify.client/"), 2.8, 1, { tag: "junk" }), f(p(h, "Library/Caches/pip/"), 1.1, 40, { tag: "junk" })],
    win: [f(p(h, "AppData", "Local", "Temp\\"), 6.4, 0, { tag: "junk", reason: "temporary files" }), f(p(h, "AppData", "Local", "Microsoft", "Edge", "User Data", "Default", "Cache\\"), 1.9, 0, { tag: "junk", reason: "Edge's cache" }), f("C:\\Windows\\SoftwareDistribution\\Download\\", 3.2, 12, { tag: "junk", reason: "Windows Update downloads" })],
  }[os];
  const docs = [f(p(h, "Downloads/"), 18.2, 1, { mostly: ["ubuntu-24.04-desktop-amd64.iso", 5.8 * GiB] }), f(p(h, "Documents/"), 6.4, 0), f(p(h, "Desktop/"), 1.2, 0)].map((d) => (os === "win" ? { ...d, name: d.name.replace(/\//g, "\\") } : d));
  return [
    C("Apps", "#3b82f6", os === "linux" ? "Applications and the data they keep: /opt, Flatpak, Snap, ~/.local/share, ~/.config." : "Applications and the data they keep.", apps),
    C("Developer", "#22c55e", "Toolchains, SDKs, simulators, containers and tool folders.", dev),
    C("Photos", "#ec4899", "Your pictures and photo libraries.", [f(p(h, os === "mac" ? "Pictures/Photos Library.photoslibrary/" : "Pictures/"), 38.6, 3)]),
    C(os === "mac" ? "Movies" : "Videos", "#8b5cf6", "Your videos and video projects.", [f(p(h, os === "mac" ? "Movies/" : "Videos/"), 21.4, 30), f(p(h, "Videos/old-trip.mov"), 4.4, 400, { tag: "unused" })]),
    C("Documents", "#22d3ee", os === "mac" ? "Documents, Desktop, Downloads and other folders in your home." : "Documents, Desktop, Downloads, other folders in your home, and loose files on other drives.", docs),
    C("Music", "#eab308", "Your music and audio projects.", [f(p(h, "Music/"), 12.3, 5)]),
    C("System data", "#9ca3af", sys, os === "linux" ? [f("/usr/", 14.2, 1, { tag: "system" }), f("/var/log/", 1.9, 0, { tag: "system", reason: "system logs" }), f("/swapfile", 4, 0, { tag: "system" })] : os === "mac" ? [f("/System/", 16.1, 1, { tag: "system" }), f("/private/var/vm/", 4, 0, { tag: "system", reason: "swap" })] : [f("C:\\Windows\\", 28.4, 0, { tag: "system" }), f("C:\\pagefile.sys", 4.75, 0, { tag: "system" })]),
    C("Caches", "#f97316", "Apps and tools rebuild these when they need them.", caches),
    C("Trash", "#ef4444", "Things you have already deleted.", [f(os === "mac" ? "~/.Trash/" : os === "win" ? "C:\\$Recycle.Bin\\" : "~/.local/share/Trash/", 3.6, 6)]),
  ];
}

/** What the demo can show the machine doing; the order is the WebAssembly core's (crates/holtty-web/src/sim.rs). */
export const SCENARIOS = [
  { key: "everyday", label: "Everyday", blurb: "Browsing, chat and music: short bursts on a quiet machine." },
  { key: "build", label: "Build", blurb: "A release build: crates download, every core compiles, then one core links." },
  { key: "gaming", label: "Gaming", blurb: "The GPU flat out, two busy game threads and a loading screen every few minutes." },
  { key: "call", label: "Video call", blurb: "Video in both directions, with the encoder on the GPU." },
  { key: "download", label: "Download", blurb: "A big download at full speed, filling the disk as it lands." },
  { key: "leak", label: "Memory leak", blurb: "An app leaks until the system swaps, then it is closed and memory comes back." },
] as const;
export type ScenarioKey = (typeof SCENARIOS)[number]["key"];

/** The process a scenario runs, with its share of the scenario's CPU and memory. */
export interface ScenarioProc {
  pid: number;
  name: string;
  cmd: string;
  share: number;
  threads: number;
}
/** The app behind a scenario: who the processes, GPU and network pages say is busy. */
export interface ScenarioApp {
  app: string;
  procs: ScenarioProc[];
}

export function scenarioApp(os: OS, key: ScenarioKey): ScenarioApp | null {
  const exe = (n: string) => (os === "win" ? `${n}.exe` : n);
  const proj = os === "win" ? "C:\\Users\\alex\\source\\repos\\holtty" : "~/projects/holtty";
  switch (key) {
    case "everyday":
      return null;
    case "build":
      return {
        app: "cargo",
        procs: [
          { pid: 30411, name: exe("rustc"), cmd: `${exe("rustc")} --crate-name holtty_core --edition=2024 -C opt-level=3 -C lto=fat`, share: 0.9, threads: sysThreads(os) + 2 },
          { pid: 30388, name: exe("cargo"), cmd: `${exe("cargo")} build --release (in ${proj})`, share: 0.1, threads: 12 },
        ],
      };
    case "gaming":
      return {
        app: "Hollow Orbit",
        procs: [
          { pid: 41207, name: os === "mac" ? "Hollow Orbit" : os === "win" ? "HollowOrbit.exe" : "HollowOrbit.x86_64", cmd: os === "mac" ? "/Applications/Hollow Orbit.app/Contents/MacOS/Hollow Orbit" : os === "win" ? '"C:\\Program Files (x86)\\Steam\\steamapps\\common\\Hollow Orbit\\HollowOrbit.exe"' : "~/.local/share/Steam/steamapps/common/Hollow Orbit/HollowOrbit.x86_64", share: 0.94, threads: 58 },
          { pid: 41190, name: os === "mac" ? "steam_osx" : exe("steam"), cmd: os === "win" ? '"C:\\Program Files (x86)\\Steam\\steam.exe"' : "steam -silent", share: 0.06, threads: 40 },
        ],
      };
    case "call":
      return {
        app: "Zoom",
        procs: [{ pid: 38820, name: os === "mac" ? "zoom.us" : os === "win" ? "Zoom.exe" : "zoom", cmd: os === "mac" ? "/Applications/zoom.us.app/Contents/MacOS/zoom.us" : os === "win" ? "C:\\Users\\alex\\AppData\\Roaming\\Zoom\\bin\\Zoom.exe" : "/opt/zoom/zoom", share: 1, threads: 64 }],
      };
    case "download":
      return os === "mac"
        ? { app: "App Store", procs: [{ pid: 36104, name: "appstoreagent", cmd: "/System/Library/PrivateFrameworks/AppStoreDaemon.framework/Support/appstoreagent", share: 1, threads: 14 }] }
        : { app: "Steam", procs: [{ pid: 36104, name: exe("steam"), cmd: os === "win" ? '"C:\\Program Files (x86)\\Steam\\steam.exe"' : "/usr/lib/steam/steam", share: 1, threads: 72 }] };
    case "leak":
      return {
        app: "Node.js",
        procs: [{ pid: 35517, name: exe("node"), cmd: `${exe("node")} --inspect server.js (in ${proj}${os === "win" ? "\\" : "/"}site)`, share: 1, threads: 11 }],
      };
  }
}
const sysThreads = (os: OS) => SYSTEM_DATA[os].threads;

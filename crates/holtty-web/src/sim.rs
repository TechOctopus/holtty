//! Readings that move like a real machine's, in scenarios: an ordinary day, a build, a game, a video call, a
//! big download, an app that leaks memory. Everyday use runs underneath every scenario and the scenario adds
//! its own app's load on top; the sums come out as the [`Snapshot`] a `Sampler` would have read.

use holtty_core::Snapshot;
use holtty_core::snapshot::{
    Cpu, Disk, Fan, Gpu, Host, Memory, MemoryPart, Network, PartKind, Sensor, Temperature,
};
use serde::Serialize;

use crate::profile::{Follows, Profile};

pub const KIB: f64 = 1024.0;
pub const MIB: f64 = KIB * 1024.0;
pub const GIB: f64 = MIB * 1024.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// Browsing, chat, music: short bursts on a quiet machine.
    Everyday,
    /// A compiler on every core, then a long single-threaded link.
    Build,
    /// The GPU flat out, two busy game threads, a steady trickle of network traffic.
    Gaming,
    /// Video in both directions, the encoder on the GPU.
    Call,
    /// A large file arriving as fast as the line allows, filling the disk.
    Download,
    /// An app that leaks memory until the system swaps, then gets closed.
    Leak,
}

impl Scenario {
    pub fn from_index(i: u32) -> Self {
        match i {
            1 => Scenario::Build,
            2 => Scenario::Gaming,
            3 => Scenario::Call,
            4 => Scenario::Download,
            5 => Scenario::Leak,
            _ => Scenario::Everyday,
        }
    }
}

/// Small, fast and seeded (splitmix64): one seed, one demo.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    /// In [0, 1).
    pub fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }

    pub fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }

    /// Centered noise in [-amp, amp].
    pub fn noise(&mut self, amp: f64) -> f64 {
        (self.f() * 2.0 - 1.0) * amp
    }
}

/// What the scenario's own app uses, so the processes lists can name who is busy.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Owned {
    /// Share of all cores, percent.
    pub cpu: f64,
    pub mem: f64,
    pub gpu: f64,
    pub rx: f64,
    pub tx: f64,
    /// A short word for what the app is doing right now ("compiling", "linking", "loading"…).
    pub stage: &'static str,
}

struct Targets {
    cores: Vec<f64>,
    gpu: f64,
    mem: f64,
    vram: f64,
    rx: f64,
    tx: f64,
    stage: &'static str,
}

/// How long the build's phases last, seconds: fetch, compile, link, rest.
const BUILD: [f64; 4] = [6.0, 104.0, 15.0, 25.0];
const GAME_CYCLE: f64 = 180.0;
const GAME_LOADING: f64 = 14.0;
/// The leak grows for `LEAK_GROW` seconds, then the app is closed and the system recovers.
const LEAK_GROW: f64 = 210.0;
const LEAK_CYCLE: f64 = 260.0;

pub struct Sim {
    pub p: Profile,
    rng: Rng,
    scenario: Scenario,
    /// Seconds into the scenario.
    t: f64,
    pub at_ms: u64,
    uptime: f64,

    // Everyday use, underneath every scenario.
    bg_load: f64,
    burst: f64,
    bg_gpu: f64,
    /// Share of the RAM.
    bg_mem: f64,

    // The scenario's own app, eased toward its targets.
    sc_cores: Vec<f64>,
    sc_gpu: f64,
    sc_mem: f64,
    vram_share: f64,
    link_core: usize,
    owned: Owned,

    // Readings.
    cores: Vec<f64>,
    usage: f64,
    gpu: f64,
    mem_used: f64,
    swap_base: f64,
    swap_used: f64,
    compressed_extra: f64,
    temp: f64,
    gpu_temp: f64,
    case_heat: f64,
    core_temps: Vec<f64>,
    load: [f64; 3],
    rx: f64,
    tx: f64,
    rx_total: f64,
    tx_total: f64,

    // What the page changed: closed apps, deleted files, the disk's contents.
    given_back: f64,
    files: f64,
    disk_used: f64,
    pub downloaded: f64,
}

impl Sim {
    pub fn new(p: Profile, scenario: Scenario, seed: u64) -> Self {
        let n = p.threads.max(1);
        let idle = p.heat.idle as f64;
        Sim {
            rng: Rng::new(seed),
            scenario,
            t: 0.0,
            at_ms: 0,
            uptime: 3.0 * 86_400.0 + 4.0 * 3600.0,
            bg_load: 14.0,
            burst: 0.0,
            bg_gpu: 3.0,
            bg_mem: 0.36,
            sc_cores: vec![0.0; n],
            sc_gpu: 0.0,
            sc_mem: 0.0,
            vram_share: 0.2,
            link_core: 0,
            owned: Owned::default(),
            cores: vec![10.0; n],
            usage: 10.0,
            gpu: 3.0,
            mem_used: 0.36 * p.ram,
            swap_base: p.swap * 0.42,
            swap_used: p.swap * 0.42,
            compressed_extra: 0.0,
            temp: idle + 4.0,
            gpu_temp: 42.0,
            case_heat: 0.15,
            core_temps: vec![idle + 4.0; n],
            load: [0.9, 1.1, 1.2].map(|l: f64| l * n as f64 / 8.0),
            rx: 0.0,
            tx: 0.0,
            rx_total: 3.52 * GIB,
            tx_total: 0.92 * GIB,
            given_back: 0.0,
            files: 0.0,
            disk_used: p.disk.total * 0.48,
            downloaded: 0.0,
            p,
        }
    }

    pub fn scenario(&self) -> Scenario {
        self.scenario
    }

    pub fn set_scenario(&mut self, s: Scenario) {
        if s != self.scenario {
            self.scenario = s;
            self.t = 0.0;
        }
    }

    pub fn owned(&self) -> Owned {
        self.owned
    }

    /// An app closed or a file deleted from RAM: that much memory comes back.
    pub fn give_back(&mut self, bytes: f64) {
        self.given_back += bytes.max(0.0);
    }

    /// The files kept in RAM disks (Linux), which the Memory card counts as their own block.
    pub fn set_files(&mut self, bytes: f64) {
        if self.files > 0.0 && bytes < self.files {
            self.give_back(self.files - bytes);
        }
        self.files = bytes.max(0.0);
    }

    /// Space the disk's contents take, before anything this demo downloads.
    pub fn set_disk_used(&mut self, bytes: f64) {
        self.disk_used = bytes.clamp(0.0, self.p.disk.total);
    }

    /// The sensors' readings in the profile's order.
    pub fn sensor_values(&self) -> Vec<f32> {
        let h = self.cpu_heat();
        let gh = self.gpu_heat();
        self.p
            .sensors
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if i == self.lead_sensor() {
                    return self.temp as f32;
                }
                let k = match s.on {
                    Follows::Cpu => h,
                    Follows::Gpu => gh,
                    Follows::Case => self.case_heat,
                };
                // A fixed per-sensor offset, so two sensors on one chip do not read the same.
                let wobble = (crate::hash01(i as u64, self.at_ms / 1000) - 0.5) * 1.2;
                (s.lo as f64 + (s.hi - s.lo) as f64 * k + wobble) as f32
            })
            .collect()
    }

    /// The sensor the card leads with: the first one on the CPU die.
    fn lead_sensor(&self) -> usize {
        self.p
            .sensors
            .iter()
            .position(|s| s.on == Follows::Cpu)
            .unwrap_or(usize::MAX)
    }

    fn cpu_heat(&self) -> f64 {
        let (idle, full) = (self.p.heat.idle as f64, self.p.heat.full as f64);
        ((self.temp - idle) / (full - idle)).clamp(0.0, 1.15)
    }

    fn gpu_heat(&self) -> f64 {
        if self.p.vram.is_some() {
            ((self.gpu_temp - 38.0) / 48.0).clamp(0.0, 1.1)
        } else {
            // Integrated graphics share the die with the CPU.
            (0.55 * self.gpu / 100.0 + 0.45 * self.cpu_heat()).clamp(0.0, 1.1)
        }
    }

    /// How busy the scenario's app wants each core, and what else it uses, `t` seconds in.
    fn targets(&mut self) -> Targets {
        let n = self.sc_cores.len();
        let ram_scale = self.p.ram / (16.0 * GIB);
        let mut t = Targets {
            cores: vec![0.0; n],
            gpu: 0.0,
            mem: 0.0,
            vram: 0.0,
            rx: 0.0,
            tx: 0.0,
            stage: "",
        };
        let r = &mut self.rng;
        match self.scenario {
            Scenario::Everyday => {}
            Scenario::Build => {
                let cycle: f64 = BUILD.iter().sum();
                let c = self.t % cycle;
                if c < BUILD[0] {
                    t.stage = "fetching crates";
                    t.cores[0] = r.range(30.0, 45.0);
                    t.rx = r.range(18.0, 34.0) * MIB;
                    t.tx = r.range(150.0, 260.0) * KIB;
                    t.mem = 0.3 * GIB;
                } else if c < BUILD[0] + BUILD[1] {
                    t.stage = "compiling";
                    for v in &mut t.cores {
                        // Now and then a core waits for a crate it depends on.
                        *v = if r.chance(0.05) {
                            r.range(25.0, 60.0)
                        } else {
                            r.range(86.0, 100.0)
                        };
                    }
                    t.mem = r.range(2.2, 3.8) * GIB * ram_scale;
                    self.link_core = (r.f() * n as f64) as usize % n.max(1);
                } else if c < BUILD[0] + BUILD[1] + BUILD[2] {
                    t.stage = "linking";
                    t.cores[self.link_core] = r.range(97.0, 100.0);
                    for (i, v) in t.cores.iter_mut().enumerate() {
                        if i != self.link_core {
                            *v = r.range(0.0, 6.0);
                        }
                    }
                    t.mem = 1.6 * GIB * ram_scale;
                } else {
                    t.stage = "done";
                }
            }
            Scenario::Gaming => {
                // Playing first, so the scenario opens on the GPU at work; a new level loads at the end.
                let c = self.t % GAME_CYCLE;
                if c >= GAME_CYCLE - GAME_LOADING {
                    // Loading a level: shaders and assets on every core, the GPU waiting.
                    t.stage = "loading";
                    for v in &mut t.cores {
                        *v = r.range(55.0, 90.0);
                    }
                    t.gpu = r.range(15.0, 35.0);
                    t.rx = r.range(0.5, 2.0) * MIB;
                } else {
                    t.stage = "playing";
                    for (i, v) in t.cores.iter_mut().enumerate() {
                        *v = match i {
                            0 => r.range(78.0, 97.0),
                            1 => r.range(55.0, 82.0),
                            _ => r.range(10.0, 30.0),
                        };
                    }
                    // Heavier scenes now and then.
                    let scene = 0.5 + 0.5 * (self.t / 17.0).sin();
                    t.gpu = (r.range(84.0, 96.0) + 4.0 * scene).min(99.0);
                    t.rx = r.range(30.0, 110.0) * KIB;
                    t.tx = r.range(14.0, 45.0) * KIB;
                }
                t.mem = 3.4 * GIB * ram_scale;
                t.vram = 0.62;
            }
            Scenario::Call => {
                t.stage = "in a call";
                for v in &mut t.cores {
                    *v = r.range(9.0, 21.0);
                }
                t.gpu = r.range(14.0, 26.0);
                t.mem = 0.9 * GIB;
                t.vram = 0.06;
                t.rx = r.range(280.0, 620.0) * KIB;
                t.tx = r.range(180.0, 420.0) * KIB;
            }
            Scenario::Download => {
                t.stage = "downloading";
                let net = n.min(3).saturating_sub(1);
                for (i, v) in t.cores.iter_mut().enumerate() {
                    *v = if i == net {
                        r.range(18.0, 32.0)
                    } else {
                        r.range(1.0, 5.0)
                    };
                }
                let wave = 0.78 + 0.22 * (self.t / 23.0).sin();
                t.rx = if r.chance(0.04) {
                    r.range(4.0, 18.0) * MIB
                } else {
                    62.0 * MIB * wave * r.range(0.88, 1.08)
                };
                t.tx = t.rx * r.range(0.01, 0.016);
                t.mem = 0.6 * GIB;
            }
            Scenario::Leak => {
                let c = self.t % LEAK_CYCLE;
                if c < LEAK_GROW {
                    t.stage = "leaking";
                    // From a little to well past the RAM, so the last minute is spent swapping.
                    let end = self.p.ram + 0.6 * self.p.swap - self.bg_mem * self.p.ram;
                    t.mem = 0.4 * GIB + (end - 0.4 * GIB).max(0.0) * (c / LEAK_GROW);
                    t.cores[n / 2] = r.range(96.0, 100.0);
                    let pressure = (self.mem_used / self.p.ram - 0.9).max(0.0) * 10.0;
                    for (i, v) in t.cores.iter_mut().enumerate() {
                        if i != n / 2 {
                            // The kernel reclaiming and compressing pages.
                            *v = pressure * r.range(5.0, 22.0);
                        }
                    }
                } else {
                    t.stage = "closed";
                }
            }
        }
        t
    }

    /// Take the reading at `at_ms`, a second after the last.
    pub fn step(&mut self, at_ms: u64) {
        self.at_ms = at_ms;
        self.t += 1.0;
        self.uptime += 1.0;
        let n = self.cores.len();
        let quiet = self.scenario != Scenario::Everyday;

        // Everyday use.
        if self.burst <= 0.0 && self.rng.chance(if quiet { 0.012 } else { 0.035 }) {
            self.burst = self.rng.range(8.0, 33.0);
        }
        let busy = self.burst > 0.0;
        self.burst -= 1.0;
        let (hi, lo) = if quiet { (26.0, 5.0) } else { (62.0, 14.0) };
        self.bg_load = (self.bg_load
            + ((if busy { hi } else { lo }) - self.bg_load) * 0.2
            + self.rng.noise(4.5))
        .clamp(1.0, 97.0);
        self.bg_gpu = (self.bg_gpu + if busy { 3.0 } else { -2.0 } + self.rng.noise(1.5))
            .clamp(0.0, if quiet { 12.0 } else { 48.0 });
        self.bg_mem = (self.bg_mem + self.rng.noise(0.003) + if busy { 0.002 } else { -0.0015 })
            .clamp(0.3, 0.48);

        // The scenario's app.
        let tg = self.targets();
        for (c, want) in self.sc_cores.iter_mut().zip(&tg.cores) {
            *c += (want - *c) * 0.6;
        }
        self.sc_gpu += (tg.gpu - self.sc_gpu) * 0.45;
        self.sc_mem = if self.scenario == Scenario::Leak && tg.stage == "leaking" {
            tg.mem
        } else {
            self.sc_mem + (tg.mem - self.sc_mem) * 0.25
        };

        // CPU and GPU.
        let mut owned_cpu = 0.0;
        for i in 0..n {
            let bg = self.bg_load * self.rng.range(0.4, 1.6) * if quiet { 0.6 } else { 1.0 };
            let total = (bg + self.sc_cores[i]).clamp(0.0, 100.0);
            owned_cpu += self.sc_cores[i].min(total);
            self.cores[i] = total;
        }
        self.usage = self.cores.iter().sum::<f64>() / n as f64;
        self.gpu = (self.bg_gpu + self.sc_gpu + self.rng.noise(1.0)).clamp(0.0, 100.0);
        let vram_want = (0.18 + self.gpu / 400.0 + tg.vram).min(0.94);
        self.vram_share += (vram_want - self.vram_share) * 0.2;

        // Memory: what is asked for, what fits, and the rest in swap.
        let ram = self.p.ram;
        let demand = (self.bg_mem * ram - self.given_back).max(0.2 * ram) + self.sc_mem.max(0.0);
        let cap = 0.965 * ram;
        let fits = demand.min(cap);
        self.mem_used += (fits - self.mem_used) * if tg.stage == "leaking" { 1.0 } else { 0.5 };
        let overflow = (demand - cap).max(0.0);
        let swap_want = (self.swap_base + overflow).min(self.p.swap * 0.98);
        self.swap_used = if swap_want > self.swap_used {
            self.swap_used + (swap_want - self.swap_used) * 0.35
        } else {
            // Swap empties slowly: pages come back only when something touches them.
            (self.swap_used - self.p.swap * 0.004).max(swap_want)
        };
        let squeeze = ((demand - 0.85 * ram).max(0.0) * 0.45).min(0.2 * ram);
        self.compressed_extra += (squeeze - self.compressed_extra) * 0.15;

        // Heat: the die follows the load within seconds, the rest of the machine within minutes.
        let (idle, full) = (self.p.heat.idle as f64, self.p.heat.full as f64);
        let shared = if self.p.vram.is_none() { 0.45 } else { 0.1 };
        let heat_in = (self.usage / 100.0 * 0.85 + self.gpu / 100.0 * shared).clamp(0.0, 1.1);
        self.temp += (idle + (full - idle) * heat_in - self.temp) * 0.09 + self.rng.noise(0.4);
        self.gpu_temp += (38.0 + self.gpu * 0.48 - self.gpu_temp) * 0.07 + self.rng.noise(0.3);
        let warm = self.cpu_heat().max(self.gpu_heat());
        self.case_heat += (warm - self.case_heat) * 0.012;
        for (ct, c) in self.core_temps.iter_mut().zip(&self.cores) {
            let want = self.temp - 3.0 + c * 0.05 + self.rng.noise(1.5);
            *ct += (want - *ct) * 0.5;
        }
        // Load average: runnable tasks, decayed over 1, 5 and 15 minutes.
        let running = self.usage / 100.0 * n as f64 + overflow / ram * 4.0;
        for (l, mins) in self.load.iter_mut().zip([1.0_f64, 5.0, 15.0]) {
            let k = (-1.0 / (60.0 * mins)).exp();
            *l = *l * k + running * (1.0 - k);
        }

        // Network: everyday bursts plus the scenario's traffic.
        let calm = if quiet { 0.5 } else { 1.0 };
        let bg_rx = if self.rng.chance(0.16) {
            self.rng.range(60.0, 1860.0) * KIB
        } else {
            self.rng.range(0.0, 18.0) * KIB
        } * calm;
        let bg_tx = if self.rng.chance(0.1) {
            self.rng.range(40.0, 540.0) * KIB
        } else {
            self.rng.range(0.0, 12.0) * KIB
        } * calm;
        self.rx = bg_rx + tg.rx;
        self.tx = bg_tx + tg.tx;
        self.rx_total += self.rx;
        self.tx_total += self.tx;

        // A download lands on the disk, until there is little room left.
        if self.scenario == Scenario::Download {
            let room = (self.p.disk.total * 0.95 - self.disk_used - self.downloaded).max(0.0);
            self.downloaded += tg.rx.min(room);
        }

        self.owned = Owned {
            cpu: owned_cpu / n as f64,
            mem: self.sc_mem.max(0.0),
            gpu: self.sc_gpu.max(0.0),
            rx: tg.rx,
            tx: tg.tx,
            stage: tg.stage,
        };
    }

    pub fn snapshot(&self) -> Snapshot {
        let p = &self.p;
        let ram = p.ram;
        let used = self.mem_used;
        let available = ram - used;
        let cached = (0.21 * ram).min(available * 0.7);
        let parts = p
            .mem_segments
            .as_ref()
            .map(|segs| {
                let kernel = ram * if p.vram.is_none() { 0.11 } else { 0.07 };
                let compressed = 0.05 * ram + self.compressed_extra;
                let files = self.files;
                let mut apps = used;
                let mut out: Vec<MemoryPart> = segs
                    .iter()
                    .filter_map(|s| {
                        let (kind, bytes) = match s.kind.as_str() {
                            "kernel" => (PartKind::Kernel, kernel),
                            "compressed" => (PartKind::Compressed, compressed),
                            "files" => (PartKind::Files, files),
                            "apps" => return Some((PartKind::Apps, s.name.clone(), 0.0)),
                            _ => return None,
                        };
                        apps -= bytes;
                        Some((kind, s.name.clone(), bytes))
                    })
                    .map(|(kind, name, bytes)| MemoryPart {
                        kind,
                        name: leak_name(name),
                        bytes: bytes as u64,
                    })
                    .collect();
                for part in &mut out {
                    if part.kind == PartKind::Apps {
                        part.bytes = apps.max(0.0) as u64;
                    }
                }
                out
            })
            .unwrap_or_default();

        let sensor_values = self.sensor_values();
        let mut sensors: Vec<Sensor> = p
            .sensors
            .iter()
            .zip(&sensor_values)
            .map(|(s, &celsius)| Sensor {
                label: s.label.clone(),
                celsius,
            })
            .collect();
        sensors.sort_by(|a, b| b.celsius.total_cmp(&a.celsius));
        let lead = p.sensors.get(self.lead_sensor());
        let h = self.cpu_heat();
        let disk_used = (self.disk_used + self.downloaded).min(p.disk.total);
        let gpu_vram = p.vram.map(|v| (v * self.vram_share) as u64);

        Snapshot {
            at_ms: self.at_ms,
            host: Host {
                name: Some(p.host.clone()),
                os: Some(p.os_name.clone()),
                uptime_secs: self.uptime as u64,
            },
            cpu: Cpu {
                model: p.cpu_model.clone(),
                threads: p.threads,
                physical_cores: p.physical_cores,
                core_split: p.core_split,
                // Turbo under load; Apple Silicon does not report a clock.
                mhz: p.ghz.map_or(0, |g| {
                    (g * 1000.0 * (0.8 + 0.55 * self.usage / 100.0)) as u64
                }),
                usage: self.usage as f32,
                per_core: self.cores.iter().map(|&c| c as f32).collect(),
                load: p.load_average.then_some(self.load),
            },
            memory: Memory {
                total: ram as u64,
                used: used as u64,
                available: available as u64,
                free: (available - cached).max(0.0) as u64,
                cached: Some(cached as u64),
                swap_total: p.swap as u64,
                swap_used: self.swap_used as u64,
                parts,
            },
            gpu: Some(Gpu {
                name: p.gpu.clone(),
                vendor: Some(p.gpu_vendor.clone()),
                usage: Some(self.gpu as f32),
                vram_used: gpu_vram,
                vram_total: p.vram.map(|v| v as u64),
                temperature: p.gpu_temp.then_some(self.gpu_temp as f32),
                sleeping: false,
            }),
            other_gpus: p
                .other_graphics
                .iter()
                .map(|name| Gpu {
                    name: name.clone(),
                    vendor: None,
                    usage: None,
                    vram_used: None,
                    vram_total: None,
                    temperature: None,
                    sleeping: false,
                })
                .collect(),
            temperature: Temperature {
                cpu: lead.map(|_| self.temp as f32),
                cpu_label: lead.map(|s| s.label.clone()),
                hottest: sensors.first().map(|s| s.celsius),
                hottest_label: sensors.first().map(|s| s.label.clone()),
                per_cpu: if p.per_core_temps {
                    self.core_temps.iter().map(|&t| Some(t as f32)).collect()
                } else {
                    Vec::new()
                },
                sensors,
                fans: p
                    .fans
                    .iter()
                    .map(|f| Fan {
                        label: f.label.clone(),
                        rpm: ((f.rpm as f64 * (0.65 + 1.3 * h)) / 10.0).round() as u32 * 10,
                        duty: Some((f.duty as f64 * (0.65 + 1.5 * h)).clamp(0.0, 100.0) as f32),
                    })
                    .collect(),
            },
            disk: Some(Disk {
                mount: p.disk.drive.clone(),
                total: p.disk.total as u64,
                used: disk_used as u64,
                available: (p.disk.total - disk_used) as u64,
            }),
            network: Network {
                interface: Some(p.iface.clone()),
                rx_rate: self.rx,
                tx_rate: self.tx,
                rx_total: self.rx_total as u64,
                tx_total: self.tx_total as u64,
            },
        }
    }
}

/// `MemoryPart` names are `&'static str` (the sampler's are literals). The demo has a handful, made once
/// per profile, so leaking them is bounded; repeated names reuse the first copy.
fn leak_name(name: String) -> &'static str {
    use std::sync::Mutex;
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = names.iter().find(|n| **n == name) {
        return n;
    }
    let n: &'static str = Box::leak(name.into_boxed_str());
    names.push(n);
    n
}

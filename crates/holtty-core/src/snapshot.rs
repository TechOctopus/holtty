//! What one reading of the machine holds. Plain data, so it builds anywhere (the website's demo makes these
//! up in WebAssembly); the `Sampler` fills it from the real machine.

use serde::Serialize;

use crate::format;
use crate::matrix::Segment;
use crate::ramp::category;

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    /// Unix time in milliseconds.
    pub at_ms: u64,
    pub host: Host,
    pub cpu: Cpu,
    pub memory: Memory,
    /// The main GPU (discrete if there is one).
    pub gpu: Option<Gpu>,
    /// Other GPUs, usually integrated graphics.
    pub other_gpus: Vec<Gpu>,
    pub temperature: Temperature,
    pub disk: Option<Disk>,
    pub network: Network,
}

#[derive(Clone, Debug, Serialize)]
pub struct Host {
    pub name: Option<String>,
    pub os: Option<String>,
    pub uptime_secs: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cpu {
    /// Short model name, e.g. "Intel Core i7-7700HQ" or "Apple M3 Pro".
    pub model: String,
    /// Logical CPUs.
    pub threads: usize,
    pub physical_cores: Option<usize>,
    /// Performance and efficiency cores, where the system reports the split (Apple Silicon).
    pub core_split: Option<(usize, usize)>,
    /// Average current frequency.
    pub mhz: u64,
    /// Total usage, 0–100.
    pub usage: f32,
    pub per_core: Vec<f32>,
    /// 1, 5 and 15 minute load average (not on Windows).
    pub load: Option<[f64; 3]>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Memory {
    pub total: u64,
    /// Total minus available.
    pub used: u64,
    pub available: u64,
    pub free: u64,
    /// Page cache that the system gives back when apps need it.
    pub cached: Option<u64>,
    pub swap_total: u64,
    pub swap_used: u64,
    /// What the used memory holds, where the platform can tell.
    pub parts: Vec<MemoryPart>,
}

impl Memory {
    pub fn used_percent(&self) -> f32 {
        format::percent(self.used as f64, self.total as f64).unwrap_or(0.0) as f32
    }

    /// The used memory as blocks for a dot-matrix fill.
    pub fn segments(&self) -> Vec<Segment> {
        self.parts
            .iter()
            .map(|p| Segment {
                name: p.name.to_string(),
                size: p.bytes as f64,
                color: p.kind.color(),
            })
            .collect()
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MemoryPart {
    pub kind: PartKind,
    pub name: &'static str,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PartKind {
    Apps,
    Compressed,
    Files,
    Kernel,
}

impl PartKind {
    pub fn color(self) -> crate::ramp::Rgb {
        match self {
            PartKind::Apps => category::APPS,
            PartKind::Compressed => category::COMPRESSED,
            PartKind::Files => category::FILES,
            PartKind::Kernel => category::KERNEL,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Gpu {
    pub name: String,
    pub vendor: Option<String>,
    /// 0–100; `None` when the platform does not report it.
    pub usage: Option<f32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub temperature: Option<f32>,
    /// A runtime-suspended discrete GPU (Linux laptops): reported idle instead of being woken by a query.
    pub sleeping: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Temperature {
    /// The CPU package or die, °C, where a sensor is known to be it.
    pub cpu: Option<f32>,
    pub cpu_label: Option<String>,
    /// The hottest sensor, °C.
    pub hottest: Option<f32>,
    pub hottest_label: Option<String>,
    /// Per logical CPU, where the platform maps core sensors to CPUs (Intel on Linux).
    pub per_cpu: Vec<Option<f32>>,
    /// Every sensor, hottest first.
    pub sensors: Vec<Sensor>,
    /// Fans with a speed sensor (Linux).
    pub fans: Vec<Fan>,
}

impl Temperature {
    /// What the card leads with and graphs: the CPU, else the hottest sensor.
    pub fn headline(&self) -> Option<f32> {
        self.cpu.or(self.hottest)
    }

    pub fn headline_label(&self) -> Option<&str> {
        match self.cpu {
            Some(_) => self.cpu_label.as_deref(),
            None => self.hottest_label.as_deref(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Fan {
    pub label: String,
    pub rpm: u32,
    /// The PWM duty the fan is driven at, 0–100, where the same chip drives it.
    pub duty: Option<f32>,
}

impl Fan {
    /// Stopped on purpose (driven at 0%), as opposed to a fan that should spin but reads 0 rpm.
    pub fn off(&self) -> bool {
        self.rpm == 0 && self.duty == Some(0.0)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Sensor {
    pub label: String,
    pub celsius: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Disk {
    pub mount: String,
    pub total: u64,
    pub used: u64,
    pub available: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Network {
    /// The busiest physical interface, as a label.
    pub interface: Option<String>,
    /// Bytes per second over physical interfaces (tunnels, bridges and VMs are left out so traffic is not
    /// counted twice).
    pub rx_rate: f64,
    pub tx_rate: f64,
    /// Since boot.
    pub rx_total: u64,
    pub tx_total: u64,
}

//! Reads the machine. Works the same on macOS, Linux and Windows; what a platform cannot report is `None`
//! (or empty), never a guess.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
#[cfg(not(target_os = "linux"))]
use sysinfo::Gpus;
use sysinfo::{
    Components, CpuRefreshKind, DiskRefreshKind, Disks, MemoryRefreshKind, Networks, RefreshKind,
    System,
};

use crate::format;
use crate::matrix::Segment;
use crate::platform;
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

pub struct Sampler {
    sys: System,
    networks: Option<Networks>,
    disks: Option<Disks>,
    components: Option<Components>,
    #[cfg(not(target_os = "linux"))]
    gpus: Option<Gpus>,
    /// The cards in /sys/class/drm, listed again once a minute.
    #[cfg(target_os = "linux")]
    drm: Option<Vec<platform::DrmGpu>>,
    soc_gpu: platform::SocGpu,
    thermal: platform::Thermal,
    #[cfg(all(feature = "nvidia", any(target_os = "linux", target_os = "windows")))]
    /// Loaded on first use; `Some(None)` once loading failed, so it is not retried every second.
    nvml: Option<Option<crate::nvml::Nvml>>,
    /// Static host/CPU facts read once at startup instead of re-reading /etc/os-release and /proc/cpuinfo every second.
    host_name: Option<String>,
    os_version: Option<String>,
    physical_cores: Option<usize>,
    core_split: Option<(usize, usize)>,
    home: PathBuf,
    last: Option<Instant>,
    count: u64,
}

impl Sampler {
    pub fn new() -> Result<Self, sysinfo::Error> {
        // The first CPU and network readings come first: the next sample measures from them.
        let sys = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::nothing().with_usage().with_frequency())
                .with_memory(MemoryRefreshKind::everything()),
        )?;
        let networks = Networks::new_with_refreshed_list().ok();
        let last = Some(Instant::now());
        Ok(Sampler {
            sys,
            networks,
            disks: Disks::new_with_refreshed_list_specifics(
                DiskRefreshKind::nothing().with_storage(),
            )
            .ok(),
            components: Components::new_with_refreshed_list().ok(),
            // Listed on the first sample, so a sleeping GPU is not woken here.
            #[cfg(not(target_os = "linux"))]
            gpus: Gpus::new().ok(),
            #[cfg(target_os = "linux")]
            drm: None,
            soc_gpu: platform::SocGpu::new(),
            thermal: platform::Thermal::new(),
            #[cfg(all(feature = "nvidia", any(target_os = "linux", target_os = "windows")))]
            nvml: None,
            host_name: System::host_name().ok(),
            os_version: System::long_os_version().ok(),
            physical_cores: System::physical_core_count().ok(),
            core_split: platform::core_split(),
            home: std::env::home_dir().unwrap_or_else(|| Path::new("/").to_path_buf()),
            last,
            count: 0,
        })
    }

    /// CPU usage is a difference between two readings; call this once before the first [`Self::sample`]
    /// when there is no time to wait for the next tick (one-shot output). The GPUs are looked up meanwhile,
    /// so loading their drivers costs no extra time.
    pub fn warm_up(&mut self) {
        let wait = sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(250));
        let since = self.last.unwrap_or_else(Instant::now);
        self.gpus();
        std::thread::sleep(wait.saturating_sub(since.elapsed()));
    }

    pub fn sample(&mut self) -> Snapshot {
        let now = Instant::now();
        let elapsed = self
            .last
            .map_or(1.0, |l| now.duration_since(l).as_secs_f64())
            .max(0.05);
        self.last = Some(now);
        self.count += 1;

        self.sys
            .refresh_cpu_specifics(CpuRefreshKind::nothing().with_usage().with_frequency());
        self.sys.refresh_memory();

        let cpu = self.cpu();
        let memory = self.memory();
        let chip = self.thermal.read();
        let (mut gpu, other_gpus) = self.gpus();
        if let Some(g) = gpu.as_mut()
            && g.temperature.is_none()
        {
            g.temperature = chip.gpu;
        }
        let temperature = self.temperature(cpu.threads, chip);
        let disk = self.disk();
        let network = self.network(elapsed);

        Snapshot {
            at_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            host: Host {
                name: self.host_name.clone(),
                os: self.os_version.clone(),
                uptime_secs: System::uptime().unwrap_or(0),
            },
            cpu,
            memory,
            gpu,
            other_gpus,
            temperature,
            disk,
            network,
        }
    }

    fn cpu(&self) -> Cpu {
        let cpus = self.sys.cpus();
        let mhz = if cpus.is_empty() {
            0
        } else {
            cpus.iter().map(|c| c.frequency()).sum::<u64>() / cpus.len() as u64
        };
        Cpu {
            model: cpus
                .first()
                .map(|c| format::cpu_model(c.brand()))
                .unwrap_or_default(),
            threads: cpus.len(),
            physical_cores: self.physical_cores,
            core_split: self.core_split,
            mhz,
            usage: self.sys.global_cpu_usage(),
            per_core: cpus.iter().map(|c| c.usage()).collect(),
            load: if cfg!(windows) {
                None
            } else {
                System::load_average()
                    .ok()
                    .map(|l| [l.one, l.five, l.fifteen])
            },
        }
    }

    fn memory(&self) -> Memory {
        let total = self.sys.total_memory();
        let available = self.sys.available_memory().min(total);
        let used = total - available;
        let platform::MemoryExtra { cached, parts } = platform::memory_extra(used);
        Memory {
            total,
            used,
            available,
            free: self.sys.free_memory(),
            cached,
            swap_total: self.sys.total_swap(),
            swap_used: self.sys.used_swap(),
            parts,
        }
    }

    fn gpus(&mut self) -> (Option<Gpu>, Vec<Gpu>) {
        // Querying a runtime-suspended NVIDIA GPU wakes it (and drains a laptop battery); report it asleep.
        if platform::nvidia_sleeping() {
            return (
                Some(Gpu {
                    name: "NVIDIA GPU".into(),
                    vendor: Some("NVIDIA".into()),
                    usage: Some(0.0),
                    vram_used: None,
                    vram_total: None,
                    temperature: None,
                    sleeping: true,
                }),
                Vec::new(),
            );
        }
        let mut list = self.gpu_list();
        // A GPU sysinfo does not list (the Raspberry Pi's).
        if list.is_empty() {
            list.extend(self.soc_gpu.read());
        }
        // Discrete first: the one with its own memory, else the first.
        list.sort_by_key(|g| std::cmp::Reverse(g.vram_total.unwrap_or(0)));
        let mut list = list.into_iter();
        let main = list.next();
        (main, list.collect())
    }

    /// On Linux the cards come from sysfs and NVIDIA's from its driver (NVML). sysinfo's own listing would
    /// describe Intel and other GPUs through a Vulkan instance, which loads every installed Vulkan driver
    /// (about 120 MB and 0.15 s of CPU) to learn a name and a memory figure that is only the caller's own use.
    #[cfg(target_os = "linux")]
    fn gpu_list(&mut self) -> Vec<Gpu> {
        if self.drm.is_none() || (self.count > 0 && self.count.is_multiple_of(60)) {
            self.drm = Some(platform::drm_gpus());
        }
        #[cfg(feature = "nvidia")]
        let nvml = self
            .nvml
            .get_or_insert_with(|| {
                self.drm
                    .iter()
                    .flatten()
                    .any(|g| g.vendor_id == platform::VENDOR_NVIDIA)
                    .then(crate::nvml::Nvml::init)
                    .flatten()
            })
            .as_ref();
        #[cfg(feature = "nvidia")]
        let has_nvml = nvml.is_some();
        #[cfg(not(feature = "nvidia"))]
        let has_nvml = false;

        let mut list = Vec::new();
        for card in self.drm.iter().flatten() {
            let vendor = card.vendor.clone();
            // Without the PCI ID database (minimal systems, containers) only the maker is known.
            let name = match &card.model {
                Some(model) => short_gpu_name(model, vendor.as_deref()),
                None => match card.vendor_id {
                    platform::VENDOR_NVIDIA => "NVIDIA GPU",
                    platform::VENDOR_AMD => "AMD GPU",
                    0x8086 => "Intel graphics",
                    _ => "GPU",
                }
                .to_string(),
            };
            let mut gpu = Gpu {
                name,
                vendor,
                usage: None,
                vram_used: None,
                vram_total: None,
                temperature: None,
                sleeping: false,
            };
            match card.vendor_id {
                // Listed from NVML below, when it loads.
                platform::VENDOR_NVIDIA if has_nvml => continue,
                platform::VENDOR_AMD => {
                    (gpu.usage, gpu.vram_used, gpu.vram_total, gpu.temperature) =
                        platform::amd_usage(&card.device);
                }
                _ => {}
            }
            list.push(gpu);
        }
        #[cfg(feature = "nvidia")]
        if let Some(nvml) = nvml {
            for i in 0..nvml.device_count().unwrap_or(0) {
                let Some(d) = nvml.device_by_index(i) else {
                    continue;
                };
                let vendor = Some("NVIDIA Corporation".to_string());
                let memory = d.memory_info();
                list.push(Gpu {
                    name: short_gpu_name(
                        &d.name().unwrap_or_else(|| "GPU".into()),
                        vendor.as_deref(),
                    ),
                    vendor,
                    usage: d.utilization_rates().map(|u| u.gpu as f32),
                    vram_used: memory.as_ref().map(|m| m.used),
                    vram_total: memory.as_ref().map(|m| m.total),
                    temperature: d.temperature().map(|t| t as f32),
                    sleeping: false,
                });
            }
        }
        // Without figures to tell them apart, NVIDIA's is the discrete one.
        list.sort_by_key(|g| !g.vendor.as_deref().is_some_and(|v| v.contains("NVIDIA")));
        list
    }

    #[cfg(not(target_os = "linux"))]
    fn gpu_list(&mut self) -> Vec<Gpu> {
        let Some(gpus) = self.gpus.as_mut() else {
            return Vec::new();
        };
        gpus.refresh(true);
        let mut list: Vec<Gpu> = gpus
            .iter()
            .map(|g| Gpu {
                name: short_gpu_name(g.model().unwrap_or("GPU"), g.vendor()),
                vendor: g.vendor().map(str::to_owned),
                usage: g.usage(),
                vram_used: g.used_memory(),
                vram_total: g.total_memory(),
                temperature: None,
                sleeping: false,
            })
            .collect();
        list.sort_by_key(|g| std::cmp::Reverse(g.vram_total.unwrap_or(0)));
        #[cfg(all(feature = "nvidia", target_os = "windows"))]
        if let Some(main) = list
            .first_mut()
            .filter(|g| g.vendor.as_deref().is_some_and(|v| v.contains("NVIDIA")))
            && let Some(nvml) = self.nvml.get_or_insert_with(crate::nvml::Nvml::init)
        {
            main.temperature = nvml
                .device_by_index(0)
                .and_then(|d| d.temperature())
                .map(|t| t as f32);
        }
        list
    }

    fn temperature(&mut self, threads: usize, chip: platform::Chip) -> Temperature {
        let mut sensors: Vec<Sensor> = [("CPU", chip.cpu), ("GPU", chip.gpu)]
            .into_iter()
            .filter_map(|(label, t)| {
                t.map(|celsius| Sensor {
                    label: label.into(),
                    celsius,
                })
            })
            .collect();
        if let Some(components) = self.components.as_mut() {
            // New sensors rarely appear; relist once a minute-ish.
            components.refresh(self.count.is_multiple_of(60));
            for c in components.iter() {
                // Apple Silicon's "PMU tcal" is a calibration constant (51.85 °C), not a temperature.
                if c.label().ends_with("tcal") {
                    continue;
                }
                if let Some(t) = c.temperature().filter(|t| *t > 0.0 && *t < 130.0) {
                    sensors.push(Sensor {
                        label: c.label().to_string(),
                        celsius: t,
                    });
                }
            }
        }
        sensors.sort_by(|a, b| b.celsius.total_cmp(&a.celsius));
        sensors.dedup_by(|a, b| a.label == b.label);
        let hottest = sensors.first().map(|s| s.celsius);
        let hottest_label = sensors.first().map(|s| s.label.clone());
        // Hottest first, so of equally good CPU sensors the hottest wins.
        let cpu = sensors
            .iter()
            .filter_map(|s| cpu_sensor_rank(&s.label).map(|rank| (rank, s)))
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, s)| s.clone());
        let per_cpu = platform::per_cpu_temperatures(threads);
        Temperature {
            cpu: cpu.as_ref().map(|s| s.celsius),
            cpu_label: cpu.map(|s| s.label),
            hottest,
            hottest_label,
            per_cpu,
            sensors,
            fans: platform::fans(),
        }
    }

    fn disk(&mut self) -> Option<Disk> {
        let disks = self.disks.as_mut()?;
        // The list (mounts) every 30 samples; the space on every sample.
        disks.refresh_specifics(
            self.count.is_multiple_of(30),
            DiskRefreshKind::nothing().with_storage(),
        );
        let home = &self.home;
        // The volume holding the user's files: on macOS the Data volume, on Windows the system drive.
        let disk = disks
            .iter()
            .filter(|d| d.total_space() > 0 && home.starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len())
            .or_else(|| disks.iter().max_by_key(|d| d.total_space()))?;
        let total = disk.total_space();
        let available = disk.available_space().min(total);
        Some(Disk {
            mount: disk.mount_point().display().to_string(),
            total,
            used: total - available,
            available,
        })
    }

    fn network(&mut self, elapsed: f64) -> Network {
        let Some(networks) = self.networks.as_mut() else {
            return Network::default();
        };
        networks.refresh(self.count.is_multiple_of(30));
        let mut out = Network::default();
        let mut busiest = (0u64, None);
        for (name, data) in networks.iter() {
            let name = name.to_string_lossy();
            if !platform::is_physical_interface(&name, data) {
                continue;
            }
            out.rx_rate += data.received() as f64 / elapsed;
            out.tx_rate += data.transmitted() as f64 / elapsed;
            out.rx_total += data.total_received();
            out.tx_total += data.total_transmitted();
            let traffic = data.total_received() + data.total_transmitted();
            if traffic >= busiest.0 {
                busiest = (traffic, Some(name.into_owned()));
            }
        }
        out.interface = busiest.1;
        out
    }
}

/// How surely a sensor is the CPU package or die, best first; `None` for other sensors (chipset, NVMe, Wi-Fi,
/// the Raspberry Pi 5's RP1 I/O chip), which can run hotter than the CPU but are not what the card leads with.
fn cpu_sensor_rank(label: &str) -> Option<u8> {
    let l = label.to_ascii_lowercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| l.starts_with(p));
    if l == "cpu" {
        // The Mac's SMC reading.
        Some(0)
    } else if starts(&["coretemp package", "k10temp tdie", "zenpower tdie"]) {
        Some(1)
    } else if starts(&["k10temp tctl", "zenpower tctl"]) {
        Some(2)
    } else if starts(&["cpu_thermal", "cpu-thermal", "soc_thermal", "soc-thermal"]) {
        // Arm boards, the Raspberry Pi among them: the SoC sensor.
        Some(3)
    } else if l.starts_with("coretemp core") {
        Some(4)
    } else {
        None
    }
}

/// "NVIDIA Corporation GP107M [GeForce GTX 1050 Mobile]" → "GeForce GTX 1050 Mobile".
fn short_gpu_name(model: &str, vendor: Option<&str>) -> String {
    let inner = match (model.find('['), model.rfind(']')) {
        (Some(a), Some(b)) if b > a => &model[a + 1..b],
        _ => model,
    };
    let mut name = inner.trim().to_string();
    if let Some(v) = vendor {
        let first = v.split_whitespace().next().unwrap_or(v);
        if let Some(rest) = name.strip_prefix(first) {
            name = rest.trim().to_string();
        }
    }
    if name.is_empty() {
        model.to_string()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_gpu_names() {
        assert_eq!(
            short_gpu_name(
                "GP107M [GeForce GTX 1050 Mobile]",
                Some("NVIDIA Corporation")
            ),
            "GeForce GTX 1050 Mobile"
        );
        assert_eq!(short_gpu_name("Apple M3 Pro", Some("Apple")), "M3 Pro");
        assert_eq!(
            short_gpu_name("NVIDIA GeForce RTX 4070", Some("NVIDIA")),
            "GeForce RTX 4070"
        );
    }

    #[test]
    fn picks_the_cpu_sensor() {
        for (label, rank) in [
            ("CPU", Some(0)),
            ("coretemp Package id 0", Some(1)),
            ("k10temp Tctl", Some(2)),
            ("cpu_thermal temp1", Some(3)),
            ("coretemp Core 2", Some(4)),
            ("rp1_adc temp1", None),
            ("nvme Composite", None),
            ("GPU", None),
        ] {
            assert_eq!(cpu_sensor_rank(label), rank, "{label}");
        }
    }

    #[test]
    fn samples_this_machine() {
        let mut s = Sampler::new().expect("sampler");
        s.warm_up();
        let snap = s.sample();
        assert!(snap.cpu.threads > 0);
        assert_eq!(snap.cpu.per_core.len(), snap.cpu.threads);
        assert!(snap.memory.total > 0 && snap.memory.used <= snap.memory.total);
        assert!((0.0..=100.0).contains(&snap.cpu.usage));
        let json = serde_json::to_string(&snap).unwrap();
        assert!(json.contains("\"cpu\""));
    }
}

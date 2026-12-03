use std::fs;
use std::path::{Path, PathBuf};

use super::MemoryExtra;
use crate::sampler::{Fan, Gpu, MemoryPart, PartKind};

fn meminfo() -> Vec<(String, u64)> {
    fs::read_to_string("/proc/meminfo")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (key, rest) = line.split_once(':')?;
            let kib: u64 = rest.split_whitespace().next()?.parse().ok()?;
            Some((key.to_string(), kib * 1024))
        })
        .collect()
}

/// Cached is the page cache plus reclaimable slab. The used memory splits into apps' private memory
/// (`AnonPages`), files held in RAM (`Shmem`: tmpfs such as /tmp and /dev/shm) and the kernel (the rest).
pub fn memory_extra(used: u64) -> MemoryExtra {
    let info = meminfo();
    let get = |k: &str| info.iter().find(|(key, _)| key == k).map(|(_, v)| *v);
    let cached = match (get("Cached"), get("SReclaimable")) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    };
    let mut parts = Vec::new();
    if let (Some(anon), Some(shmem)) = (get("AnonPages"), get("Shmem")) {
        let apps = anon.min(used);
        let files = shmem.min(used - apps);
        parts.push(MemoryPart {
            kind: PartKind::Apps,
            name: "Apps",
            bytes: apps,
        });
        parts.push(MemoryPart {
            kind: PartKind::Files,
            name: "Files in RAM",
            bytes: files,
        });
        parts.push(MemoryPart {
            kind: PartKind::Kernel,
            name: "Kernel",
            bytes: used - apps - files,
        });
    }
    MemoryExtra { cached, parts }
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// Per-core temperatures from coretemp (Intel), mapped to logical CPUs through their physical core id.
/// Empty elsewhere (AMD's k10temp reports one die temperature, shown with the other sensors).
pub fn per_cpu_temperatures(threads: usize) -> Vec<Option<f32>> {
    let Ok(dirs) = fs::read_dir("/sys/class/hwmon") else {
        return Vec::new();
    };
    let Some(dir) = dirs
        .flatten()
        .map(|d| d.path())
        .find(|p| read(p.join("name")).as_deref() == Some("coretemp"))
    else {
        return Vec::new();
    };
    let mut by_core = std::collections::HashMap::new();
    for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some(n) = file
            .strip_prefix("temp")
            .and_then(|s| s.strip_suffix("_label"))
        else {
            continue;
        };
        let Some(core) = read(entry.path())
            .and_then(|l| l.strip_prefix("Core ").and_then(|c| c.parse::<u32>().ok()))
        else {
            continue;
        };
        if let Some(milli) =
            read(dir.join(format!("temp{n}_input"))).and_then(|v| v.parse::<f32>().ok())
        {
            by_core.insert(core, milli / 1000.0);
        }
    }
    if by_core.is_empty() {
        return Vec::new();
    }
    (0..threads)
        .map(|cpu| {
            read(format!("/sys/devices/system/cpu/cpu{cpu}/topology/core_id"))
                .and_then(|id| id.parse::<u32>().ok())
                .and_then(|id| by_core.get(&id).copied())
        })
        .collect()
}

/// Every fan with a speed sensor in hwmon (`fanN_input`, rpm), with the PWM duty (`pwmN`, 0–255) when the
/// same chip drives it. The Raspberry Pi 5's fan header is `pwmfan`.
pub fn fans() -> Vec<Fan> {
    let Ok(dirs) = fs::read_dir("/sys/class/hwmon") else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = dirs.flatten().map(|d| d.path()).collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        let chip = read(dir.join("name")).unwrap_or_default();
        let mut inputs: Vec<u32> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                e.file_name()
                    .to_str()?
                    .strip_prefix("fan")?
                    .strip_suffix("_input")?
                    .parse()
                    .ok()
            })
            .collect();
        inputs.sort_unstable();
        for n in inputs {
            let Some(rpm) = read(dir.join(format!("fan{n}_input"))).and_then(|v| v.parse().ok())
            else {
                continue;
            };
            let label =
                read(dir.join(format!("fan{n}_label"))).unwrap_or_else(|| match chip.as_str() {
                    "pwmfan" | "pwm-fan" | "cooling_fan" => "Fan".into(),
                    _ => format!("{chip} fan{n}"),
                });
            let duty = read(dir.join(format!("pwm{n}")))
                .and_then(|v| v.parse::<f32>().ok())
                .map(|pwm| (pwm / 255.0 * 100.0).clamp(0.0, 100.0));
            out.push(Fan { label, rpm, duty });
        }
    }
    out
}

/// The Raspberry Pi's V3D GPU (Pi 4 and 5), which sysinfo does not list. The Raspberry Pi kernel reports how
/// long each job queue (binning, rendering, texture formatting, compute) has been busy in `gpu_stats`, which
/// needs no root. The load is the busiest queue's share of the time since the last read; the queues run in
/// parallel, so adding them up would pass 100%.
pub struct V3d {
    stats: PathBuf,
    name: &'static str,
    last: Option<GpuStats>,
}

/// `gpu_stats` at one moment: the kernel clock and each queue's busy time, in nanoseconds.
#[derive(Debug, PartialEq)]
struct GpuStats {
    timestamp: u64,
    runtimes: Vec<(String, u64)>,
}

impl GpuStats {
    /// Lines of "queue timestamp jobs runtime" under a header.
    fn parse(text: &str) -> Option<Self> {
        let mut timestamp = None;
        let mut runtimes = Vec::new();
        for line in text.lines().skip(1) {
            let mut f = line.split_whitespace();
            let (Some(queue), Some(ts), Some(_jobs), Some(rt)) =
                (f.next(), f.next(), f.next(), f.next())
            else {
                continue;
            };
            let (Ok(ts), Ok(rt)) = (ts.parse::<u64>(), rt.parse::<u64>()) else {
                continue;
            };
            timestamp = Some(timestamp.map_or(ts, |t: u64| t.max(ts)));
            runtimes.push((queue.to_string(), rt));
        }
        Some(GpuStats {
            timestamp: timestamp?,
            runtimes,
        })
    }

    /// The busiest queue's share of the time since `earlier`, 0–100.
    fn busy_since(&self, earlier: &GpuStats) -> Option<f32> {
        let span = self
            .timestamp
            .checked_sub(earlier.timestamp)
            .filter(|s| *s > 0)?;
        self.runtimes
            .iter()
            .filter_map(|(queue, rt)| {
                let (_, before) = earlier.runtimes.iter().find(|(q, _)| q == queue)?;
                Some(rt.saturating_sub(*before) as f64 / span as f64 * 100.0)
            })
            .reduce(f64::max)
            .map(|p| p.clamp(0.0, 100.0) as f32)
    }
}

impl V3d {
    pub fn open() -> Option<Self> {
        let cards = fs::read_dir("/sys/class/drm").ok()?;
        let device = cards
            .flatten()
            .map(|c| c.path().join("device"))
            .find(|d| d.join("gpu_stats").is_file())?;
        let compatible = fs::read(device.join("of_node/compatible")).unwrap_or_default();
        let compatible = String::from_utf8_lossy(&compatible);
        let name = if compatible.contains("2712") {
            "VideoCore VII"
        } else if compatible.contains("2711") {
            "VideoCore VI"
        } else {
            "V3D"
        };
        let stats = device.join("gpu_stats");
        // The first reading is the baseline for the next one.
        let last = fs::read_to_string(&stats)
            .ok()
            .and_then(|t| GpuStats::parse(&t));
        Some(V3d { stats, name, last })
    }

    pub fn read(&mut self) -> Gpu {
        let now = fs::read_to_string(&self.stats)
            .ok()
            .and_then(|t| GpuStats::parse(&t));
        let usage = match (&now, &self.last) {
            (Some(now), Some(last)) => now.busy_since(last),
            _ => None,
        };
        if now.is_some() {
            self.last = now;
        }
        Gpu {
            name: self.name.into(),
            vendor: Some("Broadcom".into()),
            usage,
            vram_used: None,
            vram_total: None,
            temperature: None,
            sleeping: false,
        }
    }
}

/// A discrete NVIDIA GPU in runtime suspend (Optimus laptops).
pub fn nvidia_sleeping() -> bool {
    let Ok(devices) = fs::read_dir("/sys/bus/pci/devices") else {
        return false;
    };
    devices.flatten().map(|d| d.path()).any(|dev| {
        read(dev.join("vendor")).as_deref() == Some("0x10de")
            && read(dev.join("class")).is_some_and(|c| c.starts_with("0x03"))
            && read(dev.join("power/runtime_status")).as_deref() == Some("suspended")
    })
}

/// Physical adapters are backed by a device; tunnels, bridges, Docker veths and Tailscale are not.
pub fn is_physical_interface(name: &str, _data: &sysinfo::NetworkData) -> bool {
    Path::new("/sys/class/net")
        .join(name)
        .join("device")
        .exists()
}

/// Performance and efficiency core counts, where the system reports them (Apple Silicon).
pub fn core_split() -> Option<(usize, usize)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_v3d_load() {
        let before = GpuStats::parse(
            "queue\ttimestamp\tjobs\truntime\n\
             bin\t1000000000\t10\t100000000\n\
             render\t1000000000\t10\t200000000\n\
             csd\t1000000000\t0\t0\n",
        )
        .unwrap();
        assert_eq!(before.timestamp, 1_000_000_000);
        assert_eq!(before.runtimes.len(), 3);
        // One second later: binning busy 10% of it, rendering 25%.
        let after = GpuStats::parse(
            "queue\ttimestamp\tjobs\truntime\n\
             bin\t2000000000\t20\t200000000\n\
             render\t2000000000\t20\t450000000\n\
             csd\t2000000000\t0\t0\n",
        )
        .unwrap();
        assert_eq!(after.busy_since(&before), Some(25.0));
        assert_eq!(before.busy_since(&after), None);
        assert_eq!(GpuStats::parse("queue\ttimestamp\tjobs\truntime\n"), None);
    }
}

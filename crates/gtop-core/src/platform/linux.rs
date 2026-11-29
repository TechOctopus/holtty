use std::fs;
use std::path::Path;

use super::MemoryExtra;
use crate::sampler::{MemoryPart, PartKind};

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

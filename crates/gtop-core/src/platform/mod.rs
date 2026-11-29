//! The few readings sysinfo does not cover, per platform. Each module offers the same functions.

use crate::sampler::MemoryPart;

pub struct MemoryExtra {
    pub cached: Option<u64>,
    pub parts: Vec<MemoryPart>,
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod other {
    use super::MemoryExtra;
    pub fn memory_extra(_used: u64) -> MemoryExtra {
        MemoryExtra {
            cached: None,
            parts: Vec::new(),
        }
    }
    pub fn per_cpu_temperatures(_threads: usize) -> Vec<Option<f32>> {
        Vec::new()
    }
    pub fn nvidia_sleeping() -> bool {
        false
    }
    pub fn is_physical_interface(name: &str, _data: &sysinfo::NetworkData) -> bool {
        !name.starts_with("lo")
    }
}
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub use other::*;

/// Interface names that are never physical adapters, on any platform.
#[allow(dead_code)]
pub(crate) fn is_virtual_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    const VIRTUAL: [&str; 24] = [
        "loopback",
        "vethernet",
        "virtual",
        "vmware",
        "virtualbox",
        "hyper-v",
        "isatap",
        "teredo",
        "tailscale",
        "wireguard",
        "zerotier",
        "npcap",
        "wan miniport",
        "pseudo",
        "tunnel",
        "tap-",
        "docker",
        "vpn",
        "-wfp",
        "-qos",
        "filter",
        "bluetooth",
        "6to4",
        "kernel debug",
    ];
    VIRTUAL.iter().any(|v| n.contains(v))
}

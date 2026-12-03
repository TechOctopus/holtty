//! The few readings sysinfo does not cover, per platform. Each module offers the same functions.

use crate::sampler::{Gpu, MemoryPart};

pub struct MemoryExtra {
    pub cached: Option<u64>,
    pub parts: Vec<MemoryPart>,
}

/// CPU and GPU temperatures from a source sysinfo does not read (the SMC on Macs).
#[derive(Clone, Copy, Debug, Default)]
pub struct Chip {
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
}

#[cfg(target_os = "macos")]
mod smc;

/// Opens the sensor source on first use and keeps it open.
pub struct Thermal {
    #[cfg(target_os = "macos")]
    smc: Option<Option<smc::Smc>>,
}

impl Thermal {
    pub fn new() -> Self {
        Thermal {
            #[cfg(target_os = "macos")]
            smc: None,
        }
    }

    pub fn read(&mut self) -> Chip {
        #[cfg(target_os = "macos")]
        if let Some(smc) = self.smc.get_or_insert_with(smc::Smc::open) {
            return smc.read_chip();
        }
        Chip::default()
    }
}

/// A GPU sysinfo does not list, read from the kernel: the Raspberry Pi's V3D on Linux.
pub struct SocGpu {
    #[cfg(target_os = "linux")]
    v3d: Option<linux::V3d>,
}

impl SocGpu {
    pub fn new() -> Self {
        SocGpu {
            #[cfg(target_os = "linux")]
            v3d: linux::V3d::open(),
        }
    }

    pub fn read(&mut self) -> Option<Gpu> {
        #[cfg(target_os = "linux")]
        if let Some(v3d) = self.v3d.as_mut() {
            return Some(v3d.read());
        }
        None
    }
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
    pub fn fans() -> Vec<crate::sampler::Fan> {
        Vec::new()
    }
    pub fn nvidia_sleeping() -> bool {
        false
    }
    pub fn core_split() -> Option<(usize, usize)> {
        None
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

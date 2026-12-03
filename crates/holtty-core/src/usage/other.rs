//! Windows and other systems: no source that says which process uses the network; GPU use comes from NVML
//! alone (in the parent module), where there is an NVIDIA GPU.

use super::{GpuUse, Moved};

pub const NET_ABOUT: &str = "This system does not tell holtty which process uses the network.";
pub const GPU_ABOUT: &str = if cfg!(feature = "nvidia") && cfg!(target_os = "windows") {
    "Each process's share of the NVIDIA GPU, from its driver. Other GPUs do not say which process uses them."
} else {
    "This system does not tell holtty which process uses the GPU."
};

pub struct NetSource;

impl NetSource {
    pub fn open() -> Option<Self> {
        None
    }

    pub fn moved(&mut self) -> Option<Moved> {
        None
    }
}

pub struct GpuSource;

impl GpuSource {
    pub fn open() -> Self {
        GpuSource
    }

    pub fn read(&mut self, _nvidia: bool) -> Option<Vec<GpuUse>> {
        None
    }
}

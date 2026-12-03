use super::MemoryExtra;

/// Cached is the system file cache from `GetPerformanceInfo`. Windows has no cheap breakdown of used memory
/// by kind, so the fill uses the plain memory ramp.
pub fn memory_extra(_used: u64) -> MemoryExtra {
    use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    let mut info: PERFORMANCE_INFORMATION = unsafe { std::mem::zeroed() };
    info.cb = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
    let ok = unsafe { GetPerformanceInfo(&mut info, info.cb) } != 0;
    let cached = ok.then(|| (info.SystemCache as u64) * (info.PageSize as u64));
    MemoryExtra {
        cached,
        parts: Vec::new(),
    }
}

pub fn per_cpu_temperatures(_threads: usize) -> Vec<Option<f32>> {
    Vec::new()
}

/// Fan speeds are Linux-only for now.
pub fn fans() -> Vec<crate::sampler::Fan> {
    Vec::new()
}

pub fn nvidia_sleeping() -> bool {
    false
}

/// Windows lists filter drivers, Hyper-V switches and VPN adapters next to the real ones; keep adapters with
/// a hardware address and a name that is not one of those.
pub fn is_physical_interface(name: &str, data: &sysinfo::NetworkData) -> bool {
    !super::is_virtual_name(name) && !data.mac_address().is_unspecified()
}

/// Performance and efficiency core counts, where the system reports them (Apple Silicon).
pub fn core_split() -> Option<(usize, usize)> {
    None
}

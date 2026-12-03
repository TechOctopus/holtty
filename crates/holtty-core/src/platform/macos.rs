use super::MemoryExtra;
use crate::sampler::{MemoryPart, PartKind};

/// Activity Monitor's split: app memory (anonymous pages that are not purgeable), wired (kernel) and
/// compressed. Cached is file-backed pages plus purgeable memory, which macOS frees under pressure.
#[allow(deprecated)] // libc points to the mach2 crate for these, but they are stable system calls.
pub fn memory_extra(used: u64) -> MemoryExtra {
    let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let ok = unsafe {
        libc::host_statistics64(
            libc::mach_host_self(),
            libc::HOST_VM_INFO64,
            (&mut stats as *mut libc::vm_statistics64).cast(),
            &mut count,
        )
    } == libc::KERN_SUCCESS;
    if !ok {
        return MemoryExtra {
            cached: None,
            parts: Vec::new(),
        };
    }
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
    let pages = |n: u64| n * page;
    let apps =
        pages((stats.internal_page_count as u64).saturating_sub(stats.purgeable_count as u64));
    let wired = pages(stats.wire_count as u64);
    let compressed = pages(stats.compressor_page_count as u64);
    let cached = pages(stats.external_page_count as u64 + stats.purgeable_count as u64);
    // Scale to the used total so the blocks add up to what the card shows.
    let sum = (apps + wired + compressed).max(1);
    let scale = |v: u64| (v as u128 * used as u128 / sum as u128) as u64;
    MemoryExtra {
        cached: Some(cached),
        parts: vec![
            MemoryPart {
                kind: PartKind::Apps,
                name: "App memory",
                bytes: scale(apps),
            },
            MemoryPart {
                kind: PartKind::Kernel,
                name: "Wired",
                bytes: scale(wired),
            },
            MemoryPart {
                kind: PartKind::Compressed,
                name: "Compressed",
                bytes: scale(compressed),
            },
        ],
    }
}

/// macOS has no per-core temperature sensors that map to CPUs; the hottest sensors are listed instead.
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

/// Wi-Fi and Ethernet are `en*`; `utun` (VPNs), `awdl`/`llw` (AirDrop), `bridge`, `anpi` and `lo` are not.
pub fn is_physical_interface(name: &str, _data: &sysinfo::NetworkData) -> bool {
    name.starts_with("en")
}

fn sysctl_u32(name: &std::ffi::CStr) -> Option<u32> {
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>();
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut u32).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0).then_some(value)
}

/// Performance and efficiency core counts on Apple Silicon (`None` on Intel Macs, which have one kind).
pub fn core_split() -> Option<(usize, usize)> {
    if sysctl_u32(c"hw.nperflevels")? < 2 {
        return None;
    }
    let performance = sysctl_u32(c"hw.perflevel0.physicalcpu")? as usize;
    let efficiency = sysctl_u32(c"hw.perflevel1.physicalcpu")? as usize;
    Some((performance, efficiency))
}

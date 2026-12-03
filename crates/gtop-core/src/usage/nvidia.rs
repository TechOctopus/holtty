//! NVIDIA GPUs through NVML: which processes run on each GPU, the share of its 3D/compute engine each used,
//! and the video memory each holds. A runtime-suspended GPU is left asleep: it runs nothing.

use std::collections::HashMap;

use nvml_wrapper::Nvml;
use nvml_wrapper::enums::device::UsedGpuMemory;
use nvml_wrapper::error::NvmlError;

use super::GpuUse;
use crate::platform;

#[derive(Default)]
pub struct Nvidia {
    /// Loaded on first use; `Some(None)` once loading failed, so it is not retried every read.
    nvml: Option<Option<Nvml>>,
    /// Per device, the newest utilization sample seen, so each read takes only the samples after it.
    seen: Vec<u64>,
}

impl Nvidia {
    /// `None` when there is no NVIDIA driver.
    pub fn read(&mut self) -> Option<Vec<GpuUse>> {
        if platform::nvidia_sleeping() {
            return Some(Vec::new());
        }
        let nvml = self
            .nvml
            .get_or_insert_with(|| Nvml::init().ok())
            .as_ref()?;
        let count = nvml.device_count().ok()?;
        self.seen.resize(count as usize, 0);
        let mut out = Vec::new();
        for i in 0..count {
            let Ok(device) = nvml.device_by_index(i) else {
                continue;
            };
            let name = device
                .name()
                .map(|n| n.trim_start_matches("NVIDIA ").to_string())
                .unwrap_or_else(|_| "NVIDIA".into());
            // pid → (memory, usage samples).
            let mut procs: HashMap<u32, (Option<u64>, Vec<u32>)> = HashMap::new();
            let running = device
                .running_graphics_processes()
                .into_iter()
                .chain(device.running_compute_processes())
                .flatten();
            for p in running {
                let memory = match p.used_gpu_memory {
                    UsedGpuMemory::Used(b) => Some(b),
                    UsedGpuMemory::Unavailable => None,
                };
                let e = procs.entry(p.pid).or_default();
                // A process listed as both graphics and compute is counted once.
                e.0 = e.0.max(memory);
            }
            let seen = &mut self.seen[i as usize];
            // The driver answers "not found" when no process used the GPU since `seen`.
            let samples = match device.process_utilization_stats(Some(*seen).filter(|s| *s > 0)) {
                Err(NvmlError::NotFound) => Ok(Vec::new()),
                other => other,
            };
            let measured = samples.is_ok();
            for s in samples.into_iter().flatten() {
                *seen = (*seen).max(s.timestamp);
                procs.entry(s.pid).or_default().1.push(s.sm_util);
            }
            out.extend(procs.into_iter().map(|(pid, (memory, util))| {
                GpuUse {
                    pid,
                    device: name.clone(),
                    usage: if util.is_empty() {
                        // Listed but without a sample since the last read: idle, where the driver measures it.
                        measured.then_some(0.0)
                    } else {
                        Some(util.iter().sum::<u32>() as f32 / util.len() as f32)
                    }
                    .map(|u| u.clamp(0.0, 100.0)),
                    memory,
                }
            }));
        }
        Some(out)
    }
}

//! Who uses the network and the GPU, for the pages the Network and GPU cards open: each process's traffic and
//! its share of the GPU. What a platform cannot tell is `None`, never a guess.
//!
//! - **Network.** Linux: the bytes on each TCP connection, from the kernel's socket statistics, matched to the
//!   process holding the socket. macOS: `nettop`, which counts every connection. Windows: not available.
//! - **GPU.** NVIDIA (Linux, Windows): the driver's per-process utilization and memory (NVML). Intel, AMD and
//!   other GPUs on Linux: each client's engine time from the kernel (DRM fdinfo). macOS: each app's GPU time
//!   from the IORegistry, as its share of the GPU's busy time.

use std::collections::HashMap;
use std::time::Instant;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as sys;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as sys;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod other;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
use other as sys;

#[cfg(all(feature = "nvidia", any(target_os = "linux", target_os = "windows")))]
mod nvidia;

/// One process's network traffic.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetUse {
    pub pid: u32,
    /// Bytes per second since the previous read.
    pub rx: f64,
    pub tx: f64,
    /// Bytes since the reader started (the page opened).
    pub rx_total: u64,
    pub tx_total: u64,
}

/// Bytes each process received and sent since the previous read, by pid.
pub(crate) type Moved = HashMap<u32, (u64, u64)>;

/// Reads each process's traffic; keep one for as long as a page shows it, so the totals add up.
pub struct NetUsage {
    source: sys::NetSource,
    last: Instant,
    tally: Tally,
}

/// Totals since the start and the rates of the last read, by pid.
#[derive(Default)]
struct Tally {
    totals: HashMap<u32, (u64, u64)>,
    rates: HashMap<u32, (f64, f64)>,
}

/// What the Network page says about where its numbers come from.
pub const NET_ABOUT: &str = sys::NET_ABOUT;
/// What the GPU page says about where its numbers come from.
pub const GPU_ABOUT: &str = sys::GPU_ABOUT;

impl NetUsage {
    /// `None` where the platform cannot tell which process uses the network. The first [`Self::read`] is the
    /// baseline and shows no traffic.
    pub fn new() -> Option<Self> {
        let mut source = sys::NetSource::open()?;
        source.moved()?;
        Some(NetUsage {
            source,
            last: Instant::now(),
            tally: Tally::default(),
        })
    }

    /// Every process that moved anything since the reader started, busiest now first. `None` when the reading
    /// failed this time.
    pub fn read(&mut self) -> Option<Vec<NetUse>> {
        let moved = self.source.moved()?;
        let now = Instant::now();
        let secs = now.duration_since(self.last).as_secs_f64().max(0.05);
        self.last = now;
        Some(self.tally.add(moved, secs))
    }
}

impl Tally {
    /// Add what moved over `secs` seconds; every process that moved anything so far, busiest now first.
    fn add(&mut self, moved: Moved, secs: f64) -> Vec<NetUse> {
        self.rates.clear();
        for (pid, (rx, tx)) in moved {
            let t = self.totals.entry(pid).or_default();
            t.0 += rx;
            t.1 += tx;
            self.rates.insert(pid, (rx as f64 / secs, tx as f64 / secs));
        }
        let mut out: Vec<NetUse> = self
            .totals
            .iter()
            .filter(|(_, (rx, tx))| rx + tx > 0)
            .map(|(&pid, &(rx_total, tx_total))| {
                let (rx, tx) = self.rates.get(&pid).copied().unwrap_or_default();
                NetUse {
                    pid,
                    rx,
                    tx,
                    rx_total,
                    tx_total,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            (b.rx + b.tx)
                .total_cmp(&(a.rx + a.tx))
                .then_with(|| (b.rx_total + b.tx_total).cmp(&(a.rx_total + a.tx_total)))
                .then_with(|| a.pid.cmp(&b.pid))
        });
        out
    }
}

/// One process's use of one GPU.
#[derive(Clone, Debug, PartialEq)]
pub struct GpuUse {
    pub pid: u32,
    /// The GPU, as its maker or model ("Intel", "GeForce GTX 1050"); empty when there is only one to tell.
    pub device: String,
    /// Share of the GPU, 0–100, over the time since the previous read.
    pub usage: Option<f32>,
    /// Video memory it holds, where the driver says.
    pub memory: Option<u64>,
}

/// Reads which processes use the GPU; keep one while a page shows it (usage is a difference between reads).
pub struct GpuUsage {
    source: sys::GpuSource,
    #[cfg(all(feature = "nvidia", any(target_os = "linux", target_os = "windows")))]
    nvidia: nvidia::Nvidia,
}

impl Default for GpuUsage {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuUsage {
    pub fn new() -> Self {
        GpuUsage {
            source: sys::GpuSource::open(),
            #[cfg(all(feature = "nvidia", any(target_os = "linux", target_os = "windows")))]
            nvidia: nvidia::Nvidia::default(),
        }
    }

    /// Every process using a GPU, busiest first; `None` when no source on this machine can tell.
    pub fn read(&mut self) -> Option<Vec<GpuUse>> {
        #[cfg(all(feature = "nvidia", any(target_os = "linux", target_os = "windows")))]
        let mut list = self.nvidia.read();
        #[cfg(not(all(feature = "nvidia", any(target_os = "linux", target_os = "windows"))))]
        let mut list: Option<Vec<GpuUse>> = None;
        let nvidia = list.is_some();
        if let Some(more) = self.source.read(nvidia) {
            list.get_or_insert_with(Vec::new).extend(more);
        }
        let mut list = list?;
        // Name the GPU only when processes use more than one.
        let first = list.first().map(|g| g.device.clone());
        if list.iter().all(|g| Some(&g.device) == first.as_ref()) {
            for g in &mut list {
                g.device.clear();
            }
        }
        list.sort_by(|a, b| {
            b.usage
                .unwrap_or(0.0)
                .total_cmp(&a.usage.unwrap_or(0.0))
                .then_with(|| b.memory.unwrap_or(0).cmp(&a.memory.unwrap_or(0)))
                .then_with(|| a.pid.cmp(&b.pid))
        });
        Some(list)
    }
}

/// `"123 KiB"`, `"4 MiB"` or a plain byte count, as DRM fdinfo writes sizes.
#[allow(dead_code)]
pub(crate) fn parse_size(text: &str) -> Option<u64> {
    let mut words = text.split_whitespace();
    let n: u64 = words.next()?.parse().ok()?;
    let unit = match words.next() {
        None => 1,
        Some("KiB") => 1 << 10,
        Some("MiB") => 1 << 20,
        Some("GiB") => 1 << 30,
        Some(_) => return None,
    };
    Some(n * unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_traffic_and_keeps_quiet_processes() {
        let mut net = Tally::default();
        let first = net.add(HashMap::from([(10, (2000, 100)), (20, (0, 0))]), 2.0);
        assert_eq!(
            first,
            vec![NetUse {
                pid: 10,
                rx: 1000.0,
                tx: 50.0,
                rx_total: 2000,
                tx_total: 100
            }]
        );
        // Process 20 starts moving; 10 goes quiet but stays listed with its total.
        let second = net.add(HashMap::from([(20, (500, 500))]), 1.0);
        assert_eq!(second.len(), 2);
        assert_eq!(
            (second[0].pid, second[0].rx, second[0].tx),
            (20, 500.0, 500.0)
        );
        assert_eq!(
            (second[1].pid, second[1].rx, second[1].rx_total),
            (10, 0.0, 2000)
        );
    }

    #[test]
    fn reads_fdinfo_sizes() {
        assert_eq!(parse_size("1024 KiB"), Some(1 << 20));
        assert_eq!(parse_size("3 MiB"), Some(3 << 20));
        assert_eq!(parse_size("512"), Some(512));
        assert_eq!(parse_size("x"), None);
        assert_eq!(parse_size("1 PB"), None);
    }

    #[test]
    fn reads_this_machine() {
        if let Some(mut net) = NetUsage::new() {
            assert!(net.read().is_some());
        }
        let mut gpu = GpuUsage::new();
        let _ = gpu.read();
        let _ = gpu.read();
    }
}

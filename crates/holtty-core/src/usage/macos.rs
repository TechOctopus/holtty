//! macOS: traffic per process from `nettop` (which counts every connection, TCP and UDP), and GPU use per app
//! from the GPU's user clients in the IORegistry (`ioreg`): each client's accumulated GPU time, turned into a
//! share of the GPU's own utilization so the apps add up to what the GPU card shows. Neither needs root.

use std::collections::HashMap;
use std::process::Command;

use super::{GpuUse, Moved};

pub const NET_ABOUT: &str =
    "Bytes on each process's connections, TCP and UDP, as nettop counts them.";
pub const GPU_ABOUT: &str = "Each app's share of the GPU: the GPU's utilization, split by the GPU time each \
    app used since the last reading.";

/* ---------- Network ---------- */

pub struct NetSource {
    /// Per pid: bytes in and out since the process started, at the last read.
    last: HashMap<u32, (u64, u64)>,
}

impl NetSource {
    pub fn open() -> Option<Self> {
        Some(NetSource {
            last: HashMap::new(),
        })
    }

    /// Bytes per process since the previous call; the first call is the baseline and moves nothing.
    pub fn moved(&mut self) -> Option<Moved> {
        let out = Command::new("/usr/bin/nettop")
            .args(["-P", "-L", "1", "-n", "-x", "-J", "bytes_in,bytes_out"])
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        let now = parse_nettop(&String::from_utf8_lossy(&out.stdout))?;
        let first = self.last.is_empty();
        let moved = now
            .iter()
            .filter_map(|(&pid, &(rx, tx))| {
                let (rx0, tx0) = match self.last.get(&pid) {
                    Some(&before) => before,
                    // Started since the last read: all of it is new.
                    None if !first => (0, 0),
                    None => (rx, tx),
                };
                let d = (rx.saturating_sub(rx0), tx.saturating_sub(tx0));
                (d.0 + d.1 > 0).then_some((pid, d))
            })
            .collect();
        self.last = now;
        Some(moved)
    }
}

/// `nettop -P -L 1 -x -J bytes_in,bytes_out`: a header naming the columns, then one line per process named
/// "name.pid". The process name's column is the one with an empty header.
fn parse_nettop(text: &str) -> Option<HashMap<u32, (u64, u64)>> {
    let mut lines = text.lines();
    let header: Vec<&str> = lines
        .by_ref()
        .find(|l| l.contains("bytes_in"))?
        .split(',')
        .map(str::trim)
        .collect();
    let col = |name: &str| header.iter().position(|h| *h == name);
    let (name, rx, tx) = (col("")?, col("bytes_in")?, col("bytes_out")?);
    let mut out: HashMap<u32, (u64, u64)> = HashMap::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        let field = |i: usize| f.get(i).copied();
        let Some(pid) = field(name)
            .and_then(|n| n.rsplit_once('.'))
            .and_then(|(_, pid)| pid.parse().ok())
        else {
            continue;
        };
        let (Some(r), Some(t)) = (
            field(rx).and_then(|v| v.parse::<u64>().ok()),
            field(tx).and_then(|v| v.parse::<u64>().ok()),
        ) else {
            continue;
        };
        let e = out.entry(pid).or_default();
        e.0 += r;
        e.1 += t;
    }
    Some(out)
}

/* ---------- GPU ---------- */

pub struct GpuSource {
    /// Per GPU and pid: accumulated GPU time at the last read.
    last: HashMap<(String, u32), u64>,
}

/// One GPU in the IORegistry: its utilization and each app's accumulated GPU time.
#[derive(Debug, Default, PartialEq)]
struct Accelerator {
    name: String,
    busy: Option<f32>,
    time: HashMap<u32, u64>,
}

impl GpuSource {
    pub fn open() -> Self {
        GpuSource {
            last: HashMap::new(),
        }
    }

    pub fn read(&mut self, _nvidia: bool) -> Option<Vec<GpuUse>> {
        let out = Command::new("/usr/sbin/ioreg")
            .args(["-r", "-l", "-w0", "-c", "IOAccelerator"])
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        let gpus = parse_ioreg(&String::from_utf8_lossy(&out.stdout));
        if gpus.iter().all(|g| g.time.is_empty()) {
            return None;
        }
        let measured = !self.last.is_empty();
        let mut now = HashMap::new();
        let mut list = Vec::new();
        for g in gpus {
            let deltas: Vec<(u32, u64)> = g
                .time
                .iter()
                .map(|(&pid, &t)| {
                    let before = self.last.get(&(g.name.clone(), pid)).copied();
                    (pid, before.map_or(0, |b| t.saturating_sub(b)))
                })
                .collect();
            let total: u64 = deltas.iter().map(|(_, d)| d).sum();
            for (pid, d) in deltas {
                let share = match (measured, g.busy) {
                    (true, Some(busy)) if total > 0 => Some(busy * d as f32 / total as f32),
                    (true, Some(_)) => Some(0.0),
                    _ => None,
                };
                list.push(GpuUse {
                    pid,
                    device: g.name.clone(),
                    usage: share.map(|s| s.clamp(0.0, 100.0)),
                    memory: None,
                });
            }
            now.extend(
                g.time
                    .into_iter()
                    .map(|(pid, t)| ((g.name.clone(), pid), t)),
            );
        }
        self.last = now;
        Some(list)
    }
}

/// `ioreg -r -l -w0 -c IOAccelerator`: each GPU starts at a "+-o" line in the first column, its user clients at
/// indented "+-o" lines. A GPU's "Device Utilization %" is in its PerformanceStatistics; a client names its
/// process in "IOUserClientCreator" ("pid 412, WindowServer") and its GPU time in "accumulatedGPUTime".
fn parse_ioreg(text: &str) -> Vec<Accelerator> {
    let mut gpus: Vec<Accelerator> = Vec::new();
    // The process of the client being read.
    let mut client: Option<u32> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("+-o ") {
            gpus.push(Accelerator {
                name: gpu_name(rest.split_whitespace().next().unwrap_or("")),
                ..Default::default()
            });
            client = None;
            continue;
        }
        let Some(gpu) = gpus.last_mut() else {
            continue;
        };
        if line.contains("+-o ") {
            client = None;
            continue;
        }
        if gpu.busy.is_none()
            && let Some(v) = numbers_after(line, "\"Device Utilization %\"=").next()
        {
            gpu.busy = Some((v as f32).clamp(0.0, 100.0));
        }
        if let Some(pid) = numbers_after(line, "\"IOUserClientCreator\" = \"pid ").next() {
            client = Some(pid as u32);
        }
        if let Some(pid) = client {
            let time: u64 = numbers_after(line, "\"accumulatedGPUTime\"=").sum();
            if time > 0 {
                *gpu.time.entry(pid).or_default() += time;
            }
        }
    }
    gpus
}

/// The whole numbers right after each `key` in `line`.
fn numbers_after<'a>(line: &'a str, key: &'a str) -> impl Iterator<Item = u64> + 'a {
    line.match_indices(key).filter_map(move |(i, _)| {
        let rest = &line[i + key.len()..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        rest[..end].parse().ok()
    })
}

/// "AGXAcceleratorG13X" → "Apple", "AMDRadeonX6000_AMDNavi14GraphicsAccelerator" → "AMD".
fn gpu_name(class: &str) -> String {
    if class.starts_with("AGX") {
        "Apple".into()
    } else if class.contains("AMD") {
        "AMD".into()
    } else if class.contains("Intel") {
        "Intel".into()
    } else if class.contains("NV") {
        "NVIDIA".into()
    } else {
        class.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nettop() {
        let text = "time,,bytes_in,bytes_out,\n\
                    12:00:00.000000,launchd.1,0,0,\n\
                    12:00:00.000000,Google Chrome H.812,123456,7890,\n\
                    12:00:00.000000,mDNSResponder.190,5000,400,\n";
        let got = parse_nettop(text).unwrap();
        assert_eq!(got[&812], (123_456, 7890));
        assert_eq!(got[&190], (5000, 400));
        let bare = parse_nettop(",bytes_in,bytes_out,\nsshd.77,10,20,\n").unwrap();
        assert_eq!(bare[&77], (10, 20));
        assert_eq!(parse_nettop("nothing here"), None);
    }

    #[test]
    fn reads_gpu_clients() {
        let text = r#"+-o AGXAcceleratorG13X  <class AGXAcceleratorG13X, id 0x1000004c1, registered>
  | {
  |   "PerformanceStatistics" = {"Tiler Utilization %"=3,"Device Utilization %"=24,"Renderer Utilization %"=20}
  | }
  |
  +-o AGXDeviceUserClient  <class AGXDeviceUserClient, id 0x1000a1c2b, !registered>
  |   {
  |     "IOUserClientCreator" = "pid 412, WindowServer"
  |     "AppUsage" = ({"API"="Metal","accumulatedGPUTime"=1000},{"API"="Metal","accumulatedGPUTime"=500})
  |   }
  |
  +-o AGXDeviceUserClient  <class AGXDeviceUserClient, id 0x1000a1c2c, !registered>
      {
        "IOUserClientCreator" = "pid 900, Safari"
        "AppUsage" = ({"API"="Metal","accumulatedGPUTime"=2500})
      }
"#;
        let gpus = parse_ioreg(text);
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].name, "Apple");
        assert_eq!(gpus[0].busy, Some(24.0));
        assert_eq!(gpus[0].time, HashMap::from([(412, 1500), (900, 2500)]));
    }
}

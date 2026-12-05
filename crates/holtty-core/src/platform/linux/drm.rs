//! GPUs as the kernel lists them, named from the PCI ID database.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use super::read;

/// A display controller the kernel lists under /sys/class/drm, named from the PCI ID database.
#[derive(Clone, Debug)]
pub struct DrmGpu {
    pub vendor_id: u32,
    /// "Intel Corporation", "NVIDIA Corporation", "Advanced Micro Devices, Inc. [AMD/ATI]"…
    pub vendor: Option<String>,
    /// "HD Graphics 630", "Navi 23 [Radeon RX 6600/6600 XT/6600M]"…
    pub model: Option<String>,
    /// The card's PCI device directory, where AMD's driver reports its load, memory and temperature.
    pub device: PathBuf,
}

pub const VENDOR_NVIDIA: u32 = 0x10de;
pub const VENDOR_AMD: u32 = 0x1002;

/// Every GPU with a DRM card, in card order. Reading sysfs and streaming pci.ids once wakes no GPU and
/// loads no driver library (which a Vulkan instance would: every installed driver, 120 MB of them).
pub fn drm_gpus() -> Vec<DrmGpu> {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut cards: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // card0, card1…; card0-HDMI-A-1 and the like are its connectors.
            (name.starts_with("card") && !name.contains('-')).then(|| (name, e.path()))
        })
        .collect();
    cards.sort_by_key(|(name, _)| name[4..].parse::<u32>().unwrap_or(u32::MAX));
    let hex =
        |p: PathBuf| read(p).and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok());
    let mut seen = Vec::new();
    let mut raw: Vec<(u32, Option<u32>, PathBuf)> = Vec::new();
    for (_, card) in cards {
        let Ok(device) = fs::canonicalize(card.join("device")) else {
            continue;
        };
        // Display controllers only (PCI class 0x03), each once.
        if !read(device.join("class")).is_some_and(|c| c.starts_with("0x03"))
            || seen.contains(&device)
        {
            continue;
        }
        seen.push(device.clone());
        let Some(vendor_id) = hex(device.join("vendor")) else {
            continue;
        };
        let device_id = hex(device.join("device"));
        raw.push((vendor_id, device_id, device));
    }
    if raw.is_empty() {
        return Vec::new();
    }
    let queries: Vec<(u32, Option<u32>)> = raw.iter().map(|&(v, d, _)| (v, d)).collect();
    let names = pci_names_many(&queries);
    raw.into_iter()
        .zip(names)
        .map(|((vendor_id, _, device), (vendor, model))| DrmGpu {
            vendor_id,
            vendor: vendor.or_else(|| vendor_name(vendor_id).map(str::to_owned)),
            model,
            device,
        })
        .collect()
}

/// An AMD GPU's load, video memory and temperature, which its driver reports in sysfs.
pub fn amd_usage(device: &Path) -> (Option<f32>, Option<u64>, Option<u64>, Option<f32>) {
    let temp = fs::read_dir(device.join("hwmon"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .find_map(|e| {
            read(e.path().join("temp1_input"))
                .and_then(|v| v.parse::<f32>().ok())
                .map(|m| m / 1000.0)
                .filter(|t| *t > 0.0 && *t < 130.0)
        });
    (
        read(device.join("gpu_busy_percent")).and_then(|v| v.parse().ok()),
        read(device.join("mem_info_vram_used")).and_then(|v| v.parse().ok()),
        read(device.join("mem_info_vram_total")).and_then(|v| v.parse().ok()),
        temp,
    )
}

fn vendor_name(id: u32) -> Option<&'static str> {
    Some(match id {
        VENDOR_NVIDIA => "NVIDIA Corporation",
        VENDOR_AMD => "Advanced Micro Devices, Inc. [AMD/ATI]",
        0x8086 => "Intel Corporation",
        0x1a03 => "ASPEED Technology, Inc.",
        0x1af4 => "Red Hat, Inc.",
        0x15ad => "VMware",
        0x80ee => "InnoTek Systemberatung GmbH",
        _ => return None,
    })
}

/// Vendor and device names from the PCI ID database, streamed in one pass for every GPU.
fn pci_names_many(queries: &[(u32, Option<u32>)]) -> Vec<(Option<String>, Option<String>)> {
    const DATABASES: [&str; 3] = [
        "/usr/share/hwdata/pci.ids",
        "/usr/share/misc/pci.ids",
        "/usr/share/pci.ids",
    ];
    let Some(file) = DATABASES.iter().find_map(|p| File::open(p).ok()) else {
        return vec![(None, None); queries.len()];
    };
    pci_lookup_many(BufReader::new(file), queries)
}

/// pci.ids lists each vendor as "8086  Intel Corporation", then its devices as "\t591b  HD Graphics 630"
/// (subsystems on lines with two tabs), followed by "C 00  ..." device classes at the end.
fn pci_lookup_many<R: BufRead>(
    mut reader: R,
    queries: &[(u32, Option<u32>)],
) -> Vec<(Option<String>, Option<String>)> {
    let mut results: Vec<(Option<String>, Option<String>)> = vec![(None, None); queries.len()];
    let mut remaining = queries.len();
    fn entry(line: &str) -> Option<(u32, &str)> {
        let (id, name) = line.split_once("  ")?;
        Some((u32::from_str_radix(id, 16).ok()?, name.trim()))
    }
    let mut line = String::new();
    let mut active_vendor: Option<u32> = None;
    while remaining > 0 {
        line.clear();
        let Ok(n) = reader.read_line(&mut line) else {
            break;
        };
        if n == 0 {
            break;
        }
        let s = line.trim_end_matches(['\r', '\n']);
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        match s.strip_prefix('\t') {
            None => {
                // Device class section at the end of pci.ids: no more vendors follow.
                if s.starts_with("C ") {
                    break;
                }
                // Leaving a matched vendor section: any query for it without a device match is done.
                if let Some(prev) = active_vendor.take() {
                    for (q, r) in queries.iter().zip(&results) {
                        if q.0 == prev && r.1.is_none() && q.1.is_some() {
                            remaining -= 1;
                        }
                    }
                    if remaining == 0 {
                        break;
                    }
                }
                if let Some((id, name)) = entry(s) {
                    let mut matched = false;
                    for (q, r) in queries.iter().zip(&mut results) {
                        if q.0 == id && r.0.is_none() {
                            r.0 = Some(name.to_owned());
                            if q.1.is_none() {
                                remaining -= 1;
                            } else {
                                matched = true;
                            }
                        }
                    }
                    if matched {
                        active_vendor = Some(id);
                    }
                }
            }
            Some(device) if active_vendor.is_some() && !device.starts_with('\t') => {
                let vid = active_vendor.unwrap();
                if let Some((id, name)) = entry(device) {
                    for (q, r) in queries.iter().zip(&mut results) {
                        if q.0 == vid && q.1 == Some(id) && r.1.is_none() {
                            r.1 = Some(name.to_owned());
                            remaining -= 1;
                        }
                    }
                }
            }
            Some(_) => {}
        }
    }
    results
}

#[cfg(test)]
mod pci_tests {
    use std::io::Cursor;

    use super::pci_lookup_many;

    const IDS: &str = "# comment\n\
10de  NVIDIA Corporation\n\
\t1c8d  GP107M [GeForce GTX 1050 Mobile]\n\
\t\t1028 07be  GP107M [GeForce GTX 1050 Mobile]\n\
8086  Intel Corporation\n\
\t591b  HD Graphics 630\n\
\t5917  UHD Graphics 620\n\
8087  Intel Corporation\n\
\t0001  Not a GPU\n\
C 00  Unclassified device\n";

    #[test]
    fn finds_multiple_vendors_and_devices_in_one_pass() {
        let res = pci_lookup_many(
            Cursor::new(IDS),
            &[(0x8086, Some(0x591b)), (0x10de, Some(0x1c8d))],
        );
        assert_eq!(res[0].0.as_deref(), Some("Intel Corporation"));
        assert_eq!(res[0].1.as_deref(), Some("HD Graphics 630"));
        assert_eq!(res[1].0.as_deref(), Some("NVIDIA Corporation"));
        assert_eq!(
            res[1].1.as_deref(),
            Some("GP107M [GeForce GTX 1050 Mobile]")
        );
    }

    #[test]
    fn unknown_device_keeps_the_vendor() {
        let res = pci_lookup_many(
            Cursor::new(IDS),
            &[(0x8086, Some(0x0001)), (0x1234, Some(0x0001))],
        );
        assert_eq!(res[0].0.as_deref(), Some("Intel Corporation"));
        assert_eq!(res[0].1, None);
        assert_eq!(res[1], (None, None));
    }
}

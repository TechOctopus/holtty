//! What each card says, worked out once so the terminal UI and the desktop app show the same text.

use serde::Serialize;

use crate::Snapshot;
use crate::format::{self, bytes, split};
use crate::history::History;
use crate::matrix::Segment;
use crate::ramp::{self, Ramp};

/// A labelled segmented meter.
#[derive(Clone, Debug, Serialize)]
pub struct Meter {
    pub label: String,
    pub percent: Option<f64>,
    pub value: String,
    #[serde(skip)]
    pub ramp: Ramp,
}

#[derive(Clone, Debug, Serialize)]
pub struct Chip {
    pub label: String,
    pub value: String,
    /// The reading, for its color on the temperature ramp.
    pub celsius: Option<f32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cpu {
    pub meta: String,
    pub value: String,
    pub cores: Vec<Meter>,
    /// `None` on Windows, which has no load average.
    pub load: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Memory {
    pub meta: String,
    pub value: String,
    pub unit: String,
    pub percent: f64,
    pub caption: String,
    #[serde(skip)]
    pub segments: Vec<Segment>,
    pub meters: Vec<Meter>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Gpu {
    pub meta: String,
    pub value: String,
    pub vram: Option<Meter>,
    pub rows: Vec<(String, String)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Temperature {
    pub meta: String,
    pub value: String,
    /// "Per CPU" or "Sensors".
    pub chips_title: String,
    pub chips: Vec<Chip>,
    /// 4 for per-CPU chips, 2 for named sensors.
    pub chip_columns: usize,
    /// Fan speeds.
    pub rows: Vec<(String, String)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Storage {
    pub meta: String,
    pub value: String,
    pub unit: String,
    pub percent: Option<f64>,
    pub caption: String,
    pub used: Meter,
    pub rows: Vec<(String, String)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Direction {
    pub value: String,
    pub unit: String,
    pub peak: String,
    pub total: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Network {
    pub meta: String,
    pub down: Direction,
    pub up: Direction,
    /// The graph's full height, bytes per second (the higher peak, at least 1 KiB/s).
    pub scale: f64,
    pub scale_label: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cards {
    pub cpu: Cpu,
    pub memory: Memory,
    pub gpu: Gpu,
    pub temperature: Temperature,
    pub storage: Storage,
    pub network: Network,
}

pub fn cards(s: &Snapshot, history: &History) -> Cards {
    Cards {
        cpu: cpu(s),
        memory: memory(s),
        gpu: gpu(s),
        temperature: temperature(s),
        storage: storage(s),
        network: network(s, history),
    }
}

fn cpu(s: &Snapshot) -> Cpu {
    let c = &s.cpu;
    let mut meta = vec![c.model.clone()];
    meta.push(match (c.core_split, c.physical_cores) {
        (Some((p, e)), _) => format!("{p}P + {e}E cores"),
        (None, Some(p)) if p != c.threads => format!("{p} cores · {} threads", c.threads),
        _ => format!("{} cores", c.threads),
    });
    if c.mhz > 0 {
        meta.push(format!("{:.1} GHz", c.mhz as f64 / 1000.0));
    }
    Cpu {
        meta: meta
            .into_iter()
            .filter(|m| !m.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        value: format!("{:.0}", c.usage),
        cores: c
            .per_core
            .iter()
            .enumerate()
            .map(|(i, u)| Meter {
                label: format!("C{i}"),
                percent: Some(*u as f64),
                value: format!("{u:.0}%"),
                ramp: ramp::CPU,
            })
            .collect(),
        load: c.load.map(|[a, b, c]| format!("{a:.2} · {b:.2} · {c:.2}")),
    }
}

fn memory(s: &Snapshot) -> Memory {
    let m = &s.memory;
    let total = m.total as f64;
    let pct = |v: u64| format::percent(v as f64, total);
    let used = bytes(m.used as f64);
    let (value, unit) = split(&used);
    let percent = m.used_percent() as f64;
    let mut meters = vec![Meter {
        label: "Available".into(),
        percent: pct(m.available),
        value: bytes(m.available as f64),
        ramp: ramp::AVAIL,
    }];
    if let Some(c) = m.cached {
        meters.push(Meter {
            label: "Cached".into(),
            percent: pct(c),
            value: bytes(c as f64),
            ramp: ramp::CACHED,
        });
    }
    meters.push(Meter {
        label: "Free".into(),
        percent: pct(m.free),
        value: bytes(m.free as f64),
        ramp: ramp::FREE,
    });
    if m.swap_total > 0 {
        meters.push(Meter {
            label: "Swap".into(),
            percent: format::percent(m.swap_used as f64, m.swap_total as f64),
            value: format!(
                "{} / {}",
                bytes(m.swap_used as f64),
                bytes(m.swap_total as f64)
            ),
            ramp: ramp::SWAP,
        });
    }
    Memory {
        meta: format!("{percent:.0}% of {}", bytes(total)),
        value: value.into(),
        unit: format!("{unit} used"),
        percent,
        caption: format!("{percent:.0}% used"),
        segments: m.segments(),
        meters,
    }
}

fn gpu(s: &Snapshot) -> Gpu {
    let others = s
        .other_gpus
        .iter()
        .map(|g| match g.usage {
            Some(u) => format!("{} {u:.0}%", g.name),
            None => g.name.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let Some(g) = &s.gpu else {
        return Gpu {
            meta: "Not found".into(),
            value: "—".into(),
            vram: None,
            rows: Vec::new(),
        };
    };
    let mut rows = Vec::new();
    let vram = match (g.vram_used, g.vram_total) {
        (Some(u), Some(t)) if t > 0 => Some(Meter {
            label: "VRAM".into(),
            percent: format::percent(u as f64, t as f64),
            value: format!("{} / {}", bytes(u as f64), bytes(t as f64)),
            ramp: ramp::GPU,
        }),
        _ => None,
    };
    // Apple Silicon and the Raspberry Pi's VideoCore have no memory of their own.
    if vram.is_none()
        && g.vendor
            .as_deref()
            .is_some_and(|v| v.contains("Apple") || v.contains("Broadcom"))
    {
        rows.push(("Memory".into(), "Shared with the CPU".into()));
    }
    if g.sleeping {
        rows.push(("State".into(), "Sleeping".into()));
    }
    if let Some(t) = g.temperature {
        rows.push(("Temperature".into(), format!("{t:.0}°C")));
    }
    if !others.is_empty() {
        rows.push(("Other graphics".into(), others));
    }
    Gpu {
        meta: g.name.clone(),
        value: g.usage.map_or("—".into(), |u| format!("{u:.0}")),
        vram,
        rows,
    }
}

/// "coretemp Package id 0" → "Package id 0", "nvme Composite WD..." → "nvme Composite WD",
/// "acpitz temp1" → "acpitz", "cpu_thermal temp1" → "CPU", "rp1_adc temp1" → "RP1 I/O".
pub fn sensor_label(label: &str) -> String {
    let l = label.strip_prefix("coretemp ").unwrap_or(label);
    let mut words: Vec<&str> = l.split_whitespace().collect();
    // hwmon names inputs without a label "temp1", "temp2"…; the chip's name says more on its own.
    let numbered = |w: &&str| {
        w.strip_prefix("temp")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    if words.len() > 1 && words.last().is_some_and(numbered) {
        words.pop();
    }
    match words.as_slice() {
        ["cpu_thermal" | "cpu-thermal"] => "CPU".into(),
        // The Raspberry Pi 5's I/O controller.
        ["rp1_adc"] => "RP1 I/O".into(),
        _ => words.into_iter().take(3).collect::<Vec<_>>().join(" "),
    }
}

fn temperature(s: &Snapshot) -> Temperature {
    let t = &s.temperature;
    let (chips_title, chips, chip_columns) = if !t.per_cpu.is_empty() {
        let chips = t
            .per_cpu
            .iter()
            .enumerate()
            .map(|(i, v)| Chip {
                label: format!("C{i}"),
                value: v.map_or("—".into(), |v| format!("{v:.0}°")),
                celsius: *v,
            })
            .collect();
        ("Per CPU", chips, 4)
    } else {
        // The sensors other than the one the card leads with.
        let lead = t.headline_label();
        let chips = t
            .sensors
            .iter()
            .filter(|x| Some(x.label.as_str()) != lead)
            .take(6)
            .map(|x| Chip {
                label: sensor_label(&x.label),
                value: format!("{:.0}°", x.celsius),
                celsius: Some(x.celsius),
            })
            .collect();
        ("Sensors", chips, 2)
    };
    let several = t.fans.len() > 1;
    let rows = t
        .fans
        .iter()
        .take(3)
        .map(|f| {
            let label = if several {
                f.label.clone()
            } else {
                "Fan".into()
            };
            let value = match f.duty {
                _ if f.off() => "Off".into(),
                Some(d) => format!("{} rpm · {d:.0}%", f.rpm),
                None => format!("{} rpm", f.rpm),
            };
            (label, value)
        })
        .collect();
    let meta = if t.cpu.is_some() {
        "CPU".into()
    } else {
        t.hottest_label.as_deref().map_or("No sensors".into(), |l| {
            format!("Hottest: {}", sensor_label(l))
        })
    };
    Temperature {
        meta,
        value: t.headline().map_or("—".into(), |v| format!("{v:.0}")),
        chips_title: chips_title.into(),
        chips,
        chip_columns,
        rows,
    }
}

fn storage(s: &Snapshot) -> Storage {
    let Some(d) = &s.disk else {
        return Storage {
            meta: "No disk".into(),
            value: "—".into(),
            unit: String::new(),
            percent: None,
            caption: "No data".into(),
            used: Meter {
                label: "Used".into(),
                percent: None,
                value: "—".into(),
                ramp: ramp::DISK,
            },
            rows: Vec::new(),
        };
    };
    let percent = format::percent(d.used as f64, d.total as f64);
    let free = bytes(d.available as f64);
    let (value, unit) = split(&free);
    let p = percent.unwrap_or(0.0);
    Storage {
        meta: format!("{p:.0}% used"),
        value: value.into(),
        unit: format!("{unit} free"),
        percent,
        caption: format!("{p:.0}% used"),
        used: Meter {
            label: "Used".into(),
            percent,
            value: format!("{p:.0}%"),
            ramp: ramp::DISK,
        },
        rows: vec![
            ("Used space".into(), bytes(d.used as f64)),
            ("Total".into(), bytes(d.total as f64)),
        ],
    }
}

fn network(s: &Snapshot, history: &History) -> Network {
    let n = &s.network;
    let (peak_rx, peak_tx) = history.peaks();
    let dir = |rate: f64, peak: f64, total: u64| {
        let r = format::rate(rate);
        let (v, u) = split(&r);
        Direction {
            value: v.into(),
            unit: u.into(),
            peak: format::rate(peak.max(rate)),
            total: bytes(total as f64),
        }
    };
    let scale = peak_rx
        .max(peak_tx)
        .max(n.rx_rate)
        .max(n.tx_rate)
        .max(1024.0);
    Network {
        meta: n.interface.clone().unwrap_or_else(|| "No adapter".into()),
        down: dir(n.rx_rate, peak_rx, n.rx_total),
        up: dir(n.tx_rate, peak_tx, n.tx_total),
        scale,
        scale_label: format!("scale {}", format::rate(scale)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_sensor_labels() {
        assert_eq!(sensor_label("coretemp Package id 0"), "Package id 0");
        assert_eq!(
            sensor_label("nvme Composite WDC PC SN730"),
            "nvme Composite WDC"
        );
        assert_eq!(sensor_label("PMU tdie1"), "PMU tdie1");
        assert_eq!(sensor_label("acpitz temp1"), "acpitz");
        assert_eq!(sensor_label("cpu_thermal temp1"), "CPU");
        assert_eq!(sensor_label("rp1_adc temp1"), "RP1 I/O");
        assert_eq!(sensor_label("temp1"), "temp1");
    }
}

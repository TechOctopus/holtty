//! holtty: print every reading of the machine once, as text or as JSON. The desktop app shares its core.

use holtty_core::format::{bytes, rate, uptime};
use holtty_core::sampler::Gpu;
use holtty_core::{Sampler, Snapshot};

const HELP: &str = "holtty: print CPU, memory, GPU, temperature, storage and network once

Usage: holtty [--json]

  --json      print the reading as JSON
  -h, --help  print this help
  -V          print the version";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut json = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--json" => json = true,
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("holtty {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            other => return Err(format!("unknown argument {other:?}; see holtty --help").into()),
        }
    }
    let mut sampler = Sampler::new()?;
    // CPU use and network rates are differences: take a first reading to measure from.
    sampler.warm_up();
    let snap = sampler.sample();
    if json {
        println!("{}", serde_json::to_string_pretty(&snap)?);
    } else {
        print!("{}", report(&snap));
    }
    Ok(())
}

/// Every reading as plain lines, one section per card.
fn report(s: &Snapshot) -> String {
    // Rows of (label, value); a label starting with a newline starts a new section after a blank line.
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut line = |label: &str, value: String| {
        if let Some(name) = label.strip_prefix('\n') {
            rows.push((String::new(), String::new()));
            rows.push((name.to_string(), value));
        } else {
            rows.push((label.to_string(), value));
        }
    };
    let gb = |v: u64| bytes(v as f64);
    let deg = |v: Option<f32>| v.map_or("—".to_string(), |v| format!("{v:.0}°C"));

    line("Host", s.host.name.clone().unwrap_or_else(|| "—".into()));
    line("System", s.host.os.clone().unwrap_or_else(|| "—".into()));
    line("Uptime", uptime(s.host.uptime_secs));

    let c = &s.cpu;
    let cores = match (c.core_split, c.physical_cores) {
        (Some((p, e)), _) => format!("{p}P + {e}E cores, {} threads", c.threads),
        (None, Some(n)) => format!("{n} cores, {} threads", c.threads),
        (None, None) => format!("{} threads", c.threads),
    };
    line("\nCPU", format!("{:.0}%", c.usage));
    line("Model", format!("{} · {cores} · {} MHz", c.model, c.mhz));
    for (i, u) in c.per_core.iter().enumerate() {
        let temp = c_temp(s, i).map_or(String::new(), |t| format!("  {t:.0}°C"));
        line(&format!("  Core {i}"), format!("{u:>3.0}%{temp}"));
    }
    if let Some([a, b, c]) = c.load {
        line("Load", format!("{a:.2} {b:.2} {c:.2}"));
    }

    let m = &s.memory;
    line(
        "\nMemory",
        format!(
            "{} of {} used ({:.0}%)",
            gb(m.used),
            gb(m.total),
            m.used_percent()
        ),
    );
    line("Available", gb(m.available));
    line("Free", gb(m.free));
    if let Some(cached) = m.cached {
        line("Cached", gb(cached));
    }
    for p in &m.parts {
        line(&format!("  {}", p.name), gb(p.bytes));
    }
    line(
        "Swap",
        format!("{} of {}", gb(m.swap_used), gb(m.swap_total)),
    );

    match &s.gpu {
        Some(g) => line("\nGPU", gpu(g)),
        None => line("\nGPU", "—".into()),
    }
    for g in &s.other_gpus {
        line("Other GPU", gpu(g));
    }

    let t = &s.temperature;
    line(
        "\nTemperature",
        format!(
            "{}{}",
            deg(t.headline()),
            t.headline_label()
                .map_or(String::new(), |l| format!(" ({l})"))
        ),
    );
    for x in t.sensors.iter().take(8) {
        line(&format!("  {}", x.label), format!("{:.0}°C", x.celsius));
    }
    for f in &t.fans {
        let duty = f.duty.map_or(String::new(), |d| format!(" ({d:.0}%)"));
        line(
            &format!("  {}", f.label),
            if f.off() {
                "off".into()
            } else {
                format!("{} rpm{duty}", f.rpm)
            },
        );
    }

    let home = std::env::home_dir().unwrap_or_default();
    let drives = holtty_core::drives::list(&home);
    line("\nStorage", String::new());
    if drives.is_empty()
        && let Some(d) = &s.disk
    {
        line(
            &format!("  {}", d.mount),
            space(d.used, d.total, d.available),
        );
    }
    for d in &drives {
        line(
            &format!("  {}", d.mount),
            space(d.used, d.total, d.available),
        );
    }

    let n = &s.network;
    line(
        "\nNetwork",
        n.interface
            .clone()
            .unwrap_or_else(|| "no physical adapter".into()),
    );
    line(
        "Download",
        format!("{} · {} since boot", rate(n.rx_rate), gb(n.rx_total)),
    );
    line(
        "Upload",
        format!("{} · {} since boot", rate(n.tx_rate), gb(n.tx_total)),
    );

    // Each section lines its values up after its longest label.
    rows.split(|(l, v)| l.is_empty() && v.is_empty())
        .map(|section| {
            let width = section
                .iter()
                .map(|(l, _)| l.chars().count())
                .max()
                .unwrap_or(0)
                + 2;
            section
                .iter()
                .map(|(l, v)| format!("{l:<width$}{v}").trim_end().to_string() + "\n")
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A logical CPU's temperature, where the platform reports one.
fn c_temp(s: &Snapshot, i: usize) -> Option<f32> {
    s.temperature.per_cpu.get(i).copied().flatten()
}

fn gpu(g: &Gpu) -> String {
    if g.sleeping {
        return format!("{} · sleeping", g.name);
    }
    let mut v = format!(
        "{} {}",
        g.usage.map_or("—".into(), |u| format!("{u:.0}%")),
        g.name
    );
    if let (Some(u), Some(t)) = (g.vram_used, g.vram_total) {
        v.push_str(&format!(
            " · VRAM {} of {}",
            bytes(u as f64),
            bytes(t as f64)
        ));
    }
    if let Some(t) = g.temperature {
        v.push_str(&format!(" · {t:.0}°C"));
    }
    v
}

fn space(used: u64, total: u64, available: u64) -> String {
    let pct = (100 * used).checked_div(total).unwrap_or(0);
    format!(
        "{} of {} used ({pct}%) · {} free",
        bytes(used as f64),
        bytes(total as f64),
        bytes(available as f64)
    )
}

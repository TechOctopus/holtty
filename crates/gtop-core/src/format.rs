//! Human-readable numbers, in binary units (KiB, MiB, GiB) as on the original dashboard.

/// `1536` → `"2 KiB"`, `9.09 GiB` → `"9.09 GiB"`: no decimals below MiB, two below 10, else one.
pub fn bytes(value: f64) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let (mut v, mut i) = (value.max(0.0), 0);
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let decimals = if i < 2 {
        0
    } else if v < 10.0 {
        2
    } else {
        1
    };
    format!("{v:.decimals$} {}", UNITS[i])
}

pub fn opt_bytes(value: Option<u64>) -> String {
    value.map_or_else(|| "—".into(), |v| bytes(v as f64))
}

/// Bytes per second.
pub fn rate(value: f64) -> String {
    format!("{}/s", bytes(value))
}

/// Split `"9.09 GiB"` into the number and the unit for the large readings.
pub fn split(text: &str) -> (&str, &str) {
    text.rsplit_once(' ').unwrap_or((text, ""))
}

pub fn percent(part: f64, whole: f64) -> Option<f64> {
    (whole > 0.0).then(|| 100.0 * part / whole)
}

/// `"3d 4h 5m"`.
pub fn uptime(secs: u64) -> String {
    format!(
        "{}d {}h {}m",
        secs / 86_400,
        secs % 86_400 / 3_600,
        secs % 3_600 / 60
    )
}

/// Shorten a CPU brand string: `"Intel(R) Core(TM) i7-7700HQ CPU @ 2.80GHz"` → `"Intel Core i7-7700HQ"`.
pub fn cpu_model(brand: &str) -> String {
    let cut = brand.find('@').map_or(brand, |at| &brand[..at]);
    cut.replace("(R)", "")
        .replace("(TM)", "")
        .replace(" CPU", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_the_dashboard() {
        assert_eq!(bytes(0.0), "0 B");
        assert_eq!(bytes(1536.0), "2 KiB");
        assert_eq!(bytes(188.1 * 1024.0 * 1024.0), "188.1 MiB");
        assert_eq!(bytes(9.09 * 1024f64.powi(3)), "9.09 GiB");
        assert_eq!(rate(6.0 * 1024.0), "6 KiB/s");
        assert_eq!(split("9.09 GiB"), ("9.09", "GiB"));
        assert_eq!(
            cpu_model("Intel(R) Core(TM) i7-7700HQ CPU @ 2.80GHz"),
            "Intel Core i7-7700HQ"
        );
        assert_eq!(cpu_model("Apple M3 Pro"), "Apple M3 Pro");
        assert_eq!(uptime(90_061), "1d 1h 1m");
    }
}

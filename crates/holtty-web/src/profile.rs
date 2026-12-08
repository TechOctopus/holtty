//! The machine a demo pretends to be. The website keeps these (marketing/src/lib/demo/data.ts) and hands one
//! over as JSON, so the names on the page and the hardware behind the readings come from one place.

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub host: String,
    pub os_name: String,
    pub cpu_model: String,
    /// Logical CPUs.
    pub threads: usize,
    pub physical_cores: Option<usize>,
    /// Performance and efficiency cores (Apple Silicon).
    pub core_split: Option<(usize, usize)>,
    pub ghz: Option<f64>,
    pub load_average: bool,
    pub ram: f64,
    pub swap: f64,
    /// What the used memory holds, where the platform says; `None` on Windows.
    pub mem_segments: Option<Vec<MemSegment>>,
    pub gpu: String,
    pub gpu_vendor: String,
    pub vram: Option<f64>,
    pub gpu_temp: bool,
    pub other_graphics: Option<String>,
    /// Per-core temperatures (Linux on Intel) instead of named sensors.
    pub per_core_temps: bool,
    pub sensors: Vec<SensorDef>,
    pub fans: Vec<FanDef>,
    pub iface: String,
    pub disk: DiskDef,
    pub heat: Heat,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MemSegment {
    pub name: String,
    /// "apps", "kernel", "compressed" or "files".
    pub kind: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Follows {
    /// The CPU die.
    Cpu,
    /// The graphics chip.
    Gpu,
    /// The rest of the machine: drive, battery, board. Warms slowly with everything else.
    Case,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SensorDef {
    /// The name the cards show (the page also has the raw one).
    pub label: String,
    /// °C when idle and under sustained full load.
    pub lo: f32,
    pub hi: f32,
    pub on: Follows,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FanDef {
    pub label: String,
    pub rpm: u32,
    pub duty: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DiskDef {
    pub total: f64,
    pub drive: String,
}

/// How hot the CPU runs, °C.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Heat {
    pub idle: f32,
    pub full: f32,
}

//! The website's live demo, in WebAssembly. Made-up readings in scenarios ([`sim`]) become real
//! [`Snapshot`]s; holtty-core then keeps their [`History`], words the cards ([`view::cards`]) and lays out
//! the dots ([`matrix`]), exactly as the desktop app does. The page only draws.
//!
//! The interface is a handful of plain exports, so the page needs no generated glue: strings and dot lists
//! are handed over through the module's memory (a pointer and a length).

pub mod profile;
pub mod sim;

use holtty_core::history::WINDOW_MS;
use holtty_core::matrix::{self, Kind, Paint, Segment};
use holtty_core::ramp::{self, Rgb};
use holtty_core::{History, Point, Snapshot, bucket, view};
use serde::{Deserialize, Serialize};

use crate::profile::Profile;
use crate::sim::{Owned, Scenario, Sim};

const SAMPLE_MS: u64 = 1000;

/// Stable pseudo-random number in [0, 1) for a pair, the dot matrix's own hash.
pub fn hash01(a: u64, b: u64) -> f64 {
    matrix::hash(a as i64, b as i64) as f64
}

pub struct Demo {
    sim: Sim,
    history: History,
    snap: Snapshot,
    /// What the disk holds, by category, before downloads.
    disk_parts: Vec<DiskPart>,
    out: Vec<u8>,
    dots: Vec<f32>,
}

#[derive(Deserialize)]
struct DiskPart {
    name: String,
    size: f64,
    color: String,
}

#[derive(Serialize)]
struct State<'a> {
    snapshot: &'a Snapshot,
    cards: view::Cards,
    scenario: u32,
    owned: Owned,
    /// The sensors in the profile's order.
    sensors: Vec<f32>,
    downloaded: f64,
}

impl Demo {
    /// A demo `now_ms`, with the ten minutes before it already sampled, as if Holtty had been open a while.
    pub fn new(profile: Profile, scenario: Scenario, seed: u64, now_ms: u64) -> Self {
        let mut sim = Sim::new(profile, scenario, seed);
        let mut history = History::default();
        let samples = WINDOW_MS / SAMPLE_MS;
        for i in (0..=samples).rev() {
            sim.step(now_ms - i * SAMPLE_MS);
            history.push(Point::from(&sim.snapshot()));
        }
        let snap = sim.snapshot();
        Demo {
            sim,
            history,
            snap,
            disk_parts: Vec::new(),
            out: Vec::new(),
            dots: Vec::new(),
        }
    }

    pub fn step(&mut self, now_ms: u64) {
        let at = now_ms.max(self.sim.at_ms + 1);
        self.sim.step(at);
        self.snap = self.sim.snapshot();
        self.history.push(Point::from(&self.snap));
    }

    pub fn state_json(&self) -> String {
        let state = State {
            snapshot: &self.snap,
            cards: view::cards(&self.snap, &self.history),
            scenario: self.sim.scenario() as u32,
            owned: self.sim.owned(),
            sensors: self.sim.sensor_values(),
            downloaded: self.sim.downloaded,
        };
        serde_json::to_string(&state).unwrap_or_default()
    }

    /// The network graph's full height: the higher peak, as the Network card says.
    fn net_scale(&self) -> f64 {
        view::cards(&self.snap, &self.history).network.scale
    }

    /// A time graph's dots: 0 CPU, 1 GPU, 2 temperature, 3 download, 4 upload (the last two share a scale).
    pub fn graph(&self, which: u32, cols: usize, rows: usize) -> Vec<matrix::Dot> {
        type Pick = fn(&Point) -> Option<f64>;
        let (pick, paint, max, peak, seed): (Pick, _, f64, bool, i64) = match which {
            0 => (|p| Some(p.cpu as f64), ramp::CPU, 100.0, false, 0),
            1 => (|p| p.gpu.map(f64::from), ramp::GPU, 100.0, false, 0),
            2 => (|p| p.temp.map(f64::from), ramp::TEMP, 100.0, false, 0),
            3 => (|p| Some(p.rx), ramp::DOWN, self.net_scale(), true, 0),
            _ => (|p| Some(p.tx), ramp::UP, self.net_scale(), true, 1),
        };
        let now = self.snap.at_ms;
        let columns = bucket(self.history.points(), now, WINDOW_MS, cols, pick, peak);
        let span = WINDOW_MS as f64 / cols.max(1) as f64;
        let first = (now.saturating_sub(WINDOW_MS) as f64 / span).round() as i64;
        matrix::graph(&columns, rows, max, Paint::Rows(paint), first, seed)
    }

    /// A fill's dots: 0 memory (in what holds it), 1 storage (in what fills it).
    pub fn fill(&self, which: u32, cols: usize, rows: usize) -> Vec<matrix::Dot> {
        if which == 0 {
            let m = &self.snap.memory;
            return matrix::fill(
                cols,
                rows,
                m.used_percent() as f64 / 100.0,
                &m.segments(),
                ramp::MEM,
            );
        }
        let Some(d) = &self.snap.disk else {
            return matrix::fill(cols, rows, 0.0, &[], ramp::DISK);
        };
        let segments: Vec<Segment> = self
            .disk_parts
            .iter()
            .map(|p| Segment {
                name: p.name.clone(),
                size: p.size
                    + if p.name == "Documents" {
                        self.sim.downloaded
                    } else {
                        0.0
                    },
                color: parse_hex(&p.color).unwrap_or(ramp::theme::MUTED),
            })
            .collect();
        matrix::fill(
            cols,
            rows,
            d.used as f64 / d.total.max(1) as f64,
            &segments,
            ramp::DISK,
        )
    }

    /// Dots as 7 floats each: column, row, kind (0 no samples, 1 unlit, 2 dim, 3 bright, 4 spark, 5 leading
    /// spark), spark phase, and the color as 0–255 red, green, blue.
    fn pack(&mut self, dots: Vec<matrix::Dot>) -> u32 {
        self.dots.clear();
        self.dots.reserve(dots.len() * 7);
        for d in &dots {
            let (kind, phase) = match d.kind {
                Kind::Empty => (0.0, 0.0),
                Kind::Idle => (1.0, 0.0),
                Kind::Dim => (2.0, 0.0),
                Kind::Bright => (3.0, 0.0),
                Kind::Spark { phase, edge } => (if edge { 5.0 } else { 4.0 }, phase),
            };
            let (r, g, b) = d.color.to_u8();
            self.dots.extend_from_slice(&[
                d.col as f32,
                d.row as f32,
                kind,
                phase,
                r as f32,
                g as f32,
                b as f32,
            ]);
        }
        dots.len() as u32
    }
}

fn parse_hex(s: &str) -> Option<Rgb> {
    let v = u32::from_str_radix(s.strip_prefix('#')?, 16).ok()?;
    Some(Rgb::hex(v))
}

// ---------- The exports ----------
//
// Every `*mut Demo` passed in is one `demo_new` returned and `demo_free` has not freed yet; the page keeps
// exactly one per mounted demo.

/// Room for `len` bytes the page fills (a JSON string) and hands to an export, which takes ownership.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` and `len` are from [`alloc`], filled with `len` bytes.
unsafe fn take_string(ptr: *mut u8, len: usize) -> String {
    let bytes = unsafe { Vec::from_raw_parts(ptr, len, len.max(1)) };
    String::from_utf8(bytes).unwrap_or_default()
}

/// A demo of the machine in `profile` (JSON), in `scenario`, ending at `now_ms`. Null if the profile does
/// not parse.
///
/// # Safety
/// `ptr` and `len` are from [`alloc`], filled with the profile's JSON.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_new(
    ptr: *mut u8,
    len: usize,
    scenario: u32,
    seed: u32,
    now_ms: f64,
) -> *mut Demo {
    let json = unsafe { take_string(ptr, len) };
    let Ok(profile) = serde_json::from_str::<Profile>(&json) else {
        return std::ptr::null_mut();
    };
    let demo = Demo::new(
        profile,
        Scenario::from_index(scenario),
        seed as u64,
        now_ms as u64,
    );
    Box::into_raw(Box::new(demo))
}

/// # Safety
/// `d` is a live demo; it is gone afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_free(d: *mut Demo) {
    if !d.is_null() {
        drop(unsafe { Box::from_raw(d) });
    }
}

/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_step(d: *mut Demo, now_ms: f64) {
    unsafe { &mut *d }.step(now_ms as u64);
}

/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_set_scenario(d: *mut Demo, scenario: u32) {
    unsafe { &mut *d }
        .sim
        .set_scenario(Scenario::from_index(scenario));
}

/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_give_back(d: *mut Demo, bytes: f64) {
    unsafe { &mut *d }.sim.give_back(bytes);
}

/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_set_files(d: *mut Demo, bytes: f64) {
    unsafe { &mut *d }.sim.set_files(bytes);
}

/// What the disk holds, as JSON `[{"name","size","color"}]`; the used space is their sum.
///
/// # Safety
/// `d` is a live demo; `ptr` and `len` are from [`alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_set_disk(d: *mut Demo, ptr: *mut u8, len: usize) {
    let d = unsafe { &mut *d };
    let json = unsafe { take_string(ptr, len) };
    if let Ok(parts) = serde_json::from_str::<Vec<DiskPart>>(&json) {
        d.sim.set_disk_used(parts.iter().map(|p| p.size).sum());
        d.disk_parts = parts;
        d.snap = d.sim.snapshot();
    }
}

/// The latest reading and the cards' text as JSON, in the demo's output buffer; returns its length.
///
/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_state(d: *mut Demo) -> u32 {
    let d = unsafe { &mut *d };
    d.out = d.state_json().into_bytes();
    d.out.len() as u32
}

/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_out_ptr(d: *mut Demo) -> *const u8 {
    unsafe { &*d }.out.as_ptr()
}

/// A time graph's dots into the demo's dot buffer; returns how many.
///
/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_graph(d: *mut Demo, which: u32, cols: u32, rows: u32) -> u32 {
    let d = unsafe { &mut *d };
    let dots = d.graph(which, cols as usize, rows as usize);
    d.pack(dots)
}

/// A fill's dots into the demo's dot buffer; returns how many.
///
/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_fill(d: *mut Demo, which: u32, cols: u32, rows: u32) -> u32 {
    let d = unsafe { &mut *d };
    let dots = d.fill(which, cols as usize, rows as usize);
    d.pack(dots)
}

/// # Safety
/// `d` is a live demo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn demo_dots_ptr(d: *mut Demo) -> *const f32 {
    unsafe { &*d }.dots.as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::GIB;

    fn profile() -> Profile {
        serde_json::from_str(&format!(
            r##"{{
            "host": "test", "osName": "Linux", "cpuModel": "Intel Core i7-7700HQ", "threads": 8,
            "physicalCores": 4, "coreSplit": null, "ghz": 2.2, "loadAverage": true,
            "ram": {ram}, "swap": {swap},
            "memSegments": [{{"name": "Apps", "kind": "apps", "color": "#569cff"}},
                            {{"name": "Kernel", "kind": "kernel", "color": "#f06078"}}],
            "gpu": "GeForce GTX 1050", "gpuVendor": "NVIDIA", "vram": {vram}, "gpuTemp": true,
            "otherGraphics": "HD Graphics 630", "perCoreTemps": true,
            "sensors": [{{"label": "Package id 0", "lo": 46, "hi": 93, "on": "cpu"}},
                        {{"label": "nvme Composite", "lo": 36, "hi": 48, "on": "case"}}],
            "fans": [{{"label": "Fan", "rpm": 2400, "duty": 38}}],
            "iface": "eno1", "disk": {{"total": {disk}, "drive": "/"}},
            "heat": {{"idle": 46, "full": 93}},
            "font": "ignored", "procs": []
        }}"##,
            ram = 16.0 * GIB,
            swap = 4.0 * GIB,
            vram = 4.0 * GIB,
            disk = 500.0 * GIB,
        ))
        .expect("profile parses")
    }

    const NOW: u64 = 1_800_000_000_000;

    /// The demo after `secs` more seconds in `scenario`.
    fn run(scenario: Scenario, secs: u64) -> Demo {
        let mut d = Demo::new(profile(), scenario, 7, NOW);
        for i in 1..=secs {
            d.step(NOW + i * SAMPLE_MS);
        }
        d
    }

    #[test]
    fn starts_with_ten_minutes_of_history_and_words_the_cards() {
        let d = run(Scenario::Everyday, 0);
        assert_eq!(d.history.points().count(), 601);
        let json: serde_json::Value = serde_json::from_str(&d.state_json()).unwrap();
        let cpu_meta = json["cards"]["cpu"]["meta"].as_str().unwrap();
        assert!(
            cpu_meta.starts_with("Intel Core i7-7700HQ · 4 cores · 8 threads"),
            "{cpu_meta}"
        );
        assert_eq!(json["cards"]["temperature"]["chips_title"], "Per CPU");
        assert_eq!(json["cards"]["memory"]["meters"][0]["label"], "Available");
        assert!(json["cards"]["cpu"]["load"].is_string());
    }

    #[test]
    fn a_build_fills_every_core_then_links_on_one() {
        let mut d = Demo::new(profile(), Scenario::Build, 1, NOW);
        // Prefill ran 601 steps; restart the cycle to know where it is.
        d.sim.set_scenario(Scenario::Everyday);
        d.sim.set_scenario(Scenario::Build);
        let mut t = NOW;
        let mut step = |d: &mut Demo, n: u64| {
            for _ in 0..n {
                t += SAMPLE_MS;
                d.step(t);
            }
        };
        step(&mut d, 60);
        assert!(d.snap.cpu.usage > 85.0, "compiling: {}", d.snap.cpu.usage);
        assert_eq!(d.sim.owned().stage, "compiling");
        let temp = d.snap.temperature.cpu.unwrap();
        assert!(temp > 80.0, "hot after a minute of compiling: {temp}");
        step(&mut d, 60);
        assert_eq!(d.sim.owned().stage, "linking");
        let busy = d.snap.cpu.per_core.iter().filter(|c| **c > 90.0).count();
        assert_eq!(busy, 1, "{:?}", d.snap.cpu.per_core);
    }

    #[test]
    fn a_leak_pushes_memory_into_swap_then_recovers() {
        let mut d = Demo::new(profile(), Scenario::Leak, 3, NOW);
        d.sim.set_scenario(Scenario::Everyday);
        d.sim.set_scenario(Scenario::Leak);
        let swap_before = d.snap.memory.swap_used;
        let mut t = NOW;
        for _ in 0..205 {
            t += SAMPLE_MS;
            d.step(t);
        }
        let m = &d.snap.memory;
        assert!(m.used_percent() > 95.0, "{}", m.used_percent());
        assert!(
            m.swap_used > swap_before + GIB as u64,
            "swap {}",
            m.swap_used
        );
        for _ in 0..50 {
            t += SAMPLE_MS;
            d.step(t);
        }
        assert!(
            d.snap.memory.used_percent() < 60.0,
            "{}",
            d.snap.memory.used_percent()
        );
    }

    #[test]
    fn a_download_fills_the_disk_and_tops_the_network_graph() {
        let before = run(Scenario::Everyday, 0).snap.disk.unwrap().used;
        let d = run(Scenario::Download, 30);
        assert!(
            d.snap.network.rx_rate > 3.0 * MIB_F,
            "{}",
            d.snap.network.rx_rate
        );
        assert!(d.snap.disk.as_ref().unwrap().used > before + 20 * GIB as u64);
        let up = d.graph(3, 40, 8);
        assert!(up.iter().any(|dot| matches!(dot.kind, Kind::Spark { .. })));
    }

    #[test]
    fn gaming_loads_the_gpu_and_its_memory() {
        let d = run(Scenario::Gaming, 40);
        let g = d.snap.gpu.as_ref().unwrap();
        assert!(g.usage.unwrap() > 70.0, "{:?}", g.usage);
        assert!(g.vram_used.unwrap() as f64 > 0.6 * 4.0 * GIB);
    }

    #[test]
    fn packs_seven_numbers_a_dot() {
        let mut d = run(Scenario::Call, 5);
        let dots = d.graph(0, 30, 10);
        assert_eq!(d.pack(dots), 300);
        assert_eq!(d.dots.len(), 2100);
        let dots = d.fill(0, 30, 10);
        assert_eq!(d.pack(dots), 300);
    }

    const MIB_F: f64 = 1024.0 * 1024.0;
}

//! Shared core of Holtty: one cross-platform [`Sampler`] that reads CPU, memory, GPU, temperature,
//! storage and network, a [`History`] of recent samples, and the dot-matrix layout and color ramps
//! that the terminal UI and the desktop app both draw.

pub mod format;
pub mod history;
pub mod matrix;
pub mod ramp;
pub mod snapshot;
pub mod view;

// Reading the real machine. Without the `sample` feature the crate is plain data and layout, and builds for
// WebAssembly (the website's demo).
#[cfg(feature = "sample")]
pub mod access;
#[cfg(feature = "sample")]
pub mod drives;
#[cfg(feature = "sample")]
pub mod du;
#[cfg(all(feature = "nvidia", any(target_os = "linux", target_os = "windows")))]
mod nvml;
#[cfg(feature = "sample")]
mod platform;
#[cfg(feature = "sample")]
pub mod procs;
#[cfg(feature = "sample")]
pub mod remove;
#[cfg(feature = "sample")]
pub mod sampler;
#[cfg(feature = "sample")]
pub mod storage;
#[cfg(feature = "sample")]
pub mod usage;

pub use history::{History, Point, bucket};
#[cfg(feature = "sample")]
pub use sampler::Sampler;
pub use snapshot::Snapshot;

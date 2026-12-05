//! Shared core of Holtty: one cross-platform [`Sampler`] that reads CPU, memory, GPU, temperature,
//! storage and network, a [`History`] of recent samples, and the dot-matrix layout and color ramps
//! that the terminal UI and the desktop app both draw.

pub mod access;
pub mod drives;
pub mod du;
pub mod format;
pub mod history;
pub mod matrix;
pub mod procs;
pub mod ramp;
pub mod remove;
pub mod sampler;
pub mod storage;
pub mod usage;
pub mod view;

#[cfg(all(feature = "nvidia", any(target_os = "linux", target_os = "windows")))]
mod nvml;
mod platform;

pub use history::{History, Point, bucket};
pub use sampler::{Sampler, Snapshot};

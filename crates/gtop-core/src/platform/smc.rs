//! CPU and GPU temperatures from the Mac's System Management Controller (AppleSMC), which needs no root.
//!
//! sysinfo only sees the PMU sensors on Apple Silicon. They sit 15–35 °C below the CPU and barely move under
//! load, and one of them (`PMU tcal`) is a constant. The SMC's `Tp*` (CPU) and `Tg*` (GPU) keys are the ones
//! Activity-Monitor-style tools show. Key names differ between chip generations, so every key with those
//! prefixes is used and readings outside a plausible range (sensors of parked cores, failed reads) are dropped.

use std::ffi::{c_char, c_void};
use std::time::{Duration, Instant};

use super::Chip;

type KernReturn = i32;
type MachPort = u32;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: MachPort, matching: *mut c_void) -> MachPort;
    fn IOServiceOpen(
        service: MachPort,
        task: MachPort,
        kind: u32,
        connect: *mut MachPort,
    ) -> KernReturn;
    fn IOServiceClose(connect: MachPort) -> KernReturn;
    fn IOObjectRelease(object: MachPort) -> KernReturn;
    fn IOConnectCallStructMethod(
        connection: MachPort,
        selector: u32,
        input: *const c_void,
        input_size: usize,
        output: *mut c_void,
        output_size: *mut usize,
    ) -> KernReturn;
}

unsafe extern "C" {
    static mach_task_self_: MachPort;
}

// The AppleSMC user client's struct (80 bytes); field layout as in Apple's SMC headers.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Version {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PowerLimits {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct KeyInfo {
    size: u32,
    kind: u32,
    attributes: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Message {
    key: u32,
    version: Version,
    limits: PowerLimits,
    info: KeyInfo,
    result: u8,
    status: u8,
    command: u8,
    index: u32,
    bytes: [u8; 32],
}

const _: () = assert!(std::mem::size_of::<Message>() == 80);

const SELECTOR: u32 = 2;
const READ_BYTES: u8 = 5;
const READ_INDEX: u8 = 8;
const READ_INFO: u8 = 9;

const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

const FLT: u32 = code(b"flt ");
const SP78: u32 = code(b"sp78");

/// The plausible range for a die temperature; anything else is a parked sensor or a bad read.
const PLAUSIBLE: std::ops::RangeInclusive<f32> = 15.0..=125.0;

/// How long the last reading stands in while every sensor of a kind reads as parked.
const HOLD: Duration = Duration::from_secs(15);

pub struct Smc {
    connection: MachPort,
    cpu: Vec<(u32, KeyInfo)>,
    gpu: Vec<(u32, KeyInfo)>,
    /// The last plausible CPU and GPU readings and when they were taken.
    held: [Option<(f32, Instant)>; 2],
}

impl Smc {
    /// Opens the SMC and lists its CPU and GPU temperature keys (a few thousand calls, once).
    pub fn open() -> Option<Smc> {
        let connection = unsafe {
            let service = IOServiceGetMatchingService(0, IOServiceMatching(c"AppleSMC".as_ptr()));
            if service == 0 {
                return None;
            }
            let mut connection = 0;
            let status = IOServiceOpen(service, mach_task_self_, 0, &mut connection);
            IOObjectRelease(service);
            if status != 0 {
                return None;
            }
            connection
        };
        let mut smc = Smc {
            connection,
            cpu: Vec::new(),
            gpu: Vec::new(),
            held: [None; 2],
        };
        let count = smc
            .info(code(b"#KEY"))
            .and_then(|info| smc.read(code(b"#KEY"), info))
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            .unwrap_or(0);
        for i in 0..count {
            let Some(key) = smc.key_at(i) else { continue };
            let [t, group, ..] = key.to_be_bytes();
            if t != b'T' || !matches!(group, b'p' | b'g') {
                continue;
            }
            let Some(info) = smc.info(key) else { continue };
            if info.kind != FLT && info.kind != SP78 {
                continue;
            }
            if group == b'p' {
                smc.cpu.push((key, info));
            } else {
                smc.gpu.push((key, info));
            }
        }
        (!smc.cpu.is_empty() || !smc.gpu.is_empty()).then_some(smc)
    }

    /// The hottest plausible CPU and GPU readings.
    ///
    /// When every cluster of the CPU is power-gated at once (idle, for a second or two), all its keys read a
    /// fixed placeholder (0, 4.6, 6.7, 8.4 °C…). The last reading then stands in for up to [`HOLD`]; with
    /// none yet (the first sample), a few quick retries usually catch a cluster awake.
    pub fn read_chip(&mut self) -> Chip {
        let mut chip = self.read_now();
        for _ in 0..4 {
            if chip.cpu.is_some() || self.held[0].is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            chip.cpu = self.read_now().cpu;
        }
        let now = Instant::now();
        for (value, held) in [&mut chip.cpu, &mut chip.gpu]
            .into_iter()
            .zip(&mut self.held)
        {
            match *value {
                Some(t) => *held = Some((t, now)),
                None => {
                    *value = held
                        .filter(|(_, at)| now.duration_since(*at) <= HOLD)
                        .map(|(t, _)| t)
                }
            }
        }
        chip
    }

    fn read_now(&self) -> Chip {
        let hottest = |keys: &[(u32, KeyInfo)]| {
            keys.iter()
                .filter_map(|&(key, info)| self.celsius(key, info))
                .filter(|t| PLAUSIBLE.contains(t))
                .max_by(f32::total_cmp)
        };
        Chip {
            cpu: hottest(&self.cpu),
            gpu: hottest(&self.gpu),
        }
    }

    fn celsius(&self, key: u32, info: KeyInfo) -> Option<f32> {
        let b = self.read(key, info)?;
        match info.kind {
            // Apple Silicon: a little-endian float.
            FLT => Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            // Intel Macs: signed 8.8 fixed point, big-endian.
            SP78 => Some(i16::from_be_bytes([b[0], b[1]]) as f32 / 256.0),
            _ => None,
        }
    }

    fn call(&self, input: &Message) -> Option<Message> {
        let mut output = Message::default();
        let mut size = std::mem::size_of::<Message>();
        let status = unsafe {
            IOConnectCallStructMethod(
                self.connection,
                SELECTOR,
                (input as *const Message).cast(),
                std::mem::size_of::<Message>(),
                (&mut output as *mut Message).cast(),
                &mut size,
            )
        };
        (status == 0 && output.result == 0).then_some(output)
    }

    fn info(&self, key: u32) -> Option<KeyInfo> {
        self.call(&Message {
            key,
            command: READ_INFO,
            ..Default::default()
        })
        .map(|m| m.info)
    }

    fn read(&self, key: u32, info: KeyInfo) -> Option<[u8; 32]> {
        self.call(&Message {
            key,
            info,
            command: READ_BYTES,
            ..Default::default()
        })
        .map(|m| m.bytes)
    }

    fn key_at(&self, index: u32) -> Option<u32> {
        self.call(&Message {
            command: READ_INDEX,
            index,
            ..Default::default()
        })
        .map(|m| m.key)
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        unsafe {
            IOServiceClose(self.connection);
        }
    }
}

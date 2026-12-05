//! Minimal run-time bindings to NVIDIA's NVML library (`libnvidia-ml.so.1` on Linux, `nvml.dll` on Windows).
//!
//! Only the ten functions Holtty calls are loaded, directly via `dlopen`/`LoadLibraryA`, avoiding both a
//! link-time dependency on the driver and the hundreds of unused symbol lookups in `nvml-wrapper`.

use std::ffi::{CStr, c_char, c_uint, c_ulonglong, c_void};
use std::mem;
use std::ptr;

const NVML_SUCCESS: c_uint = 0;
const NVML_ERROR_NOT_FOUND: c_uint = 6;
const NVML_ERROR_INSUFFICIENT_SIZE: c_uint = 7;
const NVML_TEMPERATURE_GPU: c_uint = 0;
const NVML_DEVICE_NAME_V2_BUFFER_SIZE: usize = 96;
const NVML_VALUE_NOT_AVAILABLE: u64 = u64::MAX;

type NvmlDevice = *mut c_void;

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Copy, Clone)]
pub struct MemoryInfo {
    pub total: c_ulonglong,
    pub free: c_ulonglong,
    pub used: c_ulonglong,
}

#[cfg(target_os = "linux")]
#[repr(C)]
#[derive(Copy, Clone)]
pub struct Utilization {
    pub gpu: c_uint,
    pub memory: c_uint,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct RawProcessInfo {
    pid: c_uint,
    used_gpu_memory: c_ulonglong,
    gpu_instance_id: c_uint,
    compute_instance_id: c_uint,
}

pub struct ProcessInfo {
    pub pid: u32,
    pub used_gpu_memory: Option<u64>,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ProcessUtilizationSample {
    pub pid: c_uint,
    pub timestamp: c_ulonglong,
    pub sm_util: c_uint,
    pub mem_util: c_uint,
    pub enc_util: c_uint,
    pub dec_util: c_uint,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Error {
    NotFound,
    Other,
}

type FnInit = unsafe extern "C" fn() -> c_uint;
type FnShutdown = unsafe extern "C" fn() -> c_uint;
type FnDeviceGetCount = unsafe extern "C" fn(*mut c_uint) -> c_uint;
type FnDeviceGetHandle = unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> c_uint;
type FnDeviceGetName = unsafe extern "C" fn(NvmlDevice, *mut c_char, c_uint) -> c_uint;
#[cfg(target_os = "linux")]
type FnDeviceGetMemoryInfo = unsafe extern "C" fn(NvmlDevice, *mut MemoryInfo) -> c_uint;
#[cfg(target_os = "linux")]
type FnDeviceGetUtilization = unsafe extern "C" fn(NvmlDevice, *mut Utilization) -> c_uint;
type FnDeviceGetTemperature = unsafe extern "C" fn(NvmlDevice, c_uint, *mut c_uint) -> c_uint;
type FnDeviceGetProcesses =
    unsafe extern "C" fn(NvmlDevice, *mut c_uint, *mut RawProcessInfo) -> c_uint;
type FnDeviceGetProcessUtil = unsafe extern "C" fn(
    NvmlDevice,
    *mut ProcessUtilizationSample,
    *mut c_uint,
    c_ulonglong,
) -> c_uint;

pub struct Nvml {
    _lib: Library,
    shutdown: FnShutdown,
    device_count: FnDeviceGetCount,
    device_by_index: FnDeviceGetHandle,
    device_name: FnDeviceGetName,
    #[cfg(target_os = "linux")]
    memory_info: FnDeviceGetMemoryInfo,
    #[cfg(target_os = "linux")]
    utilization: FnDeviceGetUtilization,
    temperature: FnDeviceGetTemperature,
    graphics_processes: Option<FnDeviceGetProcesses>,
    compute_processes: Option<FnDeviceGetProcesses>,
    process_utilization: Option<FnDeviceGetProcessUtil>,
}

// NVML handles are thread-safe per NVIDIA's NVML API specification, and `Sampler` / `Nvidia` stay on one thread.
unsafe impl Send for Nvml {}

impl Nvml {
    pub fn init() -> Option<Self> {
        let lib = Library::open()?;
        unsafe {
            let init: FnInit = lib.symbol(b"nvmlInit_v2\0")?;
            let shutdown: FnShutdown = lib.symbol(b"nvmlShutdown\0")?;
            let device_count: FnDeviceGetCount = lib.symbol(b"nvmlDeviceGetCount_v2\0")?;
            let device_by_index: FnDeviceGetHandle =
                lib.symbol(b"nvmlDeviceGetHandleByIndex_v2\0")?;
            let device_name: FnDeviceGetName = lib.symbol(b"nvmlDeviceGetName\0")?;
            #[cfg(target_os = "linux")]
            let memory_info: FnDeviceGetMemoryInfo = lib.symbol(b"nvmlDeviceGetMemoryInfo\0")?;
            #[cfg(target_os = "linux")]
            let utilization: FnDeviceGetUtilization =
                lib.symbol(b"nvmlDeviceGetUtilizationRates\0")?;
            let temperature: FnDeviceGetTemperature = lib.symbol(b"nvmlDeviceGetTemperature\0")?;
            let graphics_processes: Option<FnDeviceGetProcesses> =
                lib.symbol(b"nvmlDeviceGetGraphicsRunningProcesses_v3\0");
            let compute_processes: Option<FnDeviceGetProcesses> =
                lib.symbol(b"nvmlDeviceGetComputeRunningProcesses_v3\0");
            let process_utilization: Option<FnDeviceGetProcessUtil> =
                lib.symbol(b"nvmlDeviceGetProcessUtilization\0");

            if init() != NVML_SUCCESS {
                return None;
            }
            Some(Nvml {
                _lib: lib,
                shutdown,
                device_count,
                device_by_index,
                device_name,
                #[cfg(target_os = "linux")]
                memory_info,
                #[cfg(target_os = "linux")]
                utilization,
                temperature,
                graphics_processes,
                compute_processes,
                process_utilization,
            })
        }
    }

    pub fn device_count(&self) -> Option<u32> {
        let mut count: c_uint = 0;
        let rc = unsafe { (self.device_count)(&mut count) };
        (rc == NVML_SUCCESS).then_some(count)
    }

    pub fn device_by_index(&self, index: u32) -> Option<Device<'_>> {
        let mut handle: NvmlDevice = ptr::null_mut();
        let rc = unsafe { (self.device_by_index)(index, &mut handle) };
        (rc == NVML_SUCCESS && !handle.is_null()).then_some(Device { nvml: self, handle })
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
        }
    }
}

pub struct Device<'a> {
    nvml: &'a Nvml,
    handle: NvmlDevice,
}

impl Device<'_> {
    pub fn name(&self) -> Option<String> {
        let mut buf = [0 as c_char; NVML_DEVICE_NAME_V2_BUFFER_SIZE];
        let rc =
            unsafe { (self.nvml.device_name)(self.handle, buf.as_mut_ptr(), buf.len() as u32) };
        if rc != NVML_SUCCESS {
            return None;
        }
        buf[buf.len() - 1] = 0;
        let s = unsafe { CStr::from_ptr(buf.as_ptr()) };
        Some(s.to_string_lossy().into_owned())
    }

    #[cfg(target_os = "linux")]
    pub fn memory_info(&self) -> Option<MemoryInfo> {
        let mut info = MemoryInfo {
            total: 0,
            free: 0,
            used: 0,
        };
        let rc = unsafe { (self.nvml.memory_info)(self.handle, &mut info) };
        (rc == NVML_SUCCESS).then_some(info)
    }

    #[cfg(target_os = "linux")]
    pub fn utilization_rates(&self) -> Option<Utilization> {
        let mut u = Utilization { gpu: 0, memory: 0 };
        let rc = unsafe { (self.nvml.utilization)(self.handle, &mut u) };
        (rc == NVML_SUCCESS).then_some(u)
    }

    pub fn temperature(&self) -> Option<u32> {
        let mut temp: c_uint = 0;
        let rc = unsafe { (self.nvml.temperature)(self.handle, NVML_TEMPERATURE_GPU, &mut temp) };
        (rc == NVML_SUCCESS).then_some(temp)
    }

    pub fn running_graphics_processes(&self) -> Option<Vec<ProcessInfo>> {
        self.running_processes(self.nvml.graphics_processes?)
    }

    pub fn running_compute_processes(&self) -> Option<Vec<ProcessInfo>> {
        self.running_processes(self.nvml.compute_processes?)
    }

    fn running_processes(&self, f: FnDeviceGetProcesses) -> Option<Vec<ProcessInfo>> {
        let mut count: c_uint = 0;
        let rc = unsafe { f(self.handle, &mut count, ptr::null_mut()) };
        if rc != NVML_SUCCESS && rc != NVML_ERROR_INSUFFICIENT_SIZE {
            return None;
        }
        if count == 0 {
            return Some(Vec::new());
        }
        // Headroom for processes that start between the count and data queries.
        count += 5;
        let mut raw = vec![
            RawProcessInfo {
                pid: 0,
                used_gpu_memory: 0,
                gpu_instance_id: 0,
                compute_instance_id: 0,
            };
            count as usize
        ];
        let rc = unsafe { f(self.handle, &mut count, raw.as_mut_ptr()) };
        if rc != NVML_SUCCESS {
            return None;
        }
        raw.truncate(count as usize);
        Some(
            raw.into_iter()
                .map(|p| ProcessInfo {
                    pid: p.pid,
                    used_gpu_memory: (p.used_gpu_memory != NVML_VALUE_NOT_AVAILABLE)
                        .then_some(p.used_gpu_memory),
                })
                .collect(),
        )
    }

    pub fn process_utilization_stats(
        &self,
        last_seen_timestamp: Option<u64>,
    ) -> Result<Vec<ProcessUtilizationSample>, Error> {
        let f = self.nvml.process_utilization.ok_or(Error::Other)?;
        let since = last_seen_timestamp.unwrap_or(0);
        let mut count: c_uint = 0;
        let rc = unsafe { f(self.handle, ptr::null_mut(), &mut count, since) };
        match rc {
            NVML_SUCCESS | NVML_ERROR_INSUFFICIENT_SIZE => {}
            NVML_ERROR_NOT_FOUND => return Err(Error::NotFound),
            _ => return Err(Error::Other),
        }
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut samples = vec![
            ProcessUtilizationSample {
                pid: 0,
                timestamp: 0,
                sm_util: 0,
                mem_util: 0,
                enc_util: 0,
                dec_util: 0,
            };
            count as usize
        ];
        let rc = unsafe { f(self.handle, samples.as_mut_ptr(), &mut count, since) };
        match rc {
            NVML_SUCCESS => {
                samples.truncate(count as usize);
                Ok(samples)
            }
            NVML_ERROR_NOT_FOUND => Err(Error::NotFound),
            _ => Err(Error::Other),
        }
    }
}

struct Library(*mut c_void);

#[cfg(target_os = "linux")]
impl Library {
    fn open() -> Option<Self> {
        for name in [c"libnvidia-ml.so.1", c"libnvidia-ml.so"] {
            let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
            if !handle.is_null() {
                return Some(Library(handle));
            }
        }
        None
    }

    unsafe fn symbol<T: Copy>(&self, name: &[u8]) -> Option<T> {
        let ptr = unsafe { libc::dlsym(self.0, name.as_ptr().cast()) };
        (!ptr.is_null()).then(|| unsafe { mem::transmute_copy(&ptr) })
    }
}

#[cfg(target_os = "linux")]
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            libc::dlclose(self.0);
        }
    }
}

#[cfg(target_os = "windows")]
impl Library {
    fn open() -> Option<Self> {
        use windows_sys::Win32::System::LibraryLoader::LoadLibraryA;
        let handle = unsafe { LoadLibraryA(c"nvml.dll".as_ptr().cast()) };
        (!handle.is_null()).then_some(Library(handle))
    }

    unsafe fn symbol<T: Copy>(&self, name: &[u8]) -> Option<T> {
        use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
        let ptr = unsafe { GetProcAddress(self.0, name.as_ptr()) }?;
        Some(unsafe { mem::transmute_copy(&ptr) })
    }
}

#[cfg(target_os = "windows")]
impl Drop for Library {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::FreeLibrary;
        unsafe {
            FreeLibrary(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_struct_sizes_match_nvml() {
        #[cfg(target_os = "linux")]
        {
            assert_eq!(mem::size_of::<MemoryInfo>(), 24);
            assert_eq!(mem::size_of::<Utilization>(), 8);
        }
        assert_eq!(mem::size_of::<RawProcessInfo>(), 24);
        assert_eq!(mem::size_of::<ProcessUtilizationSample>(), 32);
    }
}

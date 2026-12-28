use std::{ffi::c_void, mem, ptr::null_mut};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{FreeLibrary, FILETIME, HMODULE},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::GetSystemTimes,
        },
    },
};
type Device = *mut c_void;
type Simple = unsafe extern "C" fn() -> i32;
type DeviceFn = unsafe extern "C" fn(u32, *mut Device) -> i32;
type Sample = unsafe extern "C" fn(Device, *mut [u32; 2]) -> i32;
struct Nvidia {
    module: HMODULE,
    device: Device,
    read: Sample,
    shutdown: Simple,
}
impl Nvidia {
    fn open() -> Option<Self> {
        unsafe {
            let module = LoadLibraryExW(w!("nvml.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if module.is_null() {
                return None;
            }
            // Resolve every symbol before initializing the optional vendor library.
            let result = (|| {
                let init: Simple =
                    mem::transmute(GetProcAddress(module, c"nvmlInit_v2".as_ptr().cast())?);
                let shutdown: Simple =
                    mem::transmute(GetProcAddress(module, c"nvmlShutdown".as_ptr().cast())?);
                let device_fn: DeviceFn = mem::transmute(GetProcAddress(
                    module,
                    c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast(),
                )?);
                let read: Sample = mem::transmute(GetProcAddress(
                    module,
                    c"nvmlDeviceGetUtilizationRates".as_ptr().cast(),
                )?);
                if init() != 0 {
                    return None;
                }
                let mut device = null_mut();
                if device_fn(0, &mut device) != 0 {
                    shutdown();
                    return None;
                }
                Some(Self {
                    module,
                    device,
                    read,
                    shutdown,
                })
            })();
            if result.is_none() {
                FreeLibrary(module);
            }
            result
        }
    }
    fn value(&self) -> Option<u32> {
        let mut out = [0; 2];
        unsafe { ((self.read)(self.device, &mut out) == 0).then_some(out[0]) }
    }
}
impl Drop for Nvidia {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
            FreeLibrary(self.module);
        }
    }
}
pub struct Metrics {
    gpu: Option<Nvidia>,
    prev: Option<(u64, u64)>,
}
impl Metrics {
    pub fn new() -> Self {
        let mut s = Self {
            gpu: Nvidia::open(),
            prev: None,
        };
        s.sample();
        s
    }
    pub fn sample(&mut self) -> [Option<u32>; 3] {
        unsafe {
            let mut m: MEMORYSTATUSEX = mem::zeroed();
            m.dwLength = mem::size_of_val(&m) as u32;
            let ram = (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.dwMemoryLoad);
            let mut idle: FILETIME = mem::zeroed();
            let (mut kernel, mut user) = (idle, idle);
            let ticks = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) | v.dwLowDateTime as u64;
            let mut cpu = None;
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                let total = ticks(kernel) + ticks(user);
                let free = ticks(idle);
                if let Some((t, f)) = self.prev.replace((total, free)) {
                    let dt = total.saturating_sub(t);
                    let busy = dt.saturating_sub(free.saturating_sub(f));
                    cpu = (busy * 100 + dt / 2).checked_div(dt).map(|p| p as u32);
                }
            }
            [cpu, self.gpu.as_ref().and_then(Nvidia::value), ram]
        }
    }
}

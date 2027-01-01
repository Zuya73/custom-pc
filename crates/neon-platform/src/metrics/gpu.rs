//! Read-only GPU telemetry. All calls run on the metrics worker. No subprocess,
//! elevation, driver installation or persistent device handle outside that worker.
use super::{Memory, Snapshot};
use std::{
    collections::HashMap,
    ffi::c_void,
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTER_PERFDATA,
    D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO,
    KMTQAITYPE_ADAPTERPERFDATA,
};
use windows_sys::Win32::Foundation::LUID;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
            Performance::*,
        },
    },
};

const WDDM_RETRY: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(super) struct Gpu {
    nvidia: Option<Nvidia>,
    windows: Option<Counters>,
    retry_nv: Option<Instant>,
    retry_windows: Option<Instant>,
}
impl Gpu {
    pub(super) fn sample(&mut self, s: &mut Snapshot) {
        // Clear only our own fields, including readings unsupported by this driver.
        s.gpu_c = None;
        s.gpu_clock = None;
        s.gpu_hot = None;
        s.gpu_fans = [None; 2];
        s.vram = None;
        s.power[1] = None;
        s.usage[1] = None;
        s.clocks[1] = None;
        s.silicon[3] = None;
        if self.nvidia.is_none()
            && self
                .retry_nv
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
        {
            self.nvidia = Nvidia::open();
            self.retry_nv = Some(Instant::now());
        }
        if let Some(nv) = &self.nvidia {
            if nv.read(s) {
                self.windows = None;
                self.retry_windows = None;
                return;
            }
            // Lost device/reset. Discard the handle and allow Windows to take over.
            self.nvidia = None;
            s.gpu_fans = [None; 2];
            s.clocks[1] = None;
            s.silicon[3] = None;
            self.retry_nv = Some(Instant::now());
        }
        if self.windows.as_ref().is_none_or(|c| c.misses >= 5)
            && self.retry_windows.is_none_or(|t| t.elapsed() >= WDDM_RETRY)
        {
            self.windows = Counters::open();
            self.retry_windows = Some(Instant::now());
        }
        if let Some(counters) = self.windows.as_mut() {
            counters.read(s);
        }
    }
}

fn memory(used: u64, total: u64) -> Option<Memory> {
    (total > 0 && total <= 1_u64 << 44 && used <= total).then_some(Memory { used, total })
}

// ABI from NVIDIA nvml.h. Versioned structures include the size in their low
// 24 bits. NVML reports milliwatts, bytes and MHz. It never gives RPM via %.
type Device = *mut c_void;
type Simple = unsafe extern "C" fn() -> i32;
type Count = unsafe extern "C" fn(*mut u32) -> i32;
type ByIndex = unsafe extern "C" fn(u32, *mut Device) -> i32;
type Read<T> = unsafe extern "C" fn(Device, *mut T) -> i32;
type Indexed = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
type Fields = unsafe extern "C" fn(Device, i32, *mut Field) -> i32;
#[repr(C)]
#[derive(Default)]
struct Vram {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}
#[repr(C)]
#[derive(Default)]
struct LegacyMemory {
    total: u64,
    free: u64,
    used: u64,
}
#[repr(C)]
#[derive(Default)]
struct Fan {
    version: u32,
    fan: u32,
    speed: u32,
}
#[repr(C)]
#[derive(Default)]
struct Temp {
    version: u32,
    sensor: u32,
    c: i32,
}
#[repr(C)]
#[derive(Default)]
struct Field {
    id: u32,
    scope: u32,
    timestamp: i64,
    latency: i64,
    kind: u32,
    status: i32,
    value: u64,
}
const fn version<T>(n: u32) -> u32 {
    (n << 24) | size_of::<T>() as u32
}
struct Driver {
    module: HMODULE,
    shutdown: Option<Simple>,
}
impl Drop for Driver {
    fn drop(&mut self) {
        unsafe {
            if let Some(shutdown) = self.shutdown {
                shutdown();
            }
            FreeLibrary(self.module);
        }
    }
}
// Keep the DLL alive for the lifetime of every resolved function. No symbol
// or path comes from user input. Missing optional exports affect one metric.
macro_rules! symbol {
    ($lib:expr, $name:literal,$ty:ty) => {{
        let p = GetProcAddress($lib.module, concat!($name, "\0").as_ptr());
        p.map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(f))
    }};
}
struct Nvidia {
    driver: Driver,
    device: Device,
}
impl Nvidia {
    fn open() -> Option<Self> {
        unsafe {
            let module = LoadLibraryExW(w!("nvml.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if module.is_null() {
                return None;
            }
            let mut driver = Driver {
                module,
                shutdown: None,
            };
            let init = symbol!(driver, "nvmlInit_v2", Simple)?;
            let shutdown = symbol!(driver, "nvmlShutdown", Simple)?;
            let count = symbol!(driver, "nvmlDeviceGetCount_v2", Count)?;
            let get = symbol!(driver, "nvmlDeviceGetHandleByIndex_v2", ByIndex)?;
            if init() != 0 {
                return None;
            }
            driver.shutdown = Some(shutdown);
            let mut n = 0;
            if count(&mut n) != 0 {
                return None;
            }
            for i in 0..n.min(32) {
                let mut device = null_mut();
                if get(i, &mut device) == 0 && !device.is_null() {
                    return Some(Self { driver, device });
                }
            }
            None
        }
    }
    fn vram(&self) -> Option<Memory> {
        unsafe {
            if let Some(read) = symbol!(self.driver, "nvmlDeviceGetMemoryInfo_v2", Read<Vram>) {
                let mut m = Vram {
                    version: version::<Vram>(2),
                    ..Default::default()
                };
                if read(self.device, &mut m) == 0 {
                    return memory(m.used, m.total);
                }
            }
            let read = symbol!(self.driver, "nvmlDeviceGetMemoryInfo", Read<LegacyMemory>)?;
            let mut m = LegacyMemory::default();
            if read(self.device, &mut m) != 0 {
                return None;
            }
            memory(m.used, m.total)
        }
    }
    fn temperature(&self) -> Option<i32> {
        unsafe {
            if let Some(read) = symbol!(self.driver, "nvmlDeviceGetTemperatureV", Read<Temp>) {
                let mut t = Temp {
                    version: version::<Temp>(1),
                    ..Default::default()
                };
                if read(self.device, &mut t) == 0 && (-40..=150).contains(&t.c) {
                    return Some(t.c);
                }
            }
            let read = symbol!(self.driver, "nvmlDeviceGetTemperature", Indexed)?;
            let mut value = 0;
            (read(self.device, 0, &mut value) == 0 && value <= 150).then_some(value as i32)
        }
    }
    fn memory_temp(&self) -> Option<i32> {
        unsafe {
            let read = symbol!(self.driver, "nvmlDeviceGetFieldValues", Fields)?;
            // NVML_FI_DEV_MEMORY_TEMP is memory junction temperature, not GPU hot spot.
            let mut t = Field {
                id: 82,
                status: -1,
                ..Default::default()
            };
            if read(self.device, 1, &mut t) != 0 || t.status != 0 {
                return None;
            }
            let value = match t.kind {
                1 | 2 | 5 => t.value as u32 as u64,
                3 | 4 => t.value,
                _ => return None,
            };
            (1..=150).contains(&value).then_some(value as i32)
        }
    }
    fn fans(&self) -> [Option<u32>; 2] {
        unsafe {
            let mut count = 2;
            if let Some(get) = symbol!(self.driver, "nvmlDeviceGetNumFans", Read<u32>) {
                if get(self.device, &mut count) != 0 {
                    count = 2
                }
            }
            let read = symbol!(self.driver, "nvmlDeviceGetFanSpeedRPM", Read<Fan>);
            std::array::from_fn(|i| {
                if i >= count as usize {
                    return None;
                }
                let mut f = Fan {
                    version: version::<Fan>(1),
                    fan: i as u32,
                    speed: 0,
                };
                (read?(self.device, &mut f) == 0 && f.speed <= 30000).then_some(f.speed)
            })
        }
    }
    fn read(&self, s: &mut Snapshot) -> bool {
        unsafe {
            if let Some(get) = symbol!(self.driver, "nvmlDeviceGetUtilizationRates", Read<[u32; 2]>)
            {
                let mut u = [0; 2];
                if get(self.device, &mut u) == 0 && u[0] <= 100 {
                    s.usage[1] = Some(u[0]);
                }
            }
            if let Some(get) = symbol!(self.driver, "nvmlDeviceGetClockInfo", Indexed) {
                let clk = |id| {
                    let mut mhz = 0;
                    (get(self.device, id, &mut mhz) == 0 && (1..=50000).contains(&mhz))
                        .then_some(mhz)
                };
                s.gpu_clock = clk(0);
                s.clocks[1] = clk(2);
            }
            if let Some(get) = symbol!(self.driver, "nvmlDeviceGetPowerUsage", Read<u32>) {
                let mut mw = 0;
                if get(self.device, &mut mw) == 0 && mw <= 4_000_000 {
                    s.power[1] = Some((mw + 500) / 1000)
                }
            }
            s.gpu_c = self.temperature();
            s.silicon[3] = self.memory_temp();
            s.gpu_fans = self.fans();
            s.vram = self.vram();
            s.usage[1].is_some()
                || s.gpu_c.is_some()
                || s.vram.is_some()
                || s.gpu_clock.is_some()
                || s.power[1].is_some()
        }
    }
}

// Fallback for WDDM hardware, including AMD and Intel. Match the same adapter
// in both queries and never count shared system RAM as dedicated VRAM.
struct Query(isize);
impl Drop for Query {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.0);
        }
    }
}
// WDDM reports the physical adapter's temperature in tenths of °C, but
// power in tenths of *percent*, so do not feed it into our watts field.
fn perf(id: LUID, s: &mut Snapshot) {
    unsafe {
        let mut open = D3DKMT_OPENADAPTERFROMLUID {
            AdapterLuid: id,
            hAdapter: 0,
        };
        if D3DKMTOpenAdapterFromLuid(&mut open) != 0 {
            return;
        }
        let mut data: D3DKMT_ADAPTER_PERFDATA = std::mem::zeroed();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: open.hAdapter,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: std::ptr::addr_of_mut!(data).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
        };
        let status = D3DKMTQueryAdapterInfo(&mut query);
        D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: open.hAdapter,
        });
        if status == 0 {
            apply_perf(data.Temperature, data.MemoryFrequency, data.FanRPM, s)
        }
    }
}
fn apply_perf(temp: u32, hz: u64, fan: u32, s: &mut Snapshot) {
    // Unsupported readings are often returned as all-zero records.
    if (10..=1500).contains(&temp) {
        s.gpu_c = Some(((temp + 5) / 10) as i32)
    }
    if (1_000_000..=50_000_000_000).contains(&hz) {
        s.clocks[1] = Some(((hz + 500_000) / 1_000_000) as u32)
    }
    if (1..=30_000).contains(&fan) {
        s.gpu_fans[0] = Some(fan)
    }
}
#[derive(Default)]
struct Handles {
    engines: isize,
    mem: isize,
    attempted: Option<Instant>,
}
impl Handles {
    // Either provider can still be starting at sign-in. Readings from the
    // other one keep the query alive, so retry only missing handles in place.
    fn connect(&mut self, now: Instant, mut add: impl FnMut(*const u16) -> isize) {
        if (self.engines != 0 && self.mem != 0)
            || self
                .attempted
                .is_some_and(|at| now.duration_since(at) < WDDM_RETRY)
        {
            return;
        }
        self.attempted = Some(now);
        if self.engines == 0 {
            self.engines = add(w!("\\GPU Engine(*)\\Utilization Percentage"));
        }
        if self.mem == 0 {
            self.mem = add(w!("\\GPU Adapter Memory(*)\\Dedicated Usage"));
        }
    }
}
struct Counters {
    id: LUID,
    query: Option<Query>,
    handles: Handles,
    luid: String,
    total: u64,
    buffer: Vec<u64>,
    misses: u8,
}
impl Counters {
    fn open() -> Option<Self> {
        let (_, id, total) = Self::adapters()?
            .into_iter()
            .rev()
            .max_by_key(|row| row.2)?;
        Some(Self::for_adapter(id, total))
    }
    fn adapters() -> Option<Vec<(u32, LUID, u64)>> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut adapters = Vec::new();
            for i in 0..64 {
                let Ok(device) = factory.EnumAdapters1(i) else {
                    break;
                };
                let Ok(desc) = device.GetDesc1() else {
                    continue;
                };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
                    || !matches!(desc.VendorId, 0x10de | 0x1002 | 0x8086)
                {
                    continue;
                }
                let total = desc.DedicatedVideoMemory as u64;
                adapters.push((
                    desc.VendorId,
                    LUID {
                        LowPart: desc.AdapterLuid.LowPart,
                        HighPart: desc.AdapterLuid.HighPart,
                    },
                    total,
                ));
            }
            Some(adapters)
        }
    }
    fn for_adapter(id: LUID, total: u64) -> Self {
        unsafe {
            let luid = format!(
                "luid_0x{:08x}_0x{:08x}_phys_0",
                id.HighPart as u32, id.LowPart
            );
            let mut q = 0;
            let query = (PdhOpenQueryW(null(), 0, &mut q) == 0).then(|| Query(q));
            Self {
                id,
                query,
                handles: Handles::default(),
                luid,
                total,
                buffer: Vec::new(),
                misses: 0,
            }
        }
    }
    fn read(&mut self, s: &mut Snapshot) {
        perf(self.id, s);
        if let Some(q) = &self.query {
            self.handles.connect(Instant::now(), |path| {
                let mut handle = 0;
                if unsafe { PdhAddEnglishCounterW(q.0, path, 0, &mut handle) } == 0 {
                    handle
                } else {
                    0
                }
            });
        }
        if self
            .query
            .as_ref()
            .is_none_or(|q| unsafe { PdhCollectQueryData(q.0) } != 0)
        {
            self.misses = self.misses.saturating_add(1);
            return;
        }
        let mut engines = HashMap::<u32, f64>::new();
        array(self.handles.engines, &mut self.buffer, |name, pct| {
            if let Some(i) = engine(name, &self.luid) {
                *engines.entry(i).or_default() += pct;
            }
        });
        s.usage[1] = busiest(&engines);
        array(self.handles.mem, &mut self.buffer, |name, bytes| {
            if name.eq_ignore_ascii_case(&self.luid) {
                s.vram = memory(bytes as u64, self.total)
            }
        });
        if s.usage[1].is_none() && s.vram.is_none() {
            self.misses = self.misses.saturating_add(1)
        } else {
            self.misses = 0;
        }
    }
}
fn engine(name: &str, luid: &str) -> Option<u32> {
    let (_, tail) = name.split_once("_luid_")?;
    let id = luid.strip_prefix("luid_")?;
    let rest = tail.get(id.len()..)?;
    if !tail.get(..id.len())?.eq_ignore_ascii_case(id) {
        return None;
    }
    rest.strip_prefix("_eng_")?.split_once('_')?.0.parse().ok()
}
fn busiest(engines: &HashMap<u32, f64>) -> Option<u32> {
    engines
        .values()
        .copied()
        .reduce(f64::max)
        .map(|p| p.round().clamp(0., 100.) as u32)
}
fn array(counter: isize, storage: &mut Vec<u64>, mut accept: impl FnMut(&str, f64)) {
    if counter == 0 {
        return;
    }
    unsafe {
        let mut count = 0;
        let mut bytes = 0;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, null_mut())
            != PDH_MORE_DATA
            || !(1..=16_777_216).contains(&bytes)
        {
            return;
        }
        storage.resize((bytes as usize).div_ceil(8), 0);
        let base = storage.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let capacity = storage.len() * 8;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, base) != 0
            || count as usize > capacity / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()
        {
            return;
        }
        let end = base as usize + capacity;
        for i in 0..count as usize {
            let row = base.add(i).read();
            if !matches!(
                row.FmtValue.CStatus,
                PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
            ) {
                continue;
            }
            let value = row.FmtValue.Anonymous.doubleValue;
            let ptr = row.szName as usize;
            if !value.is_finite()
                || value < 0.
                || ptr < base as usize
                || ptr >= end
                || !ptr.is_multiple_of(2)
            {
                continue;
            }
            let buf = std::slice::from_raw_parts(row.szName, ((end - ptr) / 2).min(512));
            if let Some(n) = buf.iter().position(|v| *v == 0) {
                accept(&String::from_utf16_lossy(&buf[..n]), value)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_wddm_startup_retries_only_the_missing_counter() {
        let t = Instant::now();
        for missing in [0, 1] {
            let mut handles = Handles::default();
            let mut initial = [11, 22];
            initial[missing] = 0;
            let mut first = initial.into_iter();
            handles.connect(t, |_| first.next().unwrap());
            assert_eq!([handles.engines, handles.mem], initial);
            handles.connect(t + WDDM_RETRY - Duration::from_millis(1), |_| {
                panic!("early retry")
            });
            let mut retry = std::iter::once(33);
            handles.connect(t + WDDM_RETRY, |_| retry.next().unwrap());
            initial[missing] = 33;
            assert_eq!([handles.engines, handles.mem], initial);
            handles.connect(t + WDDM_RETRY * 2, |_| panic!("duplicate counter"));
        }
    }
    #[test]
    fn wddm_units() {
        let mut s = Snapshot::default();
        apply_perf(0, 0, 0, &mut s);
        apply_perf(u32::MAX, u64::MAX, u32::MAX, &mut s);
        assert_eq!((s.gpu_c, s.clocks[1], s.gpu_fans[0]), (None, None, None));
        apply_perf(475, 2_100_000_000, 800, &mut s);
        assert_eq!(
            (s.gpu_c, s.clocks[1], s.gpu_fans[0]),
            (Some(48), Some(2100), Some(800))
        );
        assert_eq!(s.power[1], None);
    }
    #[test]
    fn units_and_abi() {
        assert_eq!(version::<Vram>(2), 0x02000028);
        assert_eq!(version::<Fan>(1), 0x0100000c);
        assert_eq!(size_of::<Field>(), 40);
        assert!(memory(5, 4).is_none());
        assert!(memory(0, 0).is_none());
        assert!(memory(4, u64::MAX).is_none());
        assert_eq!(memory(1, 8).unwrap().total, 8);
    }
    #[test]
    fn one_adapter_one_busiest_engine() {
        let luid = "luid_0x00000000_0x000000ab_phys_0";
        let mut engines = HashMap::new();
        for (id, idx, val) in [
            (0xab, 1, 25.),
            (0xab, 1, 30.),
            (0xab, 2, 34.),
            (0xbc, 1, 60.),
        ] {
            let instance =
                format!("pid_800_luid_0x00000000_0x{id:08X}_phys_0_eng_{idx}_engtype_3D");
            if let Some(n) = engine(&instance, luid) {
                *engines.entry(n).or_default() += val;
            }
        }
        assert_eq!(busiest(&engines), Some(55));
        assert_eq!(busiest(&HashMap::new()), None);
    }
    #[test]
    #[ignore = "Read-only diagnostics for NVML and PDH, no hardware changes."]
    fn live_read_only() {
        let mut gpu = Gpu::default();
        let mut s = Snapshot::default();
        gpu.sample(&mut s);
        println!(
            "NVML={} usage={:?} temp={:?} MHz={:?}/{:?} W={:?} RPM={:?} VRAM={:?} mem_temp={:?}",
            gpu.nvidia.is_some(),
            s.usage[1],
            s.gpu_c,
            s.gpu_clock,
            s.clocks[1],
            s.power[1],
            s.gpu_fans,
            s.vram,
            s.silicon[3]
        );
        if gpu.nvidia.is_some() {
            assert!(s.usage[1].is_some() || s.gpu_c.is_some() || s.vram.is_some())
        }
        for (vendor, id, total) in Counters::adapters().unwrap_or_default() {
            let mut pdh = Counters::for_adapter(id, total);
            let mut windows = Snapshot::default();
            pdh.read(&mut windows);
            std::thread::sleep(Duration::from_millis(750));
            windows = Snapshot::default();
            pdh.read(&mut windows);
            println!(
                "vendor={vendor:X} PDH usage={:?} memory={:?} WDDM temp={:?} mem_clock={:?} fan={:?}",
                windows.usage[1], windows.vram, windows.gpu_c, windows.clocks[1], windows.gpu_fans
            );
            assert!(windows.usage[1].is_none_or(|v| v <= 100));
        }
    }
}

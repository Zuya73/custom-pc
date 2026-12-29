//! Windows counters sampled on the monitoring worker, without external utilities.
use super::{memory_usage, Duration, Instant, Memory, Snapshot};
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
    System::{
        Performance::*,
        Power::*,
        ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION},
        SystemInformation::*,
        Threading::{
            GetActiveProcessorCount, GetActiveProcessorGroupCount, GetSystemTimes,
            ALL_PROCESSOR_GROUPS,
        },
    },
};

#[derive(Clone, Copy)]
struct Cpu {
    idle: u64,
    total: u64,
}
impl Cpu {
    fn read() -> Option<Self> {
        fn ticks(t: FILETIME) -> u64 {
            (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
        }
        unsafe {
            let (mut idle, mut kernel, mut user) = (zeroed(), zeroed(), zeroed());
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
                return None;
            }
            // Kernel already includes idle time.
            Some(Self {
                idle: ticks(idle),
                total: ticks(kernel).checked_add(ticks(user))?,
            })
        }
    }
    fn usage(self, prev: Self) -> Option<u32> {
        let dt = self.total.checked_sub(prev.total)?;
        let busy = dt.checked_sub(self.idle.checked_sub(prev.idle)?)?;
        (dt > 0).then(|| (busy as f64 * 100. / dt as f64).round() as u32)
    }
}

fn memory() -> Option<Memory> {
    unsafe {
        let mut m: MEMORYSTATUSEX = zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0
            || m.ullTotalPhys == 0
            || m.ullAvailPhys > m.ullTotalPhys
        {
            let mut p: PERFORMANCE_INFORMATION = zeroed();
            if GetPerformanceInfo(&mut p, size_of::<PERFORMANCE_INFORMATION>() as u32) == 0
                || p.PageSize == 0
                || p.PhysicalTotal == 0
            {
                return None;
            }
            return Some(Memory {
                used: p
                    .PhysicalTotal
                    .checked_sub(p.PhysicalAvailable)?
                    .checked_mul(p.PageSize)? as u64,
                total: p.PhysicalTotal.checked_mul(p.PageSize)? as u64,
            });
        }
        Some(Memory {
            total: m.ullTotalPhys,
            used: m.ullTotalPhys.checked_sub(m.ullAvailPhys)?,
        })
    }
}
fn battery(flag: u8, percent: u8) -> Option<u32> {
    (flag & 128 == 0 && percent <= 100).then_some(percent as u32)
}

#[derive(Clone, Copy)]
struct Link {
    id: u64,
    down: u64,
    up: u64,
}
fn links() -> Vec<Link> {
    unsafe {
        let mut table = null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return Vec::new();
        }
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let result = rows
            .iter()
            .filter(|row| row.OperStatus == IfOperStatusUp && row.Type != IF_TYPE_SOFTWARE_LOOPBACK)
            .map(|r| Link {
                id: r.InterfaceLuid.Value,
                down: r.InOctets,
                up: r.OutOctets,
            })
            .collect();
        FreeMibTable(table.cast());
        result
    }
}
// Keep both directions on the same link. Do not double count VPN traffic.
fn rates(old: &[Link], new: &[Link], elapsed: Duration) -> Option<(f64, f64)> {
    if elapsed.is_zero() {
        return None;
    }
    let divisor = 1024. * elapsed.as_secs_f64();
    new.iter()
        .filter_map(|n| {
            let p = old.iter().find(|p| p.id == n.id)?;
            Some((
                n.down.checked_sub(p.down)? as f64 / divisor,
                n.up.checked_sub(p.up)? as f64 / divisor,
            ))
        })
        .max_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)))
}

type Volumes = [Option<(char, u32, u32)>; 4];
fn volumes() -> Volumes {
    const FIXED: u32 = 3; // DRIVE_FIXED, skip remote and removable media
    const GIB: u64 = 1 << 30;
    let mut out = [None; 4];
    let mask = unsafe { GetLogicalDrives() };
    let drives = (b'A'..=b'Z')
        .filter(|letter| mask & (1 << (letter - b'A')) != 0)
        .filter_map(|letter| {
            let path = [letter as u16, 58, 92, 0];
            let (mut free, mut total) = (0, 0);
            unsafe {
                if GetDriveTypeW(path.as_ptr()) != FIXED
                    || GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, null_mut()) == 0
                    || total == 0
                    || free > total
                {
                    return None;
                }
            }
            Some((
                char::from(letter),
                (free / GIB) as u32,
                total.div_ceil(GIB) as u32,
            ))
        });
    for (slot, item) in out.iter_mut().zip(drives) {
        *slot = Some(item)
    }
    out
}

struct Counters {
    query: isize,
    load: Option<isize>,
    mhz: Option<isize>,
    performance: Option<isize>,
    idle: [Option<isize>; 4],
}
impl Drop for Counters {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
impl Counters {
    fn open(disks: Volumes) -> Option<Self> {
        let mut query = 0;
        if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
            return None;
        }
        let add = |path: &str| {
            let path: Vec<_> = path.encode_utf16().chain([0]).collect();
            let mut handle = 0;
            (unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut handle) } == 0)
                .then_some(handle)
        };
        let performance = add(r"\Processor Information(_Total)\% Processor Performance");
        let idle = disks.map(|d| add(&format!(r"\LogicalDisk({}:)\% Idle Time", d?.0)));
        Some(Self {
            query,
            load: add(r"\Processor Information(_Total)\% Processor Time"),
            mhz: add(r"\Processor Information(_Total)\Processor Frequency"),
            performance,
            idle,
        })
    }
    fn collect(&self, s: &mut Snapshot) -> Option<f64> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let value = |counter: Option<isize>| unsafe {
            // The bindings omit PDH_FMT_NOCAP100; preserve CPU boost above 100%.
            const NOCAP: u32 = 0x8000;
            let mut v = zeroed();
            if PdhGetFormattedCounterValue(counter?, PDH_FMT_DOUBLE | NOCAP, null_mut(), &mut v)
                != 0
                || !matches!(v.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA)
            {
                return None;
            }
            let x = v.Anonymous.doubleValue;
            (x.is_finite() && x >= 0.).then_some(x)
        };
        s.disk_activity = self
            .idle
            .map(|c| value(c).map(|p| 100 - p.min(100.).round() as u32));
        if s.usage[0].is_none() {
            s.usage[0] = value(self.load).map(|p| p.round().min(100.) as u32);
        }
        s.ghz = value(self.mhz)
            .filter(|v| *v > 0. && *v < 20_000.)
            .map(|v| v / 1000.);
        value(self.performance)
    }
}

fn frequency(cpus: &[PROCESSOR_POWER_INFORMATION], performance: Option<f64>) -> Option<f64> {
    if cpus.is_empty() {
        return None;
    }
    let mean = |f: fn(&PROCESSOR_POWER_INFORMATION) -> u32| {
        cpus.iter().map(|p| f(p) as f64).sum::<f64>() / (1000. * cpus.len() as f64)
    };
    // Relative performance is a time-window estimate, not the instantaneous
    // clock of a particular core. Fall back to the current OS power state.
    let boosted = performance.map(|p| mean(|c| c.MaxMhz) * p / 100.);
    boosted
        .into_iter()
        .chain([mean(|c| c.CurrentMhz)])
        .find(|v| *v > 0. && *v < 20.)
}

pub(super) struct Sampler {
    installed: Option<u64>,
    cores: Vec<PROCESSOR_POWER_INFORMATION>,
    previous: Option<(Instant, Option<Cpu>, Vec<Link>)>,
    counters: Option<Counters>,
    volumes: Volumes,
    refreshed: Option<Instant>,
}
impl Sampler {
    pub(super) fn new() -> Self {
        unsafe {
            let mut kib = 0;
            let installed = if GetPhysicallyInstalledSystemMemory(&mut kib) != 0 && kib > 0 {
                kib.checked_mul(1024)
            } else {
                None
            };
            let count = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) as usize;
            Self {
                installed,
                cores: vec![zeroed(); count],
                previous: None,
                counters: None,
                volumes: [None; 4],
                refreshed: None,
            }
        }
    }
    pub(super) fn sample(&mut self) -> Snapshot {
        let mut s = Snapshot {
            installed: self.installed,
            ram: memory(),
            uptime: unsafe { GetTickCount64() } / 60000,
            ..Default::default()
        };
        s.usage[2] = memory_usage(s.ram);
        let net = links();
        // GetSystemTimes covers only the calling group on large servers.
        let cpu = if unsafe { GetActiveProcessorGroupCount() } <= 1 {
            Cpu::read()
        } else {
            None
        };
        let now = Instant::now();
        if let Some((at, p, old)) = &self.previous {
            let elapsed = now.duration_since(*at);
            if elapsed <= Duration::from_secs(10) {
                s.usage[0] = cpu.zip(*p).and_then(|(a, b)| a.usage(b));
                s.network = rates(old.as_slice(), &net, elapsed);
            } else {
                self.counters = None;
                self.refreshed = None;
            }
        }
        self.previous = Some((now, cpu, net));
        if self
            .refreshed
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(10))
        {
            let drives = volumes();
            if self.counters.is_none()
                || drives.map(|d| d.map(|v| v.0)) != self.volumes.map(|d| d.map(|v| v.0))
            {
                self.counters = Counters::open(drives);
            }
            self.volumes = drives;
            self.refreshed = Some(now);
        }
        s.volumes = self.volumes;
        let performance = self.counters.as_ref().and_then(|q| q.collect(&mut s));
        unsafe {
            let mut status = zeroed();
            if GetSystemPowerStatus(&mut status) != 0 {
                s.battery = battery(status.BatteryFlag, status.BatteryLifePercent);
            }
            if !self.cores.is_empty()
                && CallNtPowerInformation(
                    ProcessorInformation,
                    null(),
                    0,
                    self.cores.as_mut_ptr().cast(),
                    std::mem::size_of_val(self.cores.as_slice()) as u32,
                ) == 0
            {
                s.ghz = frequency(&self.cores, performance).or(s.ghz);
            }
        }
        s
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_is_part_of_kernel() {
        let start = Cpu { idle: 5, total: 20 };
        assert_eq!(
            Cpu {
                idle: 80,
                total: 120
            }
            .usage(start),
            Some(25)
        );
        assert_eq!(start.usage(start), None);
        assert_eq!(
            Cpu {
                idle: 80,
                total: 30
            }
            .usage(start),
            None
        );
    }
    #[test]
    fn rates_exclude_resets_and_duplicate_links() {
        let link = |id, down, up| Link { id, down, up };
        let old = [link(1, 1024, 0), link(2, 512, 0)];
        let dt = Duration::from_secs(2);
        assert_eq!(
            rates(&old, &[link(2, 4608, 2048), link(1, 4096, 1024)], dt),
            Some((2., 1.))
        );
        assert_eq!(rates(&old, &[link(1, 1, 1), link(3, 4096, 2048)], dt), None);
    }
    #[test]
    fn boost_and_missing_readings() {
        let mut core: PROCESSOR_POWER_INFORMATION = unsafe { zeroed() };
        assert_eq!(frequency(&[core], None), None);
        core.MaxMhz = 4200;
        core.CurrentMhz = 2800;
        assert_eq!(frequency(&[core], Some(120.)), Some(5.04));
        assert_eq!(frequency(&[core], None), Some(2.8));
        assert_eq!(battery(128, 70), None);
        assert_eq!(battery(0, 255), None);
        assert_eq!(battery(1, 100), Some(100));
    }
    #[test]
    fn windows_read_only_sample() {
        let mut sampler = Sampler::new();
        let initial = sampler.sample();
        assert_eq!(initial.usage[0], None);
        assert_eq!(initial.network, None);
        std::thread::sleep(Duration::from_millis(650));
        let s = sampler.sample();
        assert!(s.ram.is_some_and(|m| m.used <= m.total && m.total > 0));
        assert!(s.usage[0].is_some_and(|v| v <= 100));
        assert!(s.disk_activity.iter().flatten().all(|v| *v <= 100));
        assert!(s.volumes.iter().flatten().all(|(_, a, b)| a <= b && *b > 0));
        println!(
            "CPU {:?}% {:?} GHz RAM {:?}% volumes {} activity {:?} network {} battery {}",
            s.usage[0],
            s.ghz,
            s.usage[2],
            s.volumes.iter().flatten().count(),
            s.disk_activity,
            s.network.is_some(),
            s.battery.is_some()
        );
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
}
pub fn memory_usage(mem: Option<Memory>) -> Option<u32> {
    let m = mem.filter(|m| m.total > 0 && m.used <= m.total)?;
    Some((100. * m.used as f64 / m.total as f64).round() as u32)
}
impl Snapshot {
    pub fn loads(&self) -> [Option<u32>; 4] {
        let [cpu, gpu, ram] = self.usage;
        [cpu, gpu, ram, memory_usage(self.vram)]
    }
}
pub fn gb(bytes: u64) -> String {
    let gib = bytes as f64 / 1_073_741_824.;
    format!("{gib:.1}").trim_end_matches(".0").replace('.', ",")
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Snapshot {
    pub cpu_c: Option<i32>,
    pub gpu_c: Option<i32>,
    pub ram_c: Option<i32>,
    pub dimms: [Option<i32>; 2],
    pub usage: [Option<u32>; 3],
    pub ghz: Option<f64>,
    pub vram: Option<Memory>,
    pub ram: Option<Memory>,
    pub installed: Option<u64>,
    pub board: Option<i32>,
    pub fps: Option<u32>,
    pub frames: [Option<u16>; 30],
    pub frametime_ms: Option<f32>,
    pub low_one: Option<u32>,
    pub silicon: [Option<i32>; 4],
    pub volts: [Option<f32>; 4],
    pub gpu_fans: [Option<u32>; 2],
    pub clocks: [Option<u32>; 2],
    pub gpu_clock: Option<u32>,
    pub gpu_hot: Option<i32>,
    pub drives: [Option<i32>; 4],
    pub disk_activity: [Option<u32>; 4],
    pub drive_secondary: [Option<i32>; 4],
    pub battery: Option<u32>,
    pub power: [Option<u32>; 2],
    pub fans: [Option<u32>; 4],
    pub volumes: [Option<(char, u32, u32)>; 4],
    pub network: Option<(f64, f64)>,
    pub uptime: u64,
    pub traffic: [Option<[f32; 2]>; 30],
    pub thermal: Thermal,
    pub history: [[Option<u8>; 4]; 30],
}

// Per-minute maxima, oldest first. Zero means missing. Encode °C+41
// so missing samples (including system sleep) never look like cold sensors.
#[derive(Clone, Copy, Debug)]
pub struct Thermal(pub [[u8; 3]; 60]);
impl Default for Thermal {
    fn default() -> Self {
        Self([[0; 3]; 60])
    }
}
impl Thermal {
    fn record(&mut self, elapsed: u64, values: [Option<i32>; 3]) {
        let shift = elapsed.min(60) as usize;
        self.0.rotate_left(shift);
        self.0[60 - shift..].fill([0; 3]);
        for (v, c) in self.0[59].iter_mut().zip(values) {
            if let Some(temp) = c.filter(|t| (-40..=150).contains(t)) {
                *v = (*v).max((temp + 41) as u8)
            }
        }
    }
}
#[test]
fn hour_peaks_skip_missing_minutes() {
    let mut t = Thermal::default();
    t.record(0, [Some(50), None, Some(40)]);
    t.record(0, [Some(40), Some(70), None]);
    t.record(2, [None; 3]);
    assert_eq!(t.0[57], [91, 111, 81]);
    assert_eq!(t.0[58], [0; 3]);
    t.record(60, [None; 3]);
    assert_eq!(t.0, [[0; 3]; 60]);
}
use std::time::{Duration, Instant};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        System::{Memory::*, SystemInformation::GetPhysicallyInstalledSystemMemory, Threading::*},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId},
    },
};
// AIDA64 may already be starting or have shared memory disabled. In either
// case avoid opening another copy and stealing focus from the desktop.
fn launch_once() {
    let path = std::path::Path::new(r"C:\Program Files (x86)\AIDA64\aida64.exe");
    if !path.is_file() {
        return;
    }
    unsafe extern "system" fn check(h: HWND, _: LPARAM) -> i32 {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return 1;
        }
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok != 0
            && String::from_utf16_lossy(&name[..len as usize])
                .rsplit('\\')
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case("aida64.exe"))
        {
            return 0;
        }
        1
    }
    if unsafe { EnumWindows(Some(check), 0) } != 0 && xml().is_none() {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}
fn xml() -> Option<String> {
    unsafe {
        let h = OpenFileMappingW(FILE_MAP_READ, 0, w!("AIDA64_SensorValues"));
        if h.is_null() {
            return None;
        }
        let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0);
        CloseHandle(h);
        if view.Value.is_null() {
            return None;
        }
        let mut info: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
        let mut data = Vec::new();
        let mut complete = false;
        if VirtualQuery(view.Value, &mut info, std::mem::size_of_val(&info)) != 0 {
            for i in 0..info.RegionSize.min(262144) {
                let c = view.Value.cast::<u8>().add(i).read_volatile();
                if c == 0 {
                    complete = true;
                    break;
                }
                data.push(c);
            }
        }
        UnmapViewOfFile(view);
        // The producer updates this NUL-terminated fragment in place.
        // Reject an incomplete frame and retry on the next poll.
        if !complete || data.is_empty() {
            return None;
        }
        let xml = String::from_utf8_lossy(&data);
        let fragment = xml.trim();
        if !fragment.starts_with('<')
            || !fragment.ends_with('>')
            || fragment.matches("<id>").count() != fragment.matches("</value>").count()
        {
            return None;
        }
        Some(xml.into_owned())
    }
}
fn parse(xml: &str) -> Snapshot {
    let mut vals = std::collections::HashMap::new();
    for row in xml.split("<id>").skip(1) {
        let Some((key, body)) = row.split_once("</id>") else {
            continue;
        };
        if let Some(n) = body
            .split_once("<value>")
            .and_then(|v| v.1.split_once("</value>"))
            .and_then(|v| {
                let raw = v.0.trim();
                if raw.contains(',') {
                    raw.replace(',', ".").parse::<f64>().ok()
                } else {
                    raw.parse::<f64>().ok()
                }
            })
            .filter(|v| v.is_finite())
        {
            vals.insert(key, n);
        }
    }
    let get = |key: &str| vals.get(key).copied();
    let temp = |key| {
        get(key)
            .filter(|v| (-40.0..=150.).contains(v))
            .map(|v| v.round() as i32)
    };
    let pct = |key| {
        get(key)
            .filter(|v| (0.0..=100.).contains(v))
            .map(|v| v.round() as u32)
    };
    let memory = |u, f| -> Option<Memory> {
        let (a, b) = (get(u)?, get(f)?);
        if a < 0. || b < 0. || a + b <= 0. || a + b > 1e9 {
            return None;
        }
        Some(Memory {
            used: (a * 1048576.) as u64,
            total: ((a + b) * 1048576.) as u64,
        })
    };
    let value = |key: &str, max: f64| {
        get(key)
            .filter(|v| (0.0..=max).contains(v))
            .map(|v| v.round() as u32)
    };
    let mut volumes = [None; 4];
    for (slot, volume) in volumes.iter_mut().zip(('A'..='Z').filter_map(|letter| {
        let free = value(&format!("SDRV{letter}FREESPC"), 1e8)?;
        let used = value(&format!("SDRV{letter}USEDSPC"), 1e8)?;
        Some((letter, free, used + free))
    })) {
        *slot = Some(volume);
    }
    // Select the busiest adapter rather than counting a VPN and its uplink twice.
    let network = (1..=16)
        .filter_map(|i| {
            let down = get(&format!("SNIC{i}DLRATE"))?;
            let up = get(&format!("SNIC{i}ULRATE"))?;
            (down >= 0. && up >= 0.).then_some((down, up))
        })
        .max_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
    let dimms = [temp("TDIMMTS2"), temp("TDIMMTS4")];
    // Never derive frame percentiles from the 2-second FPS snapshots. Only
    // use an explicit value published by the provider, if present.
    let timing = |keys: &[&str]| {
        keys.iter()
            .filter_map(|k| get(k))
            .find(|v| *v > 0. && *v <= 5000.)
    };
    Snapshot {
        low_one: timing(&["SRTSSFPS1LOW", "SRTSS1PLOW", "SRTSS1PERCENTLOW"])
            .map(|v| v.round() as u32),
        frametime_ms: timing(&["SRTSSFRAMETIME", "SRTSSFRAMETIMEMS"]).map(|v| v as f32),
        silicon: ["TCCD1", "TMOS", "TCHIP", "TGPU1MEM"].map(temp),
        volts: ["VCPU", "VSOC", "VGPU1", "VP12V"].map(|k| {
            get(k)
                .filter(|v| (0.01..=20.).contains(v))
                .map(|v| v as f32)
        }),
        gpu_fans: ["FGPU1", "FGPU1GPU2"].map(|k| value(k, 30000.)),
        clocks: ["SMEMCLK", "SGPU1MEMCLK"].map(|k| value(k, 50000.)),
        cpu_c: temp("TCPU").or_else(|| temp("TCPUDIO")),
        gpu_c: temp("TGPU1"),
        ram_c: dimms[0].zip(dimms[1]).map(|(a, b)| a.max(b)),
        dimms,
        usage: [pct("SCPUUTI"), pct("SGPU1UTI"), pct("SMEMUTI")],
        ghz: get("SCPUCLK")
            .filter(|v| *v > 0. && *v < 20000.)
            .map(|v| v / 1000.),
        vram: memory("SUSEDVMEM", "SFREEVMEM"),
        ram: memory("SUSEDMEM", "SFREEMEM"),
        board: temp("TMOBO"),
        fps: value("SRTSSFPS", 5000.).filter(|n| *n > 0),
        gpu_clock: value("SGPU1CLK", 10000.),
        gpu_hot: temp("TGPU1HOT"),
        disk_activity: ["SDSK1ACT", "SDSK2ACT", "SDSK3ACT", "SDSK4ACT"].map(pct),
        drive_secondary: ["THDD1TS2", "THDD2TS2", "THDD3TS2", "THDD4TS2"].map(temp),
        battery: pct("SBATT"),
        drives: ["THDD1", "THDD2", "THDD3", "THDD4"].map(temp),
        fans: ["FCHA1", "FCHA2", "FCHA4", "FCHA6"].map(|k| value(k, 30000.)),
        power: ["PCPUPKG", "PGPU1"].map(|k| value(k, 3000.)),
        network,
        volumes,
        ..Snapshot::default()
    }
}
// The UI requests one sample at a time. A suspended game or a sleeping PC
// must not leave pre-suspend readings queued for notifications on return.
pub struct Feed {
    requests: std::sync::mpsc::SyncSender<u64>,
    responses: std::sync::mpsc::Receiver<(u64, Snapshot, Duration)>,
    epoch: u64,
    due: Option<Instant>,
}
impl Feed {
    pub fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.due = Some(Instant::now());
    }
    pub fn poll(&mut self) -> Option<Snapshot> {
        while let Ok((epoch, sample, interval)) = self.responses.try_recv() {
            if epoch == self.epoch {
                self.due = Some(Instant::now() + interval);
                return Some(sample);
            }
        }
        if self.due.is_some_and(|at| Instant::now() >= at)
            && self.requests.try_send(self.epoch).is_ok()
        {
            self.due = None;
        }
        None
    }
}

#[test]
fn suspended_feed_discards_stale_readings_and_limits_requests() {
    let (requests, rx) = std::sync::mpsc::sync_channel(1);
    let (tx, responses) = std::sync::mpsc::channel();
    let mut feed = Feed {
        requests,
        responses,
        epoch: 0,
        due: Some(Instant::now()),
    };
    assert!(feed.poll().is_none());
    assert_eq!(rx.try_recv().unwrap(), 0);
    assert!(feed.poll().is_none() && rx.try_recv().is_err());
    feed.invalidate();
    tx.send((
        0,
        Snapshot {
            cpu_c: Some(95),
            ..Default::default()
        },
        Duration::ZERO,
    ))
    .unwrap();
    assert!(feed.poll().is_none());
    assert_eq!(rx.try_recv().unwrap(), 1);
    tx.send((
        1,
        Snapshot {
            cpu_c: Some(44),
            ..Default::default()
        },
        Duration::from_secs(2),
    ))
    .unwrap();
    assert_eq!(feed.poll().unwrap().cpu_c, Some(44));
    assert!(feed.poll().is_none() && rx.try_recv().is_err());
}

pub struct Metrics {
    installed: Option<u64>,
    previous: Option<(Instant, Snapshot)>,
    clock: Option<(Instant, String)>,
}
impl Metrics {
    pub fn new() -> Self {
        let mut kib = 0;
        let installed =
            (unsafe { GetPhysicallyInstalledSystemMemory(&mut kib) } != 0).then_some(kib * 1024);
        Self {
            installed,
            previous: None,
            clock: None,
        }
    }
    pub fn sample(&mut self) -> Snapshot {
        let mut sample = self.update(xml().as_deref(), Instant::now());
        sample.uptime =
            unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 60000;
        sample
    }
    fn update(&mut self, data: Option<&str>, now: Instant) -> Snapshot {
        // Only use the optional exported clock as a heartbeat. Real CPU
        // and RAM temperatures can legitimately stay unchanged for hours.
        let tick = data
            .and_then(|x| x.split_once("<id>STIME</id>"))
            .and_then(|(_, body)| body.split_once("<value>"))
            .and_then(|(_, v)| v.split_once("</value>"))
            .map(|(time, _)| time);
        let stalled = match (&self.clock, tick) {
            (Some((at, last)), Some(t)) if t == last => {
                now.duration_since(*at) > Duration::from_secs(20)
            }
            _ => {
                self.clock = tick.map(|t| (now, t.to_owned()));
                false
            }
        };
        let mut s = data.filter(|_| !stalled).map(parse).unwrap_or_default();
        s.installed = self.installed;
        if s.usage.iter().any(Option::is_some)
            || s.cpu_c.is_some()
            || s.gpu_c.is_some()
            || s.ram_c.is_some()
            || s.ram.is_some()
            || s.ghz.is_some()
            || s.vram.is_some()
        {
            self.previous = Some((now, s));
        } else if let Some((at, last)) = self.previous {
            if !stalled && now.duration_since(at) < Duration::from_secs(5) {
                return last;
            }
            self.previous = None;
        }
        s
    }
    pub fn worker() -> Feed {
        let (requests, work) = std::sync::mpsc::sync_channel(1);
        let (tx, responses) = std::sync::mpsc::channel();
        let _ = requests.try_send(0);
        std::thread::spawn(move || {
            let mut metrics = Self::new();
            if xml().is_none() {
                launch_once();
            }
            let started = Instant::now();
            let mut history = [[None; 4]; 30];
            let mut next = started;
            let mut traffic = [None; 30];
            let mut frames = [None; 30];
            let mut thermal = Thermal::default();
            let mut minute = 0;
            let mut last_epoch = 0;
            while let Ok(epoch) = work.recv() {
                if epoch != last_epoch {
                    metrics.previous = None;
                    metrics.clock = None;
                    last_epoch = epoch;
                }
                let mut s = metrics.sample();
                let now = Instant::now();
                if now >= next {
                    let elapsed = 1 + (now - next).as_secs() / 2;
                    let shift = (elapsed as usize).min(history.len());
                    frames.rotate_left(shift);
                    frames[30 - shift..].fill(None);
                    frames[29] = s.fps.map(|v| v as u16);
                    traffic.rotate_left(shift);
                    traffic[30 - shift..].fill(None);
                    traffic[29] = s.network.map(|(a, b)| [a as f32, b as f32]);
                    history.rotate_left(shift);
                    history[30 - shift..].fill([None; 4]);
                    history[29] = s.loads().map(|n| n.map(|v| v as u8));
                    next = now + Duration::from_secs(2);
                }
                let elapsed = (now - started).as_secs() / 60;
                thermal.record(elapsed - minute, [s.cpu_c, s.gpu_c, s.ram_c]);
                minute = elapsed;
                s.thermal = thermal;
                s.frames = frames;
                s.traffic = traffic;
                s.history = history;
                let loading =
                    metrics.previous.is_none() && started.elapsed() < Duration::from_secs(30);
                let interval = Duration::from_millis(if loading { 500 } else { 2000 });
                if tx.send((epoch, s, interval)).is_err() {
                    break;
                }
            }
        });
        Feed {
            requests,
            responses,
            epoch: 0,
            due: None,
        }
    }
}
#[test]
fn sensor_restart_and_clock_stall() {
    let mut m = Metrics {
        installed: Some(32 << 30),
        previous: None,
        clock: None,
    };
    let t = Instant::now();
    let data = "<id>STIME</id><value>12:01:00</value><id>TCPU</id><value>48,5</value>";
    assert_eq!(m.update(Some(data), t).cpu_c, Some(49));
    assert_eq!(m.update(None, t + Duration::from_secs(2)).cpu_c, Some(49));
    assert_eq!(m.update(None, t + Duration::from_secs(6)).cpu_c, None);
    assert_eq!(
        m.update(Some(data), t + Duration::from_secs(8)).cpu_c,
        Some(49)
    );
    assert_eq!(
        m.update(Some(data), t + Duration::from_secs(29)).cpu_c,
        None
    );
    assert_eq!(
        m.update(
            Some(&data.replace("12:01:00", "12:01:22")),
            t + Duration::from_secs(30)
        )
        .cpu_c,
        Some(49)
    );
}
#[test]
fn rejects_invalid_counters() {
    let s=parse("<id>TCPU</id><value>NaN</value><id>TCPUDIO</id><value>56</value><id>SGPU1UTI</id><value>102</value><id>SUSEDMEM</id><value>10</value><id>SFREEMEM</id><value>-1</value>");
    assert_eq!(s.cpu_c, Some(56));
    assert_eq!(s.usage[1], None);
    assert!(s.ram.is_none());
}
#[test]
fn sensors() {
    let a = "<id>TDIMMTS2</id><value>42.5</value>";
    assert_eq!(parse(a).ram_c, None);
    let b = parse(&format!(
        "{a}<id>TDIMMTS4</id><value>40</value><id>SCPUUTI</id><value>0</value>"
    ));
    assert_eq!(b.ram_c, Some(43));
    assert_eq!(b.usage[0], Some(0));
}
#[test]
fn secondary_sensors() {
    let s=parse("<id>TMOBO</id><value>45</value><id>PCPUPKG</id><value>50,9</value><id>SDRVCFREESPC</id><value>50</value><id>SDRVCUSEDSPC</id><value>120</value><id>SNIC1DLRATE</id><value>5</value><id>SNIC1ULRATE</id><value>2</value><id>SNIC3DLRATE</id><value>7</value><id>SNIC3ULRATE</id><value>1</value>");
    assert_eq!(s.board, Some(45));
    assert_eq!(s.power, [Some(51), None]);
    assert_eq!(s.volumes[0], Some(('C', 50, 170)));
    assert_eq!(s.network, Some((7., 1.)));
}
#[test]
fn game_data_does_not_invent_frames() {
    assert_eq!(parse("<id>SRTSSFPS</id><value>0</value>").fps, None);
    let s=parse("<id>SRTSSFPS</id><value>144</value><id>TGPU1HOT</id><value>73</value><id>SGPU1CLK</id><value>2535</value>");
    assert_eq!(
        (s.fps, s.gpu_hot, s.gpu_clock),
        (Some(144), Some(73), Some(2535))
    );
}

#[test]
fn explicit_and_missing_frame_sensors() {
    let s = parse("<id>SRTSSFPS</id><value>140</value>");
    assert_eq!((s.frametime_ms, s.low_one), (None, None));
    let s=parse("<id>SRTSSFRAMETIME</id><value>7,2</value><id>SRTSSFPS1LOW</id><value>65</value><id>TGPU1MEM</id><value>56</value><id>VCPU</id><value>1,12</value><id>TMOS</id><value>350</value>");
    assert_eq!((s.frametime_ms, s.low_one), (Some(7.2), Some(65)));
    assert_eq!(s.silicon, [None, None, None, Some(56)]);
    assert_eq!(s.volts[0], Some(1.12));
}

#[test]
fn disk_counters_and_battery_filter() {
    let s=parse("<id>SDSK1ACT</id><value>101</value><id>SDSK2ACT</id><value>14</value><id>THDD2TS2</id><value>44</value><id>SBATT</id><value>-1</value>");
    assert_eq!(s.disk_activity, [None, Some(14), None, None]);
    assert_eq!(s.drive_secondary, [None, Some(44), None, None]);
    assert!(s.battery.is_none());
}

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
#[path = "metrics_gpu.rs"]
mod gpu;
#[path = "metrics_system.rs"]
mod system;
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
    system: system::Sampler,
    gpu: gpu::Gpu,
}
impl Metrics {
    pub fn new() -> Self {
        Self {
            system: system::Sampler::new(),
            gpu: gpu::Gpu::default(),
        }
    }
    pub fn sample(&mut self) -> Snapshot {
        let mut s = self.system.sample();
        self.gpu.sample(&mut s);
        s
    }
    pub fn worker() -> Feed {
        let (requests, work) = std::sync::mpsc::sync_channel(1);
        let (tx, responses) = std::sync::mpsc::channel();
        let _ = requests.try_send(0);
        std::thread::spawn(move || {
            let mut metrics = Self::new();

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
                    metrics.system = system::Sampler::new();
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
                let loading = s.usage[0].is_none() && started.elapsed() < Duration::from_secs(30);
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

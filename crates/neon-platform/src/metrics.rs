//! Demand-driven sampling. Public readings have no Win32 handles.
pub use neon_core::metrics::{gb, memory_usage, CpuTemperatureSource, Memory, Snapshot, Thermal};
use std::time::{Duration, Instant};
mod cpu_temp;
mod gpu;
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
    cpu_temp: cpu_temp::Sampler,
}
impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}
impl Metrics {
    pub fn new() -> Self {
        Self {
            system: system::Sampler::new(),
            gpu: gpu::Gpu::default(),
            cpu_temp: cpu_temp::Sampler::default(),
        }
    }
    pub fn sample(&mut self) -> Snapshot {
        let mut s = self.system.sample();
        self.gpu.sample(&mut s);
        if let Some((source, degrees)) = self.cpu_temp.sample() {
            s.cpu_source = Some(source);
            s.cpu_c = Some(degrees);
        }
        s
    }
    pub fn cpu_temperature_pending(&self) -> bool {
        self.cpu_temp.pending()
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
            let mut thermal = neon_core::metrics::ThermalHistory::default();
            let mut last_epoch = 0;
            while let Ok(epoch) = work.recv() {
                if epoch != last_epoch {
                    metrics.system = system::Sampler::new();
                    metrics.cpu_temp.invalidate();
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
                let minute = |at: Instant| at.saturating_duration_since(started).as_secs() / 60;
                thermal.update(
                    minute(now),
                    metrics.cpu_temp.measured_at().map(minute),
                    &mut s,
                );
                s.frames = frames;
                s.traffic = traffic;
                s.history = history;
                let loading = s.usage[0].is_none() && started.elapsed() < Duration::from_secs(30);
                let interval = Duration::from_millis(if loading {
                    500
                } else if s.cpu_source.is_some() {
                    1000
                } else {
                    2000
                });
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

//! Demand-driven sampling. Public readings have no Win32 handles.
pub use neon_core::metrics::{gb, memory_usage, CpuTemperatureSource, Memory, Snapshot, Thermal};
use std::time::{Duration, Instant};
mod cpu_temp;
mod gpu;
mod system;
const MAX_SAMPLE_AGE: Duration = Duration::from_secs(3);

struct Response {
    epoch: u64,
    started: Instant,
    interval: Duration,
    cpu_until: Option<Instant>,
    sample: Snapshot,
}

// The UI requests one sample at a time. A suspended game or a sleeping PC
// must not leave pre-suspend readings queued for notifications on return.
pub struct Feed {
    requests: std::sync::mpsc::SyncSender<u64>,
    responses: std::sync::mpsc::Receiver<Response>,
    epoch: u64,
    due: Option<Instant>,
}
impl Feed {
    pub fn invalidate(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.due = Some(Instant::now());
    }
    pub fn poll(&mut self) -> Option<Snapshot> {
        self.poll_at(Instant::now())
    }
    fn poll_at(&mut self, now: Instant) -> Option<Snapshot> {
        while let Ok(mut response) = self.responses.try_recv() {
            if response.epoch != self.epoch {
                continue;
            }
            // A blocked UI or driver can delay the reply without a power event.
            if now.saturating_duration_since(response.started) > MAX_SAMPLE_AGE {
                self.due = Some(now);
                continue;
            }
            self.due = Some(response.started + response.interval);
            // A cached temperature may already be near its own deadline
            // when the rest of the snapshot is still fresh.
            if response.cpu_until.is_some_and(|until| now > until) {
                response.sample.cpu_c = None;
                response.sample.cpu_source = None;
            }
            return Some(response.sample);
        }
        if self.due.is_some_and(|at| now >= at) && self.requests.try_send(self.epoch).is_ok() {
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
    tx.send(Response {
        epoch: 0,
        started: Instant::now(),
        cpu_until: None,
        sample: Snapshot {
            cpu_c: Some(95),
            ..Default::default()
        },
        interval: Duration::ZERO,
    })
    .unwrap();
    assert!(feed.poll().is_none());
    assert_eq!(rx.try_recv().unwrap(), 1);
    tx.send(Response {
        epoch: 1,
        started: Instant::now(),
        cpu_until: None,
        sample: Snapshot {
            cpu_c: Some(44),
            ..Default::default()
        },
        interval: Duration::from_secs(2),
    })
    .unwrap();
    assert_eq!(feed.poll().unwrap().cpu_c, Some(44));
    assert!(feed.poll().is_none() && rx.try_recv().is_err());
}

#[test]
fn delayed_response_is_skipped_and_replaced_exactly_once() {
    let (requests, rx) = std::sync::mpsc::sync_channel(1);
    let (tx, responses) = std::sync::mpsc::channel();
    let mut feed = Feed {
        requests,
        responses,
        epoch: 2,
        due: None,
    };
    let t = Instant::now();
    let now = t + MAX_SAMPLE_AGE + Duration::from_millis(1);
    let reply = |started, c| Response {
        epoch: 2,
        started,
        interval: Duration::from_secs(2),
        cpu_until: None,
        sample: Snapshot {
            cpu_c: Some(c),
            ..Default::default()
        },
    };
    tx.send(reply(t, 96)).unwrap();
    assert!(feed.poll_at(now).is_none());
    assert_eq!(rx.try_recv().unwrap(), 2);
    assert!(feed.poll_at(now).is_none() && rx.try_recv().is_err());
    tx.send(reply(now, 48)).unwrap();
    assert_eq!(
        feed.poll_at(now + Duration::from_millis(300))
            .unwrap()
            .cpu_c,
        Some(48)
    );
    assert_eq!(feed.due, Some(now + Duration::from_secs(2)));
}

#[test]
fn cached_temperature_can_expire_while_waiting_for_the_ui() {
    let (requests, _rx) = std::sync::mpsc::sync_channel(1);
    let (tx, responses) = std::sync::mpsc::channel();
    let mut feed = Feed {
        requests,
        responses,
        epoch: 0,
        due: None,
    };
    let t = Instant::now();
    tx.send(Response {
        epoch: 0,
        started: t,
        interval: Duration::from_secs(1),
        cpu_until: Some(t + Duration::from_millis(100)),
        sample: Snapshot {
            cpu_c: Some(98),
            cpu_source: Some(CpuTemperatureSource::RyzenMaster),
            gpu_c: Some(43),
            ..Default::default()
        },
    })
    .unwrap();
    let s = feed.poll_at(t + Duration::from_millis(150)).unwrap();
    assert_eq!((s.cpu_c, s.cpu_source, s.gpu_c), (None, None, Some(43)));
}

#[derive(Default)]
struct History {
    bucket: u64,
    loads: [[Option<u8>; 4]; 30],
    traffic: [Option<[f32; 2]>; 30],
    frames: [Option<u16>; 30],
}
impl History {
    fn record(&mut self, elapsed: Duration, s: &mut Snapshot) {
        // Anchor all three graphs to the same fixed two-second buckets. Never
        // extend the time axis by the latency of every individual driver call.
        let bucket = elapsed.as_secs() / 2;
        let shift = bucket.saturating_sub(self.bucket).min(30) as usize;
        self.bucket = bucket;
        if shift != 0 {
            self.frames.rotate_left(shift);
            self.frames[30 - shift..].fill(None);
            self.traffic.rotate_left(shift);
            self.traffic[30 - shift..].fill(None);
            self.loads.rotate_left(shift);
            self.loads[30 - shift..].fill([None; 4]);
        }
        self.frames[29] = s.fps.map(|v| v as u16);
        self.traffic[29] = s.network.map(|(a, b)| [a as f32, b as f32]);
        self.loads[29] = s.loads().map(|n| n.map(|v| v as u8));
        s.frames = self.frames;
        s.traffic = self.traffic;
        s.history = self.loads;
    }
}

#[test]
fn graphs_do_not_replay_old_samples_after_gaps_or_accumulate_polling_drift() {
    let mut history = History::default();
    let mut s = Snapshot {
        usage: [Some(18), None, None],
        network: Some((20., 4.)),
        fps: Some(80),
        ..Default::default()
    };
    history.record(Duration::from_millis(1920), &mut s);
    s.usage[0] = Some(52);
    history.record(Duration::from_millis(2080), &mut s);
    assert_eq!(s.history[28][0], Some(18));
    s = Snapshot::default();
    history.record(Duration::from_secs(7), &mut s);
    assert_eq!(s.history[27][0], Some(52));
    assert_eq!(s.traffic[27], Some([20., 4.]));
    assert_eq!(s.frames[27], Some(80));
    assert_eq!(s.history[28], [None; 4]);
    history.record(Duration::from_secs(67), &mut s);
    assert_eq!(s.history, [[None; 4]; 30]);
    assert_eq!(s.traffic, [None; 30]);
    assert_eq!(s.frames, [None; 30]);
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
            let mut history = History::default();
            let mut last_poll = started;
            let mut thermal = neon_core::metrics::ThermalHistory::default();
            let mut last_epoch = 0;
            while let Ok(epoch) = work.recv() {
                let sampled = Instant::now();
                if epoch != last_epoch
                    || sampled.duration_since(last_poll) > Duration::from_secs(10)
                {
                    metrics.system = system::Sampler::new();
                    // A WDDM delta can otherwise span the entire suspension,
                    // and a lost adapter may still be in the retry backoff.
                    metrics.gpu = gpu::Gpu::default();
                    metrics.cpu_temp.invalidate();
                    last_epoch = epoch;
                }
                last_poll = sampled;
                let mut s = metrics.sample();
                let now = Instant::now();
                if now.duration_since(sampled) <= MAX_SAMPLE_AGE {
                    history.record(now.duration_since(started), &mut s);
                    let minute = |at: Instant| at.saturating_duration_since(started).as_secs() / 60;
                    thermal.update(
                        minute(now),
                        metrics.cpu_temp.measured_at().map(minute),
                        &mut s,
                    );
                }
                let loading = s.usage[0].is_none() && started.elapsed() < Duration::from_secs(30);
                let interval = Duration::from_millis(if loading {
                    500
                } else if s.cpu_source.is_some() {
                    1000
                } else {
                    2000
                });
                if tx
                    .send(Response {
                        epoch,
                        started: sampled,
                        sample: s,
                        interval,
                        cpu_until: metrics.cpu_temp.expires(s.cpu_source),
                    })
                    .is_err()
                {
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

//! Prefer telemetry already published by the user's monitor. The AMD CLI can
//! take seconds to start, so it must neither block other counters nor overlap.
use super::{CpuTemperatureSource as Source, Duration, Instant};
use std::sync::mpsc::{self, Receiver, TryRecvError};
mod amd;
mod core_temp;
mod hwinfo;
mod shared;

type Reading = (Source, i32);
const RETRY: Duration = Duration::from_secs(60);
const MIN_INTERVAL: Duration = Duration::from_secs(3);
const MAX_AGE: Duration = Duration::from_secs(7);

#[cfg(target_arch = "x86_64")]
fn is_amd() -> bool {
    let v = std::arch::x86_64::__cpuid(0);
    [v.ebx, v.edx, v.ecx].map(u32::to_le_bytes) == [*b"Auth", *b"enti", *b"cAMD"]
}
#[cfg(not(target_arch = "x86_64"))]
fn is_amd() -> bool {
    false
}

#[derive(Default)]
pub(super) struct Sampler {
    pending: Option<Receiver<(Instant, Option<i32>)>>,
    discard: bool,
    last: Option<(Instant, i32)>,
    next: Option<Instant>,
}

impl Sampler {
    pub(super) fn invalidate(&mut self) {
        self.last = None;
        self.next = None;
        // Don't allow a second child until the first has been reaped.
        self.discard = self.pending.is_some();
    }

    pub(super) fn sample(&mut self) -> Option<Reading> {
        let published = hwinfo::read()
            .map(|t| (Source::HwInfo, t))
            .or_else(|| core_temp::read().map(|t| (Source::CoreTemp, t)));
        self.poll(Instant::now(), published, is_amd(), amd::read)
    }

    fn poll(
        &mut self,
        now: Instant,
        published: Option<Reading>,
        amd: bool,
        probe: fn() -> Option<i32>,
    ) -> Option<Reading> {
        if published.is_some() || !amd {
            self.invalidate();
            return published;
        }
        if let Some(rx) = &self.pending {
            let result = rx.try_recv();
            if !matches!(result, Err(TryRecvError::Empty)) {
                self.pending = None;
                if !self.discard {
                    match result {
                        Ok((at, Some(t))) => self.last = Some((at, t)),
                        // Keep the normal schedule after a single missed poll.
                        // Do not renew the timestamp or retain stale temperatures.
                        _ if self.recent(now).is_some() => (),
                        _ => {
                            self.last = None;
                            self.next = Some(now + RETRY);
                        }
                    }
                }
            }
        }
        if self.pending.is_none() && self.next.is_none_or(|t| now >= t) {
            let (tx, rx) = mpsc::sync_channel(1);
            let worker = std::thread::Builder::new()
                .name("neon-cpu-temp".into())
                .spawn(move || {
                    let value = probe();
                    let _ = tx.send((Instant::now(), value));
                });
            if worker.is_ok() {
                self.pending = Some(rx);
                self.discard = false;
                self.next = Some(now + MIN_INTERVAL);
            } else {
                self.next = Some(now + RETRY);
            }
        }
        self.recent(now)
    }

    fn recent(&self, now: Instant) -> Option<Reading> {
        self.last
            .filter(|(at, _)| now.saturating_duration_since(*at) <= MAX_AGE)
            .map(|(_, t)| (Source::RyzenMaster, t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn never() -> Option<i32> {
        panic!("unexpected probe")
    }

    #[test]
    fn intel_only_uses_published_data_and_never_guesses() {
        let mut sampler = Sampler::default();
        for published in [
            Some((Source::CoreTemp, 77)),
            Some((Source::HwInfo, 57)),
            None,
        ] {
            assert_eq!(
                sampler.poll(Instant::now(), published, false, never),
                published
            );
            assert!(sampler.pending.is_none());
        }
    }

    #[test]
    fn published_data_preempts_an_inflight_probe_and_discards_its_result() {
        let now = Instant::now();
        let (tx, rx) = mpsc::channel();
        let mut s = Sampler {
            pending: Some(rx),
            last: Some((now, 98)),
            ..Default::default()
        };
        let reading = Some((Source::CoreTemp, 53));
        assert_eq!(s.poll(now, reading, true, never), reading);
        assert!(s.last.is_none());
        assert_eq!(s.poll(now, None, true, never), None);
        tx.send((now, Some(99))).unwrap();
        s.next = Some(now + RETRY);
        assert_eq!(s.poll(now, None, true, never), None);
        assert!(s.pending.is_none());
    }

    #[test]
    fn missed_poll_does_not_extend_age_or_cause_a_minute_long_gap() {
        let now = Instant::now();
        let (tx, rx) = mpsc::channel();
        let next = now + MIN_INTERVAL;
        let mut s = Sampler {
            pending: Some(rx),
            next: Some(next),
            last: Some((now, 52)),
            ..Default::default()
        };
        tx.send((now, None)).unwrap();
        assert_eq!(
            s.poll(now + Duration::from_secs(1), None, true, never),
            Some((Source::RyzenMaster, 52))
        );
        assert_eq!(s.next, Some(next));
        assert_eq!(s.recent(now + MAX_AGE + Duration::from_millis(1)), None);
        s.invalidate();
        assert!(s.recent(now).is_none());
    }

    #[test]
    fn late_success_expires_and_failure_clears_value_and_backs_off() {
        let now = Instant::now();
        let (tx, rx) = mpsc::channel();
        let mut s = Sampler {
            pending: Some(rx),
            next: Some(now + RETRY),
            ..Default::default()
        };
        tx.send((now, Some(62))).unwrap();
        assert_eq!(
            s.poll(now, None, true, never),
            Some((Source::RyzenMaster, 62))
        );
        assert_eq!(
            s.poll(now + MAX_AGE + Duration::from_secs(1), None, true, never),
            None
        );
        let (tx, rx) = mpsc::channel();
        s.pending = Some(rx);
        tx.send((now, None)).unwrap();
        assert_eq!(s.poll(now + RETRY, None, true, never), None);
        assert!(s.last.is_none() && s.pending.is_none());
        assert_eq!(s.next, Some(now + RETRY * 2));
    }

    #[test]
    #[ignore = "requires a supported CPU and a locally installed temperature provider"]
    fn installed_cpu_sensor() {
        let mut metrics = crate::metrics::Metrics::new();
        let start = Instant::now();
        let mut count = 0;
        while start.elapsed() < Duration::from_secs(15) {
            let t = Instant::now();
            let s = metrics.sample();
            println!(
                "{:?} {:?} {:?} °C, sampler {:?}",
                start.elapsed(),
                s.cpu_source,
                s.cpu_c,
                t.elapsed()
            );
            if let Some(c) = s.cpu_c {
                assert!(s.cpu_source.is_some() && (1..=130).contains(&c));
                count += 1;
                if count >= 5 {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        panic!("no stable CPU temperature");
    }
}

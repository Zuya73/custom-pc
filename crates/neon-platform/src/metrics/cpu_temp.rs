//! Prefer telemetry already published by the user's monitor. The AMD CLI can
//! take seconds to start, so it must neither block other counters nor overlap.
use super::{CpuTemperatureSource as Source, Duration, Instant};
use std::sync::mpsc::{self, Receiver, TryRecvError};
mod amd;
mod core_temp;
mod hwinfo;
mod shared;

type Reading = (Source, i32);
enum Probe {
    Reading(i32),
    Missed,
    Unavailable,
}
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
    pending: Option<Receiver<(Instant, Probe)>>,
    discard: bool,
    last: Option<(Instant, i32)>,
    next: Option<Instant>,
    missed: bool,
    measured_at: Option<Instant>,
    invalidated: Option<Instant>,
}

impl Sampler {
    pub(super) fn invalidate(&mut self) {
        let now = Instant::now();
        self.invalidated = Some(now);
        self.reset(now);
    }

    fn reset(&mut self, now: Instant) {
        self.last = None;
        self.measured_at = None;
        self.missed = false;
        // Keep the rate limit even if a shared publisher briefly appears.
        // A long backoff can be retried promptly on wake.
        self.next = self.next.map(|at| at.min(now + MIN_INTERVAL));
        // Don't allow a second child until the first has been reaped.
        self.discard = self.pending.is_some();
    }

    pub(super) fn sample(&mut self) -> Option<Reading> {
        self.measured_at = None;
        // A short sleep may leave the pre-sleep HWiNFO mapping inside its
        // normal 15-second validity window. Only resume with a fresh poll.
        let hw = hwinfo::read().filter(|&(_, age)| self.after_reset(Instant::now(), age));
        let published = hw
            .map(|(t, _)| (Source::HwInfo, t))
            .or_else(|| core_temp::read().map(|t| (Source::CoreTemp, t)));
        let now = Instant::now();
        let reading = self.poll(now, published, is_amd(), amd::read)?;
        self.measured_at = match reading.0 {
            Source::RyzenMaster => self.last.map(|(at, _)| at),
            Source::HwInfo => hw.and_then(|(_, age)| now.checked_sub(age)),
            Source::CoreTemp => Some(now),
        };
        Some(reading)
    }

    pub(super) fn measured_at(&self) -> Option<Instant> {
        self.measured_at
    }

    fn after_reset(&self, now: Instant, age: Duration) -> bool {
        self.invalidated
            .is_none_or(|t| now.saturating_duration_since(t) >= age)
    }

    pub(super) fn expires(&self, source: Option<Source>) -> Option<Instant> {
        let age = match source? {
            Source::RyzenMaster => MAX_AGE,
            Source::HwInfo => Duration::from_secs(hwinfo::MAX_AGE),
            Source::CoreTemp => return None,
        };
        Some(self.measured_at? + age)
    }

    pub(super) fn pending(&self) -> bool {
        self.pending.is_some() && !self.discard
    }

    fn poll(
        &mut self,
        now: Instant,
        published: Option<Reading>,
        amd: bool,
        probe: fn() -> Probe,
    ) -> Option<Reading> {
        if published.is_some() || !amd {
            self.reset(now);
            return published;
        }
        if let Some(rx) = &self.pending {
            let result = rx.try_recv();
            if !matches!(result, Err(TryRecvError::Empty)) {
                self.pending = None;
                if !self.discard {
                    match result {
                        Ok((at, Probe::Reading(t))) => {
                            self.missed = false;
                            self.last = Some((at, t));
                        }
                        // Timeout can exceed the display TTL. A single timeout
                        // must not suppress all samples for the next minute.
                        Ok((_, Probe::Missed)) if !self.missed => {
                            self.missed = true;
                            if self.next.is_none_or(|next| next <= now) {
                                self.next = Some(now + MIN_INTERVAL);
                            }
                        }
                        _ => {
                            self.last = None;
                            self.missed = false;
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
    fn never() -> Probe {
        panic!("unexpected probe")
    }

    #[test]
    fn short_suspend_rejects_earlier_shared_sample_and_late_probe() {
        let (tx, rx) = mpsc::channel();
        let mut s = Sampler {
            pending: Some(rx),
            next: Some(Instant::now() + RETRY),
            ..Default::default()
        };
        s.invalidate();
        let now = s.invalidated.unwrap();
        tx.send((now, Probe::Reading(96))).unwrap();
        assert_eq!(s.poll(now, None, true, never), None);
        assert!(!s.after_reset(now, Duration::from_secs(2)));
        assert!(!s.after_reset(now + Duration::from_secs(1), Duration::from_secs(3)));
        assert!(s.after_reset(now + Duration::from_secs(2), Duration::from_secs(1)));
        s.measured_at = Some(now);
        assert_eq!(s.expires(Some(Source::RyzenMaster)), Some(now + MAX_AGE));
        assert_eq!(
            s.expires(Some(Source::HwInfo)),
            Some(now + Duration::from_secs(15))
        );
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
        assert!(s.pending());
        assert_eq!(s.poll(now, reading, true, never), reading);
        assert!(!s.pending());
        assert!(s.last.is_none());
        assert_eq!(s.poll(now, None, true, never), None);
        tx.send((now, Probe::Reading(99))).unwrap();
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
        tx.send((now, Probe::Missed)).unwrap();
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
    fn timeout_after_expiry_retries_once_then_backs_off() {
        let t = Instant::now();
        let mut s = Sampler {
            last: Some((t, 90)),
            next: Some(t + MIN_INTERVAL),
            ..Default::default()
        };
        for n in 1..=2 {
            let now = t + Duration::from_secs(n * 11);
            let (tx, rx) = mpsc::channel();
            s.pending = Some(rx);
            tx.send((now, Probe::Missed)).unwrap();
            assert_eq!(s.poll(now, None, true, never), None);
            assert_eq!(
                s.next,
                Some(now + if n == 1 { MIN_INTERVAL } else { RETRY })
            );
            assert!(s.pending.is_none());
        }
    }

    #[test]
    fn flapping_shared_publisher_does_not_restart_the_cli_early() {
        let t = Instant::now();
        let mut s = Sampler {
            next: Some(t + MIN_INTERVAL),
            ..Default::default()
        };
        let reading = Some((Source::HwInfo, 57));
        assert_eq!(
            s.poll(t + Duration::from_secs(1), reading, true, never),
            reading
        );
        assert_eq!(s.poll(t + Duration::from_secs(2), None, true, never), None);
        assert!(s.pending.is_none());
        assert_eq!(s.next, Some(t + MIN_INTERVAL));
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
        tx.send((now, Probe::Reading(62))).unwrap();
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
        tx.send((now, Probe::Unavailable)).unwrap();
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

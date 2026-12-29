//! Per-minute buckets, kept in memory only. Missing samples (sleep, alt-tab,
// unavailable sensors) never count as zero and aren't interpolated.
use super::*;
use std::collections::VecDeque;
#[derive(Default)]
struct Minute {
    power: u64,
    reads: u32,
}
impl Minute {
    fn average(&self) -> Option<u32> {
        let (sum, n) = (self.power, self.reads);
        (sum + u64::from(n / 2))
            .checked_div(u64::from(n))
            .map(|v| v as u32)
    }
}
#[derive(Default)]
pub(super) struct Hour {
    bins: VecDeque<Minute>,
    last: Option<Instant>,
    previous: Option<(Instant, u32)>,
    source: Option<&'static str>,
    energy: f64,
    covered: f64,
}
impl Hour {
    pub(super) fn record(&mut self, now: Instant, s: &Snapshot) {
        let watts = match s.power {
            [Some(cpu), Some(gpu)] => Some(("CPU + GPU", cpu.saturating_add(gpu))),
            [None, Some(gpu)] => Some(("GPU", gpu)),
            [Some(cpu), None] => Some(("CPU", cpu)),
            _ => None,
        };
        if let Some((source, _)) = watts {
            if self.source.is_some_and(|old| old != source) {
                *self = Self::default();
            }
            self.source = Some(source);
        }
        let start = *self.last.get_or_insert(now);
        let elapsed = now.saturating_duration_since(start).as_secs() / 60;
        if elapsed > 0 {
            self.last = Some(start + Duration::from_secs(elapsed * 60));
            for _ in 0..elapsed.min(60) {
                if self.bins.len() >= 60 {
                    self.bins.pop_front();
                }
                self.bins.push_back(Minute::default())
            }
        }
        if self.bins.is_empty() {
            self.bins.push_back(Minute::default());
        }
        let current = self.bins.back_mut().unwrap();
        let watts = watts.map(|(_, v)| v);
        if let Some(v) = watts {
            current.power += u64::from(v);
            current.reads += 1;
            if let Some((before, old)) = self.previous {
                let seconds = now.saturating_duration_since(before).as_secs_f64();
                if seconds <= 5. {
                    self.energy += seconds * (f64::from(old) + f64::from(v)) / 7200.;
                    self.covered += seconds;
                }
            }
        }
        self.previous = watts.map(|v| (now, v))
    }
    pub(super) fn draw(&self, b: &mut Pixmap, f: &Fonts) {
        let s = b.width() as f32 / 412.;
        let t = Transform::from_scale(s, b.height() as f32 / 154.);
        let label = |b: &mut Pixmap, x: f32, y: f32, txt: &str, c| {
            text(b, &f.semibold, txt, (x * s, y * s), 14. * s, 0., c)
        };
        let values: Vec<_> = self.bins.iter().map(Minute::average).collect();
        let max = values.iter().flatten().copied().max();
        label(b, 104., 66., "60 мин  ·  1 мин/дел.", PALE);
        let summary = if let Some(v) = max {
            format!("Пик средних   {v} Вт")
        } else {
            "Нет данных · Вт".to_string()
        };
        label(b, 300., 66., &summary, LILAC);
        let paint = gradient(0., 111., 0., -29., &[ICE, LILAC, PINK]);
        for i in 0..60usize {
            let x = 27. + i as f32 * 6.;
            fill(
                b,
                &round(x, 81., 4., 30., 2.),
                &solid([132, 116, 188, 30]),
                t,
            );
            let Some(v) = i.checked_sub(60 - values.len()).and_then(|n| values[n]) else {
                continue;
            };
            let h = (v as f32 * 30. / max.unwrap_or(1).max(1) as f32).max(2.);
            fill(b, &round(x, 111. - h, 4., h, 2.), &paint, t)
        }
        let source = self.source.unwrap_or("GPU");
        let footer = if self.covered > 0. {
            format!(
                "{source}   ≈ {:.2} Вт·ч   /   {:02}:{:02}:{:02}",
                self.energy,
                self.covered as u64 / 3600,
                self.covered as u64 / 60 % 60,
                self.covered as u64 % 60
            )
            .replace('.', ",")
        } else {
            format!("{source}  ·  ждём показаний")
        };
        label(b, 206., 127., &footer, ICE)
    }
}
#[test]
fn hour_gaps_power_and_peaks() {
    let mut hour = Hour::default();
    let now = Instant::now();
    let mut snap = Snapshot {
        power: [Some(80), Some(100)],
        ..Default::default()
    };
    hour.record(now, &snap);
    hour.record(now + Duration::from_secs(2), &snap);
    assert_eq!(hour.bins[0].average(), Some(180));
    assert!((hour.energy - 0.1).abs() < 0.0001);
    hour.record(now + Duration::from_secs(180), &snap);
    assert_eq!(hour.covered, 2.);
    assert_eq!(hour.bins[1].average(), None);
    snap.power = [None, None];
    hour.record(now + Duration::from_secs(5000), &snap);
    assert_eq!(hour.bins.len(), 60);
    assert!(hour.bins.iter().all(|m| m.average().is_none()));
    snap.power = [None, Some(90)];
    hour.record(now + Duration::from_secs(5001), &snap);
    hour.record(now + Duration::from_secs(5003), &snap);
    assert_eq!(hour.source, Some("GPU"));
    assert_eq!(hour.bins[0].average(), Some(90));
    assert!((hour.energy - 0.05).abs() < 0.0001);
}

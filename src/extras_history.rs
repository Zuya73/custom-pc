//! Per-minute buckets, kept in memory only. Missing samples (sleep, alt-tab,
// unavailable sensors) never count as zero and aren't interpolated.
use super::*;
use std::collections::VecDeque;
#[derive(Clone, Default)]
struct Minute {
    fps: u64,
    frames: u32,
    power: u64,
    reads: u32,
    peak: [Option<i32>; 2],
}
impl Minute {
    fn average(&self, power: bool) -> Option<u32> {
        let (sum, n) = if power {
            (self.power, self.reads)
        } else {
            (self.fps, self.frames)
        };
        (sum + u64::from(n / 2))
            .checked_div(u64::from(n))
            .map(|v| v as u32)
    }
}
#[derive(Clone, Default)]
pub(super) struct Hour {
    bins: VecDeque<Minute>,
    last: Option<Instant>,
    previous: Option<(Instant, u32)>,
    energy: f64,
    covered: f64,
}
impl Hour {
    pub(super) fn record(&mut self, now: Instant, s: &Snapshot) {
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
        if let Some(v) = s.fps.filter(|v| *v > 0) {
            current.fps += u64::from(v);
            current.frames += 1
        }
        for (peak, value) in current.peak.iter_mut().zip([s.cpu_c, s.gpu_c]) {
            *peak = (*peak).max(value)
        }
        let watts = s.power[0].zip(s.power[1]).map(|(cpu, gpu)| cpu + gpu);
        if let Some(v) = watts {
            current.power += u64::from(v);
            current.reads += 1;
            if let Some((before, old)) = self.previous {
                let seconds = now.saturating_duration_since(before).as_secs_f64();
                if seconds <= 5. {
                    self.energy += seconds * f64::from(old + v) / 7200.;
                    self.covered += seconds;
                }
            }
        }
        self.previous = watts.map(|v| (now, v))
    }
    pub(super) fn draw(&self, b: &mut Pixmap, f: &Fonts, power: bool) {
        let s = b.width() as f32 / 412.;
        let t = Transform::from_scale(s, b.height() as f32 / 154.);
        let label = |b: &mut Pixmap, x: f32, y: f32, txt: &str, c| {
            text(b, &f.semibold, txt, (x * s, y * s), 14. * s, 0., c)
        };
        let values: Vec<_> = self.bins.iter().map(|m| m.average(power)).collect();
        let max = values.iter().flatten().copied().max();
        let unit = if power { "Вт" } else { "FPS" };
        label(b, 104., 66., "60 мин  ·  1 мин/дел.", PALE);
        let summary = if let Some(v) = max {
            format!("Пик средних   {v} {unit}")
        } else {
            format!("Нет данных · {unit}")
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
        if power {
            let footer = if self.covered > 0. {
                format!(
                    "CPU + GPU   ≈ {:.2} Вт·ч   /   {:02}:{:02}:{:02}",
                    self.energy,
                    self.covered as u64 / 3600,
                    self.covered as u64 / 60 % 60,
                    self.covered as u64 % 60
                )
                .replace('.', ",")
            } else {
                "CPU + GPU  ·  ждём показаний".into()
            };
            label(b, 206., 127., &footer, ICE)
        } else {
            for i in 0..2 {
                let temp = self
                    .bins
                    .iter()
                    .filter_map(|m| m.peak[i])
                    .max()
                    .map_or_else(|| "—".into(), |v| format!("{v} °C"));
                label(
                    b,
                    112. + i as f32 * 185.,
                    127.,
                    &format!("Пик {}   {temp}", ["CPU", "GPU"][i]),
                    [ICE, PINK][i],
                );
            }
        }
    }
}
#[test]
fn hour_gaps_power_and_peaks() {
    let mut hour = Hour::default();
    let now = Instant::now();
    let mut snap = Snapshot {
        power: [Some(80), Some(100)],
        fps: Some(90),
        ..Default::default()
    };
    hour.record(now, &snap);
    snap.fps = Some(120);
    hour.record(now + Duration::from_secs(2), &snap);
    assert_eq!(hour.bins[0].average(false), Some(105));
    assert!((hour.energy - 0.1).abs() < 0.0001);
    hour.record(now + Duration::from_secs(180), &snap);
    assert_eq!(hour.covered, 2.);
    assert_eq!(hour.bins[1].average(false), None);
    snap.power[0] = None;
    hour.record(now + Duration::from_secs(5000), &snap);
    assert_eq!(hour.bins.len(), 60);
    assert!(hour.bins.iter().all(|m| m.average(true).is_none()));
}

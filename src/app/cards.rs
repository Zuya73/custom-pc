use super::*;
// Keep text rasterization off the animation path. Only changed cards are blended.
pub(super) struct Fade {
    start: Instant,
    old: tiny_skia::Pixmap,
    frame: tiny_skia::Pixmap,
    old_usage: [f32; 4],
    target: [f32; 4],
    weight: u16,
    changes: Vec<std::ops::Range<usize>>,
}
impl Fade {
    fn new(
        old: tiny_skia::Pixmap,
        next: &tiny_skia::Pixmap,
        old_usage: [f32; 4],
        target: [f32; 4],
    ) -> Self {
        // Merge adjacent dirty blocks. A clock tick usually changes only a few digits.
        const BLOCK: usize = 128;
        let mut changes: Vec<std::ops::Range<usize>> = Vec::new();
        for (i, (a, b)) in old
            .data()
            .chunks(BLOCK)
            .zip(next.data().chunks(BLOCK))
            .enumerate()
        {
            if a == b {
                continue;
            }
            let offset = i * BLOCK;
            if let Some(last) = changes.last_mut().filter(|r| r.end == offset) {
                last.end += a.len();
            } else {
                changes.push(offset..offset + a.len());
            }
        }
        Self {
            old,
            frame: next.clone(),
            old_usage,
            target,
            weight: 0,
            changes,
            start: Instant::now(),
        }
    }
    fn loads(&self, progress: f32) -> [f32; 4] {
        if progress >= 1. {
            return self.target;
        }
        std::array::from_fn(|j| self.old_usage[j] + (self.target[j] - self.old_usage[j]) * progress)
    }
    fn blend(&mut self, next: &tiny_skia::Pixmap, weight: u16, clear_overlay: bool) {
        let dst = self.frame.data_mut();
        if clear_overlay || weight == 256 {
            dst.copy_from_slice(next.data());
        }
        self.weight = weight;
        if weight == 256 {
            return;
        }
        for r in &self.changes {
            let from = &self.old.data()[r.clone()];
            let to = &next.data()[r.clone()];
            let out = &mut dst[r.clone()];
            for ((dst, &a), &b) in out.iter_mut().zip(from).zip(to) {
                *dst = ((u16::from(a) * (256 - weight) + u16::from(b) * weight + 128) >> 8) as u8;
            }
        }
    }
    // Recover the last visible text without baking a second set of needles into it.
    fn displayed_base(mut self, next: &tiny_skia::Pixmap) -> tiny_skia::Pixmap {
        self.blend(next, self.weight, true);
        self.frame
    }
}
#[test]
fn interrupted_fade_resumes_from_displayed_text_and_all_four_meters() {
    let a = tiny_skia::Pixmap::new(97, 1).unwrap();
    let mut b = a.clone();
    b.data_mut()[128..256].fill(200);
    b.data_mut()[384..].fill(80);
    let mut f = Fade::new(a.clone(), &b, [0.; 4], [20., 40., 60., 80.]);
    assert_eq!(f.changes, [128..256, 384..388]);
    f.blend(&b, 64, false);
    let loads = f.loads(0.25);
    assert_eq!(loads, [5., 10., 15., 20.]);
    let expected = f.frame.clone();
    assert_eq!(expected.data()[128], 50);
    assert_eq!(expected.data()[384], 20);
    f.frame.data_mut().fill(42);
    let mut next = Fade::new(f.displayed_base(&b), &a, loads, [0.; 4]);
    next.blend(&a, 0, false);
    assert_eq!(next.frame.data(), expected.data());
    assert_eq!(next.loads(0.), loads);
    next.blend(&a, 256, false);
    assert_eq!(next.frame.data(), a.data());
    assert_eq!(next.loads(1.), [0.; 4]);
}
fn ease(t: f32) -> f32 {
    crate::motion::fraction(t)
}
#[test]
fn animation_is_bounded_and_monotonic() {
    assert_eq!(ease(-0.2), 0.);
    assert_eq!(ease(0.5), 0.5);
    assert_eq!(ease(1.1), 1.);
    for frame in 0..100 {
        assert!(ease(frame as f32 / 100.) <= ease((frame + 1) as f32 / 100.));
    }
}
impl App {
    pub(super) fn render(&mut self, i: usize) {
        if self.clean || self.extras.hidden(&self.cfg, i) {
            self.widgets[i].hide();
            self.fades[i] = None;
            self.images[i] = None;
            return;
        }
        if self.schedule.covered[i] {
            self.schedule.mark(i);
            return;
        }
        let r = self.cfg.panels[i];
        let image = self.extras.style(&self.cfg, i, &self.fonts, |fonts| {
            fonts.card_base(
                i,
                r,
                self.stats,
                self.weather.value.as_ref(),
                self.weather.offline,
            )
        });
        let target = self.stats.loads().map(|v| v.unwrap_or_default() as f32);
        if let Some(old) = self.images[i].replace(image) {
            let image = self.images[i].as_ref().unwrap();
            if old.width() == image.width() && old.height() == image.height() {
                let running = self.fades[i].as_ref();
                let same_load = i != 1 || running.map_or(self.usage, |f| f.target) == target;
                if same_load
                    && (running.is_none() || animations_enabled())
                    && old.data() == image.data()
                {
                    if self.widgets[i].opacity() != draw::alpha(&self.cfg, i) {
                        self.widgets[i].present(r, draw::alpha(&self.cfg, i));
                    }
                    return;
                }
                if animations_enabled() {
                    let base = match self.fades[i].take() {
                        Some(f) => f.displayed_base(&old),
                        None => old,
                    };
                    self.fades[i] = Some(Fade::new(base, image, self.usage, target));
                    return;
                }
            }
        }
        self.fades[i] = None;
        let image = self.images[i].as_ref().unwrap();
        if i == 1 {
            self.usage = target;
            let mut frame = image.clone();
            draw::meters(&mut frame, target, &self.cfg);
            self.widgets[i].upload(r, &frame, draw::alpha(&self.cfg, i));
        } else {
            self.widgets[i].upload(r, image, draw::alpha(&self.cfg, i));
        }
    }
    pub(super) fn animate_cards(&mut self) -> bool {
        let now = Instant::now();
        let mut active = false;
        for i in 0..self.widgets.len() {
            if self.schedule.covered[i] {
                // The uploaded surface can still contain a partial blend.
                if self.fades[i].take().is_some() {
                    self.images[i] = None;
                    self.schedule.mark(i);
                }
                continue;
            }
            let Some(f) = self.fades[i].as_mut() else {
                continue;
            };
            let elapsed = if animations_enabled() {
                now.duration_since(f.start).as_secs_f32()
            } else {
                1.
            };
            let meters = i == 1 && matches!(draw::monitor_page(), 0 | 4);
            let animate_meters = meters && (draw::monitor_page() == 4 || f.target != f.old_usage);
            let progress = if animate_meters {
                ease(elapsed / 0.32)
            } else {
                1.
            };
            let mix = (ease(elapsed / 0.18) * 256.).round() as u16;
            if !animate_meters && mix == f.weight && mix < 256 {
                active = true;
                continue;
            }
            f.blend(self.images[i].as_ref().unwrap(), mix, meters);
            if i == 1 {
                self.usage = f.loads(progress);
                if meters {
                    draw::meters(&mut f.frame, self.usage, &self.cfg);
                }
            }
            self.widgets[i].upload(self.cfg.panels[i], &f.frame, draw::alpha(&self.cfg, i));
            if mix == 256 && progress >= 1. {
                self.fades[i] = None
            } else {
                active = true
            }
        }
        active
    }
    pub(super) fn repaint(&mut self) {
        self.extras.sync(&mut self.cfg, self.area);
        self.extras.repaint();
        for i in 0..self.widgets.len() {
            self.render(i)
        }
    }
}

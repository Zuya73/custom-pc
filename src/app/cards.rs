use super::*;
// Keep text rasterization off the animation path. Only changed cards are blended.
pub(super) struct Fade {
    start: Instant,
    old: tiny_skia::Pixmap,
    frame: tiny_skia::Pixmap,
    old_usage: [f32; 3],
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
        let target = self.stats.usage.map(|v| v.unwrap_or_default() as f32);
        if let Some(old) = self.images[i].replace(image) {
            let image = self.images[i].as_ref().unwrap();
            if old.width() == image.width() && old.height() == image.height() {
                if old.data() == image.data() && (i != 1 || self.usage == target) {
                    if self.widgets[i].opacity() != draw::alpha(&self.cfg, i) {
                        self.widgets[i].present(r, draw::alpha(&self.cfg, i));
                    }
                    return;
                }
                if animations_enabled() {
                    self.fades[i] = Some(Fade {
                        start: Instant::now(),
                        old,
                        frame: image.clone(),
                        old_usage: self.usage,
                    });
                    return;
                }
            }
        }
        self.fades[i] = None;
        let image = self.images[i].as_ref().unwrap();
        if i == 1 {
            self.usage = target;
            let mut frame = image.clone();
            draw::meters(&mut frame, target, &self.cfg, self.stats.vram);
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
            let elapsed = now.duration_since(f.start).as_secs_f32();
            let length = match i {
                1 => 0.32,
                _ => 0.18,
            };
            let image = self.images[i].as_ref().unwrap();
            let mix = (ease(elapsed / 0.18) * 256.).round() as u16;
            if mix == 256 {
                f.frame.data_mut().copy_from_slice(image.data());
            } else {
                for ((dst, &a), &b) in f
                    .frame
                    .data_mut()
                    .iter_mut()
                    .zip(f.old.data())
                    .zip(image.data())
                {
                    *dst = ((u16::from(a) * (256 - mix) + u16::from(b) * mix + 128) >> 8) as u8;
                }
            }
            if i == 1 {
                let progress = ease(elapsed / length);
                for (j, v) in self.stats.usage.iter().enumerate() {
                    self.usage[j] =
                        f.old_usage[j] + (v.unwrap_or_default() as f32 - f.old_usage[j]) * progress;
                }
                draw::meters(&mut f.frame, self.usage, &self.cfg, self.stats.vram);
            }
            self.widgets[i].upload(self.cfg.panels[i], &f.frame, draw::alpha(&self.cfg, i));
            if ease(elapsed / length) >= 1. {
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

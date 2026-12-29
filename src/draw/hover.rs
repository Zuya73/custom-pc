use super::*;
use crate::{
    layer::Layer,
    music::{button_at, BUTTON_X},
};
use std::time::Instant;

#[derive(Default)]
pub(crate) struct PlayerHover {
    target: Option<usize>,
    heart: Option<(String, bool)>,
    burst: Option<Instant>,
    progress: f32,
    strength: [f32; 6],
    transition: Option<(Instant, [f32; 6])>,
    scratch: Option<Pixmap>,
}
impl PlayerHover {
    pub fn liked(&mut self, liked: bool, key: &str, now: Instant) {
        if let Some((old, value)) = &mut self.heart {
            if old == key {
                if liked != *value {
                    self.burst = (liked && crate::ui::animations_enabled()).then_some(now);
                    *value = liked;
                    self.progress = 0.;
                }
                return;
            }
        }
        self.heart = Some((key.to_owned(), liked));
        self.burst = None;
        self.progress = 0.;
    }
    pub fn hit(x: i32, y: i32, mask: u8) -> Option<usize> {
        button_at(x, y).filter(|&i| i < 4 || mask & (1 << i) != 0)
    }
    // A rapid change of direction starts at the last displayed intensities.
    pub fn update(&mut self, now: Instant, target: Option<usize>) -> bool {
        let animating = self.burst.is_some();
        if let Some(start) = self.burst {
            self.progress = (now.saturating_duration_since(start).as_secs_f32() / 0.42).min(1.);
            if self.progress >= 1. {
                self.burst = None;
            }
        }
        if self.target != target {
            self.target = target;
            if !crate::ui::animations_enabled() {
                self.strength = std::array::from_fn(|i| if Some(i) == target { 1. } else { 0. });
                self.transition = None;
                return true;
            }
            self.transition = Some((now, self.strength));
        }
        let Some((start, from)) = self.transition else {
            return animating;
        };
        let elapsed = now.saturating_duration_since(start).as_secs_f32();
        let mut moving = false;
        for (i, value) in self.strength.iter_mut().enumerate() {
            let on = Some(i) == target;
            let goal = if on { 1. } else { 0. };
            let t = (elapsed / if on { 0.115 } else { 0.155 }).min(1.);
            *value = goal + (from[i] - goal) * (1. - t).powi(3);
            moving |= t < 1. && from[i] != goal;
        }
        if !moving {
            self.transition = None;
        }
        true
    }
    pub fn moving(&self) -> bool {
        self.transition.is_some() || self.burst.is_some()
    }
    pub fn paint(&self, b: &mut Pixmap, mask: u8, compact: bool) {
        let t = if compact {
            Transform::identity()
        } else {
            Transform::from_scale(b.width() as f32 / 412., b.height() as f32 / 154.)
        };
        if self.burst.is_some() && mask & 8 != 0 {
            let x = if compact { 234. } else { 306. };
            let y = if compact { 27. } else { 117. };
            let k = self.progress;
            for j in 0..10 {
                let a = std::f32::consts::TAU * j as f32 / 10. + k * 0.36;
                let r = 11. + (1. - (1. - k).powi(3)) * 13.;
                let mut ink = if j % 2 == 0 { PINK } else { PALE };
                ink[3] = ((1. - k) * 255.) as u8;
                circle(b, x + r * a.cos(), y + r * a.sin(), 2.3 - k * 1.6, ink, t);
            }
        }
        for (i, &v) in self.strength.iter().enumerate() {
            let enabled = mask & (1 << i) != 0;
            if v < 0.003 || (i >= 4 && (!enabled || compact)) {
                continue;
            }
            let x = BUTTON_X[i] as f32 - if compact { 72. } else { 0. };
            let y = if compact { 27. } else { 117. };
            let radius = if enabled && i == 1 { 22. } else { 20. };
            let path = PathBuilder::from_circle(x, y, radius + v).unwrap();
            let tint = |mut c: Ink, alpha: f32| {
                c[3] = (v * alpha) as u8;
                c
            };
            let (a, z) = if i == 3 { (LILAC, PINK) } else { (ICE, LILAC) };
            if enabled {
                for (width, alpha) in [(7., 24.), (4., 44.)] {
                    line(b, &path, &solid(tint(z, alpha)), width, t);
                }
            }
            let intensity = if enabled { 245. } else { 125. };
            let inner = if !enabled {
                23.
            } else if i == 1 {
                28.
            } else {
                62.
            };
            fill(
                b,
                &path,
                &gradient(
                    x - 17.,
                    y - 17.,
                    34.,
                    34.,
                    &[tint(a, inner), tint(z, inner * 0.52)],
                ),
                t,
            );
            line(
                b,
                &path,
                &gradient(
                    x - 16.,
                    y - 16.,
                    32.,
                    32.,
                    &[tint(a, intensity), tint(z, intensity)],
                ),
                if enabled { 1.7 } else { 1.25 },
                t,
            );
        }
    }
    // Keep the clean card intact. A hover never re-rasterizes text or cover art.
    pub fn upload(&mut self, base: &Pixmap, layer: &mut Layer, r: BoxPx, mask: u8, alpha: u8) {
        if self.burst.is_none() && self.strength.iter().all(|&v| v == 0.) {
            layer.upload(r, base, alpha);
            return;
        }
        let mut buf = if let Some(mut buf) = self
            .scratch
            .take()
            .filter(|b| b.width() == base.width() && b.height() == base.height())
        {
            buf.data_mut().copy_from_slice(base.data());
            buf
        } else {
            base.clone()
        };
        self.paint(&mut buf, mask, false);
        layer.upload(r, &buf, alpha);
        self.scratch = Some(buf);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hit_tracks_controls_and_avoids_gaps() {
        for (i, x) in BUTTON_X.into_iter().enumerate() {
            assert_eq!(PlayerHover::hit(x, 117, 127), Some(i));
            assert_eq!(PlayerHover::hit(x, 117, 0), (i < 4).then_some(i));
            assert_eq!(PlayerHover::hit(x, 85, 127), None);
            assert_eq!(PlayerHover::hit(x + 28, 117, 127), None);
        }
    }
    #[test]
    fn burst_ends_without_pointer_motion() {
        let mut h = PlayerHover::default();
        let now = Instant::now();
        h.liked(false, "a", now);
        h.liked(true, "b", now);
        assert!(!h.moving());
        h.burst = Some(now);
        assert!(h.update(now + std::time::Duration::from_millis(100), None));
        assert!(h.moving());
        assert!(h.update(now + std::time::Duration::from_millis(450), None));
        assert!(!h.moving());
        assert!(!h.update(now + std::time::Duration::from_millis(460), None));
    }
    #[test]
    fn hover_clears_after_rapid_switch() {
        let mut h = PlayerHover::default();
        let t = Instant::now();
        for (i, target) in [Some(0), Some(1), Some(2), Some(1), None]
            .into_iter()
            .enumerate()
        {
            h.update(t + std::time::Duration::from_millis(i as u64 * 25), target);
            h.update(
                t + std::time::Duration::from_millis(i as u64 * 25 + 12),
                target,
            );
        }
        h.update(t + std::time::Duration::from_secs(1), None);
        assert_eq!(h.strength, [0.; 6]);
        assert!(!h.moving());
    }
    #[test]
    #[ignore = "render synthetic hover previews at all supported scales"]
    fn player_hover_scales() {
        let f = Fonts::load().unwrap();
        for scale in crate::config::SCALES {
            let r = BoxPx::new(0, 0, (412 * scale + 50) / 100, (154 * scale + 50) / 100);
            for mask in [0u8, 127] {
                let m = crate::music::Track {
                    mask,
                    playing: mask != 0,
                    title: "Яндекс Музыка".into(),
                    ..Default::default()
                };
                let base = f.player(r, &m);
                for (i, x) in BUTTON_X
                    .into_iter()
                    .enumerate()
                    .take(if mask == 0 { 4 } else { 6 })
                {
                    let mut hot = PlayerHover::default();
                    hot.strength[i] = 1.;
                    let mut frame = base.clone();
                    hot.paint(&mut frame, mask, false);
                    assert_ne!(base.data(), frame.data());
                    for (k, (a, b)) in base.pixels().iter().zip(frame.pixels()).enumerate() {
                        if a != b {
                            let px = (k as i32 % r.w) * 412 / r.w;
                            let py = (k as i32 / r.w) * 154 / r.h;
                            assert!((px - x).abs() <= 29 && (py - 117).abs() <= 29);
                        }
                    }
                    if (scale == 100 || scale == 150 || scale == 65) && (i == 1 || i == 3) {
                        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
                            frame
                                .save_png(
                                    std::path::PathBuf::from(dir)
                                        .join(format!("hover-{scale}-{mask}-{i}.png")),
                                )
                                .unwrap();
                        }
                    }
                }
            }
        }
    }
}

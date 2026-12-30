//! Keep a separate source and presentation surface per taskbar. On a scaled
//! desktop a hover usually changes only a few of the 48-pixel-high strips.
use super::{fit_image, Pixmap, Rect, Transform};
use tiny_skia::{BlendMode, FilterQuality, Paint, Pattern, SpreadMode};

#[derive(Default)]
pub(super) struct BarRaster {
    previous: Option<(Rect, Pixmap)>,
    scaled: Option<Pixmap>,
    changed: Vec<bool>,
}

impl BarRaster {
    /// None means the layer already holds this frame at the correct position.
    pub(super) fn update(&mut self, frame: Pixmap, bar: Rect) -> Option<&Pixmap> {
        let w = frame.width() as usize;
        let h = frame.height() as usize;
        let prev = self
            .previous
            .as_ref()
            .filter(|(r, p)| *r == bar && p.width() as usize == w && p.height() as usize == h);
        if prev.is_some_and(|(_, p)| p.data() == frame.data()) {
            return None;
        }
        if w == bar.w as usize && h == bar.h as usize {
            self.scaled = None;
        } else if let (Some((_, prev)), Some(out)) = (prev, &mut self.scaled) {
            const TILE: usize = 32;
            self.changed.clear();
            self.changed.resize(w.div_ceil(TILE), false);
            for (a, b) in prev
                .data()
                .chunks_exact(w * 4)
                .zip(frame.data().chunks_exact(w * 4))
            {
                for (dirty, (a, b)) in self
                    .changed
                    .iter_mut()
                    .zip(a.chunks(TILE * 4).zip(b.chunks(TILE * 4)))
                {
                    *dirty = *dirty || a != b;
                }
            }
            // Sample the original full-size image, preserving global pixel
            // centers even when the monitor width doesn't divide evenly.
            let paint = Paint {
                shader: Pattern::new(
                    frame.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Bicubic,
                    1.,
                    Transform::identity(),
                ),
                blend_mode: BlendMode::Source,
                anti_alias: false,
                ..Default::default()
            };
            let transform = Transform::from_scale(bar.w as f32 / w as f32, bar.h as f32 / h as f32);
            let mut i = 0;
            while i < self.changed.len() {
                if !self.changed[i] {
                    i += 1;
                    continue;
                }
                // Pad both sides by the two-pixel support of the bicubic filter.
                let start = (i * TILE).saturating_sub(2);
                while i < self.changed.len() && self.changed[i] {
                    i += 1;
                }
                let end = (i * TILE + 2).min(w);
                let rect =
                    tiny_skia::Rect::from_ltrb(start as f32, 0., end as f32, h as f32).unwrap();
                out.fill_rect(rect, &paint, transform, None);
            }
        } else {
            self.scaled = Some(fit_image(frame.clone(), bar));
        }
        let (_, source) = self.previous.insert((bar, frame));
        Some(self.scaled.as_ref().unwrap_or(source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::Layout;
    fn sample(bar: Rect, x: usize) -> Pixmap {
        let w = Layout::width(bar) as usize;
        let mut p = Pixmap::new(w as u32, 48).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(32, 12, 14, 207));
        for row in p.data_mut().chunks_exact_mut(4 * w) {
            row[4 * x..4 * (x + 35).min(w)].fill(255);
        }
        p
    }

    #[test]
    fn incremental_matches_full_at_tile_edges_and_after_display_changes() {
        let mut raster = BarRaster::default();
        for height in [60, 72, 84, 96, 48] {
            let bar = Rect::new(-1921, -height, 1921, height);
            let w = Layout::width(bar) as usize;
            for x in [0, 31, 32, 500, w - 1] {
                let frame = sample(bar, x);
                let reference = fit_image(frame.clone(), bar);
                let result = raster.update(frame.clone(), bar).unwrap();
                assert!(
                    result.data() == reference.data(),
                    "difference at {height}px x={x}"
                );
                assert!(raster.update(frame, bar).is_none());
            }
            let moved = Rect::new(0, -height, 1921, height);
            assert!(raster.update(sample(bar, w - 1), moved).is_some());
        }
    }

    #[test]
    #[ignore = "release microbenchmark: two taskbars, moving highlight, no UI"]
    fn measure_hover_scaling() {
        use std::{hint::black_box, time::Instant};
        for height in [48, 72, 96] {
            let bars = [
                Rect::new(0, 0, 2560, height),
                Rect::new(-3840, 0, 3840, height),
            ];
            let samples = bars.map(|r| {
                (0..8)
                    .map(|i| sample(r, Layout::width(r) as usize / 2 + i * 12))
                    .collect::<Vec<_>>()
            });
            for fast in [false, true] {
                let mut caches = [BarRaster::default(), BarRaster::default()];
                let mut timings = Vec::new();
                for i in 0..68 {
                    let start = Instant::now();
                    for j in 0..2 {
                        let frame = samples[j][i % 8].clone();
                        if fast {
                            black_box(caches[j].update(frame, bars[j]).unwrap());
                        } else {
                            black_box(fit_image(frame, bars[j]));
                        }
                    }
                    if i >= 4 {
                        timings.push(start.elapsed().as_micros());
                    }
                }
                timings.sort_unstable();
                println!(
                    "height={height}, cached={fast}, median={}us p95={}us",
                    timings[32], timings[60]
                );
            }
        }
    }
}

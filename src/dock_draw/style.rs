//! Icons are rendered locally. Keep originals and never mutate shortcuts.
use super::*;
pub(crate) fn styled(icon: &Pixmap, style: u8) -> Option<Pixmap> {
    if style == 0 {
        return None;
    }
    if style >= 4 {
        // Compute edges on the premultiplied source, including inner contrast
        // lines so solid square icons still have a recognizable glyph.
        let mut b = icon.clone();
        let data = icon.data().as_chunks::<4>().0;
        let width = icon.width() as usize;
        let [ice, white, pink] = [ICE, PALE, PINK].map(crate::palette::map);
        let sample = |i: usize| -> (f32, f32) {
            let p = data[i];
            (
                p[3] as f32,
                (p[0] as f32 * 0.213 + p[1] as f32 * 0.715 + p[2] as f32 * 0.072),
            )
        };
        for (i, p) in b.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (a, l) = sample(i);
            let x = i % width;
            let y = i / width;
            let contrast = |j: Option<usize>| {
                let (aa, ll) = j.map_or((0., 0.), sample);
                (aa - a).abs().max((ll - l).abs())
            };
            let left = contrast((x > 0).then(|| i - 1));
            let right = contrast((x + 1 < width).then_some(i + 1));
            let top = contrast(i.checked_sub(width));
            let bottom = contrast((i + width < data.len()).then_some(i + width));
            let edge = left.max(right).max(top).max(bottom);
            if style == 4 {
                // Soft two-tone linework with no surrounding tile.
                let alpha = a.min((0.18 * a + 1.55 * edge + 0.20 * l).round());
                for k in 0..3 {
                    p[k] = (white[k] as f32 * alpha / 255.).round() as u8;
                }
                p[3] = alpha as u8;
            } else {
                // Split complementary edges and subtle horizontal scan lines.
                let t = if left > right + 65. {
                    0.
                } else if right > left + 65. {
                    1.
                } else {
                    (y as f32 / icon.height() as f32 + x as f32 / width as f32) * 0.5
                };
                let alpha = a.max(0.65 * edge);
                let scan = if y % 5 == 4 { 0.86 } else { 1. };
                let brightness =
                    (0.19 * a + 0.83 * l + 0.48 * (edge - 110.).max(0.)).min(alpha) * scan;
                for k in 0..3 {
                    let tint = ice[k] as f32 * (1. - t) + pink[k] as f32 * t;
                    let light = if a > 0. { (l / a).powi(5) } else { 0. };
                    p[k] = (brightness * (light + (1. - light) * tint / 255.))
                        .round()
                        .min(alpha) as u8;
                }
                p[3] = alpha as u8;
            }
        }
        return Some(b);
    }
    if style == 1 {
        let mut b = Pixmap::new(32, 32)?;
        let p = round(0.8, 0.8, 30.4, 30.4, 8.);
        fill(
            &mut b,
            &p,
            &gradient(0., 0., 32., 32., &[[164, 136, 246, 112], [54, 41, 98, 165]]),
            Transform::identity(),
        );
        line(
            &mut b,
            &p,
            &solid([235, 216, 255, 124]),
            1.,
            Transform::identity(),
        );
        b.draw_pixmap(
            0,
            0,
            icon.as_ref(),
            &PixmapPaint {
                quality: tiny_skia::FilterQuality::Bicubic,
                ..Default::default()
            },
            Transform::from_scale(25. / icon.width() as f32, 25. / icon.height() as f32)
                .post_translate(3.5, 3.5),
            None,
        );
        return Some(b);
    }
    let mut b = icon.clone();
    let colors = [ICE, LILAC, PINK].map(crate::palette::map);
    let width = b.width() as usize;
    let max = (b.width() + b.height()).max(2) as f32;
    for (i, p) in b.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = p[3] as f32;
        if a == 0. {
            continue;
        }
        let luminance = (0.213 * p[0] as f32 + 0.715 * p[1] as f32 + 0.072 * p[2] as f32) / a;
        let x = (i % width + i / width) as f32 * 2. / max;
        let j = x as usize;
        let t = x.fract();
        for channel in 0..3 {
            let v = if style == 2 {
                0.25 + 0.75 * luminance
            } else {
                let c = colors[j][channel] as f32 * (1. - t) + colors[j + 1][channel] as f32 * t;
                c * (0.38 + 0.69 * luminance) / 255. + 0.10 * luminance
            };
            p[channel] = (v * a).round().min(a) as u8;
        }
    }
    Some(b)
}
#[derive(Default)]
pub(super) struct Slide {
    offset: Vec<f32>,
    last: Option<std::time::Instant>,
}
impl Slide {
    pub(super) fn shift(&mut self, from: usize, to: usize, count: usize) {
        if from == to || from >= count || to >= count {
            return;
        }
        self.offset.resize(count, 0.);
        let prev = self.offset.remove(from);
        self.offset.insert(to, prev + (from as f32 - to as f32));
        for (i, n) in self.offset.iter_mut().enumerate() {
            if (from..to).contains(&i) {
                *n += 1.;
            }
            if i > to && i <= from {
                *n -= 1.;
            }
        }
        self.last = Some(std::time::Instant::now());
    }
    pub(super) fn advance(&mut self, count: usize, enabled: bool) -> bool {
        if self.last.is_none() {
            return false;
        }
        if !enabled || count != self.offset.len() {
            *self = Self::default();
            return true;
        }
        let now = std::time::Instant::now();
        let dt = now
            .duration_since(self.last.replace(now).unwrap())
            .as_secs_f32();
        let factor = (-dt.min(0.05) * 25.).exp();
        for n in &mut self.offset {
            *n *= factor;
        }
        if self.offset.iter().all(|n| n.abs() < 0.004) {
            *self = Self::default()
        }
        true
    }
    pub(super) fn get(&self, slot: usize) -> f32 {
        self.offset.get(slot).copied().unwrap_or_default()
    }
}
#[test]
fn shift_keeps_neighbor_positions_continuous() {
    let mut s = Slide::default();
    s.shift(0, 2, 4);
    assert_eq!(s.offset, [1., 1., -2., 0.]);
    s.shift(2, 0, 4);
    assert_eq!(s.offset, [0.; 4]);
    s.shift(3, 1, 4);
    assert_eq!(s.offset, [0., 2., -1., -1.]);
    assert!(s.advance(4, false));
    assert!(s.offset.is_empty())
}
#[test]
fn styles_preserve_premultiplied_alpha() {
    let mut icon = Pixmap::new(32, 32).unwrap();
    icon.fill(tiny_skia::Color::from_rgba8(25, 182, 239, 124));
    for style in 1..=5 {
        let p = styled(&icon, style).unwrap();
        assert!(p.data() != icon.data());
        assert!(p
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|s| s[..3].iter().all(|c| *c <= s[3])));
    }
}

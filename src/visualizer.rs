use crate::config::Settings;
use crate::draw::{ICE, LILAC, PINK};
use tiny_skia::Pixmap;
// The CPU fallback and GPU share the same five animated stops. Motion is
// independent of frame rate. A fixed palette remains when motion is disabled.
pub(crate) fn stops(cfg: &Settings, phase: f32, levels: &[f32]) -> [crate::draw::Ink; 5] {
    if cfg.spectrum_color {
        let [r, g, b] = cfg.spectrum_rgb;
        return [[r, g, b, 255]; 5];
    }
    let base = [ICE, LILAC, PINK, LILAC, ICE].map(crate::palette::map);
    let base: [_; 5] =
        std::array::from_fn(|i| crate::palette::gradient_at(i as f32 / 4.).unwrap_or(base[i]));
    if !cfg.animations || !cfg.music_pulse {
        return base;
    }
    let bass = levels
        .iter()
        .take(9)
        .copied()
        .fold(0., f32::max)
        .clamp(0., 1.);
    let f = phase * 0.68;
    std::array::from_fn(|i| {
        let shift = (f + i as f32 * 0.6).sin() * (0.39 + 0.32 * bass);
        let a = base[i];
        let b = base[if shift < 0. { (i + 3) % 4 } else { (i + 1) % 4 }];
        let mut ink = a;
        for j in 0..3 {
            ink[j] = (a[j] as f32 + (b[j] as f32 - a[j] as f32) * shift.abs()).round() as u8;
        }
        ink
    })
}
#[test]
fn palette_motion_respects_setting() {
    let mut c = Settings::new(Default::default());
    c.music_pulse = true;
    c.animations = true;
    assert_ne!(stops(&c, 0., &[1.]), stops(&c, 1., &[1.]));
    c.music_pulse = false;
    assert_eq!(stops(&c, 0., &[1.]), stops(&c, 1., &[0.]));
}
// Both renderers use the same integer pitch and centre. Preserve the smooth
// sampling density on wave modes; width/gap apply only to discrete bars.
#[derive(Clone, Copy)]
pub(crate) struct Geometry {
    count: i32,
    width: i32,
    gap: i32,
}
impl Geometry {
    pub fn new(c: &Settings) -> Self {
        if matches!(mode(c), 1 | 4) {
            return Self {
                count: 0,
                width: 3,
                gap: 3,
            };
        }
        let (width, gap) = if c.spectrum_width == 0 {
            (3, 3)
        } else {
            (
                i32::from(c.spectrum_width.min(12)),
                i32::from(c.spectrum_gap.min(20)),
            )
        };
        Self {
            count: i32::from(c.spectrum_count.min(512)),
            width,
            gap,
        }
    }
    pub fn layout(self, width: i32) -> (i32, i32, i32, f32) {
        let max = (width / (2 * (self.width + self.gap))).max(1);
        let half = if self.count == 0 {
            max
        } else {
            (self.count / 2).clamp(1, max)
        };
        let step = (width / (2 * half)).max(1);
        (
            half,
            (width - step * half * 2) / 2,
            step,
            self.width as f32 * 0.5,
        )
    }
}
pub fn spectrum(width: i32, levels: &[f32], cfg: &Settings, phase: f32) -> Pixmap {
    let mut b = Pixmap::new(width as u32, 54).unwrap();
    paint(&mut b, levels, cfg, phase);
    b
}
pub fn paint(b: &mut Pixmap, levels: &[f32], cfg: &Settings, phase: f32) {
    let width = b.width() as i32;
    b.data_mut().fill(0);
    if levels.is_empty() || !levels.iter().any(|v| *v > 0.001) {
        return;
    }
    // Keep a constant visual pitch independently of the FFT band count.
    let (half, margin, step, radius) = Geometry::new(cfg).layout(width);
    let last = levels.len() - 1;
    let band = |i: usize| {
        (levels[i.saturating_sub(1)] + 2. * levels[i] + levels[(i + 1).min(last)]) * 0.25
    };
    let palette = stops(cfg, phase, levels);
    let style = mode(cfg);
    let bass = bass_peak(levels);
    let phase = if cfg.animations { phase } else { 0. };
    let height_limit = 0.46 * cfg.spectrum_height.clamp(30, 100) as f32;
    let gain = cfg.sensitivity.clamp(50, 200) as f32 / 100.;
    let raster_height = b.height().min(54) as i32;
    let mut wave = None;
    let pixels = b.data_mut();
    let count = if style == 2 { half * 2 } else { half };
    for i in 0..count {
        let u = (i as f32 + 0.5) / count as f32;
        let pos = u * last as f32;
        let a = pos as usize;
        let v = band(a) + (band((a + 1).min(last)) - band(a)) * pos.fract();
        let edge = ((1. - u) * 16.).min(1.) * if style == 2 { (u * 16.).min(1.) } else { 1. };
        let height = 1. + height_limit * (v * gain).clamp(0., 1.).powf(0.82) * edge;
        let height = shape(style, height, bass, u, phase);
        let top = 51. - height;
        let t = u * 4.;
        let j = t as usize;
        let color: [f32; 3] = std::array::from_fn(|k| {
            palette[j][k] as f32 * (1. - t.fract()) + palette[j + 1][k] as f32 * t.fract()
        });
        let x = margin + (if style == 2 { i } else { half + i }) * step + step / 2;
        let mut paint = |col: i32, y: i32, alpha: f32| {
            if !(0..width).contains(&col) || !(0..raster_height).contains(&y) {
                return;
            }
            let a = alpha.clamp(0., 1.);
            let rgba = [
                (color[0] * a) as u8,
                (color[1] * a) as u8,
                (color[2] * a) as u8,
                (255. * a) as u8,
            ];
            let off = ((y * width + col) * 4) as usize;
            if pixels[off + 3] < rgba[3] {
                pixels[off..off + 4].copy_from_slice(&rgba);
            }
        };
        if style == 5 {
            let rx = radius.ceil() as i32;
            for k in 0..10 {
                let Some(alpha) = segment(height, k) else {
                    break;
                };
                let y = 50 - k * 5;
                for col in x - rx..x + rx {
                    for row in y - 3..y {
                        paint(col, row, alpha);
                        paint(width - 1 - col, row, alpha);
                    }
                }
            }
            continue;
        }
        if style == 1 || style == 4 {
            // Cubic B-spline. Shared tangents avoid seams on steep peaks.
            let sample = |idx: i32| {
                let z = ((idx as f32 + 0.5) / half as f32).clamp(0., 1.);
                let pos = z * last as f32;
                let j = pos as usize;
                let v = band(j) + (band((j + 1).min(last)) - band(j)) * pos.fract();
                51. - shape(
                    style,
                    1. + height_limit
                        * (v * gain).clamp(0., 1.).powf(0.82)
                        * ((1. - z) * 16.).min(1.),
                    bass,
                    z,
                    phase,
                )
            };
            let (p0, p2) = wave.unwrap_or_else(|| (sample(i - 1), sample(i + 1)));
            let p1 = top;
            let p3 = sample(i + 2);
            wave = Some((p1, p3));
            for dx in 0..6 {
                let col = x + dx - 3;
                let t = dx as f32 / 6.;
                let ridge = (p0 * (1. - t).powi(3)
                    + p1 * (4. - 6. * t * t + 3. * t.powi(3))
                    + p2 * (1. + 3. * t + 3. * t * t - 3. * t.powi(3))
                    + p3 * t.powi(3))
                    / 6.;
                let height = 51. - ridge;
                let curtain = if style == 4 {
                    0.5 + 0.5 * (col as f32 * 0.055 + phase * 1.8).sin()
                } else {
                    0.
                };
                for y in (ridge as i32 - 5)..54 {
                    let d = y as f32 - ridge;
                    let a = if style == 1 {
                        (1.7 - d.abs()).clamp(0., 1.) + 0.23 * (1. - d.abs() / height).max(0.)
                    } else {
                        let t = ((d + 5.) / (height + 7.)).clamp(0., 1.);
                        let strand =
                            (1. - (d - height * (0.24 + 0.2 * curtain)).abs() / 3.).max(0.);
                        t * t * 0.85 + 0.28 * (1. - d.abs() / 5.).max(0.) + 0.27 * curtain * strand
                    };
                    paint(col, y, a);
                    paint(width - 1 - col, y, a);
                }
            }
            continue;
        }
        if style == 3 {
            for k in 0..3 {
                let t = (phase * 0.55 + (i * 37 % 97) as f32 / 97. + k as f32 / 3.).fract();
                let y = 51. - height * t;
                for dy in -2..=2 {
                    for dx in -2..=2 {
                        let a = (1.9 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0., 1.)
                            * (1. - 0.68 * t);
                        let row = y as i32 + dy;
                        paint(x + dx, row, a);
                        paint(width - 1 - x - dx, row, a);
                    }
                }
            }
            continue;
        }
        // Rasterize each pair of rounded bars directly into premultiplied RGBA.
        for y in (top as i32 - 3)..54 {
            let dy = (top - y as f32).max(y as f32 - 51.).max(0.);
            let light = 1. - 0.28 * ((y as f32 - top) / height).clamp(0., 1.);
            let radius = radius.min(3. + (51. - top) / 2.);
            let extent = radius.ceil() as i32;
            for dx in -extent..=extent {
                let d = ((dx * dx) as f32 + dy * dy).sqrt();
                let alpha = ((radius + 0.5 - d).clamp(0., 1.)
                    + 0.09 * (radius + 1.5 - d).clamp(0., 1.))
                .min(1.)
                    * light;
                paint(x + dx, y, alpha);
                if style != 2 {
                    paint(width - 1 - x - dx, y, alpha);
                }
            }
        }
    }
}

#[test]
fn no_decorative_drift_with_animations_disabled() {
    for style in [3, 4] {
        let cfg = Settings {
            animations: false,
            spectrum_style: style,
            ..Settings::new(Default::default())
        };
        let levels = [0.35, 0.75, 0.1];
        assert_eq!(
            spectrum(516, &levels, &cfg, 0.).data(),
            spectrum(516, &levels, &cfg, 1.).data()
        );
    }
}
#[test]
fn wide_spectrum() {
    assert!(
        spectrum(2560, &[0.; 68], &Settings::new(Default::default()), 0.)
            .data()
            .iter()
            .all(|v| *v == 0)
    );
    let mut bands = [0.6; 68];
    bands[0] = 0.;
    let image = spectrum(2560, &bands, &Settings::new(Default::default()), 0.);
    let row = &image.data()[51 * 2560 * 4..52 * 2560 * 4];
    let count = row
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 120)
        .count();
    assert_eq!(count, 426 * 3);
    for (a, b) in row
        .as_chunks::<4>()
        .0
        .iter()
        .zip(row.as_chunks::<4>().0.iter().rev())
    {
        assert_eq!(a, b);
    }
}

#[test]
fn styles_are_distinct_and_premultiplied() {
    let mut cfg = Settings::new(crate::config::Rect::new(0, 0, 1920, 1080));
    let mut preview = Pixmap::new(900, 5 * 62).unwrap();
    preview.fill(tiny_skia::Color::from_rgba8(23, 14, 34, 255));
    let bands: [f32; 68] = std::array::from_fn(|i| {
        0.41 + 0.28 * (i as f32 * 0.52).cos() + 0.16 * (i as f32 * 0.18).sin()
    });
    let mut images = Vec::new();
    for mode in 0..5 {
        cfg.spectrum_style = mode;
        let image = spectrum(900, &bands, &cfg, 0.5);
        assert!(image
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[..3].iter().all(|v| *v <= p[3])));
        assert!(image.data().iter().any(|v| *v > 100));
        assert!(!images.contains(&image));
        preview.draw_pixmap(
            0,
            i32::from(mode) * 62,
            image.as_ref(),
            &Default::default(),
            tiny_skia::Transform::identity(),
            None,
        );
        images.push(image);
    }
    if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
        preview
            .save_png(std::path::PathBuf::from(dir).join("styles.png"))
            .unwrap();
    }
}

#[test]
fn spacing_color_and_symmetric_density() {
    let mut cfg = Settings::new(Default::default());
    cfg.spectrum_count = 80;
    cfg.spectrum_width = 5;
    cfg.spectrum_gap = 2;
    cfg.spectrum_color = true;
    cfg.spectrum_rgb = [235, 25, 81];
    assert_eq!(Geometry::new(&cfg).layout(1200), (40, 0, 15, 2.5));
    assert_eq!(stops(&cfg, 0., &[1.])[0], [235, 25, 81, 255]);
    for w in [1, 160, 410, 1920, 2560, 3840] {
        for width in [1, 4, 12] {
            cfg.spectrum_width = width;
            let img = spectrum(w, &[0.5; 68], &cfg, 0.);
            let row = &img.data()[(50 * w * 4) as usize..(51 * w * 4) as usize];
            assert!(row
                .as_chunks::<4>()
                .0
                .iter()
                .eq(row.as_chunks::<4>().0.iter().rev()));
        }
    }
}

thread_local! {static OFFSET:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};}

#[derive(Default)]
pub(crate) struct Rotation {
    last_signal: Option<std::time::Instant>,
}
impl Rotation {
    // Change style on a fresh burst of system audio, never on a short beat gap.
    pub fn update(&mut self, s: &Settings, levels: &crate::audio::Levels, now: std::time::Instant) {
        if !s.spectrum_auto || !s.audio || s.eq_dashboard {
            self.last_signal = None;
            OFFSET.set(0);
        } else if levels.iter().any(|&v| v > 0.02)
            && self
                .last_signal
                .replace(now)
                .is_some_and(|t| now.duration_since(t) >= std::time::Duration::from_secs(2))
        {
            next_mode(s);
        }
    }
}
#[test]
fn rotation_waits_for_silence_and_fresh_signal() {
    use std::time::{Duration, Instant};
    let mut s = Settings::new(Default::default());
    s.audio = true;
    s.spectrum_auto = true;
    let mut r = Rotation::default();
    let t = Instant::now();
    let first = mode(&s);
    for (n, v) in [(0, 0.5), (1, 0.2), (4, 0.)] {
        r.update(&s, &[v; crate::audio::BANDS], t + Duration::from_secs(n));
        assert_eq!(mode(&s), first);
    }
    r.update(&s, &[0.2; crate::audio::BANDS], t + Duration::from_secs(5));
    assert_ne!(mode(&s), first);
    s.spectrum_auto = false;
    r.update(&s, &[0.2; crate::audio::BANDS], t + Duration::from_secs(6));
    assert_eq!(mode(&s), s.spectrum_style);
}
fn next_mode(s: &Settings) {
    OFFSET.set(if s.spectrum_auto {
        (OFFSET.get() + 1) % 5
    } else {
        0
    })
}
pub(crate) fn mode(s: &Settings) -> u8 {
    if s.eq_dashboard {
        return 5;
    }
    if s.spectrum_auto {
        (s.spectrum_style.min(4) + OFFSET.get()) % 5
    } else {
        s.spectrum_style
    }
}
/// The FFT already uses logarithmic bands. Cross-fade at both boundaries.
pub(crate) fn balance(levels: &mut crate::audio::Levels, gains: [u8; 3]) {
    if gains == [100; 3] {
        return;
    }
    let [low, mid, high] = gains.map(|v| v.min(200) as f32 * 0.01);
    for (i, v) in levels.iter_mut().enumerate() {
        let mix = |a: f32, b: f32, center: f32| {
            a + (b - a) * ((i as f32 - center + 3.) / 6.).clamp(0., 1.)
        };
        let k = if i < 32 {
            mix(low, mid, 18.)
        } else {
            mix(mid, high, 45.)
        };
        *v = (*v * k).clamp(0., 1.);
    }
}
#[test]
fn three_bands_and_mode_rotation() {
    let mut levels = [0.6; crate::audio::BANDS];
    balance(&mut levels, [0, 100, 200]);
    assert_eq!((levels[0], levels[31], levels[67]), (0., 0.6, 1.));
    let mut s = Settings::new(Default::default());
    s.spectrum_auto = true;
    let first = mode(&s);
    for _ in 0..4 {
        next_mode(&s);
        assert_ne!(mode(&s), first)
    }
    next_mode(&s);
    assert_eq!(mode(&s), first);
}
pub(crate) fn bass_peak(levels: &[f32]) -> f32 {
    levels
        .iter()
        .take(12)
        .fold(0f32, |peak, n| peak.max(*n))
        .clamp(0., 1.)
}
// Keep both renderers on the same envelope. Low frequencies lift the
// particles while the phase offset travels across the liquid wave.
pub(crate) fn shape(style: u8, height: f32, bass: f32, u: f32, phase: f32) -> f32 {
    let scale = match style {
        1 => 1. + (u * 19. - phase * 2.7).sin() * 0.13 * bass,
        3 => 0.8 + bass * 0.52,
        _ => 1.,
    };
    (height * scale).min(48.)
}

pub(crate) fn segment(height: f32, k: i32) -> Option<f32> {
    let delta = height - k as f32 * 5.;
    (delta > 0.).then(|| (0.70 + 0.03 * k as f32) * (delta / 3.).min(1.))
}
#[test]
fn segmented_dashboard_has_gaps_and_falls_silent() {
    let mut cfg = Settings::new(Default::default());
    cfg.eq_dashboard = true;
    let mut b = spectrum(765, &[1.; 64], &cfg, 0.);
    assert!(b.data().iter().any(|&v| v != 0));
    for row in [46, 50] {
        assert!(b.data()[row * 765 * 4..(row + 1) * 765 * 4]
            .iter()
            .all(|&v| v == 0))
    }
    paint(&mut b, &[0.; 64], &cfg, 0.);
    assert!(b.data().iter().all(|&v| v == 0));
}

#[test]
fn short_surfaces_clip_spectrum() {
    let mut cfg = Settings::new(Default::default());
    for style in 0..=4 {
        cfg.spectrum_style = style;
        let levels = [0.6; 68];
        let full = spectrum(640, &levels, &cfg, 0.);
        let mut small = Pixmap::new(640, 40).unwrap();
        paint(&mut small, &levels, &cfg, 0.);
        assert_eq!(small.data(), &full.data()[..small.data().len()]);
    }
}

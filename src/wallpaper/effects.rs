//! Native photo animation. Build optical masks once, then reuse the same
//! premultiplied RGBA buffers on the renderer thread. No per-frame allocations.
use super::Style;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

pub(super) struct Effects {
    // Only the editable RGBA preview needs the original after applying brightness.
    source: Option<Pixmap>,
    base: Pixmap,
    output: Pixmap,
    brightness: u8,
    lamps: Vec<Lamp>,
    road: Road,
    drops: Vec<Drop>,
}

impl Effects {
    pub(super) fn new(source: &Pixmap, width: u32, height: u32) -> Option<Self> {
        Self::build(source, width, height, None)
    }

    pub(super) fn desktop(
        source: &Pixmap,
        width: u32,
        height: u32,
        brightness: u8,
    ) -> Option<Self> {
        Self::build(source, width, height, Some(brightness))
    }

    fn build(source: &Pixmap, width: u32, height: u32, desktop: Option<u8>) -> Option<Self> {
        if width == 0
            || height == 0
            || width > 16384
            || height > 16384
            || u64::from(width) * u64::from(height) > 33_177_600
        {
            return None;
        }
        let mut photo = Pixmap::new(width, height)?;
        let (sw, sh) = (source.width() as f32, source.height() as f32);
        let k = (width as f32 / sw).max(height as f32 / sh);
        let transform = Transform::from_scale(k, k).post_translate(
            (width as f32 - sw * k) * 0.5,
            (height as f32 - sh * k) * 0.5,
        );
        photo.draw_pixmap(
            0,
            0,
            source.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bicubic,
                ..Default::default()
            },
            transform,
            None,
        );
        // Composite transparent PNGs onto black. All later blends are opaque.
        for pixel in photo.data_mut().as_chunks_mut::<4>().0 {
            pixel[3] = 255;
            if desktop.is_some() {
                pixel.swap(0, 2);
            }
        }
        let count = (width as usize * height as usize / 1750).clamp(72, 4800);
        let lamps = emitters(&photo);
        let road = Road::new(&photo);
        let brightness = desktop.unwrap_or(100).clamp(30, 130);
        if brightness != 100 {
            let lut = brightness_lut(brightness);
            for p in photo.data_mut().as_chunks_mut::<4>().0 {
                *p = adjust(*p, &lut);
            }
        }
        Some(Self {
            lamps,
            road,
            drops: (0..count).map(Drop::new).collect(),
            source: desktop.is_none().then(|| photo.clone()),
            base: photo,
            output: Pixmap::new(width, height)?,
            brightness,
        })
    }

    pub(super) fn frame(&mut self, style: &Style, time: f32) -> &Pixmap {
        let light = style.brightness.clamp(30, 130);
        let mut native_style;
        let style = if let Some(source) = &self.source {
            if light != self.brightness {
                self.brightness = light;
                let lut = brightness_lut(light);
                for (p, s) in self
                    .base
                    .data_mut()
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(source.data().as_chunks::<4>().0)
                {
                    *p = adjust(*s, &lut);
                }
            }
            style
        } else {
            // Desktop style changes replace the surface. The static photo, lights
            // and reflections already use native BGR order, only swap the tint.
            debug_assert_eq!(light, self.brightness);
            native_style = *style;
            native_style.color.swap(0, 2);
            &native_style
        };
        if style.glow == 0 && style.rain == 0 && style.reflections == 0 {
            return &self.base;
        }
        self.output.data_mut().copy_from_slice(self.base.data());
        let w = self.output.width() as usize;
        let h = self.output.height() as usize;
        let pixels = self.output.data_mut().as_chunks_mut::<4>().0;
        if style.glow > 0 {
            for lamp in &self.lamps {
                lamp.paint(pixels, style, time);
            }
        }
        if style.reflections > 0 {
            self.road.paint(pixels, w, style, time);
        }
        if style.rain > 0 {
            rain(pixels, w, h, &self.drops, style, time);
        }
        &self.output
    }
}

fn brightness_lut(light: u8) -> [u8; 256] {
    std::array::from_fn(|i| ((i * light as usize + 50) / 100).min(255) as u8)
}

fn adjust([r, g, b, _]: [u8; 4], lut: &[u8; 256]) -> [u8; 4] {
    [lut[r as usize], lut[g as usize], lut[b as usize], 255]
}

fn noise(seed: usize) -> f32 {
    let n = (seed as u32).wrapping_mul(0x9e3779b9);
    let n = (n ^ (n >> 16)).wrapping_mul(0x85ebca6b);
    (n ^ (n >> 13)) as f32 / u32::MAX as f32
}

struct Lamp {
    spans: Vec<(usize, usize)>,
    mask: Vec<u8>,
    color: [u8; 3],
    phase: f32,
    rate: f32,
}

// Prefer bright saturated highlights (signs and tail lights). Suppress nearby
// peaks so a single headlight cannot cover the image with a dozen halos.
fn emitters(photo: &Pixmap) -> Vec<Lamp> {
    let w = photo.width() as usize;
    let h = photo.height() as usize;
    let unit = (h.min(w) / 10).clamp(6, 280);
    let pixels = photo.data().as_chunks::<4>().0;
    let mut peaks = vec![(0u16, 0usize); w.div_ceil(unit) * h.div_ceil(unit)];
    for y in (0..h * 4 / 5).step_by(3) {
        for x in (0..w).step_by(3) {
            let [r, g, b, _] = pixels[y * w + x];
            let top = r.max(g).max(b);
            let low = r.min(g).min(b);
            let score = u16::from(top) + u16::from(top - low) / 2;
            let best = &mut peaks[(y / unit) * w.div_ceil(unit) + x / unit];
            if score > best.0 {
                *best = (score, y * w + x);
            }
        }
    }
    peaks.sort_unstable_by_key(|&(score, _)| std::cmp::Reverse(score));
    let mut picked = Vec::new();
    let mut lights = Vec::new();
    for (score, i) in peaks {
        if score < 110 || lights.len() >= 16 {
            break;
        }
        let (x, y) = (i % w, i / w);
        if picked
            .iter()
            .any(|&(a, b)| x.abs_diff(a).pow(2) + y.abs_diff(b).pow(2) < unit * unit)
        {
            continue;
        }
        picked.push((x, y));
        let radius = (unit as f32 * (0.62 + noise(i) * 0.64)) as usize;
        let left = x.saturating_sub(radius);
        let top = y.saturating_sub(radius);
        let right = (x + radius + 1).min(w);
        let bottom = (y + radius + 1).min(h);
        let mut mask = Vec::with_capacity((right - left) * (bottom - top));
        let mut spans = Vec::with_capacity(bottom - top);
        let power = (score as f32 / 255.).min(1.) * 92.;
        for py in top..bottom {
            let start = mask.len();
            let dy = py.abs_diff(y) as f32 / radius as f32;
            for px in left..right {
                let dx = px.abs_diff(x) as f32 / radius as f32;
                let v = (1. - dx * dx - dy * dy).max(0.);
                mask.push((v.powi(4) * power) as u8);
            }
            // The fourth-power falloff leaves most of the square exactly zero.
            let row = &mask[start..];
            if let Some(first) = row.iter().position(|&m| m != 0) {
                let end = row.iter().rposition(|&m| m != 0).unwrap() + 1;
                let len = end - first;
                spans.push((py * w + left + first, len));
                mask.copy_within(start + first..start + end, start);
                mask.truncate(start + len);
            } else {
                mask.truncate(start);
            }
        }
        let [r, g, b, _] = pixels[i];
        lights.push(Lamp {
            spans,
            mask,
            color: [r, g, b],
            phase: noise(i + 27) * std::f32::consts::TAU,
            rate: 0.72 + noise(i + 41) * 0.96,
        });
    }
    lights
}

impl Lamp {
    fn paint(&self, pixels: &mut [[u8; 4]], style: &Style, t: f32) {
        let pulse = 0.65
            + 0.25 * (t * self.rate + self.phase).sin()
            + 0.1 * (t * 2.7 + self.phase * 3.).sin();
        let gain = pulse * style.glow as f32 * 0.01;
        let rgb: [u16; 3] = std::array::from_fn(|i| {
            ((self.color[i] as f32 * 0.52 + style.color[i] as f32 * 0.48) * gain) as u16
        });
        let [r, g, b] = rgb;
        let rgb = [r, g, b, 0];
        let mut rest = self.mask.as_slice();
        for &(first, len) in &self.spans {
            let (mask, tail) = rest.split_at(len);
            rest = tail;
            for (p, &m) in pixels[first..first + len].iter_mut().zip(mask) {
                for j in 0..4 {
                    p[j] = p[j].saturating_add(((u16::from(m) * rgb[j]) >> 8) as u8);
                }
            }
        }
    }
}

// A vertically diffused reflection of actual local lights, limited to the
// pavement. Precompute the texture and sample each row with a different phase.
struct Road {
    strip: Vec<[u8; 4]>,
    rows: Vec<(f32, f32, f32)>,
    margin: usize,
}
impl Road {
    fn new(photo: &Pixmap) -> Self {
        let w = photo.width() as usize;
        let h = photo.height() as usize;
        let n = (h / 5).max(1);
        let margin = (w / 200).clamp(2, 32);
        let stride = w + margin * 2;
        let pixels = photo.data().as_chunks::<4>().0;
        let mut strip = Vec::with_capacity(n * stride);
        let mut rows = Vec::with_capacity(n);
        let mut trail = vec![[0u16; 3]; stride];
        for y in 0..n {
            let depth = y as f32 / n as f32;
            let fade = ((depth - 0.04) * 4.).clamp(0., 1.);
            let height = (h - n).saturating_sub(y * 2 + 1);
            let phase = noise(y / 3 + 33) * 2.1 + y as f32 * 0.06;
            let sparkle = (0.45 + noise(y + 211) * 0.55) * fade * fade;
            rows.push((phase, sparkle, depth));
            for (x, col) in trail.iter_mut().enumerate() {
                let px = x.saturating_sub(margin).min(w - 1);
                let source = pixels[height * w + px];
                let peak = source[0].max(source[1]).max(source[2]);
                let mut out = [0; 4];
                for c in 0..3 {
                    let light = (u16::from(peak.saturating_sub(46)) * u16::from(source[c])) >> 8;
                    col[c] = ((col[c] * 15 + light) / 16).max(light / 2);
                    out[c] = col[c] as u8;
                }
                strip.push(out);
            }
        }
        Self {
            strip,
            rows,
            margin,
        }
    }
    fn paint(&self, pixels: &mut [[u8; 4]], w: usize, style: &Style, t: f32) {
        let start = pixels.len() - self.rows.len() * w;
        let stride = w + 2 * self.margin;
        let power = style.reflections as f32 * 0.01;
        for (i, &(phase, fade, depth)) in self.rows.iter().enumerate() {
            let wave = (phase + t * 1.52).sin() * 0.59 + (phase * 2.4 - t * 2.17).sin() * 0.4;
            let offset = (self.margin as f32 * (1. + wave * depth)) as usize;
            let light = power * fade * (0.76 + 0.2 * (phase * 1.3 - t * 2.1).cos());
            let [r, g, b] = style
                .color
                .map(|c| ((132. + c as f32 * 0.48) * light) as u16);
            if r | g | b == 0 {
                continue;
            }
            let gain = [r, g, b, 0];
            let idx = start + i * w;
            let src = i * stride + offset;
            for (p, q) in pixels[idx..idx + w]
                .iter_mut()
                .zip(&self.strip[src..src + w])
            {
                for j in 0..4 {
                    p[j] = p[j].saturating_add(((u16::from(q[j]) * gain[j]) >> 8) as u8);
                }
            }
        }
    }
}

struct Drop {
    x: f32,
    y: f32,
    speed: f32,
    length: f32,
    alpha: f32,
}

impl Drop {
    fn new(i: usize) -> Self {
        let layer = match i % 10 {
            0 => 1.,
            1..=3 => 0.62,
            _ => 0.3,
        };
        let seed = 5 * i + 17;
        Self {
            x: noise(seed),
            y: noise(seed + 1),
            speed: (0.25 + 0.66 * layer) * (0.8 + 0.4 * noise(seed + 2)),
            length: (0.003 + 0.017 * layer) * (0.7 + 0.6 * noise(seed + 3)),
            alpha: (0.13 + 0.44 * layer) * (0.5 + 0.5 * noise(seed + 4)),
        }
    }
}

fn rain(pixels: &mut [[u8; 4]], w: usize, h: usize, drops: &[Drop], style: &Style, t: f32) {
    let density = style.rain.min(100) as usize;
    let opacity = 0.36 + density as f32 * 0.0064;
    let color = style.color.map(|c| u16::from(c) / 2 + 128);
    let wind = 0.13 + 0.024 * (t * 0.48).sin();
    for d in &drops[..drops.len() * density / 100] {
        let length = (h as f32 * d.length).max(2.);
        let at = d.y + t * d.speed;
        let y = at.fract() * (h as f32 + length);
        let x = (d.x - at * 0.13 * h as f32 / w as f32).rem_euclid(1.) * w as f32;
        let alpha = d.alpha * opacity * 255.;
        for row in ((y - length).ceil().max(0.) as usize)..((y.ceil() as usize).min(h)) {
            let dy = y - row as f32;
            let px = x + wind * dy;
            let ix = px as usize;
            if ix + 1 >= w {
                continue;
            }
            let gain = alpha * (1. - dy / length).max(0.) * dy.min(1.);
            let f = px.fract();
            for (offset, weight) in [(0, 1. - f), (1, f)] {
                let p = &mut pixels[row * w + ix + offset];
                let a = (gain * weight) as u16;
                for c in 0..3 {
                    p[c] = ((u16::from(p[c]) * (256 - a) + color[c] * a) >> 8) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

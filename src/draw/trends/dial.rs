//! Fixed dial marks are sparse. Cache their premultiplied samples and draw
//! just the moving needle as a path. One size/theme per rendering thread.
use super::*;
use std::cell::RefCell;

const WARNING: Ink = [255, 69, 105, 255];
#[derive(PartialEq)]
struct Key {
    size: (u32, u32),
    transform: Transform,
    colors: [Ink; 4],
    warning: Ink,
}

type Samples = Vec<(usize, Ink)>;
struct Dials {
    key: Key,
    marks: Vec<Samples>,
}
thread_local! {static DIALS:RefCell<Option<Dials>>=const{RefCell::new(None)};}

fn mark(b: &mut Pixmap, t: Transform, x: f32, k: usize, ink: Ink) {
    tick(
        b,
        t,
        x,
        k as f32 / 30.,
        if k % 5 == 0 { 32. } else { 36. },
        if k >= 26 { WARNING } else { ink },
    );
}

impl Dials {
    fn new(key: Key, order: u8) -> Self {
        let (w, h) = key.size;
        let t = key.transform;
        let mut scratch = Pixmap::new(w, h).unwrap();
        let mut marks = Vec::with_capacity(124);
        // Center radius 36, half length 4, round cap <= 1.2, plus AA fringe.
        let pad = (6. * t.sx.max(t.sy)).ceil() as i32 + 3;
        for n in 0..4 {
            let x = 65. + 94. * n as f32;
            for k in 0..=30 {
                mark(&mut scratch, t, x, k, TINT[metric(n, order)]);
                let (dy, dx) = (144. + 252. * (k as f32 / 30.)).to_radians().sin_cos();
                let mut center = tiny_skia::Point::from_xy(x + 36. * dx, 66. + 36. * dy);
                t.map_point(&mut center);
                let (cx, cy) = (center.x as i32, center.y as i32);
                let mut samples = Vec::new();
                let pixels = scratch.data_mut();
                for y in (cy - pad).max(0)..=(cy + pad).min(h as i32 - 1) {
                    for x in (cx - pad).max(0)..=(cx + pad).min(w as i32 - 1) {
                        let i = 4 * (y as usize * w as usize + x as usize);
                        if pixels[i + 3] != 0 {
                            samples.push((i, pixels[i..i + 4].try_into().unwrap()));
                            pixels[i..i + 4].fill(0);
                        }
                    }
                }
                marks.push(samples);
            }
        }
        Self { key, marks }
    }
}
pub(super) fn paint(b: &mut Pixmap, t: Transform, values: [f32; 4], order: u8) {
    let key = Key {
        size: (b.width(), b.height()),
        transform: t,
        colors: std::array::from_fn(|n| crate::palette::map(TINT[metric(n, order)])),
        warning: crate::palette::map(WARNING),
    };
    DIALS.with_borrow_mut(|cache| {
        if cache.as_ref().is_none_or(|d| d.key != key) {
            *cache = Some(Dials::new(key, order));
        }
        let d = cache.as_ref().unwrap();
        for n in 0..4 {
            let value = values[metric(n, order)].clamp(0., 100.);
            if value <= 0. {
                continue;
            }
            let last = (value * 0.3).round() as usize;
            let data = b.data_mut();
            for mark in &d.marks[n * 31..=n * 31 + last] {
                for &(i, src) in mark {
                    let inv = 255 - u16::from(src[3]);
                    for (dst, s) in data[i..i + 4].iter_mut().zip(src) {
                        *dst = s.saturating_add(((u16::from(*dst) * inv + 127) / 255) as u8);
                    }
                }
            }
            tick(b, t, 65. + 94. * n as f32, value / 100., 30., WHITE);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn direct(b: &mut Pixmap, t: Transform, values: [f32; 4], order: u8) {
        for n in 0..4 {
            let j = metric(n, order);
            let value = values[j].clamp(0., 100.);
            if value <= 0. {
                continue;
            }
            let x = 65. + 94. * n as f32;
            for k in 0..=(value * 0.3).round() as usize {
                mark(b, t, x, k, TINT[j]);
            }
            tick(b, t, x, value / 100., 30., WHITE);
        }
    }
    #[test]
    fn dials_match_paths_after_scaling_reordering_and_clipping() {
        for (w, h, z) in [
            (412, 154, 1.),
            (517, 193, 1.15),
            (296, 111, 0.9),
            (824, 308, 1.3),
        ] {
            let t = Transform::from_scale(z * w as f32 / 412., z * h as f32 / 154.)
                .post_translate(w as f32 * (1. - z) * 0.5, h as f32 * (1. - z) * 0.5);
            for order in [0, 2, 2, 3] {
                let mut a = Pixmap::new(w, h).unwrap();
                a.fill(tiny_skia::Color::from_rgba8(16, 25, 48, 220));
                let mut b = a.clone();
                let values = [0., 18.5, 91., 100.];
                direct(&mut a, t, values, order);
                paint(&mut b, t, values, order);
                let delta = a
                    .data()
                    .iter()
                    .zip(b.data())
                    .map(|(&x, &y)| x.abs_diff(y))
                    .max()
                    .unwrap();
                assert!(delta <= 2, "{w}x{h} delta={delta}");
            }
        }
    }
    #[test]
    #[ignore = "measure meter overlay only in release mode"]
    fn dial_frame_cost() {
        for render in [direct, paint] {
            let mut b = Pixmap::new(412, 154).unwrap();
            let start = std::time::Instant::now();
            for i in 0..1000 {
                b.data_mut().fill(0);
                let v = (i % 101) as f32;
                render(&mut b, Transform::identity(), [v, 100. - v, 35., 63.], 0);
                std::hint::black_box(&b);
            }
            println!("1000 frames in {:?}", start.elapsed());
        }
    }
}

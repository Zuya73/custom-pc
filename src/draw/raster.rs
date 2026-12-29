//! Text and card background caches, with their eviction tests.
use super::*;
// Glyph masks are blended directly into the premultiplied RGBA buffer.
pub(crate) fn text(
    b: &mut Pixmap,
    font: &Font,
    txt: &str,
    center: (f32, f32),
    size: f32,
    spacing: f32,
    c: Ink,
) {
    // Glyphs bypass tiny-skia paints, so apply the active theme here once.
    let c = crate::palette::map(c);
    GLYPHS.with_borrow_mut(|cache| {
        let width = txt
            .chars()
            .map(|ch| cache.get(font, ch, size).0.advance_width + spacing)
            .sum::<f32>()
            - spacing;
        let mut x = center.0 - width * 0.5;
        let baseline = (center.1 + size * 0.35).round() as i32;
        let w = b.width() as usize;
        let h = b.height() as i32;
        let bytes = b.data_mut();
        for ch in txt.chars() {
            let (m, alpha) = cache.get(font, ch, size);
            let x0 = x.round() as i32 + m.xmin;
            let y0 = baseline - m.height as i32 - m.ymin;
            x += m.advance_width + spacing;
            let left = (-x0).max(0) as usize;
            let right = m.width.min((w as i32 - x0).max(0) as usize);
            if left >= right {
                continue;
            }
            for (row, mask) in alpha.chunks_exact(m.width).enumerate() {
                let y = y0 + row as i32;
                if !(0..h).contains(&y) {
                    continue;
                }
                let offset = (y as usize * w + (x0 + left as i32) as usize) * 4;
                let dst = &mut bytes[offset..offset + 4 * (right - left)];
                for (pixel, &opacity) in dst
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&mask[left..right])
                {
                    if opacity == 0 {
                        continue;
                    }
                    if opacity == 255 {
                        *pixel = c;
                        continue;
                    }
                    let a = u32::from(opacity);
                    for (dst, ink) in pixel.iter_mut().zip(c) {
                        *dst =
                            ((u32::from(ink) * a + u32::from(*dst) * (255 - a) + 127) / 255) as u8;
                    }
                }
            }
        }
    })
}

type GlyphKey = (usize, char, u32);
type Glyph = (fontdue::Metrics, Box<[u8]>);
#[derive(Default)]
struct Glyphs {
    entries: std::collections::HashMap<GlyphKey, Glyph>,
    order: std::collections::VecDeque<GlyphKey>,
    bytes: usize,
}
impl Glyphs {
    fn get(&mut self, font: &Font, ch: char, size: f32) -> &Glyph {
        let key = (font.file_hash(), ch, size.to_bits());
        if !self.entries.contains_key(&key) {
            let (m, mask) = font.rasterize(ch, size);
            while self.bytes + mask.len() > 2 * 1024 * 1024 || self.entries.len() >= 2048 {
                let Some(old) = self.order.pop_front() else {
                    break;
                };
                self.bytes -= self.entries.remove(&old).unwrap().1.len();
            }
            self.bytes += mask.len();
            self.order.push_back(key);
            self.entries.insert(key, (m, mask.into_boxed_slice()));
        }
        &self.entries[&key]
    }
}
pub(crate) fn advance(font: &Font, ch: char, size: f32) -> f32 {
    GLYPHS.with_borrow_mut(|cache| cache.get(font, ch, size).0.advance_width)
}
type BackgroundKey = (
    i32,
    i32,
    u32,
    (bool, u8, bool),
    [Ink; 8],
    usize,
    (u8, u8, Vec<[u8; 3]>),
);
// Preserve the rounded outline, shadow and gradient together. Individually
// scaled widgets used to evict each other's background on every refresh.
const BG_BYTES: usize = 2 * 1024 * 1024;
const BG_SLOTS: usize = 4;
thread_local! {
    static GLYPHS:std::cell::RefCell<Glyphs>=std::cell::RefCell::new(Glyphs::default());
    static BACKGROUND:std::cell::RefCell<Vec<(BackgroundKey,Pixmap)>>=const{std::cell::RefCell::new(Vec::new())};
}
pub(crate) fn card_background(r: BoxPx) -> Pixmap {
    if crate::palette::isolated() {
        return Pixmap::new(r.w as u32, r.h as u32).unwrap();
    }
    let detail = crate::palette::detail();
    let (stroke, blur) = (detail.0, detail.1);
    let key = (
        r.w,
        r.h,
        crate::palette::radius(17.).to_bits(),
        crate::palette::frame_style(),
        [
            [15, 4, 25, 100],
            [40, 22, 57, 236],
            [16, 11, 30, 242],
            LILAC,
            [134, 105, 203, 255],
            [226, 104, 202, 255],
            PINK,
            [3, 1, 7, 255],
        ]
        .map(crate::palette::map),
        crate::palette::gradient_inks(&[LILAC, PINK]).len(),
        detail,
    );
    BACKGROUND.with_borrow_mut(|slot| {
        if let Some(i) = slot.iter().position(|(old, _)| old == &key) {
            slot[..=i].rotate_right(1);
            return slot[0].1.clone();
        }
        let mut b = Pixmap::new(r.w as u32, r.h as u32).unwrap();
        let s = r.w as f32 / 412.;
        let t = Transform::from_scale(s, r.h as f32 / 154.);
        let bg = round(5., 5., 402., 144., 17.);
        let shadow = crate::palette::frame_style().1;
        if shadow > 0 {
            for (width, alpha) in [(9., 0.3), (7., 0.6), (5., 0.9)] {
                line(
                    &mut b,
                    &bg,
                    &solid([3, 1, 7, (shadow as f32 * alpha) as u8]),
                    width,
                    t,
                );
            }
        }
        line(&mut b, &bg, &solid([15, 4, 25, 100]), 5., t);
        fill(
            &mut b,
            &bg,
            &gradient(155., 0., 67., 154., &[[40, 22, 57, 236], [16, 11, 30, 242]]),
            t,
        );
        if crate::palette::frame_style().0 && stroke > 0 {
            let px = stroke as f32 * 0.1;
            if blur > 0 {
                for (width, factor) in [(9., 0.12), (6., 0.24), (3., 0.48)] {
                    let mut ink = LILAC;
                    ink[3] = (blur as f32 * factor) as u8;
                    line(&mut b, &bg, &solid(ink), px + width * blur as f32 / 100., t);
                }
            }
            line(&mut b, &bg, &edge(412., 154.), px, t);
        }
        if b.data().len() <= 1024 * 1024 {
            let mut used = b.data().len();
            let keep = slot
                .iter()
                .take(BG_SLOTS - 1)
                .take_while(|(_, p)| {
                    used += p.data().len();
                    used <= BG_BYTES
                })
                .count();
            slot.truncate(keep);
            slot.insert(0, (key, b.clone()));
        }
        b
    })
}
#[test]
#[ignore = "benchmark mixed-scale card rendering with Windows fonts"]
fn mixed_scale_widget_benchmark() {
    let f = Fonts::load().unwrap();
    let sizes = [(330, 123), (412, 154), (494, 185), (618, 231)];
    let render = |i: usize| {
        let (w, h) = sizes[i];
        f.card(
            1,
            BoxPx::new(0, 0, w, h),
            crate::metrics::Snapshot::default(),
            None,
            false,
        )
    };
    let clear = || BACKGROUND.with_borrow_mut(Vec::clear);
    let reference: Vec<_> = (0..4)
        .map(|i| {
            clear();
            render(i)
        })
        .collect();
    for (i, p) in reference.iter().enumerate() {
        assert_eq!(p.data(), render(i).data());
    }
    for mixed in [false, true] {
        clear();
        let start = std::time::Instant::now();
        for i in 0..160 {
            std::hint::black_box(render(i % 4));
            if !mixed {
                BACKGROUND.with_borrow_mut(|v| v.truncate(1));
            }
        }
        println!(
            "mixed={mixed} 160 full cards in {:?}, per card {:?}",
            start.elapsed(),
            start.elapsed() / 160
        );
    }
    for n in 0..10 {
        card_background(BoxPx::new(0, 0, 616 + n, 300));
        BACKGROUND.with_borrow(|slot| {
            assert!(slot.len() <= BG_SLOTS);
            assert!(slot.iter().map(|(_, b)| b.data().len()).sum::<usize>() <= BG_BYTES)
        });
    }
}
#[test]
#[ignore = "local rendering benchmark with Windows fonts"]
fn widget_render_benchmark() {
    use std::{hint::black_box, time::Instant};
    let fonts = Fonts::load().unwrap();
    let mut image = Pixmap::new(700, 80).unwrap();
    let r = BoxPx::new(0, 0, 412, 154);
    let mut stats = crate::metrics::Snapshot {
        usage: [Some(47), Some(18), Some(55)],
        ghz: Some(4.72),
        cpu_c: Some(58),
        gpu_c: Some(46),
        ..Default::default()
    };
    for pass in 0..4 {
        let now = Instant::now();
        for n in 0..2000 {
            text(
                &mut image,
                &fonts.semibold,
                "Яндекс Погода · Процессор 4,72 ГГц · 58 °C",
                (340., 40.),
                [14., 16., 18., 21.][n % 4],
                0.,
                PALE,
            );
            black_box(&image);
        }
        let glyphs = now.elapsed().as_micros();
        let now = Instant::now();
        for n in 0..200 {
            stats.usage[0] = Some(n % 101);
            black_box(fonts.card(1, r, stats, None, false));
            black_box(fonts.card(0, r, stats, None, false));
        }
        println!(
            "pass {pass} labels-us {glyphs} cards-us {}",
            now.elapsed().as_micros()
        );
    }
}

#[test]
#[ignore = "uses Windows fonts"]
fn bounded_widget_cache() {
    let fonts = Fonts::load().unwrap();
    let mut image = Pixmap::new(220, 48).unwrap();
    let render = |img: &mut Pixmap| {
        text(
            img,
            &fonts.semibold,
            "  Пример №42 · 18 °C",
            (8., 20.),
            18.,
            0.,
            PINK,
        );
        text(img, &fonts.light, "08:27", (219., 50.), 58., 0., ICE);
    };
    render(&mut image);
    GLYPHS.with_borrow_mut(|cache| {
        for i in 0..2100 {
            cache.get(&fonts.semibold, 'А', 10. + i as f32 / 400.);
        }
        assert!(cache.bytes <= 2 * 1024 * 1024 && cache.entries.len() <= 2048);
    });
    let mut again = Pixmap::new(220, 48).unwrap();
    render(&mut again);
    assert_eq!(image.data(), again.data());
    let mut cfg = crate::config::Settings::new(BoxPx::new(0, 0, 2560, 1440));
    let rect = BoxPx::new(0, 0, 412, 154);
    let base = card_background(rect);
    assert_eq!(base.data(), card_background(rect).data());
    cfg.card_opacity = 45;
    crate::palette::select(&cfg, None);
    assert_ne!(base.data(), card_background(rect).data());
    cfg.card_opacity = 100;
    crate::palette::select(&cfg, None);
}

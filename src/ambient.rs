//! Four narrow desktop strips. Only the layer alpha changes on audio frames.
use crate::{
    audio::Levels,
    config::{Rect, Settings},
    draw,
    layer::{self, Layer},
};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_BOTTOM;
type Key = (Rect, draw::Ink, draw::Ink);
#[derive(Default)]
pub(crate) struct Glow {
    layers: Vec<(Layer, Rect)>,
    keys: Option<Key>,
    next: Option<Instant>,
    alpha: u8,
}
fn strip(w: i32, h: i32, side: usize, low: draw::Ink, high: draw::Ink) -> Option<Pixmap> {
    let mut b = Pixmap::new(w as u32, h as u32)?;
    for (i, p) in b.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (
            i as f32 % w as f32 / w as f32,
            (i / w as usize) as f32 / h as f32,
        );
        let (u, v) = match side {
            0 => (y, x),
            1 => (1. - y, 1. - x),
            2 => (1. - x, y),
            _ => (x, 1. - y),
        };
        let alpha = (255. * (1. - v).powi(3) * (0.48 + 2. * u * (1. - u))) as u8;
        let c = |i: usize| {
            ((low[i] as f32 * (1. - u) + high[i] as f32 * u) * alpha as f32 / 255.) as u8
        };
        *p = tiny_skia::PremultipliedColorU8::from_rgba(c(0), c(1), c(2), alpha)?;
    }
    Some(b)
}
impl Glow {
    pub fn update(&mut self, cfg: &Settings, levels: &Levels, paused: bool) {
        if !cfg.ambient_edges || !cfg.audio || !cfg.animations || paused {
            if self.keys.is_some() {
                *self = Self::default();
            }
            return;
        }
        let now = Instant::now();
        if self.next.is_some_and(|t| t > now) {
            return;
        }
        self.next = Some(now + Duration::from_millis(32));
        let bass = levels[..14].iter().sum::<f32>() / 14.;
        let goal = if bass < 0.018 { 0. } else { bass.sqrt() * 148. };
        let diff = goal - self.alpha as f32;
        let a = if diff.abs() <= 4. {
            goal as u8
        } else {
            (self.alpha as f32 + diff * if diff > 0. { 0.48 } else { 0.2 }) as u8
        };
        if a == 0 && self.alpha == 0 {
            return;
        }
        let r = layer::area();
        let key = (
            r,
            crate::palette::map(draw::ICE),
            crate::palette::map(draw::PINK),
        );
        if self.keys != Some(key) {
            self.layers.clear();
            if r.w < 60 || r.h < 60 || r.w > 16000 || r.h > 16000 {
                return;
            }
            let n = 24;
            for (side, bounds) in [
                Rect::new(r.x, r.y, n, r.h),
                Rect::new(r.right() - n, r.y, n, r.h),
                Rect::new(r.x, r.y, r.w, n),
                Rect::new(r.x, r.bottom() - n, r.w, n),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(img) = strip(bounds.w, bounds.h, side, key.1, key.2) {
                    let mut l = Layer::new("Neon · Подсветка", false);
                    if l.upload(bounds, &img, a) {
                        l.place(bounds, HWND_BOTTOM);
                        self.layers.push((l, bounds));
                    }
                }
            }
            self.keys = Some(key);
        } else if a != self.alpha {
            for (l, bounds) in &mut self.layers {
                if a == 0 {
                    l.hide()
                } else {
                    l.present(*bounds, a);
                    if self.alpha == 0 {
                        l.place(*bounds, HWND_BOTTOM)
                    }
                }
            }
        }
        self.alpha = a;
    }
}
#[test]
fn edge_falloff_is_directional() {
    for side in 0..4 {
        let b = strip(24, 24, side, draw::ICE, draw::PINK).unwrap();
        let test = |x, y| b.pixel(x, y).unwrap().alpha();
        assert!(match side {
            0 => test(0, 12) > test(23, 12),
            1 => test(0, 12) < test(23, 12),
            2 => test(12, 0) > test(12, 23),
            _ => test(12, 0) < test(12, 23),
        });
    }
}

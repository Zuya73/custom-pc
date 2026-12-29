//! Pointer-transparent desktop grid. One bitmap per drag, released on mouse-up.
use crate::{
    config::{Rect, Settings},
    draw,
    layer::{work_for, Layer},
};
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_TOP;
#[derive(Default)]
pub struct Guides {
    overlay: Option<(Rect, Layer)>,
}
impl Guides {
    pub fn hide(&mut self) {
        self.overlay = None;
    }
    pub fn update(&mut self, cfg: &Settings, index: usize) {
        if !cfg.grid {
            return;
        }
        let pos = if index < 4 {
            Some(cfg.panels[index])
        } else {
            cfg.extra_pos[index - 4]
        };
        let Some(r) = pos else { return };
        let area = work_for(r);
        if self
            .overlay
            .as_ref()
            .is_some_and(|(previous, _)| *previous == area)
        {
            return;
        }
        self.hide();
        let Some(bg) = grid(area, cfg.grid_step) else {
            return;
        };
        let mut view = Layer::new("Neon · Сетка", false);
        if view.upload(area, &bg, 255) {
            view.place(area, HWND_TOP);
            self.overlay = Some((area, view));
        }
    }
}
fn grid(area: Rect, step: i32) -> Option<Pixmap> {
    if area.w < 1 || area.h < 1 || (area.w as i64 * area.h as i64) > 10_000_000 {
        return None;
    }
    let mut bg = Pixmap::new(area.w as u32, area.h as u32)?;
    let stride = step.clamp(4, 48) as usize;
    let t = Transform::identity();
    let [r, g, b, a] = crate::palette::map([191, 145, 235, 100]);
    let dot = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    let line = draw::solid([191, 145, 235, 37]);
    for x in (0..area.w as usize).step_by(stride * 5) {
        bg.fill_rect(
            tiny_skia::Rect::from_xywh(x as f32, 0., 1., area.h as f32)?,
            &line,
            t,
            None,
        );
    }
    for y in (0..area.h as usize).step_by(stride * 5) {
        bg.fill_rect(
            tiny_skia::Rect::from_xywh(0., y as f32, area.w as f32, 1.)?,
            &line,
            t,
            None,
        );
    }
    let pixels = bg.pixels_mut();
    for y in (0..area.h as usize).step_by(stride) {
        for x in (0..area.w as usize).step_by(stride) {
            pixels[y * area.w as usize + x] = dot;
        }
    }

    Some(bg)
}
#[test]
fn monitor_local_alignment() {
    let b = grid(Rect::new(-900, 0, 800, 400), 12).unwrap();
    assert!(b.pixel(24, 36).unwrap().alpha() > 0);
    assert_eq!(b.pixel(25, 36).unwrap().alpha(), 0);
    assert!(grid(Rect::new(0, 0, 40000, 40000), 4).is_none());
}

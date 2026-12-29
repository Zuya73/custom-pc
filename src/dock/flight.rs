//! An animated icon in a click-through layer. Do not move, capture or
//! alter the target window; follow only a validated app in the foreground.
use super::*;
use crate::dock_apps::App;
#[derive(Default)]
pub(super) struct Flight {
    layer: Option<Layer>,
    waiting: Option<(App, POINT, Instant)>,
    flight: Option<(POINT, POINT, Instant, HWND)>,
}
fn location(from: POINT, to: POINT, t: f32) -> POINT {
    let mid = t * (1. - t);
    POINT {
        x: from.x + ((to.x - from.x) as f32 * t).round() as i32,
        y: from.y + ((to.y - from.y) as f32 * t - 52. * mid).round() as i32,
    }
}
impl Flight {
    pub fn hide(&mut self) {
        if let Some(l) = &mut self.layer {
            l.hide()
        }
        self.flight = None;
        self.waiting = None
    }
    pub fn start(&mut self, a: &App, p: POINT, _bar: Rect, enabled: bool) {
        self.hide();
        if enabled && crate::motion::animations_enabled() && !a.active && a.icon.is_some() {
            self.waiting = Some((a.clone(), p, Instant::now()))
        }
    }
    pub fn step(&mut self, apps: &[App], bar: Rect, enabled: bool) -> bool {
        if self.flight.is_none() && self.waiting.is_none() {
            return false;
        }
        if !enabled {
            self.hide();
            return false;
        }
        let active = unsafe { GetForegroundWindow() };
        if let Some((a, p, start)) = &self.waiting {
            if start.elapsed() > Duration::from_secs(2) {
                self.hide();
                return false;
            }
            let Some(window) = apps
                .iter()
                .find(|b| b.same_slot(a))
                .and_then(App::source)
                .filter(|w| *w == active)
            else {
                return false;
            };
            let Some(r) = bounds(window).filter(|r| {
                r.w >= 80 && r.h >= 64 && monitor_rect(*r, true) == monitor_rect(bar, true)
            }) else {
                return false;
            };
            let dest = POINT {
                x: p.x.clamp(r.x + 32, r.right() - 32),
                y: (r.bottom() - 46).min(bar.y - 68),
            };
            let layer = self
                .layer
                .get_or_insert_with(|| Layer::new("Neon · Запуск", false));
            let mut b = Pixmap::new(48, 48).unwrap();
            draw::circle(
                &mut b,
                24.,
                24.,
                22.,
                [144, 106, 210, 90],
                Transform::identity(),
            );
            if let Some(pic) = &a.icon {
                b.draw_pixmap(
                    8,
                    8,
                    pic.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
            let origin = *p;
            if !layer.upload(Rect::new(p.x - 24, p.y - 24, 48, 48), &b, 1) {
                self.hide();
                return false;
            }
            self.flight = Some((origin, dest, Instant::now(), window));
            self.waiting = None;
        }
        if let Some((from, to, start, window)) = self.flight {
            let t = crate::motion::fraction(start.elapsed().as_secs_f32() / 0.23);
            if t >= 1. || window != active {
                self.hide();
                return false;
            }
            let at = location(from, to, t);
            let rect = Rect::new(at.x - 24, at.y - 24, 48, 48);
            if let Some(layer) = &mut self.layer {
                layer.present(rect, (210. * (1. - t * t)) as u8);
                layer.place(rect, HWND_TOPMOST);
            }
            return true;
        }
        false
    }
}
#[test]
fn flight_ends_at_validated_target() {
    let a = POINT { x: -1500, y: 1320 };
    let b = POINT { x: -800, y: 1000 };
    let end = location(a, b, 1.);
    assert_eq!((end.x, end.y), (b.x, b.y));
    assert!(location(a, b, 0.5).y < 1160)
}

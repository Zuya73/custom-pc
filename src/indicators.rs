//! Transient input indicators and EQ controls. No global input hooks.
use crate::{
    config::{PanelMode, Rect, Settings},
    draw::{self, Fonts},
    layer::{self, Layer},
    music::Track,
};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Default)]
pub struct Indicators {
    previous: Option<(bool, u32)>,
    badge: Option<Layer>,
    at: Option<(Instant, Rect)>,
    alpha: u8,
    player: Option<Layer>,
    controls: Option<(Rect, u8, bool, bool)>,
    hover: draw::PlayerHover,
    clean: Option<Pixmap>,
    last_over: Option<Instant>,
}
fn card(w: i32, h: i32) -> Pixmap {
    let mut b = Pixmap::new(w as _, h as _).unwrap();
    let (w, h) = (w as f32, h as f32);
    let r = draw::round(1., 1., w - 2., h - 2., 18.);
    draw::fill(
        &mut b,
        &r,
        &draw::gradient(0., 0., w, h, &[[43, 26, 63, 254], [16, 12, 30, 255]]),
        Transform::identity(),
    );
    draw::line(&mut b, &r, &draw::edge(w, h), 1.4, Transform::identity());
    b
}
fn inside(r: Rect, p: POINT) -> bool {
    p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < r.bottom()
}
fn key_at(r: Rect, p: POINT) -> Option<i32> {
    inside(r, p)
        .then_some(p.x - r.x + 72)
        .filter(|x| [105, 172, 239, 306].iter().any(|k| (k - x).abs() <= 25))
}
impl Indicators {
    pub fn owns(&self, h: HWND) -> bool {
        self.controls.is_some() && self.player.as_ref().is_some_and(|l| l.hwnd == h)
    }
    pub fn press(&self, p: POINT) -> Option<i32> {
        key_at(self.controls?.0, p)
    }
    fn hide_player(&mut self) {
        if let Some(l) = &mut self.player {
            l.hide();
        }
        self.controls = None;
        self.hover = Default::default();
        self.clean = None;
        self.last_over = None;
    }
    pub fn tick(
        &mut self,
        c: &Settings,
        f: &Fonts,
        shell: &crate::shell::Shell,
        m: &Track,
        paused: bool,
    ) {
        if paused || c.panel_mode != PanelMode::Custom {
            self.hide_player();
            self.previous = None;
            self.at = None;
            if let Some(l) = &mut self.badge {
                l.hide();
            }
            return;
        }
        if c.caps_osd || c.language_osd {
            self.input(c, f);
        } else {
            self.previous = None;
        }
        let Some(z) = shell
            .music_zone
            .or_else(|| self.controls.map(|k| k.0))
            .filter(|_| m.mask & 15 != 0 && c.audio)
        else {
            self.hide_player();
            return;
        };
        let r = Rect::new(z.x + (z.w - 267) / 2, z.bottom() - 54, 267, 54);
        let p = layer::cursor();
        let over = inside(r, p)
            && unsafe {
                let h = GetAncestor(WindowFromPoint(p), GA_ROOT);
                self.owns(h) || shell.spectrum_at(h) || crate::shell::desktop(h)
            };
        if over {
            self.last_over = Some(Instant::now());
        } else if self
            .last_over
            .is_none_or(|t| t.elapsed() > Duration::from_millis(220))
        {
            self.hide_player();
            return;
        }
        let state = (r, m.mask, m.playing, m.liked);
        if self.controls == Some(state) {
            return;
        }
        let l = self
            .player
            .get_or_insert_with(|| Layer::new("Neon · Плеер", true));
        let mut b = card(267, 54);

        draw::player_buttons(&mut b, m, Transform::identity(), true);
        self.clean = Some(b.clone());
        self.hover.paint(&mut b, m.mask, true);
        let opening = self.controls.is_none() && c.animations;
        if l.upload(r, &b, if opening { 24 } else { 255 }) {
            l.place(r, HWND_TOPMOST);
            if opening {
                l.start_fade();
            }
            self.controls = Some(state);
        }
    }
    fn input(&mut self, c: &Settings, f: &Fonts) {
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_null() {
            return;
        }
        let thread = unsafe { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
        let locale = unsafe { GetKeyboardLayout(thread) } as usize as u32 & 0xffff;
        let caps = unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 != 0;
        let Some((old, lang)) = self.previous.replace((caps, locale)) else {
            return;
        };
        let (key, title) = if caps != old && c.caps_osd {
            (
                "Aa".to_owned(),
                if caps {
                    "Caps Lock включён"
                } else {
                    "Caps Lock выключен"
                },
            )
        } else if lang != locale && c.language_osd {
            let mut buf = [0; 85];
            let n = unsafe {
                windows_sys::Win32::Globalization::LCIDToLocaleName(locale, buf.as_mut_ptr(), 85, 0)
            };
            if n < 3 {
                return;
            }
            (
                String::from_utf16_lossy(&buf[..2]).to_uppercase(),
                "Язык ввода",
            )
        } else {
            return;
        };
        let a = layer::work_for(layer::bounds(fg).unwrap_or_default());
        let r = Rect::new(a.x + (a.w - 252) / 2, a.y + 110, 252, 52).fit(a);
        let mut b = card(252, 52);
        draw::fill(
            &mut b,
            &draw::round(12., 9., 48., 34., 10.),
            &draw::solid([123, 91, 177, 106]),
            Transform::identity(),
        );
        draw::text(&mut b, &f.semibold, &key, (36., 25.), 16., 0., draw::LILAC);
        draw::text(
            &mut b,
            &f.semibold,
            title,
            (149., 25.),
            15.,
            0.,
            draw::WHITE,
        );
        let l = self
            .badge
            .get_or_insert_with(|| Layer::new("Neon · Ввод", false));
        self.alpha = if c.animations { 2 } else { 255 };
        if l.upload(r, &b, self.alpha) {
            l.place(r, HWND_TOPMOST);
            self.at = Some((Instant::now(), r));
        }
    }
    pub fn animate(&mut self) -> bool {
        let mut fade = self.player.as_mut().is_some_and(Layer::fade);
        if let (Some((r, mask, _, _)), Some(l), Some(base)) =
            (self.controls, &mut self.player, &self.clean)
        {
            let p = layer::cursor();
            let target = key_at(r, p)
                .filter(|_| unsafe { WindowFromPoint(p) } == l.hwnd)
                .and_then(|x| draw::PlayerHover::hit(x, 117, mask));
            if self.hover.update(Instant::now(), target) {
                let mut b = base.clone();
                self.hover.paint(&mut b, mask, true);
                l.upload(r, &b, l.opacity());
            }
            fade |= self.hover.moving();
        }
        if let (Some((t, r)), Some(l)) = (self.at, &mut self.badge) {
            let x = t.elapsed().as_secs_f32();
            if x >= 1.15 {
                l.hide();
                self.at = None;
            } else {
                let u = if crate::ui::animations_enabled() {
                    (x.min(1.15 - x) / 0.14).clamp(0., 1.)
                } else {
                    1.
                };
                let alpha = (255. * u) as u8;
                if alpha != self.alpha {
                    self.alpha = alpha;
                    l.present(
                        Rect {
                            y: r.y + ((1. - u) * 6.) as i32,
                            ..r
                        },
                        alpha,
                    );
                }
                return fade || u < 1.;
            }
        }
        fade
    }
}
#[test]
fn transport_edges() {
    let r = Rect::new(-200, 104, 267, 54);
    for i in 0..4 {
        assert_eq!(
            key_at(
                r,
                POINT {
                    x: -167 + 67 * i,
                    y: 117
                }
            ),
            Some(105 + i * 67)
        );
    }
    assert_eq!(key_at(r, POINT { x: -134, y: 130 }), None);
    assert_eq!(key_at(r, POINT { x: -167, y: 158 }), None);
}

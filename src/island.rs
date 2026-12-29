use crate::{
    config::{Rect, Settings},
    draw::{self, Fonts, ICE, LILAC, PALE, PINK, WHITE},
    launcher::label,
    layer::{area, cursor, Layer},
    music::{Music, Track, BUTTON_X},
};
use std::time::Instant;
use tiny_skia::{Pixmap, Transform};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::WindowsAndMessaging::HWND_TOPMOST,
};
fn hit(x: i32, y: i32) -> Option<usize> {
    if !(51..=99).contains(&y) {
        return None;
    }
    BUTTON_X[..4].iter().position(|&i| (i - 34 - x).abs() <= 26)
}
fn paint(f: &Fonts, m: &Track, h: i32, hot: Option<usize>, trail: f32) -> Pixmap {
    let mut b = Pixmap::new(344, h as u32).unwrap();
    let t = Transform::identity();
    let card = draw::round(2., 2., 340., h as f32 - 4., 21.);
    draw::fill(
        &mut b,
        &card,
        &draw::gradient(0., 0., 310., 80., &[[43, 25, 61, 250], [14, 10, 26, 252]]),
        t,
    );
    draw::line(&mut b, &card, &draw::edge(344., h as f32), 1.5, t);
    for (i, n) in [8., 18., 12., 22., 9.].into_iter().enumerate() {
        let x = 19. + i as f32 * 5.;
        let hh = if m.playing { n } else { 4. };
        draw::fill(
            &mut b,
            &draw::round(x, 24. - hh / 2., 3., hh, 1.5),
            &draw::gradient(19., 0., 24., 0., &[ICE, LILAC, PINK]),
            t,
        );
    }
    label(&mut b, f, &m.title, (54, 16, 268), 14., WHITE);
    label(&mut b, f, &m.artist, (54, 33, 268), 11., PALE);
    if h > 62 {
        if let Some(i) = hot {
            draw::circle(
                &mut b,
                (BUTTON_X[i] - 34) as f32,
                75.,
                21.,
                [153, 109, 245, 88],
                t,
            );
        }
        draw::player_buttons(&mut b, m, Transform::from_translate(38., 48.), true);
    }
    if trail < 1. {
        let x = 28. + trail * 288.;
        for i in 0..16 {
            let xx = x - i as f32 * 4.;
            if xx > 24. {
                draw::circle(
                    &mut b,
                    xx,
                    h as f32 - 3.,
                    2.,
                    [255, 175, 245, 255 - i * 16],
                    t,
                );
            }
        }
    }
    b
}
#[derive(Default)]
pub(crate) struct Island {
    layer: Option<Layer>,
    at: Rect,
    identity: (String, String, String),
    state: (bool, bool, u8, [u8; 4], bool),
    hot: Option<usize>,
    expanded: bool,
    transition: Option<(Instant, i32)>,
    trail: Option<Instant>,
    motion: bool,
}
impl Island {
    pub fn owns(&self, h: HWND) -> bool {
        self.layer.as_ref().is_some_and(|l| l.hwnd == h)
    }
    pub fn click(&self, p: POINT, m: &mut Music) {
        if self.at.h >= 99 {
            if let Some(i) = hit(p.x - self.at.x, p.y - self.at.y) {
                m.press(BUTTON_X[i], 117);
            }
        }
    }
    fn over(&self, p: POINT) -> bool {
        self.layer.is_some()
            && (self.at.x..self.at.right()).contains(&p.x)
            && (self.at.y..self.at.y + self.at.h).contains(&p.y)
    }
    pub fn tick(&mut self, cfg: &Settings, f: &Fonts, m: &Track, paused: bool) {
        if !cfg.island || paused || m.title.is_empty() || (!m.playing && !self.over(cursor())) {
            if self.layer.is_some() {
                *self = Self::default();
            }
            return;
        }
        let a = area();
        let at = Rect::new(a.x + (a.w - 344) / 2, a.y + 9, 344, self.at.h.max(48));
        let changed =
            self.identity.0 != m.key || self.identity.1 != m.title || self.identity.2 != m.artist;
        let state = (
            m.playing,
            m.liked,
            m.mask,
            crate::palette::map(LILAC),
            cfg.song_trail,
        );
        self.motion = crate::ui::animations_enabled();
        if !cfg.song_trail || !self.motion {
            self.trail = None;
        }
        if changed {
            self.identity = (m.key.clone(), m.title.clone(), m.artist.clone());
            if self.motion && cfg.song_trail {
                self.trail = Some(Instant::now());
            }
        }
        if changed || self.at != at || self.state != state || self.layer.is_none() {
            self.state = state;
            self.at = at;
            self.layer
                .get_or_insert_with(|| Layer::new("Neon · Сейчас играет", true));
            self.render(f, m, 1.);
        }
        self.animate(f, m);
    }
    fn render(&mut self, f: &Fonts, m: &Track, k: f32) {
        if let Some(l) = &mut self.layer {
            let b = paint(f, m, self.at.h, self.hot, k);
            l.upload(self.at, &b, 255);
            l.place(self.at, HWND_TOPMOST);
        }
    }
    pub fn animate(&mut self, f: &Fonts, m: &Track) -> bool {
        if self.layer.is_none() {
            return false;
        }
        let p = cursor();
        let over = self.over(p);
        let hot = if over && self.at.h >= 99 {
            hit(p.x - self.at.x, p.y - self.at.y)
        } else {
            None
        };
        let mut dirty = self.hot != hot;
        self.hot = hot;
        if over != self.expanded {
            self.expanded = over;
            self.transition = Some((Instant::now(), self.at.h));
        }
        if let Some((at, h)) = self.transition {
            let k = if self.motion {
                crate::motion::fraction(at.elapsed().as_secs_f32() / 0.18)
            } else {
                1.
            };
            let to = if self.expanded { 104 } else { 48 };
            let n = h + ((to - h) as f32 * k).round() as i32;
            dirty |= n != self.at.h;
            self.at.h = n;
            if k >= 1. {
                self.transition = None
            }
        }
        let k = self.trail.map_or(1., |at| {
            crate::motion::fraction(at.elapsed().as_secs_f32() / 0.68)
        });
        dirty |= self.trail.is_some();
        if k >= 1. {
            self.trail = None;
        }
        if dirty {
            self.render(f, m, k)
        }
        self.transition.is_some() || self.trail.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn control_geometry() {
        for (i, x) in BUTTON_X[..4].iter().enumerate() {
            assert_eq!(hit(x - 34, 75), Some(i));
        }
        assert_eq!(hit(71, 23), None);
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            let m = Track {
                title: "Ночной город".into(),
                artist: "Neon Tokyo".into(),
                playing: true,
                mask: 63,
                ..Default::default()
            };
            paint(&Fonts::load().unwrap(), &m, 104, Some(3), 0.66)
                .save_png(std::path::PathBuf::from(dir).join("island15.png"))
                .unwrap();
        }
    }
}

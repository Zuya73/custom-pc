//! Expanded view of the existing local player session. Controls still go
//! through Music::press, including its feature mask and track-bound seek.
use crate::{
    config::{Rect, Settings},
    draw::{self, Fonts, ICE, LILAC, PALE, PINK, WHITE},
    layer::{self, Layer},
    music::{Music, Track},
};
use std::time::Instant;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
#[path = "music_art.rs"]
mod art_view;
const HEIGHT: i32 = 283;
const OFFSET: i32 = 124;

// A tiny box-filtered image with bilinear reconstruction keeps the blur cost
// independent of the screen resolution. Clip to the inset of the real card.
pub(crate) fn backdrop(b: &mut Pixmap, album: &Pixmap, radius: f32) {
    let mut tiny = Pixmap::new(10, 6).unwrap();
    let w = album.width();
    let h = album.height();
    for y in 0..6 {
        for x in 0..10 {
            let mut s = [0u32; 3];
            for v in 0..5 {
                for u in 0..5 {
                    let c = album
                        .pixel(
                            ((x * 5 + u) * w / 50).min(w - 1),
                            ((y * 5 + v) * h / 30).min(h - 1),
                        )
                        .unwrap();
                    s[0] += c.red() as u32;
                    s[1] += c.green() as u32;
                    s[2] += c.blue() as u32;
                }
            }
            let rgb = s.map(|n| ((n + 12) / 25) as u8);
            tiny.pixels_mut()[(y * 10 + x) as usize] =
                tiny_skia::PremultipliedColorU8::from_rgba(rgb[0], rgb[1], rgb[2], 255).unwrap();
        }
    }
    let sx = b.width() as f32 / 412.;
    let sy = b.height() as f32;
    let mut mask = tiny_skia::Mask::new(b.width(), b.height()).unwrap();
    let inset = 6. * sx;
    let path = draw::round(
        inset,
        inset,
        b.width() as f32 - 2. * inset,
        sy - 2. * inset,
        radius * sx,
    );
    mask.fill_path(
        &path,
        tiny_skia::FillRule::Winding,
        true,
        Transform::identity(),
    );
    b.draw_pixmap(
        0,
        0,
        tiny.as_ref(),
        &PixmapPaint {
            opacity: 0.23,
            quality: FilterQuality::Bilinear,
            ..Default::default()
        },
        Transform::from_scale(b.width() as f32 / 10., sy / 6.),
        Some(&mask),
    );
}
fn paint(f: &Fonts, m: &Track, s: &Settings, hot: Option<usize>) -> Pixmap {
    let mut b = Pixmap::new(412, HEIGHT as u32).unwrap();
    let t = Transform::identity();
    let card = draw::round(4., 4., 404., (HEIGHT - 8) as f32, 18.);
    draw::fill(
        &mut b,
        &card,
        &draw::gradient(0., 0., 412., 280., &[[43, 25, 61, 255], [14, 10, 26, 255]]),
        t,
    );
    if s.cover_blur && !s.hide_cover {
        if let Some(album) = &m.cover {
            backdrop(&mut b, album, 17.);
        }
    }
    draw::line(&mut b, &card, &draw::edge(412., 280.), 1.5, t);
    let with_cover = !s.hide_cover && m.cover.is_some();
    if let Some(art) = m
        .cover
        .as_ref()
        .filter(|_| with_cover && !matches!(s.music_art, 1 | 2))
    {
        let zoom = 132. / art.width() as f32;
        let mut mask = tiny_skia::Mask::new(412, HEIGHT as u32).unwrap();
        mask.fill_path(
            &draw::round(22., 27., 132., 132., 12.),
            tiny_skia::FillRule::Winding,
            true,
            t,
        );
        b.draw_pixmap(
            0,
            0,
            art.as_ref().as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bicubic,
                ..Default::default()
            },
            Transform::from_translate(22., 27.).pre_scale(zoom, zoom),
            Some(&mask),
        );
    }
    let center = if with_cover { 275. } else { 206. };
    let width = if with_cover { 206. } else { 324. };
    let label = |b: &mut Pixmap, txt: &str, y: f32, size: f32, color| {
        let mut value = String::new();
        let mut left = width;
        for c in txt.chars().filter(|c| !c.is_control()) {
            left -= draw::advance(&f.semibold, c, size);
            if left < size {
                value.push('…');
                break;
            }
            value.push(c)
        }
        draw::text(b, &f.semibold, &value, (center, y), size, 0., color)
    };
    draw::fill(
        &mut b,
        &draw::round(center - 67., 16., 134., 28., 14.),
        &draw::solid(if hot == Some(8) {
            [124, 86, 170, 240]
        } else {
            [74, 50, 100, 206]
        }),
        t,
    );
    label(
        &mut b,
        "Выход звука  ›",
        30.,
        13.,
        if hot == Some(8) { WHITE } else { PALE },
    );
    label(
        &mut b,
        if m.title.is_empty() {
            "Яндекс Музыка"
        } else {
            &m.title
        },
        65.,
        21.,
        WHITE,
    );
    label(
        &mut b,
        if m.mask == 0 {
            "Открой вкладку в Chrome"
        } else if m.artist.is_empty() {
            "Моя волна"
        } else {
            &m.artist
        },
        94.,
        14.,
        PALE,
    );
    if m.accent.is_some() {
        draw::fill(
            &mut b,
            &draw::round(center - 96., 119., 192., 34., 12.),
            &draw::solid(if hot == Some(6) {
                [114, 82, 160, 230]
            } else {
                [74, 50, 100, 206]
            }),
            t,
        );
        let pinned = m.accent == Some(s.custom_color) && s.accent == 5 && !s.theme_override;
        label(
            &mut b,
            if pinned {
                "Цвет закреплён"
            } else {
                "Закрепить цвет"
            },
            136.,
            14.,
            if pinned { ICE } else { LILAC },
        );
    }
    draw::text(
        &mut b,
        &f.semibold,
        "×",
        (386., 24.),
        22.,
        0.,
        if hot == Some(7) { PINK } else { PALE },
    );
    if let Some(n) = m.progress {
        let w = 340. * n.min(1000) as f32 / 1000.;
        draw::fill(
            &mut b,
            &draw::round(36., 183., 340., 5., 2.5),
            &draw::solid([143, 117, 181, 96]),
            t,
        );
        if w > 0. {
            draw::fill(
                &mut b,
                &draw::round(36., 183., w.max(5.), 5., 2.5),
                &draw::gradient(36., 0., 340., 0., &[ICE, LILAC, PINK]),
                t,
            );
        }
        draw::circle(&mut b, 36. + w, 185.5, 4., WHITE, t);
    }
    if let Some(i) = hot.filter(|&i| i < 6 && m.mask & (1 << i) != 0) {
        draw::circle(
            &mut b,
            crate::music::BUTTON_X[i] as f32,
            241.,
            26.,
            [178, 138, 244, 105],
            t,
        );
    }
    draw::player_buttons(
        &mut b,
        m,
        Transform::from_translate(0., OFFSET as f32),
        false,
    );
    b
}
fn placement(anchor: Rect, area: Rect) -> Rect {
    let x = if anchor.x - 424 >= area.x {
        anchor.x - 424
    } else {
        anchor.right() + 12
    };
    let r = if x + 412 <= area.right() {
        Rect::new(x, anchor.y, 412, HEIGHT)
    } else {
        Rect::new(
            anchor.x,
            if anchor.y - HEIGHT - 8 >= area.y {
                anchor.y - HEIGHT - 8
            } else {
                anchor.bottom() + 8
            },
            412,
            HEIGHT,
        )
    };
    r.fit(area)
}
fn contains(r: Rect, p: POINT) -> bool {
    (r.x..r.right()).contains(&p.x) && (r.y..r.bottom()).contains(&p.y)
}
fn hit(x: i32, y: i32, has_cover: bool) -> Option<usize> {
    let center = if has_cover { 275 } else { 206 };
    if (370..405).contains(&x) && (7..43).contains(&y) {
        Some(7)
    } else if (x - center).abs() <= 67 && (16..44).contains(&y) {
        Some(8)
    } else if (x - center).abs() <= 96 && (119..153).contains(&y) {
        Some(6)
    } else {
        crate::music::button_at(x, y - OFFSET)
    }
}
#[derive(PartialEq, Eq)]
struct Appearance {
    pink: [u8; 4],
    hide_cover: bool,
    blur: bool,
    custom: bool,
    stage: bool,
    art: u8,
    animations: bool,
}
#[derive(Default)]
pub(crate) struct Expanded {
    stage: Option<Layer>,
    stage_rect: Option<Rect>,
    art_mode: u8,
    rotating: bool,
    last_paint: Option<Instant>,
    turn: f32,
    layer: Option<Layer>,
    at: Rect,
    anchor: Option<Rect>,
    hot: Option<usize>,
    last: Option<Track>,
    colors: Option<Appearance>,
    image: Option<Pixmap>,
    fade: Option<(Instant, Pixmap)>,
}
impl Expanded {
    pub fn open(&self) -> bool {
        self.layer.is_some()
    }
    pub fn invalidate(&mut self) {
        self.anchor = None;
    }
    pub fn hide(&mut self) {
        *self = Self::default();
    }
    pub fn owns(&self, h: HWND) -> bool {
        self.layer.as_ref().is_some_and(|l| l.hwnd == h)
            || self.stage.as_ref().is_some_and(|l| l.hwnd == h)
    }
    pub fn toggle(&mut self, r: Rect, f: &Fonts, m: &Track, s: &Settings) {
        if self.layer.is_some() {
            self.hide();
            return;
        }
        self.layer = Some(Layer::new("Neon · Яндекс Музыка", true));
        self.update(r, f, m, s)
    }
    pub fn click(&mut self, p: POINT, m: &mut Music, s: &mut Settings) -> bool {
        if !contains(self.at, p) {
            self.hide();
            return false;
        }
        let (x, y) = art_view::local(p, self.at);
        match hit(x, y, !s.hide_cover && m.track.cover.is_some()) {
            Some(7) => self.hide(),
            Some(8) => crate::ui::audio_outputs(),
            Some(6) => {
                if let Some(rgb) = m.track.accent {
                    s.custom_color = rgb;
                    s.accent = 5;
                    s.theme_override = false;
                    self.last = None;
                    return true;
                }
            }
            _ if (175..=199).contains(&y) => {
                m.press(x, 85);
            }
            _ => {
                m.press(x, y - OFFSET);
            }
        }
        false
    }
    pub fn update(&mut self, anchor: Rect, f: &Fonts, m: &Track, s: &Settings) {
        if self.layer.is_none() {
            return;
        }
        let p = layer::cursor();
        if self.stage.is_some() && unsafe { GetAsyncKeyState(VK_ESCAPE as i32) < 0 } {
            self.hide();
            return;
        }
        if self.last.is_some()
            && self.stage.is_none()
            && !contains(anchor, p)
            && !contains(self.at, p)
            && unsafe {
                GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0
            }
        {
            self.hide();
            return;
        }
        let hot = if contains(self.at, p) && self.owns(unsafe { WindowFromPoint(p) }) {
            let (x, y) = art_view::local(p, self.at);
            hit(x, y, !s.hide_cover && m.cover.is_some())
        } else {
            None
        };
        let colors = Some(Appearance {
            pink: crate::palette::map(PINK),
            hide_cover: s.hide_cover,
            blur: s.cover_blur,
            custom: s.accent == 5 && m.accent == Some(s.custom_color),
            stage: s.music_stage,
            art: s.music_art,
            animations: s.animations,
        });
        if self.anchor == Some(anchor)
            && self.last.as_ref() == Some(m)
            && hot == self.hot
            && colors == self.colors
        {
            return;
        }
        let refresh = self.anchor != Some(anchor) || self.colors != colors;
        self.anchor = Some(anchor);
        self.at = placement(anchor, layer::work_for(anchor));
        self.colors = colors;
        self.hot = hot;
        let b = paint(f, m, s, hot);
        let new_track = self.last.as_ref().is_some_and(|v| {
            v.key != m.key || v.cover_id != m.cover_id || v.cover.is_some() != m.cover.is_some()
        });
        let opening = self.last.is_none() && s.animations;
        if s.music_stage {
            let screen = layer::monitor_rect(anchor, true);
            if refresh || new_track || self.stage_rect != Some(screen) {
                let cover = m.cover.as_deref().filter(|_| !s.hide_cover && s.cover_blur);
                self.stage_rect = None;
                if let Some(bg) = art_view::stage_bg(screen, cover) {
                    let l = self
                        .stage
                        .get_or_insert_with(|| Layer::new("Neon · Музыкальный экран", true));
                    if l.upload(screen, &bg, 255) {
                        l.place(screen, HWND_TOPMOST);
                        self.stage_rect = Some(screen);
                    }
                }
            }
        } else {
            self.stage_rect = None;
        }
        if let Some(screen) = self.stage_rect {
            self.at = art_view::stage_rect(screen)
        } else {
            self.stage = None;
        }
        let old_mode = self.art_mode;
        let old_turn = self.turn;
        self.art_mode = if s.hide_cover || m.cover.is_none() {
            0
        } else {
            s.music_art
        };
        self.rotating = self.art_mode != 0 && m.playing && s.animations;
        if !s.animations {
            self.fade = None
        }
        if new_track {
            self.turn = 0.;
        }
        self.last_paint = None;
        if new_track && s.animations {
            self.fade = self.image.take().map(|mut old| {
                if let Some(art) = self.last.as_ref().and_then(|v| v.cover.as_deref()) {
                    art_view::detail(
                        &mut old,
                        art,
                        old_mode,
                        old_turn,
                        &[0.; crate::audio::BANDS],
                    );
                }
                (Instant::now(), old)
            });
        }
        let layer = self.layer.as_mut().unwrap();
        if self.fade.is_none() && (opening || self.art_mode == 0) {
            let mut first;
            let b = if let Some(album) = m.cover.as_deref().filter(|_| self.art_mode != 0) {
                first = b.clone();
                art_view::detail(
                    &mut first,
                    album,
                    self.art_mode,
                    self.turn,
                    &[0.; crate::audio::BANDS],
                );
                &first
            } else {
                &b
            };
            let display = if self.stage.is_some() {
                Some(art_view::zoomed(b, self.at))
            } else {
                None
            };
            layer.upload(
                self.at,
                display.as_ref().unwrap_or(b),
                if opening { 24 } else { 255 },
            );
        }
        layer.place(self.at, HWND_TOPMOST);
        if let Some(bg) = &self.stage {
            unsafe {
                SetWindowPos(
                    bg.hwnd,
                    layer.hwnd,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
        if opening {
            layer.start_fade();
        }
        self.last = Some(m.clone());
        self.image = Some(b);
    }
    pub fn animate(&mut self, levels: &crate::audio::Levels) -> bool {
        let Some(layer) = self.layer.as_mut() else {
            return false;
        };
        if layer.fade() {
            return true;
        }
        let Some(image) = &self.image else {
            return false;
        };
        let now = Instant::now();
        if self.fade.is_none()
            && (self.art_mode == 0
                || self
                    .last_paint
                    .is_some_and(|p| !self.rotating || now.duration_since(p).as_millis() < 30))
        {
            return false;
        }
        if let Some(start) = self.last_paint.filter(|_| self.rotating) {
            self.turn = (self.turn + now.duration_since(start).as_secs_f32().min(0.1) / 9.).fract();
        }
        self.last_paint = Some(now);
        let mut frame = image.clone();
        if let Some(album) = self.last.as_ref().and_then(|m| m.cover.as_deref()) {
            art_view::detail(&mut frame, album, self.art_mode, self.turn, levels);
        }
        if let Some((at, old)) = &self.fade {
            let opacity = crate::motion::fraction(at.elapsed().as_secs_f32() / 0.26);
            if opacity >= 1. {
                self.fade = None;
            } else {
                frame.draw_pixmap(
                    0,
                    0,
                    old.as_ref(),
                    &PixmapPaint {
                        opacity: 1. - opacity,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        if self.stage.is_some() {
            frame = art_view::zoomed(&frame, self.at);
        }
        layer.upload(self.at, &frame, 255);
        self.fade.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_controls_are_aligned() {
        for (i, x) in crate::music::BUTTON_X.into_iter().enumerate() {
            assert_eq!(hit(x, 241, true), Some(i));
        }
        assert_eq!(hit(386, 22, true), Some(7));
        assert_eq!(hit(275, 30, true), Some(8));
        assert_eq!(hit(206, 30, false), Some(8));
        assert_eq!(hit(255, 136, true), Some(6));
        let area = Rect::new(-1920, 0, 1920, 1032);
        let p = placement(Rect::new(-420, 300, 412, 154), area);
        assert_eq!(p, p.fit(area));
        assert!(p.right() <= -420)
    }
    #[test]
    #[ignore = "render a synthetic player"]
    fn player_image() {
        let mut cfg = Settings::new(Rect::default());
        cfg.cover_blur = true;
        let f = Fonts::load().unwrap();
        let mut art = Pixmap::new(132, 132).unwrap();
        draw::fill(
            &mut art,
            &draw::round(0., 0., 132., 132., 3.),
            &draw::gradient(0., 0., 75., 125., &[LILAC, PINK, [27, 8, 66, 255]]),
            Transform::identity(),
        );
        draw::circle(
            &mut art,
            66.,
            59.,
            36.,
            [255, 180, 118, 255],
            Transform::identity(),
        );
        for i in 0..10 {
            let h = ((i * 631) % 47 + 14) as f32;
            draw::fill(
                &mut art,
                &draw::round(i as f32 * 14., 132. - h, 12., h, 0.),
                &draw::solid([23, 10, 47, 255]),
                Transform::identity(),
            );
        }
        let m = Track {
            title: "Ночной экспресс".into(),
            artist: "Neon Avenue".into(),
            mask: 127,
            liked: true,
            playing: true,
            accent: Some([214, 94, 153]),
            cover: Some(std::rc::Rc::new(art)),
            progress: Some(435),
            ..Default::default()
        };
        let img = paint(&f, &m, &cfg, Some(1));
        let mut gallery = Pixmap::new(412 * 2, HEIGHT as u32 * 2).unwrap();
        let levels: crate::audio::Levels =
            std::array::from_fn(|i| 0.5 + 0.4 * (i as f32 * 1.35).sin());
        for mode in 0..4 {
            cfg.music_art = mode;
            let mut frame = paint(&f, &m, &cfg, Some(1));
            art_view::detail(&mut frame, m.cover.as_deref().unwrap(), mode, 0.07, &levels);
            gallery.draw_pixmap(
                (mode as i32 % 2) * 412,
                (mode as i32 / 2) * HEIGHT,
                frame.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
        }
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            gallery
                .save_png(std::path::PathBuf::from(dir).join("music14.png"))
                .unwrap();
        }
        if let Some(dir) = std::env::var_os("NEON_PREVIEW_DIR") {
            img.save_png(std::path::PathBuf::from(dir).join("expanded.png"))
                .unwrap();
        }
    }
}

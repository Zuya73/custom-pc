use crate::{
    config::Rect,
    draw::{self, Fonts},
    layer::{area, Layer},
};
use std::time::Instant;
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_TOPMOST;

pub struct Toast {
    layer: Layer,
    animation: Option<(Instant, Rect)>,
    alpha: u8,
    base: Option<tiny_skia::Pixmap>,
    step: u32,
}
impl Toast {
    pub fn new() -> Self {
        Self {
            layer: Layer::new("Neon · Событие", false),
            animation: None,
            alpha: 0,
            base: None,
            step: 0,
        }
    }
    pub fn hide(&mut self) {
        self.layer.hide();
        self.animation = None;
        self.base = None;
    }
    pub fn show(&mut self, fonts: &Fonts, msg: &str) {
        self.open(paint(fonts, msg));
    }
    pub fn track(&mut self, fonts: &Fonts, track: &crate::music::Track) {
        let Some(cover) = &track.cover else {
            self.show(fonts, &track.title);
            return;
        };
        let mut b = background();
        b.draw_pixmap(
            0,
            0,
            cover.as_ref().as_ref(),
            &tiny_skia::PixmapPaint {
                quality: tiny_skia::FilterQuality::Bicubic,
                ..Default::default()
            },
            tiny_skia::Transform::from_scale(
                46. / cover.width() as f32,
                46. / cover.height() as f32,
            )
            .post_translate(17., 14.),
            None,
        );
        crate::launcher::label(&mut b, fonts, &track.title, (78, 26, 268), 16., draw::WHITE);
        crate::launcher::label(
            &mut b,
            fonts,
            if track.artist.is_empty() {
                "Яндекс Музыка"
            } else {
                &track.artist
            },
            (78, 49, 268),
            14.,
            draw::LILAC,
        );
        self.open(b);
    }
    fn open(&mut self, img: tiny_skia::Pixmap) {
        let a = area();
        let pos = Rect::new(a.right() - 384, a.bottom() - 106, 370, 78).fit(a);
        if self.layer.upload(pos, &img, 1) {
            self.layer.place(pos, HWND_TOPMOST);
            self.alpha = 1;
            self.base = Some(img);
            self.step = 0;
            self.animation = Some((Instant::now(), pos));
        }
    }
    pub fn tick(&mut self) -> bool {
        let Some((at, r)) = self.animation else {
            return false;
        };
        let elapsed = at.elapsed().as_secs_f32();
        if elapsed > 4.5 {
            self.hide();
            return false;
        }
        let progress = if crate::ui::animations_enabled() {
            (elapsed.min(4.5 - elapsed) / 0.19).clamp(0., 1.)
        } else {
            1.
        };
        let ease = 1. - (1. - progress).powi(3);
        let pos = Rect {
            y: r.y + ((1. - ease) * 10.) as i32,
            ..r
        };
        let alpha = (ease * 255.).max(1.) as u8;
        let step = (elapsed * 24.) as u32;
        if self.step != step && crate::ui::animations_enabled() {
            self.step = step;
            if let Some(mut img) = self.base.clone() {
                let w = 316. * (1. - elapsed / 4.5);
                if w > 2. {
                    draw::fill(
                        &mut img,
                        &draw::round(27., 66., w, 2., 1.),
                        &draw::gradient(27., 0., 316., 0., &[draw::ICE, draw::LILAC, draw::PINK]),
                        tiny_skia::Transform::identity(),
                    );
                }
                self.layer.upload(pos, &img, alpha);
                self.alpha = alpha;
            }
        } else if self.alpha != alpha {
            self.alpha = alpha;
            self.layer.present(pos, alpha);
        }
        progress < 1.
    }
}
fn background() -> tiny_skia::Pixmap {
    let mut b = tiny_skia::Pixmap::new(370, 78).unwrap();
    let t = tiny_skia::Transform::identity();
    let p = draw::round(2., 2., 366., 74., 18.);
    draw::fill(
        &mut b,
        &p,
        &draw::gradient(0., 0., 366., 74., &[[45, 27, 64, 255], [21, 13, 35, 255]]),
        t,
    );
    draw::line(&mut b, &p, &draw::edge(368., 76.), 1.4, t);
    b
}
fn paint(f: &Fonts, msg: &str) -> tiny_skia::Pixmap {
    let mut b = background();
    draw::text(
        &mut b,
        &f.semibold,
        "NEON TOKYO",
        (185., 22.),
        12.,
        1.4,
        draw::LILAC,
    );
    let mut title = String::new();
    let mut width = 0.;
    for c in msg.chars() {
        width += f.semibold.metrics(c, 16.).advance_width;
        if width > 312. {
            title.push('…');
            break;
        }
        title.push(c);
    }
    draw::text(
        &mut b,
        &f.semibold,
        &title,
        (185., 49.),
        16.,
        0.,
        draw::WHITE,
    );
    b
}
#[test]
fn fits_long_notice() {
    let fonts = Fonts::load().unwrap();
    let b = paint(&fonts, &"Проверка события ".repeat(20));
    assert_eq!(b.width(), 370);
    assert!(b.data().contains(&255));
}

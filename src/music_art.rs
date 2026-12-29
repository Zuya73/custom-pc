//! Visual reactions to measured playback levels. No audio buffers or account data.
use super::*;
use crate::audio::{Levels, BANDS};
use tiny_skia::{FillRule, PathBuilder};
pub(super) fn detail(b: &mut Pixmap, art: &Pixmap, mode: u8, turn: f32, levels: &Levels) {
    let t = Transform::identity();
    let cx = 88.;
    let cy = 93.;
    let (w, h) = (art.width() as f32, art.height() as f32);
    let circle = |b: &mut Pixmap, r: f32, c| draw::circle(b, cx, cy, r, c, t);
    if mode == 3 {
        let path = draw::round(22., 27., 132., 132., 12.);
        draw::fill(b, &path, &draw::solid([10, 7, 24, 120]), t);
        let mut bars = PathBuilder::new();
        for i in 0..31 {
            let v = levels[i * 2].clamp(0., 1.);
            let y = 1.2 + v * 42.;
            let x = 28. + i as f32 * 4.;
            bars.move_to(x, cy - y);
            bars.line_to(x, cy + y);
        }
        if let Some(p) = bars.finish() {
            draw::line(
                b,
                &p,
                &draw::gradient(28., 80., 118., 0., &[ICE, LILAC, PINK]),
                2.4,
                t,
            )
        }
        return;
    }
    if !(1..=2).contains(&mode) {
        return;
    }
    let vinyl = mode == 1;
    let r = if vinyl { 35. } else { 46. };
    if vinyl {
        circle(b, 65., [12, 8, 21, 255]);
        for i in 0..10 {
            let r = 39. + i as f32 * 2.6;
            let ring = PathBuilder::from_circle(cx, cy, r).unwrap();
            draw::line(b, &ring, &draw::solid([154, 126, 185, 54]), 0.8, t)
        }
        for i in 0..2 {
            let mut p = PathBuilder::new();
            for n in 0..32 {
                let a = turn * std::f32::consts::TAU
                    + i as f32 * std::f32::consts::PI
                    + n as f32 * 0.014;
                let (y, x) = a.sin_cos();
                p.move_to(cx + x * 36., cy + y * 36.);
                p.line_to(cx + x * 63., cy + y * 63.);
            }
            draw::line(
                b,
                &p.finish().unwrap(),
                &draw::solid([203, 189, 251, 29]),
                0.9,
                t,
            )
        }
    } else {
        let mut path = PathBuilder::new();
        for i in 0..64 {
            let angle = i as f32 * std::f32::consts::TAU / 64.;
            let (y, x) = angle.sin_cos();
            let amp = levels[i * BANDS / 64].clamp(0., 1.);
            let outer = 54. + amp * 15.;
            path.move_to(cx + x * 50., cy + y * 50.);
            path.line_to(cx + x * outer, cy + y * outer);
        }
        draw::line(
            b,
            &path.finish().unwrap(),
            &draw::gradient(20., 36., 123., 120., &[ICE, LILAC, PINK]),
            2.6,
            t,
        );
    }
    let mut mask = tiny_skia::Mask::new(b.width(), b.height()).unwrap();
    mask.fill_path(
        &PathBuilder::from_circle(cx, cy, r).unwrap(),
        FillRule::Winding,
        true,
        t,
    );
    let tr = Transform::from_translate(-w / 2., -h / 2.)
        .post_scale(2. * r / w, 2. * r / h)
        .post_rotate(if vinyl { turn * 360. } else { 0. })
        .post_translate(cx, cy);
    b.draw_pixmap(
        0,
        0,
        art.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        },
        tr,
        Some(&mask),
    );
    if vinyl {
        circle(b, 6., [22, 12, 42, 255]);
        circle(b, 2., LILAC)
    }
}
pub(super) fn stage_bg(r: Rect, art: Option<&Pixmap>) -> Option<Pixmap> {
    if r.w < 412 || r.h < HEIGHT || i64::from(r.w) * i64::from(r.h) > 13_000_000 {
        return None;
    }
    let mut base = Pixmap::new(720, 405)?;
    draw::fill(
        &mut base,
        &draw::round(0., 0., 720., 405., 0.),
        &draw::gradient(
            0.,
            0.,
            720.,
            405.,
            &[[36, 23, 54, 255], [12, 8, 22, 255], [30, 14, 39, 255]],
        ),
        Transform::identity(),
    );
    if let Some(art) = art {
        backdrop(&mut base, art, 4.);
    }
    let mut out = Pixmap::new(r.w as u32, r.h as u32)?;
    out.draw_pixmap(
        0,
        0,
        base.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        },
        Transform::from_translate(-15., -15.).post_scale(r.w as f32 / 690., r.h as f32 / 375.),
        None,
    );
    Some(out)
}
pub(super) fn zoomed(b: &Pixmap, r: Rect) -> Pixmap {
    let mut out = Pixmap::new(r.w as u32, r.h as u32).unwrap();
    out.draw_pixmap(
        0,
        0,
        b.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        },
        Transform::from_scale(r.w as f32 / 412., r.h as f32 / HEIGHT as f32),
        None,
    );
    out
}
pub(super) fn stage_rect(area: Rect) -> Rect {
    let scale = (area.w as f32 / 600.)
        .min(area.h as f32 / 460.)
        .clamp(1., 2.);
    let (w, h) = (
        (412. * scale).round() as i32,
        (HEIGHT as f32 * scale).round() as i32,
    );
    Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h)
}
pub(super) fn local(p: POINT, r: Rect) -> (i32, i32) {
    (
        (p.x - r.x) * 412 / r.w.max(1),
        (p.y - r.y) * HEIGHT / r.h.max(1),
    )
}
#[test]
fn scaled_player_hit_targets() {
    for (w, h) in [(1920, 1080), (2560, 1440), (1280, 720), (1024, 768)] {
        let a = Rect::new(-w, 0, w, h);
        let r = stage_rect(a);
        assert_eq!(r, r.fit(a));
        for (id, x) in crate::music::BUTTON_X.iter().enumerate() {
            let (x, y) = local(
                POINT {
                    x: r.x + x * r.w / 412,
                    y: r.y + 241 * r.h / HEIGHT,
                },
                r,
            );
            assert_eq!(hit(x, y, true), Some(id));
        }
    }
}

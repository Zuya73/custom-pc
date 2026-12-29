//! Coordinate transforms and hit testing shared by the canvas and overlay controls.
use super::{Control, Pixmap, Rect, Row, Transform, BASE_ORDER, H, NAV, PER_PAGE, POINT, W};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Hit {
    Search,
    Favorites,
    Star(usize),
    History,
    Redo,
    Try,
    Compare,
    Turn(i32),
    Close,
    Tab(usize),
    Row(usize, i32),
    Inspect(usize),
    Page(usize),
}

pub(super) fn hit(x: i32, y: i32, list: &[Row]) -> Option<Hit> {
    if (W - 55..W - 11).contains(&x) && (13..55).contains(&y) {
        return Some(Hit::Close);
    }
    if (16..193).contains(&x) && (52..78).contains(&y) {
        return Some(if x > 153 { Hit::Favorites } else { Hit::Search });
    }
    if (16..193).contains(&x) && (502..586).contains(&y) {
        return Some(Hit::Turn(i32::from(x >= 105) + 2 * i32::from(y >= 543)));
    }
    if (599..730).contains(&x) && (14..49).contains(&y) {
        return Some(if x < 665 { Hit::History } else { Hit::Redo });
    }
    if (484..593).contains(&x) && (14..49).contains(&y) {
        return Some(Hit::Try);
    }
    if (981..1124).contains(&x) && (14..46).contains(&y) {
        return Some(Hit::Compare);
    }
    if (16..193).contains(&x) && y >= 78 {
        let i = (y - 78) / NAV;
        if i < PER_PAGE as i32 && (y - 78) % NAV < NAV - 1 {
            return Some(Hit::Tab(BASE_ORDER[i as usize]));
        }
    }
    if (225..730).contains(&x) && y >= 90 {
        let i = ((y - 90) / 53) as usize;
        if (y - 90) % 53 < 48 {
            let item = list.get(i)?;
            if (514..542).contains(&x) {
                return Some(Hit::Star(i));
            }
            let start = match item.2 {
                Control::Toggle(_) => 657,
                Control::Button(_) | Control::Step(_) => 543,
            };
            if x < start || (matches!(item.2, Control::Step(_)) && (588..676).contains(&x)) {
                return Some(Hit::Inspect(i));
            }
            return Some(Hit::Row(
                i,
                if matches!(item.2, Control::Step(_)) && x < 588 {
                    -1
                } else {
                    1
                },
            ));
        }
    }
    None
}

// Use a single logical coordinate space for painting, dragging, and hit tests.
pub(super) fn bounds(a: Rect) -> Rect {
    let k = (a.w as f32 / W as f32).min(a.h as f32 / H as f32).min(1.);
    let w = (W as f32 * k).round().max(1.) as i32;
    let h = (H as f32 * k).round().max(1.) as i32;
    Rect::new(a.x + (a.w - w) / 2, a.y + (a.h - h) / 2, w, h)
}
pub(super) fn refit(current: Rect, work: Rect) -> Rect {
    let size = bounds(work);
    Rect::new(current.x, current.y, size.w, size.h).fit(work)
}
pub(super) fn local(r: Rect, p: POINT) -> (i32, i32) {
    (
        ((p.x - r.x) * W).div_euclid(r.w.max(1)),
        ((p.y - r.y) * H).div_euclid(r.h.max(1)),
    )
}
pub(super) fn fit_image(img: Pixmap, r: Rect) -> Pixmap {
    if (r.w, r.h) == (W, H) {
        return img;
    }
    let mut dst = Pixmap::new(r.w as u32, r.h as u32).unwrap();
    dst.draw_pixmap(
        0,
        0,
        img.as_ref(),
        &tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        },
        Transform::from_scale(r.w as f32 / W as f32, r.h as f32 / H as f32),
        None,
    );
    dst
}

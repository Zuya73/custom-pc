use super::BoxPx;
use tiny_skia::*;
pub(crate) type Ink = [u8; 4];
pub(crate) const WHITE: Ink = [255, 255, 255, 255];
pub(crate) const ICE: Ink = [149, 173, 255, 255];
pub(crate) const LILAC: Ink = [179, 142, 255, 255];
pub(crate) const PINK: Ink = [255, 87, 187, 255];
pub(crate) const PALE: Ink = [231, 212, 255, 255];
pub(crate) fn color(c: Ink) -> Color {
    let [r, g, b, a] = crate::palette::map(c);
    Color::from_rgba8(r, g, b, a)
}
pub(crate) fn solid(c: Ink) -> Paint<'static> {
    Paint {
        shader: Shader::SolidColor(color(c)),
        ..Default::default()
    }
}
pub(crate) fn gradient(x: f32, y: f32, w: f32, h: f32, inks: &[Ink]) -> Paint<'static> {
    let stops = crate::palette::custom_stops(inks).unwrap_or_else(|| {
        let inks = crate::palette::gradient_inks(inks);
        inks.iter()
            .enumerate()
            .map(|(i, c)| GradientStop::new(i as f32 / (inks.len() - 1) as f32, color(*c)))
            .collect()
    });
    Paint {
        shader: LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x + w, y + h),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap(),
        ..Default::default()
    }
}
pub(crate) fn edge(w: f32, h: f32) -> Paint<'static> {
    gradient(
        0.,
        0.,
        w,
        h,
        &[
            LILAC,
            [134, 105, 203, 255],
            [226, 104, 202, 255],
            PINK,
            LILAC,
        ],
    )
}
pub(crate) fn round(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut p = PathBuilder::new();
    let b = y + h;
    let a = x + w;
    let r = crate::palette::radius(r).min(w / 2.).min(h / 2.);
    let k = r * 0.448;
    p.move_to(x + r, y);
    p.line_to(a - r, y);
    p.cubic_to(a - k, y, a, y + k, a, y + r);
    p.line_to(a, b - r);
    p.cubic_to(a, b - k, a - k, b, a - r, b);
    p.line_to(x + r, b);
    p.cubic_to(x + k, b, x, b - k, x, b - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish().unwrap()
}
pub(crate) fn line(b: &mut Pixmap, path: &Path, paint: &Paint, width: f32, t: Transform) {
    b.stroke_path(
        path,
        paint,
        &Stroke {
            width,
            line_cap: LineCap::Round,
            ..Default::default()
        },
        t,
        None,
    )
}
pub(crate) fn fill(b: &mut Pixmap, path: &Path, paint: &Paint, t: Transform) {
    b.fill_path(path, paint, FillRule::Winding, t, None)
}
pub(crate) fn circle(b: &mut Pixmap, x: f32, y: f32, r: f32, c: Ink, t: Transform) {
    fill(b, &PathBuilder::from_circle(x, y, r).unwrap(), &solid(c), t)
}
pub fn logo() -> Pixmap {
    let mut b = Pixmap::new(23, 23).unwrap();
    let paint = gradient(
        0.,
        0.,
        23.,
        23.,
        &[[211, 185, 255, 255], LILAC, [234, 103, 221, 255], PINK],
    );
    for x in [0., 12.] {
        for y in [0., 12.] {
            b.fill_rect(
                Rect::from_xywh(x, y, 11., 11.).unwrap(),
                &paint,
                Transform::identity(),
                None,
            );
        }
    }
    b
}
pub fn frame(w: i32, h: i32, boxes: &[BoxPx], radius: f32) -> Pixmap {
    let mut b = Pixmap::new(w as u32, h as u32).unwrap();
    for r in boxes {
        let p = round(r.x as f32, r.y as f32, r.w as f32, r.h as f32, radius);
        let t = Transform::identity();
        line(&mut b, &p, &solid([175, 95, 239, 58]), 5., t);
        line(
            &mut b,
            &p,
            &gradient(r.x as f32, 0., r.w as f32, 0., &[LILAC, PINK, LILAC]),
            2.15,
            t,
        );
    }
    b
}
